//! The simulated disk: a [`SpillIo`] with visible and durable bytes and seeded faults, and a
//! streamed schedule ([`Schedule`]) run over it with the spill forced on every eviction.
//!
//! A write goes to `<path>.tmp`, is synced (its bytes become durable) and renamed over the
//! path, as [`svet_world::persist::write_durable`] does; a rename and a remove reach both the visible
//! and the durable side. A failed write leaves a part of the temporary file visible and never
//! synced. [`SimDisk::crash`] throws away everything that was not synced and, with
//! [`Faults::truncate_on_crash`], cuts one durable file at a seeded byte, as a torn write.
//!
//! A fault is drawn from a hash of the seed, the operation, the path and the path's attempt
//! count, so the workers' order does not change which call fails.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use svet_world::hash::Fnv1a;
use svet_world::{
    ChunkCoord, StreamConfig, StreamError, Streamer, World, layout::Chunk, persist::PersistConfig,
    persist::SpillError, persist::SpillIo, persist::decode_spill, persist::encode_spill,
    persist::tmp_path, stream::Residency, stream::Tier,
};

use crate::stream_steps::{NoiseSource, Schedule, StreamStep, focus_voxel, table};

/// Where the streamer's spill files go on the simulated disk.
pub const SPILL_DIR: &str = "/sim/spill";

/// The faults a [`SimDisk`] injects, each in parts per million of its calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    /// Writes that fail, ppm.
    pub fail_write_ppm: u32,
    /// Renames that fail, ppm.
    pub fail_rename_ppm: u32,
    /// Reads that fail, ppm.
    pub fail_read_ppm: u32,
    /// [`SimDisk::crash`] cuts one durable file at a seeded byte.
    pub truncate_on_crash: bool,
    /// A planted bug: every write keeps a truncated file, visible and durable, and reports
    /// `Ok`.
    pub keep_truncated: bool,
}

impl Faults {
    /// The gate's faults: 5 % of writes, renames and reads fail, and a crash tears a file.
    pub const GATE: Self = Self {
        fail_write_ppm: 50_000,
        fail_rename_ppm: 50_000,
        fail_read_ppm: 50_000,
        truncate_on_crash: true,
        keep_truncated: false,
    };
}

/// What a [`SimDisk`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiskCounts {
    /// Write calls, failed ones included.
    pub writes: u64,
    /// Writes that failed.
    pub failed_writes: u64,
    /// Renames that failed.
    pub failed_renames: u64,
    /// Read calls, failed ones included.
    pub reads: u64,
    /// Reads that failed.
    pub failed_reads: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Call {
    Write,
    Rename,
    Read,
    Cut,
}

struct State {
    visible: BTreeMap<PathBuf, Vec<u8>>,
    durable: BTreeMap<PathBuf, Vec<u8>>,
    attempts: BTreeMap<(Call, PathBuf), u64>,
    counts: DiskCounts,
}

/// A disk in memory with visible and durable bytes and seeded faults.
pub struct SimDisk {
    seed: u64,
    faults: Faults,
    state: Mutex<State>,
}

impl SimDisk {
    /// An empty disk whose faults are drawn from `seed`.
    pub fn new(seed: u64, faults: Faults) -> Self {
        Self {
            seed,
            faults,
            state: Mutex::new(State {
                visible: BTreeMap::new(),
                durable: BTreeMap::new(),
                attempts: BTreeMap::new(),
                counts: DiskCounts::default(),
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A draw for `call` on `path`, from the seed and the path's attempt count.
    fn draw(&self, st: &mut State, call: Call, path: &Path) -> u64 {
        let n = st.attempts.entry((call, path.to_owned())).or_insert(0);
        *n += 1;
        let mut h = Fnv1a::default();
        h.write(&self.seed.to_le_bytes());
        h.write(&[call as u8]);
        h.write(path.as_os_str().as_encoded_bytes());
        h.write(&n.to_le_bytes());
        h.finish()
    }

    fn fails(&self, st: &mut State, call: Call, path: &Path, ppm: u32) -> bool {
        ppm > 0 && self.draw(st, call, path) % 1_000_000 < u64::from(ppm)
    }

    /// Makes `path`'s visible bytes durable.
    pub fn sync(&self, path: &Path) {
        let mut st = self.lock();
        if let Some(b) = st.visible.get(path).cloned() {
            st.durable.insert(path.to_owned(), b);
        }
    }

    /// A power cut: the visible files become the durable ones and, with
    /// [`Faults::truncate_on_crash`], one of them is cut at a seeded byte. Returns the cut file.
    pub fn crash(&self) -> Option<PathBuf> {
        let mut st = self.lock();
        let mut cut = None;
        if self.faults.truncate_on_crash && !st.durable.is_empty() {
            let pick = self.draw(&mut st, Call::Cut, Path::new(""));
            let path = st
                .durable
                .keys()
                .nth((pick % st.durable.len() as u64) as usize)
                .cloned()
                .expect("a durable file");
            let at = self.draw(&mut st, Call::Cut, &path);
            let bytes = st.durable.get_mut(&path).expect("a durable file");
            bytes.truncate((at % bytes.len().max(1) as u64) as usize);
            cut = Some(path);
        }
        st.visible = st.durable.clone();
        cut
    }

    /// The durable files and their bytes, by path.
    pub fn durable(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        self.lock().durable.clone()
    }

    /// What the disk did so far.
    pub fn counts(&self) -> DiskCounts {
        self.lock().counts
    }
}

impl SpillIo for SimDisk {
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), SpillError> {
        let tmp = tmp_path(path);
        let mut st = self.lock();
        st.counts.writes += 1;
        if self.fails(&mut st, Call::Write, path, self.faults.fail_write_ppm) {
            let at = (self.draw(&mut st, Call::Cut, &tmp) % bytes.len().max(1) as u64) as usize;
            st.visible.insert(tmp, bytes[..at].to_vec());
            st.counts.failed_writes += 1;
            return Err(SpillError::Io);
        }
        let kept = if self.faults.keep_truncated {
            &bytes[..bytes.len() / 2]
        } else {
            bytes
        };
        st.visible.insert(tmp.clone(), kept.to_vec());
        st.durable.insert(tmp.clone(), kept.to_vec());
        if self.fails(&mut st, Call::Rename, path, self.faults.fail_rename_ppm) {
            st.visible.remove(&tmp);
            st.durable.remove(&tmp);
            st.counts.failed_renames += 1;
            return Err(SpillError::Io);
        }
        let st = &mut *st;
        for side in [&mut st.visible, &mut st.durable] {
            let b = side.remove(&tmp).expect("the synced temporary file");
            side.insert(path.to_owned(), b);
        }
        Ok(())
    }

    fn read(&self, path: &Path) -> Result<Vec<u8>, SpillError> {
        let mut st = self.lock();
        st.counts.reads += 1;
        if self.fails(&mut st, Call::Read, path, self.faults.fail_read_ppm) {
            st.counts.failed_reads += 1;
            return Err(SpillError::Io);
        }
        st.visible.get(path).cloned().ok_or(SpillError::Io)
    }

    fn remove(&self, path: &Path) {
        let mut st = self.lock();
        st.visible.remove(path);
        st.durable.remove(path);
    }
}

/// The chunk a spill file's name says it holds: `chunk_X_Y_Z_SEQ.vxs`, maybe with `.tmp`.
pub fn file_coord(path: &Path) -> Option<ChunkCoord> {
    let name = path.file_name()?.to_str()?.strip_prefix("chunk_")?;
    let mut it = name.split('_').map(str::parse::<i32>);
    Some(ChunkCoord([
        it.next()?.ok()?,
        it.next()?.ok()?,
        it.next()?.ok()?,
    ]))
}

/// What a disk run saw.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiskSummary {
    /// Edits the world applied.
    pub edits_applied: u64,
    /// Resident edited chunks compared with their last edited bytes, over the run.
    pub compared: u64,
    /// The spill errors the streamer reported, in order.
    pub errors: Vec<StreamError>,
    /// What the disk did.
    pub counts: DiskCounts,
    /// The file the crash cut, if any.
    pub cut: Option<PathBuf>,
    /// Durable files after the crash, and those of them that decode as `Corrupt`.
    pub durable_files: usize,
    /// Of [`Self::durable_files`], those that decode as `Corrupt`.
    pub corrupt_files: usize,
}

/// The streamer configuration of a disk run: full radius 1, LOD radius 1, no hysteresis,
/// and a RAM cap of one empty chunk, so every edited chunk spills on eviction.
pub fn config() -> StreamConfig {
    StreamConfig {
        residency: Residency {
            r_full: 1,
            r_lod: 1,
            hysteresis: 0,
            clip: None,
        },
        workers: 2,
        persist: PersistConfig {
            ram_cap_bytes: size_of::<Chunk>() as u64,
            spill_dir: Some(PathBuf::from(SPILL_DIR)),
            world_key: 0x0d15_c000,
        },
    }
}

fn chunk_bytes(world: &World, c: ChunkCoord, key: u64) -> Option<Vec<u8>> {
    let chunk = world.store().get(c)?;
    let chunk = chunk.read().unwrap_or_else(PoisonError::into_inner);
    Some(encode_spill(c, &chunk, key))
}

/// Runs seed `seed`'s schedule of `steps` steps over a [`SimDisk`] with `faults`.
pub fn run(seed: u64, steps: usize, faults: Faults) -> Result<DiskSummary, String> {
    run_schedule(&Schedule::generate(seed, steps), faults)
}

/// Runs `schedule` (its syncs do nothing here) over a [`SimDisk`] seeded with its seed,
/// checking after every poll and settle that each resident chunk that was edited holds its
/// last edited bytes (never the source's generation), and after every settle that an edited
/// chunk the focus wants full is resident or had a spill error reported. Then the disk
/// crashes, a new streamer runs over it under the same world key, and every durable file
/// must decode to the chunk its name gives or be `Corrupt`.
pub fn run_schedule(schedule: &Schedule, faults: Faults) -> Result<DiskSummary, String> {
    let seed = schedule.seed;
    let cfg = config();
    let key = cfg.persist.world_key;
    let disk = Arc::new(SimDisk::new(seed, faults));
    let (mut writer, mut res) = World::new(&table()).into_writer();
    let world = Arc::clone(writer.world());
    let source = Arc::new(NoiseSource(schedule.world));
    let mut streamer = Streamer::new(source.clone(), cfg.clone());
    streamer.set_spill_io(disk.clone());
    let mut sum = DiskSummary::default();
    let mut expected: BTreeMap<ChunkCoord, Vec<u8>> = BTreeMap::new();
    let mut failed: BTreeSet<ChunkCoord> = BTreeSet::new();
    let mut focus = ChunkCoord([0; 3]);
    streamer.update(&[focus_voxel(focus)]);

    let check = |expected: &BTreeMap<ChunkCoord, Vec<u8>>,
                 world: &World,
                 sum: &mut DiskSummary,
                 at: &str|
     -> Result<(), String> {
        for (&c, want) in expected {
            if let Some(got) = chunk_bytes(world, c, key) {
                sum.compared += 1;
                if &got != want {
                    return Err(format!(
                        "seed {seed} {at}: chunk {:?} came back without its edits",
                        c.0
                    ));
                }
            }
        }
        Ok(())
    };
    for (i, step) in schedule.steps.iter().enumerate() {
        let at = format!("step {i} ({step})");
        let settle = match *step {
            StreamStep::Edit { .. } => {
                let op = step.edit_op(&world).expect("an edit step");
                if let Ok(r) = writer.apply(&op) {
                    sum.edits_applied += 1;
                    for &c in &r.touched {
                        let b = chunk_bytes(&world, c, key).expect("a touched chunk is resident");
                        expected.insert(c, b);
                    }
                }
                continue;
            }
            StreamStep::Focus(d) => {
                focus = ChunkCoord([0, 1, 2].map(|k| focus.0[k] + d[k]));
                streamer.update(&[focus_voxel(focus)]);
                continue;
            }
            StreamStep::Sync => continue,
            StreamStep::Poll => false,
            StreamStep::Settle => true,
        };
        let ev = if settle {
            streamer.wait_idle(&mut res)
        } else {
            streamer.poll(&mut res)
        };
        for &e in &ev.errors {
            let StreamError::Spill { coord, .. } = e else {
                unreachable!("a spill is the streamer's one error: {e:?}");
            };
            failed.insert(coord);
            sum.errors.push(e);
        }
        check(&expected, &world, &mut sum, &at)?;
        if settle {
            let f = focus.0;
            let wanted = [
                [0, 0, 0],
                [1, 0, 0],
                [-1, 0, 0],
                [0, 1, 0],
                [0, -1, 0],
                [0, 0, 1],
            ]
            .into_iter()
            .chain([[0, 0, -1]])
            .map(|d| ChunkCoord([f[0] + d[0], f[1] + d[1], f[2] + d[2]]));
            for c in wanted.filter(|c| expected.contains_key(c)) {
                if streamer.tier(c) == Some(Tier::Full) {
                    failed.remove(&c);
                } else if !failed.contains(&c) {
                    return Err(format!(
                        "seed {seed} {at}: edited chunk {:?} is wanted full, not resident, and \
                         no spill error was reported for it",
                        c.0
                    ));
                }
            }
        }
    }
    let ev = streamer.wait_idle(&mut res);
    sum.errors.extend(ev.errors.iter().copied());
    check(&expected, &world, &mut sum, "the drain")?;
    drop(streamer);

    sum.cut = disk.crash();
    let (_, mut after) = World::new(&table()).into_writer();
    let mut again = Streamer::new(source, cfg);
    again.set_spill_io(disk.clone());
    again.update(&[focus_voxel(focus)]);
    again.wait_idle(&mut after);
    drop(again);
    for (path, bytes) in disk.durable() {
        let named = file_coord(&path).ok_or_else(|| format!("seed {seed}: stray {path:?}"))?;
        sum.durable_files += 1;
        match decode_spill(&bytes, key) {
            Ok((c, _)) if c == named => {}
            Ok((c, _)) => {
                return Err(format!(
                    "seed {seed}: {path:?} decodes to chunk {:?}, not {:?}",
                    c.0, named.0
                ));
            }
            Err(SpillError::Corrupt) => sum.corrupt_files += 1,
            Err(e) => return Err(format!("seed {seed}: {path:?} decodes to {e:?}")),
        }
    }
    sum.counts = disk.counts();
    Ok(sum)
}
