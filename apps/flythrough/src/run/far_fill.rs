//! The far field's fill reading (`--far-read fill,FROM[,jump]`; feature `far-read`; Plan 0139
//! Phase 1). From run frame FROM the run is paced at [`PACE`] a frame, as a window's, and
//! reads after each frame, per clip level, the seconds until every clip chunk of the level
//! *in view* ([`in_view`]) and of its *ball* is generated (resident in the world) and
//! mirrored: four columns a level. Once a second it prints the streamer's and the mirror's
//! counts with the syncs' uploads, new meshes and stops since the last line.
//!
//! In each episode the first frame at which [`STILL_SHARE`] of level 1's ball is generated
//! (the share the owner's still read, `far levels 11913 ... of 44473`) writes the display and
//! a map of its classes under [`DIR`], and prints the far pixels by class ([`classify`]):
//! a face on its clip chunk's side beside a neighbour not mirrored, beside one mirrored, at
//! the ball's edge, or any other face, by what the chunk is (`Cells`, uniform); and what the
//! misses under and over the horizon read.
//!
//! With `jump` the eye then moves [`JUMP`] voxels along +x when the fill ends, and back when
//! that one ends: the third fill is the jump to the start pose from 2 km away. An episode
//! ends when every level's ball is mirrored with nothing queued, or after [`EPISODE_MAX`].
//! The run ends with the last episode, after the source's coarse path is timed over a sample
//! of each level's ball by answer ([`Run::fill_cost`]) and the filled view is written at
//! [`SPIN`] yaws, [`SPIN_FRAMES`] frames each (`fill-yaw-DEG.png`).

use super::Run;
use super::far_read::region;
use crate::app::ms_since;
use crate::now;
use std::time::{Duration, Instant};
use svet_app::Gpu;
use svet_render::Camera;
use svet_world::lod::{ClipChunk, ClipCoord};
use svet_world::{ChunkCoord, World};

/// The frame time the reading paces the run at: a 60 Hz window's.
const PACE: Duration = Duration::from_micros(16_667);

/// The share of level 1's ball generated at which an episode's still is taken: the owner's
/// still read 11913 of 44473.
const STILL_SHARE: f64 = 11913.0 / 44473.0;

/// The yaws the filled view is written at after the last episode, and the frames each holds.
const SPIN: u32 = 12;
const SPIN_FRAMES: u32 = 6;

/// The jump's length along +x, voxels: 2 km.
const JUMP: f32 = 20_000.0;

/// The longest an episode is read for.
const EPISODE_MAX: f64 = 300.0;

/// Frames between two checks of the balls' lists.
const BALL_EVERY: u64 = 15;

/// A coarse call under this many microseconds that answers uniform read no column.
const BOUND_US: f64 = 20.0;

/// The coarse calls timed a level.
const COST_SAMPLES: usize = 1500;

/// Where the still and its class map go.
const DIR: &str = "target/far-read";

/// The episodes' names.
const EPISODES: [&str; 3] = ["cold start", "jump 2 km away", "jump back from 2 km"];

/// One level's clip chunks still waited for: in view and in the ball, generated and mirrored.
#[derive(Default)]
struct Waiting {
    lists: [Vec<ClipCoord>; 4],
    totals: [usize; 4],
    /// Seconds into the episode at which each list emptied.
    done: [Option<f64>; 4],
}

/// The reading's state.
#[derive(Default)]
pub(crate) struct Fill {
    began: Option<Instant>,
    frames: u64,
    episode: usize,
    /// The episode's start, its first frame, and the process time at it in seconds.
    ep: Option<(Instant, u64, f64)>,
    levels: Vec<Waiting>,
    /// Near chunks generated when the first clip chunk was, and the seconds into the episode.
    first_clip: Option<(u64, f64)>,
    /// The streamer's and the mirror's counters at the episode's start and at the last line.
    at_start: Counters,
    at_line: Counters,
    line_at: f64,
    still: bool,
    home: Option<Camera>,
    /// Frames into the closing spin, once the last episode has ended.
    spin: Option<u32>,
}

/// The counters a line and an episode difference.
#[derive(Clone, Copy, Default)]
struct Counters {
    frames: u64,
    near: u64,
    clip: u64,
    uploaded: u64,
    remeshed: u64,
    stopped: [u64; 3],
    columns: u64,
}

/// Whether clip chunk `at`'s bounding sphere meets the view of `camera` at `aspect`.
fn in_view(camera: &Camera, aspect: f32, at: ClipCoord) -> bool {
    let (f, r, u) = camera.basis();
    let span = at.span() as f32;
    let lo = at.min_voxel();
    let c = svet_render::glam::Vec3::new(
        lo[0] as f32 + span / 2.0,
        lo[1] as f32 + span / 2.0,
        lo[2] as f32 + span / 2.0,
    );
    let d = c - camera.position;
    let radius = span * 0.866_025_4;
    let ty = (camera.vfov / 2.0).tan();
    let (ay, ax) = (ty.atan(), (ty * aspect).atan());
    // The four side planes' inward normals.
    [
        f * ax.sin() - r * ax.cos(),
        f * ax.sin() + r * ax.cos(),
        f * ay.sin() - u * ay.cos(),
        f * ay.sin() + u * ay.cos(),
    ]
    .iter()
    .all(|n| d.dot(*n) >= -radius)
}

/// The focus clip chunk of `level` under `camera`.
fn focus_of(camera: &Camera, level: u8) -> ChunkCoord {
    let v = crate::edits::voxel_of(camera.position);
    ChunkCoord(v.0.map(|c| c.div_euclid(64) >> level))
}

/// `level`'s ball of radius `r` around `focus`.
fn ball(level: u8, focus: ChunkCoord, r: i32) -> Vec<ClipCoord> {
    let mut out = Vec::new();
    for dx in -r..=r {
        for dy in -r..=r {
            for dz in -r..=r {
                if dx * dx + dy * dy + dz * dz <= r * r {
                    let c = [focus.0[0] + dx, focus.0[1] + dy, focus.0[2] + dz];
                    out.push(ClipCoord::new(level, c));
                }
            }
        }
    }
    out
}

impl Fill {
    /// The line a second: the counts, the lists' lengths and the syncs since the last line.
    fn line(
        &mut self,
        t: f64,
        levels: u8,
        now: Counters,
        st: Option<&svet_world::stream::StreamStats>,
        far: Option<&svet_render::FarStats>,
    ) {
        let d = self.at_line;
        let syncs = (now.frames - d.frames).max(1);
        println!(
            "far fill t {t:.1}: resident {:?}, mirrored {:?}, waiting [view gen, view mir, ball gen, ball mir] {:?}; near queued {} in flight {} generated {}, clip queued {} in flight {} generated {}; mirror pending {}; since the last line {syncs} syncs: uploads {} remeshes {} columns {} stopped [time, bytes, pool] {:?}",
            st.map(|s| s.resident_clip[..usize::from(levels)].to_vec()),
            far.map(|f| {
                (0..usize::from(levels))
                    .map(|l| f.cells[l] + f.solid[l] + f.air[l])
                    .collect::<Vec<_>>()
            }),
            self.levels
                .iter()
                .map(|w| [0, 1, 2, 3].map(|i| w.lists[i].len()))
                .collect::<Vec<_>>(),
            st.map_or(0, |s| s.queued),
            st.map_or(0, |s| s.in_flight),
            now.near - self.at_start.near,
            st.map_or(0, |s| s.queued_clip),
            st.map_or(0, |s| s.clip_in_flight),
            now.clip - self.at_start.clip,
            far.map_or(0, |f| f.pending),
            now.uploaded - d.uploaded,
            now.remeshed - d.remeshed,
            now.columns - d.columns,
            [0, 1, 2].map(|i| now.stopped[i] - d.stopped[i]),
        );
        self.at_line = now;
        self.line_at = t;
    }
}

impl Fill {
    /// An episode's closing lines: the four columns a level, the workers' and the mirror's.
    fn end_lines(
        &self,
        t: f64,
        lead: f64,
        whole: bool,
        now: Counters,
        far: Option<&svet_render::FarStats>,
    ) {
        let name = EPISODES[self.episode];
        let d = self.at_start;
        let n = now.frames - d.frames;
        println!(
            "far fill {name}: {} after {t:.1} s, {n} frames ({:.2} ms a frame)",
            if whole { "filled" } else { "NOT filled" },
            (t - lead) * 1000.0 / n.max(1) as f64
        );
        for (l, w) in self.levels.iter().enumerate() {
            println!(
                "far fill {name}: level {} seconds to [view generated, view mirrored, ball generated, ball mirrored] {:?} of {:?} chunks, left {:?}",
                l + 1,
                w.done.map(|s| s.map(|s| (s * 100.0).round() / 100.0)),
                w.totals,
                [0, 1, 2, 3].map(|i| w.lists[i].len()),
            );
        }
        println!(
            "far fill {name}: workers: first clip chunk {:?} [near chunks before it, s]; near chunks generated by the last clip chunk {}, clip chunks generated {}",
            self.first_clip,
            now.near - d.near,
            now.clip - d.clip
        );
        let solid: u32 = far.map_or(0, |f| f.solid.iter().sum());
        println!(
            "far fill {name}: mirror: {n} syncs, uploads {} ({:.2} a sync), remeshes {} ({:.2} a uniform solid chunk held, {solid} held), columns {}, syncs stopped [time, bytes, pool] {:?}",
            now.uploaded - d.uploaded,
            (now.uploaded - d.uploaded) as f64 / n.max(1) as f64,
            now.remeshed - d.remeshed,
            (now.remeshed - d.remeshed) as f64 / f64::from(solid.max(1)),
            now.columns - d.columns,
            [0, 1, 2].map(|i| now.stopped[i] - d.stopped[i]),
        );
        println!("far fill {name}: mirror holds {far:?}");
    }
}

impl Run {
    /// The counters now.
    fn fill_counters(&self, frames: u64) -> Counters {
        let st = self.stream.as_ref().map(|s| s.streamer.stats());
        let far = self
            .gfx
            .as_ref()
            .and_then(|g| svet_render::debug::far_stats(&g.mirror));
        Counters {
            frames,
            near: st.as_ref().map_or(0, |s| s.generated_chunks),
            clip: st.as_ref().map_or(0, |s| s.generated_clip),
            uploaded: far.as_ref().map_or(0, |f| f.uploaded),
            remeshed: far.as_ref().map_or(0, |f| f.remeshed),
            stopped: far
                .as_ref()
                .map_or([0; 3], |f| [f.stopped[0], f.stopped[1], f.deferred_syncs]),
            columns: far.as_ref().map_or(0, |f| f.columns_written),
        }
    }

    /// Begins an episode at drawn frame `frame`: each level's lists for the eye now.
    fn fill_begin(&mut self, frame: u32, levels: u8, r_clip: i32) {
        let frames = self.far_reading.fill.frames;
        let camera = self.fly.camera;
        let aspect = self.gfx.as_ref().map_or(16.0 / 9.0, |g| {
            let [w, h] = g.frame.output_size();
            w as f32 / h as f32
        });
        let at_start = self.fill_counters(frames);
        let fill = &mut self.far_reading.fill;
        fill.home.get_or_insert(camera);
        fill.levels = (1..=levels)
            .map(|k| {
                let all = ball(k, focus_of(&camera, k), r_clip);
                let view: Vec<ClipCoord> = all
                    .iter()
                    .copied()
                    .filter(|&at| in_view(&camera, aspect, at))
                    .collect();
                Waiting {
                    totals: [view.len(), view.len(), all.len(), all.len()],
                    lists: [view.clone(), view, all.clone(), all],
                    done: [None; 4],
                }
            })
            .collect();
        // The cold start counts from the process's start, a jump from its own frame.
        let process_s = crate::app::ms_since(self.start) / 1000.0;
        let lead = if fill.episode == 0 { process_s } else { 0.0 };
        fill.ep = Some((now(), frames, lead));
        fill.first_clip = None;
        fill.still = false;
        fill.at_start = at_start;
        fill.at_line = at_start;
        fill.line_at = 0.0;
        println!(
            "far fill {}: begins at frame {frame}, {process_s:.2} s into the process, eye {:?}, in view per level {:?} of ball {}",
            EPISODES[fill.episode],
            camera.position.to_array(),
            fill.levels.iter().map(|w| w.totals[0]).collect::<Vec<_>>(),
            fill.levels.first().map_or(0, |w| w.totals[2]),
        );
    }

    /// The fill reading's step after drawn frame `frame`.
    pub(crate) fn fill_step(&mut self, gpu: &Gpu, from: u32, frame: u32, jump: bool) {
        if frame < from {
            return;
        }
        let Some(clip) = self
            .stream
            .as_ref()
            .and_then(|s| s.streamer.config().residency.clip)
        else {
            return;
        };
        let levels = super::far::far_levels(self.args.profile).min(clip.levels);
        if self.far_reading.fill.spin.is_some() {
            self.fill_spin();
            return;
        }
        let began = *self.far_reading.fill.began.get_or_insert_with(now);
        let frames = self.far_reading.fill.frames;
        if self.far_reading.fill.ep.is_none() {
            self.fill_begin(frame, levels, clip.r_clip);
        }
        let (ep_began, ep_frame, lead) = self.far_reading.fill.ep.expect("set above");
        let t = ms_since(ep_began) / 1000.0 + lead;
        let counts = self.fill_counters(frames);

        // The lists: the views' every frame, the balls' every [`BALL_EVERY`]th.
        let check_ball = (frames - ep_frame).is_multiple_of(BALL_EVERY);
        if let Some(gfx) = self.gfx.as_ref() {
            let world: &World = &self.world;
            for w in &mut self.far_reading.fill.levels {
                for i in 0..4 {
                    if w.done[i].is_some() || (i >= 2 && !check_ball) {
                        continue;
                    }
                    if i % 2 == 0 {
                        w.lists[i].retain(|&at| world.clip(at).is_none());
                    } else {
                        w.lists[i]
                            .retain(|&at| !svet_render::debug::clip_mirrored(&gfx.mirror, at));
                    }
                    if w.lists[i].is_empty() {
                        w.done[i] = Some(t);
                    }
                }
            }
        }
        let fill = &mut self.far_reading.fill;
        if fill.first_clip.is_none() && counts.clip > fill.at_start.clip {
            fill.first_clip = Some((counts.near - fill.at_start.near, t));
            println!(
                "far fill: first clip chunk generated at {t:.2} s, after {} near chunks of this episode",
                counts.near - fill.at_start.near
            );
        }

        let st = self.stream.as_ref().map(|s| s.streamer.stats());
        let far = self
            .gfx
            .as_ref()
            .and_then(|g| svet_render::debug::far_stats(&g.mirror));
        let fill = &mut self.far_reading.fill;
        if t - fill.line_at >= 1.0 {
            fill.line(t, levels, counts, st.as_ref(), far.as_ref());
        }

        let fill = &self.far_reading.fill;
        let l1 = &fill.levels[0];
        let share = 1.0 - l1.lists[2].len() as f64 / l1.totals[2].max(1) as f64;
        if !fill.still && check_ball && share >= STILL_SHARE {
            let name = format!("fill-{}", fill.episode);
            self.far_reading.fill.still = true;
            println!(
                "far fill still {name}: frame {frame}, t {t:.2} s, resident {:?}, level 1's ball {:.0} % generated",
                st.as_ref().map(|s| s.resident_clip),
                share * 100.0
            );
            self.fill_still(gpu, clip.r_clip, &name);
        }

        let idle = st
            .as_ref()
            .is_some_and(|s| s.queued_clip == 0 && s.clip_in_flight == 0)
            && far.as_ref().is_some_and(|f| f.pending == 0);
        let fill = &mut self.far_reading.fill;
        let whole = fill
            .levels
            .iter()
            .all(|w| w.done.iter().all(Option::is_some));
        if (whole && idle) || t - lead > EPISODE_MAX {
            fill.end_lines(t, lead, whole, counts, far.as_ref());
            fill.ep = None;
            fill.episode += 1;
            let home = fill.home.expect("set with the first episode");
            match (jump, fill.episode) {
                (true, 1) => self.fly.camera.position.x = home.position.x + JUMP,
                (true, 2) => self.fly.camera = home,
                _ => {
                    self.fill_cost(levels, clip);
                    self.far_reading.fill.spin = Some(0);
                }
            }
        }

        // The pace: a frame ahead of its slot waits for it.
        let fill = &mut self.far_reading.fill;
        fill.frames += 1;
        let slot = began + PACE * fill.frames as u32;
        if let Some(wait) = slot.checked_duration_since(now()) {
            std::thread::sleep(wait);
        }
    }

    /// The closing spin's frame: the view just drawn written when its yaw has held
    /// [`SPIN_FRAMES`] frames, then the next yaw; the run ends after the last.
    fn fill_spin(&mut self) {
        let Some(n) = self.far_reading.fill.spin else {
            return;
        };
        let (i, held) = (n / SPIN_FRAMES, n % SPIN_FRAMES);
        let step = 360 / SPIN;
        if n > 0 && held == 0 {
            if let Some(gfx) = self.gfx.as_mut() {
                let [w, h] = gfx.frame.output_size();
                let rgb = super::still::rgb(&gfx.frame.read_rgba8(), false);
                let path = format!("{DIR}/fill-yaw-{:03}.png", (i - 1) * step);
                if let Err(e) = super::still::write_png(std::path::Path::new(&path), &rgb, w, h) {
                    eprintln!("far fill spin: cannot write {path}: {e}");
                }
            }
            if i >= SPIN {
                self.args.frames = Some(self.frame);
                return;
            }
        }
        self.fly.camera.yaw = ((i * step) as f32).to_radians();
        self.far_reading.fill.spin = Some(n + 1);
    }

    /// Writes the display and the class map, and prints the frame's pixels by class.
    fn fill_still(&mut self, gpu: &Gpu, r_clip: i32, name: &str) {
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let f = &mut gfx.frame;
        let records =
            svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(f));
        let pos =
            svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(f));
        let display = f.read_rgba8();
        let (internal, output) = (f.internal_size(), f.output_size());
        let camera = self.fly.camera;
        let shot = Shot {
            records: &records,
            pos: &pos,
            display: &display,
            internal,
            output,
        };
        let map = classify(&shot, &camera, &self.world, &gfx.mirror, r_clip);
        let dir = std::path::Path::new(DIR);
        let rgb = super::still::rgb(&display, false);
        let written = std::fs::create_dir_all(dir)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                super::still::write_png(
                    &dir.join(format!("{name}-still.png")),
                    &rgb,
                    output[0],
                    output[1],
                )
            })
            .and_then(|()| {
                super::still::write_png(
                    &dir.join(format!("{name}-classes.png")),
                    &map,
                    internal[0],
                    internal[1],
                )
            });
        match written {
            Ok(()) => {
                println!("far fill still: wrote {DIR}/{name}-still.png and {name}-classes.png")
            }
            Err(e) => eprintln!("far fill still: cannot write under {DIR}: {e}"),
        }
    }

    /// Times the source's coarse path over [`COST_SAMPLES`] clip chunks of each level's ball
    /// around the eye, on this thread, by answer: uniform with no column read (under
    /// [`BOUND_US`]), uniform after its columns, `Cells`; and the `Cells` chunks' mesh as a
    /// worker meshes it. The ruins' source only.
    fn fill_cost(&self, levels: u8, clip: svet_world::lod::ClipResidency) {
        use svet_world::WorldSource;
        use svet_world::lod::ClipFill;
        if self.args.mode != crate::cli::RunMode::Ruins {
            return;
        }
        let source = ruins::vegetated(ruins::RuinsSource::standalone(self.args.seed));
        let camera = self.fly.camera;
        for k in 1..=levels {
            let all = ball(k, focus_of(&camera, k), clip.r_clip);
            let step = (all.len() / COST_SAMPLES).max(1);
            // [calls, seconds] by answer, then the meshes.
            let mut sums = [[0.0f64; 2]; 4];
            for &at in all.iter().step_by(step) {
                let mut out = svet_world::layout::Chunk::default();
                let t0 = now();
                let fill = source.coarse_chunk(at, clip.rule, &mut out);
                let s = ms_since(t0) / 1000.0;
                let class = match fill {
                    ClipFill::Cells => 2,
                    _ if s * 1.0e6 < BOUND_US => 0,
                    _ => 1,
                };
                sums[class][0] += 1.0;
                sums[class][1] += s;
                if class == 2 {
                    let t0 = now();
                    let quads = svet_render::debug::far_clip_quads(&self.world, at);
                    if quads.is_some() {
                        sums[3][0] += 1.0;
                        sums[3][1] += ms_since(t0) / 1000.0;
                    }
                }
            }
            let row = |c: [f64; 2]| {
                format!(
                    "{} calls, {:.1} us each",
                    c[0],
                    c[1] * 1.0e6 / c[0].max(1.0)
                )
            };
            let total = sums[..3].iter().map(|c| c[1]).sum::<f64>();
            let n = sums[..3].iter().map(|c| c[0]).sum::<f64>();
            println!(
                "far fill cost level {k}: every {step}th of {} chunks, one thread: uniform by bound {}; uniform after columns {}; cells {}; cells mesh alone {}; the ball's coarse calls by this sample {:.1} CPU s",
                all.len(),
                row(sums[0]),
                row(sums[1]),
                row(sums[2]),
                row(sums[3]),
                total / n.max(1.0) * all.len() as f64
            );
        }
    }
}

/// A frame as the classes read it.
struct Shot<'a> {
    records: &'a [[u16; 4]],
    pos: &'a [[f32; 4]],
    display: &'a [u8],
    internal: [u32; 2],
    output: [u32; 2],
}

/// The far classes' names.
const CLASSES: [&str; 5] = [
    "side beside a neighbour not generated",
    "side beside a neighbour generated, not mirrored",
    "side at the ball's edge",
    "side beside a mirrored neighbour",
    "any other face",
];

/// The class map's colours, then the near hits', the misses' under and over the horizon.
const COLORS: [[u8; 3]; 8] = [
    [230, 40, 40],
    [240, 140, 30],
    [200, 60, 200],
    [60, 200, 60],
    [110, 110, 110],
    [40, 40, 40],
    [30, 30, 160],
    [120, 180, 255],
];

/// Prints the internal pixels of `shot` by class and gives the class map (RGB, internal
/// size). A far hit's cell is the one behind its face; its face is on its clip chunk's side
/// when the cell is the chunk's first or last along the face's axis, looking out.
fn classify(
    shot: &Shot<'_>,
    camera: &Camera,
    world: &World,
    mirror: &svet_render::GpuWorld,
    r_clip: i32,
) -> Vec<u8> {
    let [iw, ih] = shot.internal;
    let [ow, oh] = shot.output;
    let eye = camera.position.to_array();
    let (f, r, u) = camera.basis();
    let ty = (camera.vfov / 2.0).tan();
    let tx = ty * ow as f32 / oh as f32;
    // Per level, per class, by the chunk's kind (cells, uniform, not in the world).
    let mut far = [[[0u64; 3]; 5]; 3];
    let mut near = 0u64;
    // Misses under and over the horizon: pixels and their display's summed channels.
    let mut miss = [[0u64; 4]; 2];
    let mut far_rgb = [0u64; 4];
    let mut map = vec![0u8; (iw * ih * 3) as usize];
    for y in 0..ih {
        for x in 0..iw {
            let j = (y * iw + x) as usize;
            let rec = shot.records[j];
            let ox = ((x as f32 + 0.5) * ow as f32 / iw as f32) as u32;
            let oy = ((y as f32 + 0.5) * oh as f32 / ih as f32) as u32;
            let o = 4 * (oy.min(oh - 1) * ow + ox.min(ow - 1)) as usize;
            let px = &shot.display[o..o + 3];
            let add = |sum: &mut [u64; 4]| {
                sum[0] += 1;
                for c in 0..3 {
                    sum[c + 1] += u64::from(px[c]);
                }
            };
            let level = region(rec);
            let color = match level {
                0 | 5 => {
                    near += 1;
                    5
                }
                4 => {
                    let (sx, sy) = (
                        (2.0 * (x as f32 + 0.5) / iw as f32 - 1.0) * tx,
                        (1.0 - 2.0 * (y as f32 + 0.5) / ih as f32) * ty,
                    );
                    let dir = f + r * sx + u * sy;
                    let over = usize::from(dir.z >= 0.0);
                    add(&mut miss[over]);
                    6 + over
                }
                _ => {
                    add(&mut far_rgb);
                    let class = far_class(rec, shot.pos[j], eye, world, mirror, r_clip, camera);
                    far[usize::from(level) - 1][class.0][class.1] += 1;
                    class.0
                }
            };
            map[3 * j..3 * j + 3].copy_from_slice(&COLORS[color]);
        }
    }
    let mean = |s: [u64; 4]| [1, 2, 3].map(|c| s[c] / s[0].max(1));
    println!(
        "far fill still: internal {iw} x {ih}: near or entity {near}; far {} mean display rgb {:?}; miss under the horizon {} mean rgb {:?}; miss over the horizon {} mean rgb {:?}",
        far_rgb[0],
        mean(far_rgb),
        miss[0][0],
        mean(miss[0]),
        miss[1][0],
        mean(miss[1]),
    );
    for (l, classes) in far.iter().enumerate() {
        for (c, kinds) in classes.iter().enumerate() {
            println!(
                "far fill still: level {} {}: [cells, uniform, not in the world] {kinds:?}",
                l + 1,
                CLASSES[c]
            );
        }
    }
    map
}

/// A far hit's class ([`CLASSES`]) and its chunk's kind (0 `Cells`, 1 uniform, 2 not in the
/// world).
fn far_class(
    rec: [u16; 4],
    pos: [f32; 4],
    eye: [f32; 3],
    world: &World,
    mirror: &svet_render::GpuWorld,
    r_clip: i32,
    camera: &Camera,
) -> (usize, usize) {
    let level = region(rec);
    let edge = f32::from(1u16 << level);
    let axis = (u32::from(rec[3]) >> 3 & 3) as usize;
    // The face's normal along its axis, toward the eye.
    let mut n = [0i32; 3];
    if axis >= 1 {
        let a = axis - 1;
        n[a] = if pos[a] - eye[a] > 0.0 { -1 } else { 1 };
    }
    let cell = [0, 1, 2].map(|a| ((pos[a] - n[a] as f32 * 0.5 * edge) / edge).floor() as i32);
    let chunk = cell.map(|c| c.div_euclid(64));
    let local = cell.map(|c| c.rem_euclid(64));
    let at = ClipCoord::new(level, chunk);
    let kind = match world.clip(at).as_deref() {
        Some(ClipChunk::Cells(_)) => 0,
        Some(ClipChunk::Uniform(_)) => 1,
        None => 2,
    };
    let side = (0..3).any(|a| (n[a] > 0 && local[a] == 63) || (n[a] < 0 && local[a] == 0));
    if !side {
        return (4, kind);
    }
    let nb = ClipCoord::new(level, [0, 1, 2].map(|a| chunk[a] + n[a]));
    let class = if svet_render::debug::clip_mirrored(mirror, nb) {
        3
    } else if nb.chunk.distance2(focus_of(camera, level)) > i64::from(r_clip).pow(2) {
        2
    } else if world.clip(nb).is_some() {
        1
    } else {
        0
    };
    (class, kind)
}
