//! `world_budget --source outdoor`: the far field's census (ADR-0028) around a spawn of the
//! outdoor hills.
//!
//! ```text
//! cargo run --release -p flythrough --example world_budget -- --source outdoor --far 3,22 --trees none
//! cargo run --release -p flythrough --example world_budget -- --source outdoor --far 3,22 \
//!     --trees forest --far-rule level --leaf-fill 64 --far-canopy voxels
//! ```
//!
//! Flags: `--far LEVELS,R` (clip levels 1 to `LEVELS`, radius `R` clip chunks; default 3,22),
//! `--trees none|sparse|forest` (default none), `--far-rule level|volume` (`MipRule::Half` or
//! `HalfVolume`, default level), `--leaf-fill N` (default the trees' `LEAF_FILL`),
//! `--far-canopy envelope|voxels` (default envelope), `--far-trees exact|sampled` (the tree
//! cells' arm, `trees::FarTrees`; default sampled under the envelope, exact under voxels;
//! sampled needs the envelope), `--spawn outside|inside|forest` (default
//! forest with trees, outside without), `--eye X,Y[,LIFT]` (the eye at column `(X, Y)`, `LIFT`
//! voxels over the surface there, default 300; overrides `--spawn`), `--threads N` (default
//! half the logical cores, the streamer's default workers), `--flight SECONDS` (streams the
//! far field along a flight instead of the census, `flight.rs`; the eye defaults to
//! `[0, -5568]`).
//!
//! Every coarse call is timed by the wall and by the calling thread's CPU time (`cpu_now`:
//! the kernel's per-thread scheduler counter; under load the two part, the wall counting the
//! time a ready thread waits for a core). With trees, a call's CPU time is split by
//! `CoarseStep`: the hills' coarse path, the generation of the full chunks a tree's box meets,
//! their mips and the cells' copy, or under the sampled arm the point sample.
//!
//! Per level, the clip chunks of the ball of radius `R + 1` (the hysteresis) around the level's
//! clip chunk over the spawn are generated through the source's coarse path on `--threads`
//! threads, each pulling the next clip chunk, and each call timed. Figures are over the ball of
//! radius `R` (`d2 <= R^2`, the streamer's metric) unless a line says `R + 1`:
//!
//! - the clip chunks by kind (uniform air, uniform solid, cells) and the `Cells` ones whose box
//!   meets `OutdoorSource::carve_bounds`, of which *kept by the carve* holds no grass or soil
//!   cell (the clip chunks the carve keeps from the `Uniform(rock)` answer);
//! - the `Cells` clip chunks' bricks (`World::clip_census`): `Full` bricks by count of
//!   non-air materials, and `Full` bricks per `Cells` clip chunk (mean and percentiles);
//! - the projected mirror: each `Full` brick a slot of its bin's units, each `Cells` clip
//!   chunk a 2112-byte record, the level's table `W^3` entries with `W = 2 (R + 1) + 1`; CPU
//!   bytes: `chunk_ram` of a `Cells` clip chunk plus `size_of::<ClipChunk>()` for every clip
//!   chunk (the map's and the `Arc`s' overhead not counted);
//! - the rate: busy seconds (the sum of the coarse calls' times), clip chunks and cells per
//!   busy second, per kind, and the busy share (busy over threads times wall);
//! - the leading faces: for a one-chunk step of the focus along +x, -x, +y and -y, the clip
//!   chunks that enter the ball of radius `R` by kind, their `Cells` share and the coarse
//!   calls' busy and CPU seconds; at 10 m/s (100 voxels a second) a level steps `100 / (64 << k)` times a second,
//!   so the workers the faces keep busy are that times the face's busy seconds.
//!
//! With trees: the full chunks a tree's box meets (each generated in full by the coarse path),
//! and per level, over every tree and over the trees whose axis lies in the level's ring
//! (horizontal distance from the spawn's eye in `[s_k, s_(k+1))`, `s_1 = (16 - 2) x 64` at the
//! default `r_full`, `s_k = (R - 2) x 64 x 2^(k-1)` above, the last ring ending at the far
//! limit): the share whose canopy keeps a leaf cell (a cell meeting its sphere), the share
//! whose trunk keeps a `bark` cell under its canopy (a cell meeting the trunk's column wholly
//! above the axis column's surface and wholly under the canopy's sphere), and over the
//! canopy's *interior* cells (wholly inside its sphere, meeting no trunk voxel, wholly over the
//! highest surface under the tree's box) the share kept as leaf; *clear* interior cells also
//! meet no other tree's sphere or trunk, and for them the ratio of the kept cells' volume
//! (`8^k` voxels a cell) to the full-detail leaf voxels inside them.
//!
//! Last, the full-detail rate of the same source over the full chunks within 8 chunks of the
//! spawn's chunk, on the same threads: voxels per busy second per thread.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use flythrough::outdoor::{BARK, GRASS, OutdoorSource, SOIL, Spawn, is_leaf};
use flythrough::trees::{
    CoarseStep, FarCanopy, FarTrees, ForestSource, LEAF_FILL, Placement, TRUNK_SINK, TreeDensity,
};
use flythrough::{chunk_ram, now, outdoor_materials};
use svet_render::internals::{BIN_COUNT, RECORD_BYTES};
use svet_world::{
    AIR, CHUNK_EDGE, Chunk, ChunkCoord, ClipChunk, ClipCoord, ClipFill, MaterialId, MipRule, World,
    WorldSource,
};

use super::{LABEL, add_slot, mib, projection, usage};

/// `--source outdoor`'s flags.
pub struct FarArgs {
    levels: u8,
    r: i32,
    trees: TreeDensity,
    rule: MipRule,
    leaf_fill: u32,
    canopy: FarCanopy,
    /// `--far-trees`, when given.
    far_trees: Option<FarTrees>,
    spawn: Option<Spawn>,
    /// `--eye X,Y[,LIFT]`: the eye's column and its height over the surface there.
    eye: Option<[i32; 3]>,
    threads: usize,
    /// `--flight SECONDS`: the streamed flight instead of the census.
    flight: Option<u32>,
}

/// The [`CoarseStep`]s a tree clip chunk's CPU time is split by.
const STEPS: usize = CoarseStep::ALL.len();

/// `--eye`'s default height over the surface: 30 m.
const EYE_LIFT: i32 = 300;

impl Default for FarArgs {
    fn default() -> Self {
        Self {
            levels: 3,
            r: 22,
            trees: TreeDensity::None,
            rule: MipRule::Half,
            leaf_fill: LEAF_FILL,
            canopy: FarCanopy::Envelope,
            far_trees: None,
            spawn: None,
            eye: None,
            threads: (std::thread::available_parallelism().map_or(1, usize::from) / 2).max(1),
            flight: None,
        }
    }
}

impl FarArgs {
    /// The tree cells' arm: `--far-trees`, else the forest's default under the envelope and
    /// the exact arm under voxels (the only one it reads).
    pub fn far_trees(&self) -> FarTrees {
        self.far_trees.unwrap_or(match self.canopy {
            FarCanopy::Envelope => FarTrees::default(),
            FarCanopy::Voxels => FarTrees::Exact,
        })
    }

    /// Reads flag `a` with value `v` when it is one of this arm's; false otherwise.
    pub fn parse(&mut self, a: &str, v: &str) -> bool {
        match a {
            "--far" => {
                let p: Vec<i32> = v.split(',').filter_map(|p| p.parse().ok()).collect();
                let [levels, r]: [i32; 2] = p.try_into().unwrap_or_else(|_| usage(v));
                if !(1..=3).contains(&levels) || r < 3 {
                    usage(v);
                }
                self.levels = levels as u8;
                self.r = r;
            }
            "--trees" => {
                self.trees = *TreeDensity::ALL
                    .iter()
                    .find(|d| d.name() == v)
                    .unwrap_or_else(|| usage(v));
            }
            "--far-rule" => {
                self.rule = match v {
                    "level" => MipRule::Half,
                    "volume" => MipRule::HalfVolume,
                    _ => usage(v),
                };
            }
            "--leaf-fill" => self.leaf_fill = v.parse().unwrap_or_else(|_| usage(v)),
            "--far-canopy" => {
                self.canopy = *FarCanopy::ALL
                    .iter()
                    .find(|c| c.name() == v)
                    .unwrap_or_else(|| usage(v));
            }
            "--far-trees" => {
                self.far_trees = Some(
                    *FarTrees::ALL
                        .iter()
                        .find(|t| t.name() == v)
                        .unwrap_or_else(|| usage(v)),
                );
            }
            "--spawn" => {
                self.spawn = Some(
                    *Spawn::ALL
                        .iter()
                        .find(|s| s.name() == v)
                        .unwrap_or_else(|| usage(v)),
                );
            }
            "--eye" => {
                let p: Vec<i32> = v
                    .split(',')
                    .map(|p| p.parse().unwrap_or_else(|_| usage(v)))
                    .collect();
                self.eye = Some(match p[..] {
                    [x, y] => [x, y, EYE_LIFT],
                    [x, y, lift] => [x, y, lift],
                    _ => usage(v),
                });
            }
            "--flight" => self.flight = Some(v.parse().unwrap_or_else(|_| usage(v))),
            "--threads" => {
                self.threads = v.parse().unwrap_or_else(|_| usage(v));
                if self.threads == 0 {
                    usage(v);
                }
            }
            _ => return false,
        }
        true
    }
}

/// What a coarse call answered.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Air,
    Solid,
    Cells,
}

/// One clip chunk of a level's ball of radius `R + 1`.
struct Row {
    /// Offset from the level's focus clip chunk, in clip chunks.
    off: [i32; 3],
    kind: Kind,
    /// Wall seconds the coarse call took.
    busy: f64,
    /// CPU seconds the coarse call took ([`cpu`]).
    cpu: f64,
}

/// What one coarse call gave the census.
struct Call {
    clip: ClipChunk,
    busy: f64,
    cpu: f64,
    /// With trees, the call's CPU seconds by [`CoarseStep`] (in its `ALL` order) and the full
    /// chunks it generated.
    split: [f64; STEPS],
    fulls: u32,
}

/// The offsets `d2 <= r^2` around a focus, in x-fastest order.
fn ball(r: i32) -> Vec<[i32; 3]> {
    let r2 = r * r;
    let mut v = Vec::new();
    for z in -r..=r {
        for y in -r..=r {
            for x in -r..=r {
                if x * x + y * y + z * z <= r2 {
                    v.push([x, y, z]);
                }
            }
        }
    }
    v
}

fn d2(o: [i32; 3]) -> i32 {
    o.iter().map(|v| v * v).sum()
}

/// The `p`-th percentile (nearest rank) of sorted `v`; 0 when empty.
fn pct(v: &[u64], p: usize) -> u64 {
    if v.is_empty() {
        return 0;
    }
    v[((v.len() * p).div_ceil(100)).clamp(1, v.len()) - 1]
}

/// The calling thread's CPU seconds: the kernel's per-thread scheduler counter, the first
/// field of `/proc/thread-self/schedstat` (nanoseconds on a CPU), read through a file each
/// thread opens once. The kernel brings the counter up to date at each scheduler tick and
/// switch, so one reading lags by up to a tick (1 ms at `HZ=1000`): a single short call's
/// difference is noisy, a sum over many is not biased. `None` where the file is missing (not
/// Linux): the census then prints no CPU time, and `--threads 1` makes the wall its stand-in.
fn cpu_now() -> Option<f64> {
    use std::cell::RefCell;
    thread_local! {
        static FILE: RefCell<Option<std::fs::File>> =
            RefCell::new(std::fs::File::open("/proc/thread-self/schedstat").ok());
    }
    FILE.with(|f| {
        let f = f.borrow();
        let f = f.as_ref()?;
        #[cfg(unix)]
        {
            let mut buf = [0u8; 96];
            let n = std::os::unix::fs::FileExt::read_at(f, &mut buf, 0).ok()?;
            let s = std::str::from_utf8(&buf[..n]).ok()?;
            let ns: u64 = s.split_whitespace().next()?.parse().ok()?;
            Some(ns as f64 * 1e-9)
        }
        #[cfg(not(unix))]
        {
            let _ = f;
            None
        }
    })
}

/// [`cpu_now`], 0 where there is none.
pub(super) fn cpu() -> f64 {
    cpu_now().unwrap_or(0.0)
}

/// Runs `job(i)` for `i` in `0..n` on `threads` threads, each pulling the next index; returns
/// every result in index order with the wall seconds and the CPU seconds the threads spent
/// over their whole loops (each thread's [`cpu`] at its end less at its start).
fn pool<T: Send>(n: usize, threads: usize, job: impl Fn(usize) -> T + Sync) -> (Vec<T>, f64, f64) {
    let next = AtomicUsize::new(0);
    let start = now();
    let parts: Vec<(Vec<(usize, T)>, f64)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let c0 = cpu();
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            break;
                        }
                        out.push((i, job(i)));
                    }
                    (out, cpu() - c0)
                })
            })
            .collect();
        hs.into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    let wall = (now() - start).as_secs_f64();
    let thread_cpu = parts.iter().map(|(_, c)| c).sum();
    let mut all: Vec<(usize, T)> = parts.into_iter().flat_map(|(v, _)| v).collect();
    all.sort_unstable_by_key(|(i, _)| *i);
    (all.into_iter().map(|(_, t)| t).collect(), wall, thread_cpu)
}

/// The source the census reads: the hills alone, or with trees.
enum Source {
    Hills(OutdoorSource),
    Forest(Box<ForestSource>),
}

impl Source {
    fn get(&self) -> &(dyn WorldSource + Sync) {
        match self {
            Self::Hills(s) => s,
            Self::Forest(s) => s.as_ref(),
        }
    }

    fn hills(&self) -> &OutdoorSource {
        match self {
            Self::Hills(s) => s,
            Self::Forest(s) => s.base(),
        }
    }

    fn forest(&self) -> Option<&ForestSource> {
        match self {
            Self::Hills(_) => None,
            Self::Forest(s) => Some(s),
        }
    }
}

/// Whether the voxel box `lo..lo + edge` meets the carve's bounding box.
fn meets_carve(bounds: &[[i64; 3]; 2], lo: [i64; 3], edge: i64) -> bool {
    (0..3).all(|k| lo[k] <= bounds[1][k] && bounds[0][k] < lo[k] + edge)
}

/// Whether any cell of `chunk` is grass or soil.
fn has_ground_top(chunk: &Chunk) -> bool {
    chunk
        .bricks()
        .iter()
        .any(|b| (0..svet_world::BRICK_VOXELS).any(|i| matches!(b.get(i), GRASS | SOIL)))
}

/// The full chunks a tree's box meets.
fn tree_chunks(forest: &ForestSource) -> HashSet<ChunkCoord> {
    let mut set = HashSet::new();
    for t in forest.placements() {
        let [lo, hi] = t.bounds().map(|v| v.map(|c| c.div_euclid(CHUNK_EDGE)));
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    set.insert(ChunkCoord([x, y, z]));
                }
            }
        }
    }
    set
}

/// Sums over a level's figures, for the run's totals.
#[derive(Default)]
struct Totals {
    cells: u64,
    mirror: u64,
    ram: u64,
    workers: f64,
    forest_workers: f64,
    /// The same two by CPU time.
    workers_cpu: f64,
    forest_workers_cpu: f64,
    /// The first fill (every level's ball of `R + 1`): wall busy and CPU seconds of the calls.
    fill_busy: f64,
    fill_cpu: f64,
}

/// `--source outdoor`.
pub fn run(seed: u64, a: &FarArgs) {
    let hills = OutdoorSource::new(seed);
    let source = if a.trees == TreeDensity::None {
        Source::Hills(hills)
    } else {
        let start = now();
        if a.far_trees == Some(FarTrees::Sampled) && a.canopy != FarCanopy::Envelope {
            usage("--far-trees sampled needs --far-canopy envelope");
        }
        let f = ForestSource::new(hills, a.trees, a.leaf_fill)
            .with_far_canopy(a.canopy)
            .with_far_trees(a.far_trees());
        println!(
            "{:LABEL$}{} trees, built in {:.2} s",
            "forest:",
            f.placements().len(),
            (now() - start).as_secs_f64()
        );
        Source::Forest(Box::new(f))
    };
    let spawn = a.spawn.unwrap_or(if a.trees == TreeDensity::None {
        Spawn::Outside
    } else {
        Spawn::Forest
    });
    if let Some(seconds) = a.flight {
        fly(seed, a, source, seconds);
        return;
    }
    let (eye, pose) = match a.eye {
        Some([x, y, lift]) => (
            [x, y, source.hills().height(x, y) + lift],
            format!("--eye {x},{y} ({lift} over the surface)"),
        ),
        None => (
            source.hills().spawn(spawn).0.0,
            format!("spawn {}", spawn.name()),
        ),
    };
    let focus_full = ChunkCoord(eye.map(|v| v.div_euclid(CHUNK_EDGE)));
    let table = outdoor_materials();
    let rule = match a.rule {
        MipRule::HalfVolume => "volume",
        _ => "level",
    };
    println!(
        "{:LABEL$}seed {seed}, {pose} eye {eye:?}, levels {}, R {}, trees {} (leaf fill {}, \
         far canopy {}, far trees {}), rule {rule}, {} threads",
        "outdoor far field:",
        a.levels,
        a.r,
        a.trees.name(),
        a.leaf_fill,
        a.canopy.name(),
        a.far_trees().name(),
        a.threads
    );
    println!(
        "{:LABEL$}{}",
        "CPU time:",
        if cpu_now().is_some() {
            "per thread, the kernel's scheduler counter (/proc/thread-self/schedstat)"
        } else {
            "none on this system: the CPU columns read 0; run --threads 1 and read the wall"
        }
    );
    let tree_set = source.forest().map(tree_chunks);
    if let Some(s) = &tree_set {
        println!(
            "{:LABEL$}{} full chunks meet a tree's box",
            "tree chunks:",
            s.len()
        );
    }
    let world = World::new(&table);
    let mut totals = Totals::default();
    for level in 1..=a.levels {
        totals = level_census(
            &world,
            &source,
            a,
            level,
            focus_full,
            tree_set.as_ref(),
            totals,
        );
    }
    let censuses = world.clip_census();
    for (k, c) in censuses.iter().enumerate().take(usize::from(a.levels)) {
        let indent = |s: String| s.replace('\n', "\n                   ");
        println!(
            "{:LABEL$}{}",
            format!("L{} bricks:", k + 1),
            indent(c.bricks.to_string())
        );
    }
    println!(
        "{:LABEL$}cells {} clip chunks; mirror {} B ({:.1} MiB, {:.3} GB); CPU {} B ({:.1} MiB, \
         {:.3} GB); faces at 10 m/s keep {:.3} workers busy by wall, {:.3} by CPU ({:.3} and \
         {:.3} wholly over the forest); first fill {:.2} busy s, {:.2} CPU s",
        "total:",
        totals.cells,
        totals.mirror,
        mib(totals.mirror),
        totals.mirror as f64 / 1e9,
        totals.ram,
        mib(totals.ram),
        totals.ram as f64 / 1e9,
        totals.workers,
        totals.workers_cpu,
        totals.forest_workers,
        totals.forest_workers_cpu,
        totals.fill_busy,
        totals.fill_cpu,
    );
    if let Some(forest) = source.forest() {
        tree_census(&world, forest, a, eye);
    }
    near_rate(&source, focus_full, a.threads);
    // The process's peak resident set, where the kernel reports one.
    if let Ok(s) = std::fs::read_to_string("/proc/self/status")
        && let Some(l) = s.lines().find(|l| l.starts_with("VmHWM"))
    {
        println!(
            "{:LABEL$}{}",
            "peak RSS:",
            l.trim_start_matches("VmHWM:").trim()
        );
    }
}

/// `--flight SECONDS`: the far field streamed along the flight (`flight.rs`).
fn fly(seed: u64, a: &FarArgs, source: Source, seconds: u32) {
    let [x, y, lift] = a.eye.unwrap_or([0, -5568, EYE_LIFT]);
    let f = super::flight::Flight {
        seconds,
        levels: a.levels,
        r: a.r,
        rule: a.rule,
        threads: a.threads,
        eye: [x, y, source.hills().height(x, y) + lift],
    };
    println!(
        "{:LABEL$}seed {seed}, trees {} (far trees {}), rule {}",
        "outdoor flight:",
        a.trees.name(),
        a.far_trees().name(),
        if a.rule == MipRule::HalfVolume {
            "volume"
        } else {
            "level"
        },
    );
    let table = outdoor_materials();
    match source {
        Source::Hills(h) => super::flight::run(h, &table, &f),
        Source::Forest(t) => super::flight::run(*t, &table, &f),
    }
}

/// Generates, prints and keeps (in `world`, radius `R` only) one level's census; returns
/// `t` with the level's figures added.
#[expect(
    clippy::too_many_lines,
    reason = "one printed table, read top to bottom"
)]
fn level_census(
    world: &World,
    source: &Source,
    a: &FarArgs,
    level: u8,
    focus_full: ChunkCoord,
    tree_set: Option<&HashSet<ChunkCoord>>,
    mut t: Totals,
) -> Totals {
    let focus = ClipCoord::of_chunk(level, focus_full).chunk.0;
    let offs = ball(a.r + 1);
    let src = source.get();
    let (out, wall, thread_cpu) = pool(offs.len(), a.threads, |i| {
        let at = ClipCoord::new(level, [0, 1, 2].map(|k| focus[k] + offs[i][k]));
        let mut chunk = Chunk::default();
        let mut split = [0f64; STEPS];
        let mut fulls = 0;
        let start = now();
        let c0 = cpu();
        let fill = match source.forest() {
            Some(f) => {
                let mut last = c0;
                f.coarse_chunk_marked(at, a.rule, &mut chunk, &mut |step| {
                    let c = cpu();
                    let k = CoarseStep::ALL.iter().position(|s| *s == step).unwrap_or(0);
                    split[k] += c - last;
                    fulls += u32::from(step == CoarseStep::Generate);
                    last = c;
                })
            }
            None => src.coarse_chunk(at, a.rule, &mut chunk),
        };
        let cpu_s = cpu() - c0;
        let busy = (now() - start).as_secs_f64();
        let clip = match fill {
            ClipFill::Unsupported => panic!("the outdoor source has a coarse path"),
            ClipFill::Uniform(m) => ClipChunk::Uniform(m),
            ClipFill::Cells => ClipChunk::Cells(Box::new(chunk)),
        };
        Call {
            clip,
            busy,
            cpu: cpu_s,
            split,
            fulls,
        }
    });
    let r2 = a.r * a.r;
    let carve = source.hills().carve_bounds();
    let mut rows = Vec::with_capacity(offs.len());
    let mut bins = [0u64; BIN_COUNT];
    let mut full_per: Vec<u64> = Vec::new();
    let (mut ram, mut meets, mut kept, mut tree_fulls) = (0u64, 0u64, 0u64, 0u64);
    // Busy seconds and clip chunks by kind, over the ball of radius R + 1.
    let mut busy_by = [0f64; 3];
    let mut cpu_by = [0f64; 3];
    let mut n_by = [0u64; 3];
    let busy_all: f64 = out.iter().map(|c| c.busy).sum();
    let cpu_all: f64 = out.iter().map(|c| c.cpu).sum();
    // `Cells` clip chunks (radius R + 1) a tree's box reaches: count, busy and CPU seconds,
    // the CPU split by step and the full chunks generated.
    let (mut tree_n, mut tree_busy, mut tree_cpu) = (0u64, 0f64, 0f64);
    let (mut tree_split, mut tree_gen) = ([0f64; STEPS], 0u64);
    for (off, call) in offs.iter().zip(out) {
        let Call {
            clip,
            busy,
            cpu: cpu_s,
            split,
            fulls,
        } = call;
        let at = ClipCoord::new(level, [0, 1, 2].map(|k| focus[k] + off[k]));
        let kind = match &clip {
            ClipChunk::Uniform(m) if *m == AIR => Kind::Air,
            ClipChunk::Uniform(_) => Kind::Solid,
            ClipChunk::Cells(_) => Kind::Cells,
        };
        let ki = kind as usize;
        busy_by[ki] += busy;
        cpu_by[ki] += cpu_s;
        n_by[ki] += 1;
        rows.push(Row {
            off: *off,
            kind,
            busy,
            cpu: cpu_s,
        });
        if let Some(set) = tree_set
            && kind == Kind::Cells
            && at.full_chunks().coords().iter().any(|c| set.contains(c))
        {
            tree_n += 1;
            tree_busy += busy;
            tree_cpu += cpu_s;
            tree_gen += u64::from(fulls);
            for k in 0..STEPS {
                tree_split[k] += split[k];
            }
        }
        if d2(*off) > r2 {
            continue;
        }
        ram += size_of::<ClipChunk>() as u64;
        if let ClipChunk::Cells(chunk) = &clip {
            ram += chunk_ram(chunk);
            let mut full = 0;
            for i in 0..svet_world::CHUNK_BRICKS {
                add_slot(&mut bins, chunk.bricks(), i, world.materials(), false);
                full += u64::from(matches!(chunk.brick(i), svet_world::Brick::Full(_)));
            }
            full_per.push(full);
            if meets_carve(&carve, at.min_voxel(), at.span()) {
                meets += 1;
                if !has_ground_top(chunk) {
                    kept += 1;
                }
            }
        }
        if let Some(set) = tree_set {
            tree_fulls += at
                .full_chunks()
                .coords()
                .iter()
                .filter(|c| set.contains(c))
                .count() as u64;
        }
        world.insert_clip(at, Arc::new(clip));
    }
    full_per.sort_unstable();
    let census = &world.clip_census()[usize::from(level - 1)];
    let cells = census.cells;
    let w = u64::try_from(2 * (a.r + 1) + 1).unwrap_or(0);
    let records = cells * RECORD_BYTES;
    let mirror = super::pool_bytes(&bins) + records + w * w * w * 4;
    let lbl = |s: &str| format!("L{level} {s}:");
    println!(
        "{:LABEL$}{} clip chunks in R ({} in R + 1): uniform air {}, uniform solid {}, cells {}; \
         cells meeting the carve's box {meets}, kept by the carve {kept}",
        lbl("kinds"),
        census.chunks(),
        rows.len(),
        census.uniform_air,
        census.uniform_solid,
        cells,
    );
    let mean = if full_per.is_empty() {
        0.0
    } else {
        full_per.iter().sum::<u64>() as f64 / full_per.len() as f64
    };
    println!(
        "{:LABEL$}per cells clip chunk: mean {mean:.1}, p10 {}, p50 {}, p90 {}, max {}",
        lbl("Full bricks"),
        pct(&full_per, 10),
        pct(&full_per, 50),
        pct(&full_per, 90),
        full_per.last().copied().unwrap_or(0),
    );
    projection(
        &format!("L{level}"),
        &bins,
        cells,
        w * w * w,
        world.materials().len(),
    );
    println!(
        "{:LABEL$}{mirror} B ({:.1} MiB): pool, {cells} records, table {w}^3; CPU {ram} B ({:.1} MiB)",
        lbl("bytes"),
        mib(mirror),
        mib(ram),
    );
    let threads = a.threads as f64;
    let per = |k: usize| {
        if busy_by[k] > 0.0 {
            n_by[k] as f64 / busy_by[k]
        } else {
            0.0
        }
    };
    let per_cpu = |k: usize| {
        if cpu_by[k] > 0.0 {
            n_by[k] as f64 / cpu_by[k]
        } else {
            0.0
        }
    };
    println!(
        "{:LABEL$}{} clip chunks in {wall:.2} s wall, busy {busy_all:.2} s, share {:.3}; per busy \
         s: air {:.0} ({} in {:.3} s), solid {:.0} ({} in {:.3} s), cells {:.1} ({} in {:.3} s, \
         {:.3e} cells/s)",
        lbl("rate"),
        rows.len(),
        busy_all / (threads * wall),
        per(0),
        n_by[0],
        busy_by[0],
        per(1),
        n_by[1],
        busy_by[1],
        per(2),
        n_by[2],
        busy_by[2],
        per(2) * 262_144.0,
    );
    println!(
        "{:LABEL$}calls {cpu_all:.2} CPU s (the threads' loops {thread_cpu:.2} CPU s, CPU over \
         busy {:.3}); per CPU s: air {:.0} ({:.3} s), solid {:.0} ({:.3} s), cells {:.1} ({:.3} \
         s, {:.3e} cells/s)",
        lbl("CPU"),
        cpu_all / busy_all.max(1e-12),
        per_cpu(0),
        cpu_by[0],
        per_cpu(1),
        cpu_by[1],
        per_cpu(2),
        cpu_by[2],
        per_cpu(2) * 262_144.0,
    );
    if tree_set.is_some() {
        println!(
            "{:LABEL$}{tree_fulls} full chunks meet a tree's box under the ball's clip chunks \
             ({:.3e} voxel samples)",
            lbl("trees"),
            tree_fulls as f64 * 262_144.0
        );
    }
    let tree_mean = tree_busy / tree_n.max(1) as f64;
    let tree_mean_cpu = tree_cpu / tree_n.max(1) as f64;
    // Workers a face keeps busy were its `Cells` clip chunks each a tree's (the face wholly
    // over the forest): its other clip chunks' seconds as read, its cells at the tree mean.
    let (mut forest_workers, mut forest_workers_cpu) = (0.0, 0.0);
    // The leading faces: the clip chunks a one-chunk step brings into the ball of radius R.
    let by_off: HashMap<[i32; 3], &Row> = rows.iter().map(|r| (r.off, r)).collect();
    let steps = 100.0 / (64u32 << level) as f64;
    let (mut face_workers, mut face_workers_cpu) = (0.0, 0.0);
    let mut face_line = Vec::new();
    for d in [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]] {
        let face: Vec<&Row> = by_off
            .values()
            .filter(|r| {
                let rel = [0, 1, 2].map(|k| r.off[k] - d[k]);
                d2(rel) <= r2 && d2(r.off) > r2
            })
            .copied()
            .collect();
        let n = face.len();
        let count = |k: Kind| face.iter().filter(|r| r.kind == k).count();
        let (air, solid, c) = (count(Kind::Air), count(Kind::Solid), count(Kind::Cells));
        let busy: f64 = face.iter().map(|r| r.busy).sum();
        let busy_cpu: f64 = face.iter().map(|r| r.cpu).sum();
        let other = |f: fn(&Row) -> f64| -> f64 {
            face.iter()
                .filter(|r| r.kind != Kind::Cells)
                .map(|r| f(r))
                .sum()
        };
        face_workers += steps * busy / 4.0;
        face_workers_cpu += steps * busy_cpu / 4.0;
        forest_workers += steps * (other(|r| r.busy) + c as f64 * tree_mean) / 4.0;
        forest_workers_cpu += steps * (other(|r| r.cpu) + c as f64 * tree_mean_cpu) / 4.0;
        face_line.push(format!(
            "{d:?} {n} (air {air}, solid {solid}, cells {c} = {:.2} %; {busy:.3} s wall, \
             {busy_cpu:.3} s CPU, {:.4} workers by CPU)",
            100.0 * c as f64 / n.max(1) as f64,
            steps * busy_cpu
        ));
    }
    println!(
        "{:LABEL$}{}; {steps:.3} steps/s at 10 m/s keep {face_workers:.4} workers busy by wall, \
         {face_workers_cpu:.4} by CPU (mean of the four)",
        lbl("faces"),
        face_line.join(", ")
    );
    if tree_set.is_some() {
        let n = tree_n.max(1) as f64;
        let split = CoarseStep::ALL
            .iter()
            .zip(tree_split)
            .map(|(s, v)| format!("{} {:.4}", s.name(), v / n))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "{:LABEL$}{tree_n} cells clip chunks a tree reaches (R + 1), {tree_mean:.4} s wall, \
             {tree_mean_cpu:.4} s CPU each ({split}; {:.1} full chunks generated each); a face \
             wholly over the forest at 10 m/s keeps {forest_workers:.4} workers busy by wall, \
             {forest_workers_cpu:.4} by CPU",
            lbl("forest face"),
            tree_gen as f64 / n,
        );
    }
    t.cells += cells;
    t.mirror += mirror;
    t.ram += ram;
    t.workers += face_workers;
    t.forest_workers += forest_workers;
    t.workers_cpu += face_workers_cpu;
    t.forest_workers_cpu += forest_workers_cpu;
    t.fill_busy += busy_all;
    t.fill_cpu += cpu_all;
    t
}

/// One tree's figures at one level.
#[derive(Default, Clone, Copy)]
struct TreeRow {
    ring: usize,
    canopy_leaf: bool,
    trunk_bark: bool,
    interior: u64,
    interior_kept: u64,
    clear: u64,
    clear_kept: u64,
    /// Full-detail leaf voxels inside the clear cells.
    clear_leaf: u64,
}

/// The cells of resident clip chunks, a clip chunk looked up once.
struct Cells<'a> {
    world: &'a World,
    level: u8,
    cache: HashMap<ChunkCoord, Option<Arc<ClipChunk>>>,
}

impl Cells<'_> {
    /// The level's cell `c` (in cells); air where no clip chunk is resident.
    fn get(&mut self, c: [i32; 3]) -> MaterialId {
        let at = ChunkCoord(c.map(|v| v.div_euclid(CHUNK_EDGE)));
        let (world, level) = (self.world, self.level);
        let chunk = self
            .cache
            .entry(at)
            .or_insert_with(|| world.clip(ClipCoord::new(level, at)));
        chunk
            .as_ref()
            .map_or(AIR, |ch| ch.cell(c.map(|v| v.rem_euclid(CHUNK_EDGE))))
    }
}

/// A tree's canopy sphere and trunk column in world voxels.
struct Shape {
    centre: [i64; 3],
    r2: i64,
    axis: [i64; 2],
    rt2: i64,
    /// The trunk's z range, inclusive.
    trunk_z: [i64; 2],
}

impl Shape {
    fn of(t: &Placement) -> Self {
        let lo = t.bounds()[0].map(i64::from);
        let s = t.shape;
        let c = s.canopy_centre().map(i64::from);
        Self {
            centre: [0, 1, 2].map(|k| lo[k] + c[k]),
            r2: i64::from(s.canopy_r).pow(2),
            axis: [i64::from(t.axis[0]), i64::from(t.axis[1])],
            rt2: i64::from(s.trunk_r).pow(2),
            trunk_z: [lo[2], lo[2] + i64::from(TRUNK_SINK + s.height) - 1],
        }
    }

    /// Whether the voxel box `lo..=hi` meets the sphere, and whether it lies wholly inside.
    fn sphere(&self, lo: [i64; 3], hi: [i64; 3]) -> (bool, bool) {
        let (mut near, mut far) = (0, 0);
        for k in 0..3 {
            let c = self.centre[k];
            let n = c.clamp(lo[k], hi[k]) - c;
            let f = (lo[k] - c).abs().max((hi[k] - c).abs());
            near += n * n;
            far += f * f;
        }
        (near <= self.r2, far <= self.r2)
    }

    /// Whether the voxel box `lo..=hi` meets the trunk.
    fn trunk(&self, lo: [i64; 3], hi: [i64; 3]) -> bool {
        let n: i64 = (0..2)
            .map(|k| (self.axis[k].clamp(lo[k], hi[k]) - self.axis[k]).pow(2))
            .sum();
        n <= self.rt2 && lo[2] <= self.trunk_z[1] && self.trunk_z[0] <= hi[2]
    }
}

/// What a tree's cells are read against at one level.
struct Scan<'a> {
    shapes: &'a [Shape],
    /// The other trees whose boxes meet this tree's columns.
    others: &'a [usize],
    /// The highest surface under the tree's box.
    ground: i64,
    /// A cell's edge in voxels.
    e: i64,
    forest: &'a ForestSource,
}

impl Scan<'_> {
    /// Adds tree `t`'s cells (shape `sh`) to `row`.
    fn tree(&self, t: &Placement, sh: &Shape, cells: &mut Cells<'_>, row: &mut TreeRow) {
        let e = self.e;
        let [blo, bhi] = t.bounds().map(|v| v.map(i64::from));
        let canopy_bottom = sh.centre[2] - i64::from(t.shape.canopy_r);
        let base = i64::from(t.base);
        for cz in blo[2].div_euclid(e)..=bhi[2].div_euclid(e) {
            for cy in blo[1].div_euclid(e)..=bhi[1].div_euclid(e) {
                for cx in blo[0].div_euclid(e)..=bhi[0].div_euclid(e) {
                    let lo = [cx * e, cy * e, cz * e];
                    let hi = lo.map(|v| v + e - 1);
                    let (meets, inside) = sh.sphere(lo, hi);
                    let trunk = sh.trunk(lo, hi);
                    if !meets && !trunk {
                        continue;
                    }
                    let m = cells.get([cx, cy, cz].map(|v| v as i32));
                    if meets && is_leaf(m) {
                        row.canopy_leaf = true;
                    }
                    if trunk && m == BARK && lo[2] > base && hi[2] < canopy_bottom {
                        row.trunk_bark = true;
                    }
                    if !inside || trunk || lo[2] <= self.ground {
                        continue;
                    }
                    let kept = is_leaf(m);
                    row.interior += 1;
                    row.interior_kept += u64::from(kept);
                    let clear = self.others.iter().all(|&j| {
                        let o = &self.shapes[j];
                        !o.sphere(lo, hi).0 && !o.trunk(lo, hi)
                    });
                    if clear {
                        row.clear += 1;
                        row.clear_kept += u64::from(kept);
                        for z in lo[2]..=hi[2] {
                            for y in lo[1]..=hi[1] {
                                for x in lo[0]..=hi[0] {
                                    let v = [x, y, z].map(|v| v as i32);
                                    row.clear_leaf += u64::from(is_leaf(self.forest.material(v)));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The trees' figures at each level, over every tree and over each level's ring.
fn tree_census(world: &World, forest: &ForestSource, a: &FarArgs, eye: [i32; 3]) {
    let trees = forest.placements();
    let shapes: Vec<Shape> = trees.iter().map(Shape::of).collect();
    // Trees by the 64-voxel xy columns their boxes meet.
    let mut by_col: HashMap<[i32; 2], Vec<usize>> = HashMap::new();
    for (i, t) in trees.iter().enumerate() {
        let [lo, hi] = t.bounds();
        for y in lo[1].div_euclid(64)..=hi[1].div_euclid(64) {
            for x in lo[0].div_euclid(64)..=hi[0].div_euclid(64) {
                by_col.entry([x, y]).or_default().push(i);
            }
        }
    }
    let hills = forest.base();
    let (ground, wall, _) = pool(trees.len(), a.threads, |i| {
        let [lo, hi] = trees[i].bounds();
        let mut m = i32::MIN;
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                m = m.max(hills.height(x, y));
            }
        }
        i64::from(m)
    });
    println!(
        "{:LABEL$}highest surface under each of {} trees' boxes in {wall:.2} s",
        "trees:",
        trees.len()
    );
    let s1 = f64::from((16 - 2) * 64);
    let edges: Vec<f64> = (1..=4)
        .map(|k| {
            if k == 1 {
                s1
            } else {
                f64::from(((a.r - 2) * 64) << (k - 1))
            }
        })
        .collect();
    let ring_of = |t: &Placement| {
        let d = (0..2)
            .map(|k| f64::from(t.axis[k] - eye[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        edges.iter().position(|&e| d < e).unwrap_or(4)
    };
    for level in 1..=a.levels {
        let e = 1i64 << level;
        let start = now();
        let (rows, _, _) = pool(trees.len(), a.threads, |i| {
            let t = &trees[i];
            let sh = &shapes[i];
            let mut cells = Cells {
                world,
                level,
                cache: HashMap::new(),
            };
            let others: Vec<usize> = {
                let [lo, hi] = t.bounds();
                let mut v: Vec<usize> = (lo[1].div_euclid(64)..=hi[1].div_euclid(64))
                    .flat_map(|y| {
                        (lo[0].div_euclid(64)..=hi[0].div_euclid(64)).map(move |x| [x, y])
                    })
                    .filter_map(|c| by_col.get(&c))
                    .flatten()
                    .copied()
                    .filter(|&j| j != i)
                    .collect();
                v.sort_unstable();
                v.dedup();
                v
            };
            let mut row = TreeRow {
                ring: ring_of(t),
                ..TreeRow::default()
            };
            let scan = Scan {
                shapes: &shapes,
                others: &others,
                ground: ground[i],
                e,
                forest,
            };
            scan.tree(t, sh, &mut cells, &mut row);
            row
        });
        let secs = (now() - start).as_secs_f64();
        let line = |rows: &[&TreeRow]| {
            let n = rows.len().max(1) as f64;
            let sum = |f: fn(&TreeRow) -> u64| rows.iter().map(|r| f(r)).sum::<u64>();
            let (int, int_k) = (sum(|r| r.interior), sum(|r| r.interior_kept));
            let (cl, cl_k, leaf) = (
                sum(|r| r.clear),
                sum(|r| r.clear_kept),
                sum(|r| r.clear_leaf),
            );
            let vol = (e * e * e) as f64;
            let ratios: Vec<f64> = rows
                .iter()
                .filter(|r| r.clear_leaf > 0)
                .map(|r| r.clear_kept as f64 * vol / r.clear_leaf as f64)
                .collect();
            let mean_ratio = ratios.iter().sum::<f64>() / ratios.len().max(1) as f64;
            format!(
                "{} trees: canopy leaf {:.1} %, trunk bark {:.1} %; interior fill {:.2} % of {int}; \
                 clear fill {:.2} % of {cl}; volume ratio clear: pooled {:.3}, mean {mean_ratio:.3} \
                 over {} trees",
                rows.len(),
                100.0 * rows.iter().filter(|r| r.canopy_leaf).count() as f64 / n,
                100.0 * rows.iter().filter(|r| r.trunk_bark).count() as f64 / n,
                100.0 * int_k as f64 / int.max(1) as f64,
                100.0 * cl_k as f64 / cl.max(1) as f64,
                cl_k as f64 * vol / leaf.max(1) as f64,
                ratios.len(),
            )
        };
        let all: Vec<&TreeRow> = rows.iter().collect();
        let ring: Vec<&TreeRow> = rows
            .iter()
            .filter(|r| r.ring == usize::from(level))
            .collect();
        let lo = edges[usize::from(level) - 1];
        let hi = edges[usize::from(level)];
        println!(
            "{:LABEL$}all {} ({secs:.2} s)",
            format!("L{level} trees:"),
            line(&all)
        );
        println!(
            "{:LABEL$}ring [{lo:.0}, {hi:.0}) voxels: {}",
            format!("L{level} ring:"),
            line(&ring)
        );
    }
}

/// The full-detail rate of the source over the full chunks within 8 chunks of `focus`.
fn near_rate(source: &Source, focus: ChunkCoord, threads: usize) {
    let offs = ball(8);
    let src = source.get();
    let (busy, wall, _) = pool(offs.len(), threads, |i| {
        let c = ChunkCoord([0, 1, 2].map(|k| focus.0[k] + offs[i][k]));
        let mut chunk = Chunk::default();
        let start = now();
        let c0 = cpu();
        src.chunk(c, &mut chunk);
        (cpu() - c0, (now() - start).as_secs_f64())
    });
    let b: f64 = busy.iter().map(|(_, w)| w).sum();
    let c: f64 = busy.iter().map(|(c, _)| c).sum();
    let voxels = offs.len() as f64 * 262_144.0;
    println!(
        "{:LABEL$}{} full chunks in {wall:.2} s wall, busy {b:.2} s, share {:.3}: {:.3e} \
         voxels/s per busy thread; {c:.2} CPU s, {:.3e} voxels per CPU s",
        "full-detail rate:",
        offs.len(),
        b / (threads as f64 * wall),
        voxels / b,
        voxels / c.max(1e-12),
    );
}
