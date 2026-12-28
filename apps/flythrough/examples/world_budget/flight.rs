//! `world_budget --source outdoor --flight SECONDS`: the far field streamed (ADR-0028). A
//! `Streamer` keeps the near tier (`r_full` 16, `r_lod` equal to it) and the clip levels of
//! `--far LEVELS,R` resident around an eye that first waits for its whole residency (the first
//! fill), then flies along +y at 10 m/s (100 voxels a second) at a fixed height for `SECONDS`
//! of 60 Hz ticks, each tick paced by the wall: `update`, then `poll`.
//!
//! The source is wrapped by one that times every call it answers (`svet-world` reads no
//! clock): by the wall and by the calling worker's CPU time, apart for full chunks and for each
//! clip level. The busy share is the calls' seconds over the workers times the flight's wall.
//! Each level's latency is the streamer's, in ticks from the update that first wanted a clip
//! chunk to its insertion, over the clip chunks it inserted during the flight; the ring's are
//! those whose farthest corner lies past the level's switch distance from the eye's chunk
//! (`s_1 = (r_full - 2) x 64`, `s_k = (R - 2) x 64 x 2^(k-1)`).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use flythrough::now;
use svet_world::{
    CHUNK_EDGE, ChunkCoord, StreamConfig, Streamer, VoxelCoord, World, WorldSource, layout::Chunk,
    lod::ClipCoord, lod::ClipFill, lod::ClipResidency, lod::MipRule, persist::PersistConfig,
    stream::Residency,
};

use super::LABEL;
use super::far::cpu;

/// The near tier's radius: `BuildSettings`'s default `r_full`.
const R_FULL: i32 = 16;
/// Ticks a second.
const HZ: u32 = 60;
/// Voxels a second: 10 m/s.
const SPEED: f64 = 100.0;

/// Nanoseconds by the wall and by CPU time, and calls, of one kind of call.
#[derive(Default)]
struct Meter {
    wall: AtomicU64,
    cpu: AtomicU64,
    calls: AtomicU64,
}

impl Meter {
    fn add(&self, wall: f64, cpu: f64) {
        self.wall.fetch_add((wall * 1e9) as u64, Ordering::Relaxed);
        self.cpu
            .fetch_add((cpu.max(0.0) * 1e9) as u64, Ordering::Relaxed);
        self.calls.fetch_add(1, Ordering::Relaxed);
    }

    /// Wall seconds, CPU seconds and calls so far.
    fn read(&self) -> (f64, f64, u64) {
        (
            self.wall.load(Ordering::Relaxed) as f64 * 1e-9,
            self.cpu.load(Ordering::Relaxed) as f64 * 1e-9,
            self.calls.load(Ordering::Relaxed),
        )
    }
}

/// A source whose calls are timed: `meters[0]` full chunks, `meters[k]` level `k`'s clip chunks.
struct Timed<S> {
    inner: S,
    meters: [Meter; 4],
}

impl<S: WorldSource> WorldSource for Timed<S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let (t0, c0) = (now(), cpu());
        self.inner.chunk(coord, out);
        self.meters[0].add((now() - t0).as_secs_f64(), cpu() - c0);
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        let (t0, c0) = (now(), cpu());
        let fill = self.inner.coarse_chunk(at, rule, out);
        self.meters[usize::from(at.level)].add((now() - t0).as_secs_f64(), cpu() - c0);
        fill
    }
}

/// The flight's settings, from `--source outdoor`'s flags.
pub struct Flight {
    pub seconds: u32,
    pub levels: u8,
    pub r: i32,
    pub rule: MipRule,
    pub threads: usize,
    /// The eye's voxel at the start.
    pub eye: [i32; 3],
}

/// The meters' (wall, CPU) seconds now, per meter.
fn snapshot(m: &[Meter; 4]) -> [(f64, f64, u64); 4] {
    [0, 1, 2, 3].map(|i| m[i].read())
}

/// The `p`-th percentile (nearest rank) of `v`, sorted ascending; 0 when empty.
fn pct(v: &[u32], p: usize) -> u32 {
    if v.is_empty() {
        return 0;
    }
    v[((v.len() * p).div_ceil(100)).clamp(1, v.len()) - 1]
}

/// Whether `at`'s farthest corner lies past its level's switch distance from the centre of the
/// eye's full chunk `f`.
fn in_ring(at: ClipCoord, f: ChunkCoord, r: i32) -> bool {
    let k = i64::from(at.level);
    let finer = if at.level == 1 { R_FULL } else { r };
    let switch = ((i64::from(finer) - 2).max(0) * i64::from(CHUNK_EDGE)) << (k - 1);
    let (lo, span) = (at.min_voxel(), at.span());
    let far2: i64 = (0..3)
        .map(|a| {
            let p = i64::from(f.0[a]) * i64::from(CHUNK_EDGE) + i64::from(CHUNK_EDGE) / 2;
            (lo[a] - p).pow(2).max((lo[a] + span - p).pow(2))
        })
        .sum();
    far2 > switch * switch
}

/// Streams `source`'s far field along the flight and prints the busy shares and latencies.
pub fn run<S: WorldSource + Send + Sync + 'static>(
    source: S,
    table: &svet_world::MaterialTable,
    f: &Flight,
) {
    let timed = Arc::new(Timed {
        inner: source,
        meters: Default::default(),
    });
    let (_, mut res) = World::new(table).into_writer();
    let cfg = StreamConfig {
        residency: Residency {
            r_full: R_FULL,
            r_lod: R_FULL,
            hysteresis: 1,
            clip: Some(ClipResidency {
                levels: f.levels,
                r_clip: f.r,
                r_clip_inner: None,
                hysteresis: 1,
                rule: f.rule,
            }),
        },
        workers: f.threads,
        persist: PersistConfig::default(),
    };
    let mut s = Streamer::new(timed.clone(), cfg);
    println!(
        "{:LABEL$}eye {:?} along +y at {SPEED} voxels/s for {} s of {HZ} Hz ticks; r_full {R_FULL} \
         (r_lod = r_full), levels {}, R {}, {} workers",
        "flight:", f.eye, f.seconds, f.levels, f.r, f.threads
    );
    let start = now();
    s.update(&[VoxelCoord(f.eye)]);
    let ev = s.wait_idle(&mut res);
    let fill_wall = (now() - start).as_secs_f64();
    let fill = snapshot(&timed.meters);
    let st = s.stats();
    println!(
        "{:LABEL$}{:.2} s wall; full chunks {} ({:.2} busy s, {:.2} CPU s); clip chunks per level \
         {:?}; coarse calls by level (busy s, CPU s): {}",
        "first fill:",
        fill_wall,
        st.resident_full,
        fill[0].0,
        fill[0].1,
        st.resident_clip,
        (1..=3)
            .map(|k| format!("L{k} {} ({:.2}, {:.2})", fill[k].2, fill[k].0, fill[k].1))
            .collect::<Vec<_>>()
            .join(", "),
    );
    let _ = ev;

    let ticks = f.seconds * HZ;
    let mut near_lat: Vec<u32> = Vec::new();
    let mut lat: [Vec<u32>; 3] = Default::default();
    let mut ring_lat: [Vec<u32>; 3] = Default::default();
    let mut evicted = [0usize; 3];
    let mut late_ticks = 0u32;
    let t0 = now();
    for t in 1..=ticks {
        let y = f.eye[1] + (SPEED * f64::from(t) / f64::from(HZ)).round() as i32;
        let eye = [f.eye[0], y, f.eye[2]];
        let fc = ChunkCoord(eye.map(|v| v.div_euclid(CHUNK_EDGE)));
        s.update(&[VoxelCoord(eye)]);
        let ev = s.poll(&mut res);
        near_lat.extend(&ev.latency_ticks);
        for (at, &l) in ev.clip_loaded.iter().zip(&ev.clip_latency_ticks) {
            let i = usize::from(at.level - 1);
            lat[i].push(l);
            if in_ring(*at, fc, f.r) {
                ring_lat[i].push(l);
            }
        }
        for at in &ev.clip_evicted {
            evicted[usize::from(at.level - 1)] += 1;
        }
        let due = t0 + Duration::from_secs_f64(f64::from(t) / f64::from(HZ));
        let n = now();
        if n < due {
            std::thread::sleep(due - n);
        } else {
            late_ticks += 1;
        }
    }
    let wall = (now() - t0).as_secs_f64();
    let end = snapshot(&timed.meters);
    let st = s.stats();
    let workers = f.threads as f64 * wall;
    let d = |i: usize| {
        (
            end[i].0 - fill[i].0,
            end[i].1 - fill[i].1,
            end[i].2 - fill[i].2,
        )
    };
    let (busy, busy_cpu) = (0..4).fold((0.0, 0.0), |(w, c), i| (w + d(i).0, c + d(i).1));
    println!(
        "{:LABEL$}{:.2} s wall for {ticks} ticks ({late_ticks} late); busy share {:.4} by wall, \
         {:.4} by CPU ({:.3} and {:.3} workers); at the end: queued {} near, {} clip; in flight \
         {} near, {} clip",
        "flight:",
        wall,
        busy / workers,
        busy_cpu / workers,
        busy / wall,
        busy_cpu / wall,
        st.queued,
        st.queued_clip,
        st.in_flight,
        st.clip_in_flight,
    );
    near_lat.sort_unstable();
    let near = d(0);
    println!(
        "{:LABEL$}{} loaded, {:.3} workers by wall, {:.3} by CPU; latency ticks p50 {} p95 {} max {}",
        "near:",
        near.2,
        near.0 / wall,
        near.1 / wall,
        pct(&near_lat, 50),
        pct(&near_lat, 95),
        near_lat.last().copied().unwrap_or(0),
    );
    for k in 0..usize::from(f.levels) {
        let m = d(k + 1);
        lat[k].sort_unstable();
        ring_lat[k].sort_unstable();
        println!(
            "{:LABEL$}{} generated, {} inserted, {} evicted, {} resident; {:.3} workers by wall, \
             {:.3} by CPU; latency ticks p50 {} p95 {} max {}; ring {} inserted, p50 {} p95 {} \
             max {} ({:.2} s p95)",
            format!("L{}:", k + 1),
            m.2,
            lat[k].len(),
            evicted[k],
            st.resident_clip[k],
            m.0 / wall,
            m.1 / wall,
            pct(&lat[k], 50),
            pct(&lat[k], 95),
            lat[k].last().copied().unwrap_or(0),
            ring_lat[k].len(),
            pct(&ring_lat[k], 50),
            pct(&ring_lat[k], 95),
            ring_lat[k].last().copied().unwrap_or(0),
            f64::from(pct(&ring_lat[k], 95)) / f64::from(HZ),
        );
    }
}
