//! The key light over a chunk column that lands while the world loads (Plan 0145): the
//! outdoor hills with no trees streamed in process around a still eye, the far field's three
//! levels filling behind the first frame as the fly-through's start fills them, and one full
//! chunk column in view held back at the source until everything else is resident, mirrored
//! and at rest. The column then lands in two parts, the sun term's pass held over the second,
//! and every frame reads its pixels' key slot (the visibility pair's g), the sky term's source
//! word and the sun term's tile states. A second scene, flat ground with a ridge behind the
//! eye toward a low sun, reads the order a caster out of view lands in (Phase 3).
//!
//! The steps are a frame's, in the fly-through's order: the stream updated and taken, the
//! mirror synced with no byte budget, the live queue stepped, the frame rendered. Before the
//! landing the stream is polled and the rig waits on state (the source holds workers, so a
//! wait for an idle stream would not return); from the landing on each frame waits for the
//! stream's idle, so the column's second part lands whole in one frame.

use flythrough::test_support as support;

use std::sync::{Arc, Condvar, Mutex};
use support::{HEIGHT, WIDTH};
use svet_render::debug::{self, SunTileState};
use svet_render::exposure::Exposure;
use svet_render::settings::Lighting;
use svet_render::sky::{Body, Sky};
use svet_render::test_support::{FrameSetters, LightSetters};
use svet_render::{Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu};
use svet_world::lod::{ClipCoord, ClipFill, ClipResidency, MipRule};
use svet_world::stream::{Residency, StreamView};
use svet_world::{ChunkCoord, StreamConfig, Streamer, VoxelCoord, World, WorldSource};

/// The streamed radii: full 9 with no LOD-only ring, three clip levels of radius 8.
const R_FULL: i32 = 9;
const R_CLIP: i32 = 8;
const LEVELS: u8 = 3;
/// The fly-through's switch at those radii (`run::far::switch_t`): level 1 from
/// `7 x 64 - 32`, level 2 from `6 x 128 - 64`, level 3 from `6 x 256 - 128`, the far limit
/// `6 x 64 x 8`. The dissolve's band is the 128 voxels before level 1's start, from 288.
const SWITCH: [f32; 4] = [416.0, 704.0, 1408.0, 3072.0];
/// The eye's lifts over the ground at the vista's column (`outdoor::FOREST`), tried from the
/// lowest: at the highest the held column's far corner is 290 voxels from the eye, where the
/// dissolve's band starts.
const EYE_LIFTS: std::ops::RangeInclusive<i32> = 40..=180;
/// The held column's chunk offset from the eye's along +y, the way the eye faces: past the
/// start's near chunks (`svet_runtime::startup::NEAR_D2`) and short of the dissolve's band.
const HELD_AHEAD: i32 = 3;
/// The sun: 70 degrees up, from the south-east.
const SUN: [f32; 3] = [0.2, -0.28, 0.94];
/// Frames of the table after the landing, and the frames of them the sun term's pass is held.
const TABLE_FRAMES: usize = 120;
const HELD_FRAMES: i64 = 90;
/// Frames a wait on state gives up after.
const MAX_FRAMES: usize = 6000;
/// Frames rendered at rest before a read counts as settled: twice the landing's fade.
const REST_FRAMES: usize = 32;

/// A source with the full chunks of one chunk column held in two parts, each until
/// [`Gated::open_part`] opens it: the chunks from `split` up (the top part) and those under
/// it (the lower part). With a pace, a coarse call waits for one of the frame's permits
/// ([`Gated::grant`]): a source that takes time, so the clip chunks land over the frames in
/// the order they are taken.
struct Gated {
    inner: Box<dyn WorldSource + Send + Sync>,
    held: [i32; 2],
    split: i32,
    /// Whether the lower part and the top part are open.
    open: Mutex<[bool; 2]>,
    /// The coarse calls left to the frame; `None` with no pace.
    permits: Mutex<Option<usize>>,
    wake: Condvar,
}

impl Gated {
    fn open_part(&self, top: bool) {
        self.open.lock().expect("the gate's lock")[usize::from(top)] = true;
        self.wake.notify_all();
    }

    fn open(&self) {
        self.open_part(false);
        self.open_part(true);
    }

    /// Sets the coarse calls left to `permits`: a frame's, or `None` for no pace.
    fn grant(&self, permits: Option<usize>) {
        *self.permits.lock().expect("the pace's lock") = permits;
        self.wake.notify_all();
    }
}

/// Opens the gate when dropped: declared after the streamer, it goes first, so the workers
/// held in the column end before the streamer joins them, on a failed assertion too.
struct OpenAtEnd(Arc<Gated>);

impl Drop for OpenAtEnd {
    fn drop(&mut self) {
        self.0.open();
        self.0.grant(None);
    }
}

impl WorldSource for Gated {
    fn chunk(&self, coord: ChunkCoord, out: &mut svet_world::layout::Chunk) {
        if [coord.0[0], coord.0[1]] == self.held {
            let part = usize::from(coord.0[2] >= self.split);
            let mut open = self.open.lock().expect("the gate's lock");
            while !open[part] {
                open = self.wake.wait(open).expect("the gate's lock");
            }
        }
        self.inner.chunk(coord, out);
    }

    fn coarse_chunk(
        &self,
        at: ClipCoord,
        rule: MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> ClipFill {
        let mut permits = self.permits.lock().expect("the pace's lock");
        while *permits == Some(0) {
            permits = self.wake.wait(permits).expect("the pace's lock");
        }
        if let Some(n) = permits.as_mut() {
            *n -= 1;
        }
        drop(permits);
        self.inner.coarse_chunk(at, rule, out)
    }
}

/// The key slot's source and value (`pair.wgsl`'s `key_slot_decode`): `m` a cast ray's
/// running mean, `r` a record's, `h` the horizon's (the store's term, or a far record's lit
/// value), `f` a value in a landing's fade, `-` between the ranges.
fn key_slot(y: f32) -> (char, f32) {
    let e = 1.0 / 512.0;
    for (lo, tag) in [(0.0, 'm'), (-2.0, 'r'), (2.0, 'h'), (4.0, 'f')] {
        if y >= lo - e && y <= lo + 1.0 + e {
            let v = if tag == 'r' { -1.0 - y } else { y - lo };
            return (tag, v.clamp(0.0, 1.0));
        }
    }
    ('-', 0.0)
}

/// One pixel of a frame: its hit, the level of its record (0 a near face, or a level's cell
/// standing in inside level 1's start), its shading normal's cosine on the sun, its key slot,
/// the sky term's source word and the accumulated direct part's luminance.
#[derive(Clone, Copy)]
struct Px {
    p: [f32; 4],
    level: u8,
    cos: f32,
    key: (char, f32),
    word: u8,
    direct: f32,
}

/// The sun term's tiles over a world column: the near map's, then levels 1 to 3.
type Tiles = [(SunTileState, Option<i32>); 4];

fn tile_word(t: (SunTileState, Option<i32>)) -> String {
    let s = match t.0 {
        SunTileState::Absent => "absent",
        SunTileState::NeverComputed => "never",
        SunTileState::Stale => "stale",
        SunTileState::Computed => "computed",
    };
    t.1.map_or_else(|| format!("{s}:no top"), |h| format!("{s}:{h}"))
}

/// The streamed rig: see the module's lines.
struct Rig {
    /// First, so it drops before the streamer joins its workers.
    _open: OpenAtEnd,
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: GpuWorld,
    frame: Frame,
    world: Arc<World>,
    res: svet_world::Residency,
    streamer: Streamer,
    source: Arc<Gated>,
    camera: Camera,
    eye: VoxelCoord,
    view: StreamView,
    /// The direction to the sun.
    sun: [f32; 3],
    /// The held column's chunk x and y.
    held: [i32; 2],
    /// The source's coarse calls a tick ([`Gated::grant`]), `None` for no pace.
    pace: Option<usize>,
    /// Whether the far field is placed: the mirror takes the switch before each sync.
    far: bool,
    /// Whether a frame waits for the stream's idle (from the landing on).
    wait: bool,
    /// Whether clip chunks are held out of the mirror ([`Rig::hold_level`]), and the far
    /// field's pending count before the last frame's sync: held ones stay pending.
    holding: bool,
    far_pending: u64,
    frames: usize,
}

impl Rig {
    /// The stream updated toward the view and taken into the mirror, the mirror synced.
    fn tick(&mut self) {
        if self.pace.is_some() {
            self.source.grant(self.pace);
        }
        self.streamer.set_view(Some(self.view));
        self.streamer.update(&[self.eye]);
        let ev = if self.wait {
            self.streamer.wait_idle(&mut self.res)
        } else {
            self.streamer.poll(&mut self.res)
        };
        self.gpu.apply_events(&ev);
        self.gpu.set_focus(self.eye);
        if self.far {
            self.gpu.set_far(LEVELS, SWITCH);
        }
        svet_render::test_support::sync_now(&mut self.gpu, &self.world).expect("the mirror fits");
    }

    /// One frame: [`Rig::tick`], the live queue's step under the streamed view, the frame
    /// rendered and the device waited on; the queue's stats.
    fn step(&mut self) -> svet_render::bake::QueueStats {
        self.far_pending = debug::far_stats(&self.gpu).map_or(0, |f| f.pending);
        self.tick();
        self.frame.light_mut().sync_residency(&self.streamer);
        let view = svet_runtime::light::queue_view(
            &self.camera,
            self.frame.output_size(),
            Some(svet_runtime::light::StreamedView {
                streamer: &self.streamer,
                r_full: R_FULL,
                light_radius: self.gpu.light_radius(),
            }),
        );
        let st = self
            .frame
            .light_mut()
            .bake_queue_step(&mut self.gpu, &self.world, &view)
            .expect("the queue runs")
            .expect("the queue's step");
        self.frame
            .render_once(&self.gpu, &self.camera, &LightSettings::default());
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the device polls");
        self.frame.light().wait_bake_step();
        self.frames += 1;
        st
    }

    /// The last frame's pixels, the lighting grid's.
    fn read(&self) -> Vec<Px> {
        let (d, q) = (&self.device, &self.queue);
        let hits = debug::read_rgba32f(d, q, debug::light_hit_positions(&self.frame));
        let info = debug::read_rgba16u(d, q, debug::hit_records(&self.frame));
        let pair = debug::read_rgba16f(d, q, debug::visibility_pair(&self.frame));
        let m = debug::read_rgba16f(d, q, debug::moments(&self.frame));
        let dir = debug::read_rgba16f(d, q, debug::direct_accumulated(&self.frame));
        assert_eq!(hits.len(), info.len(), "the lighting at the full size");
        let len = self.sun.iter().map(|v| v * v).sum::<f32>().sqrt();
        (0..hits.len())
            .map(|i| Px {
                p: hits[i],
                level: ((info[i][3] >> 7) & 3) as u8,
                cos: svet_render::test_support::octa16_normal(info[i][0], info[i][1])
                    .iter()
                    .zip(self.sun)
                    .map(|(n, s)| n * s / len)
                    .sum(),
                key: key_slot(pair[i][1]),
                word: debug::source_word(m[i][3]),
                direct: dir[i][3],
            })
            .collect()
    }

    /// The held column's voxel box in x and y, `inset` voxels inside its edges.
    fn in_held(&self, p: [f32; 4], inset: f32) -> bool {
        p[3] < 1.0e30
            && (0..2).all(|a| {
                let lo = (self.held[a] * 64) as f32;
                p[a] >= lo + inset && p[a] < lo + 64.0 - inset
            })
    }

    /// Holds level `level`'s clip chunks over the held column out of the mirror (`on`), or
    /// releases them (`debug::hold_clip`): a level that has not arrived over it.
    fn hold_level(&mut self, level: u8, on: bool) {
        let c = self.eye.chunk().0[2] >> level;
        for z in c - R_CLIP - 1..=c + R_CLIP + 1 {
            let at = ClipCoord::new(level, [self.held[0] >> level, self.held[1] >> level, z]);
            debug::hold_clip(&mut self.gpu, at, on);
        }
    }

    /// The sun term's tiles over the held column's centre.
    fn tiles(&self) -> Tiles {
        let x = self.held.map(|c| c * 64 + 32);
        [0, 1, 2, 3].map(|layer| debug::sun_term_state(&self.gpu, layer, x))
    }

    /// The held column's full chunks the streamer wants (within the full radius of the eye's
    /// chunk) that the mirror does not hold full.
    fn held_missing(&self) -> usize {
        self.held_left(None)
    }

    /// [`Rig::held_missing`] of one part of the column: its top part (`Some(true)`), its
    /// lower chunks, or both.
    fn held_left(&self, top: Option<bool>) -> usize {
        let e = self.eye.chunk().0;
        (-R_FULL..=R_FULL)
            .map(|dz| ChunkCoord([self.held[0], self.held[1], e[2] + dz]))
            .filter(|c| {
                let d2: i32 = (0..3).map(|k| (c.0[k] - e[k]).pow(2)).sum();
                d2 <= R_FULL * R_FULL
                    && top.is_none_or(|t| (c.0[2] >= self.source.split) == t)
                    && !(self.gpu.is_mirrored(*c) && !self.gpu.is_lod(*c))
            })
            .count()
    }

    /// Whether nothing is left to arrive or compute with the held column as it is: no stream
    /// job but the `held` ones in flight, no clip job, nothing pending in the mirror or its
    /// far field (but the clip chunks held out, their count as the frame before), the live
    /// queue idle and no sun tile stale or never computed.
    fn at_rest(&self, st: &svet_render::bake::QueueStats, held: usize) -> bool {
        let s = self.streamer.stats();
        let far = debug::far_stats(&self.gpu).map_or(0, |f| f.pending);
        let books = debug::sun_term_books(&self.gpu);
        s.queued == 0
            && s.in_flight == held
            && s.queued_clip == 0
            && s.clip_in_flight == 0
            && (far == 0 || (self.holding && far == self.far_pending))
            && self.gpu.pending_chunks() == 0
            && svet_runtime::light::drain_idle(st)
            && books[0] == 0
            && books[1] == 0
    }

    /// Frames until [`Rig::at_rest`] holds, then [`REST_FRAMES`] more: the frames stepped.
    fn rest(&mut self, held: usize, what: &str) -> usize {
        let from = self.frames;
        for _ in 0..MAX_FRAMES {
            let st = self.step();
            if self.at_rest(&st, held) {
                for _ in 0..REST_FRAMES {
                    self.step();
                }
                return self.frames - from;
            }
        }
        panic!(
            "{what}: not at rest after {MAX_FRAMES} frames: {:?}, far {:?}, pending {}, sun books {:?}",
            self.streamer.stats(),
            debug::far_stats(&self.gpu),
            self.gpu.pending_chunks(),
            debug::sun_term_books(&self.gpu),
        );
    }
}

/// What a rig streams and looks at.
struct Scene {
    source: Box<dyn WorldSource + Send + Sync>,
    /// The chunk column held at the source until [`Gated::open`]; a scene that holds none
    /// names a column the stream never asks for.
    held: [i32; 2],
    /// The chunk z the held column's top part starts at ([`Gated`]).
    split: i32,
    eye: VoxelCoord,
    camera: Camera,
    /// The direction to the sun, and the sky's zero altitude.
    sun: [f32; 3],
    ground_z: i32,
    /// The stream's workers, and the source's coarse calls a tick (`None` for no pace).
    workers: usize,
    pace: Option<usize>,
    /// The key light's sweep (`svet_runtime::streaming::key_light_sweep`'s top span in
    /// voxels); 0 for the view alone.
    top_span: f32,
}

/// The hills with no trees from the vista's column, the column [`HELD_AHEAD`] chunks ahead
/// held: the eye looks at the ground at the held column's centre, from the lowest lift whose
/// line to it clears the hills between by 8 voxels. The sun is [`SUN`], or with `shadowed`
/// [`shadowing_sun`]'s.
fn hills(shadowed: bool) -> Scene {
    let hills = flythrough::outdoor::OutdoorSource::new(1);
    let [fx, fy] = flythrough::outdoor::FOREST;
    let held = [fx.div_euclid(64), fy.div_euclid(64) + HELD_AHEAD];
    let aim = held.map(|c| c * 64 + 32);
    let ground = [aim[0], aim[1], hills.height(aim[0], aim[1])];
    let clear = |lift: i32| {
        let from = [fx, fy, hills.height(fx, fy) + lift];
        (1..58).all(|i| {
            let at = [0, 1, 2].map(|k| from[k] + (ground[k] - from[k]) * i / 64);
            hills.height(at[0], at[1]) + 8 < at[2]
        })
    };
    let lift = EYE_LIFTS
        .step_by(10)
        .find(|&l| clear(l))
        .expect("a lift with the held column's ground in sight");
    let eye = VoxelCoord([fx, fy, hills.height(fx, fy) + lift]);
    // The top part: from the chunk that holds the column's highest ground.
    let top = (0..64 * 64)
        .map(|i| hills.height(held[0] * 64 + i % 64, held[1] * 64 + i / 64))
        .max()
        .expect("a column");
    println!("hills: the eye's lift {lift}, the held column's highest ground {top}");
    let sun = if shadowed {
        shadowing_sun(&hills, held)
    } else {
        SUN
    };
    Scene {
        camera: camera_at(eye, ground),
        source: Box::new(hills),
        held,
        split: top.div_euclid(64),
        eye,
        sun,
        ground_z: flythrough::outdoor::BASE_Z,
        // The held column takes a worker a chunk until it lands: 19 at most, and 8 more.
        workers: 27,
        pace: None,
        top_span: 0.0,
    }
}

/// The camera at the centre of voxel `eye`, looking at voxel `at`.
fn camera_at(eye: VoxelCoord, at: [i32; 3]) -> Camera {
    let to = [0, 1, 2].map(|k| (at[k] - eye.0[k]) as f32);
    Camera {
        position: eye.0.map(|v| v as f32 + 0.5).into(),
        yaw: to[1].atan2(to[0]),
        pitch: to[2].atan2(to[0].hypot(to[1])),
        vfov: 70f32.to_radians(),
    }
}

/// [`start`] on [`hills`] under [`SUN`].
fn rig(coarsest: bool) -> Option<Rig> {
    start(hills(false), coarsest)
}

/// The sun's elevations [`shadowing_sun`] tries, degrees, highest first.
const SHADOW_ELEVATIONS: [f64; 5] = [12.0, 9.0, 6.0, 4.0, 3.0];

/// A sun under which the hills shadow every corner and the centre of the held column's
/// ground, 4 voxels inside its box: at the highest of [`SHADOW_ELEVATIONS`] that has one, the
/// first azimuth, in steps of 5 degrees from +x, at which a march over the heights (2 voxels a step, to 4096) from
/// each of those points finds the ground over the sun's line by 8 voxels or more.
fn shadowing_sun(hills: &flythrough::outdoor::OutdoorSource, held: [i32; 2]) -> [f32; 3] {
    let lo = held.map(|c| c * 64 + 4);
    let hi = held.map(|c| c * 64 + 59);
    let points = [
        [lo[0], lo[1]],
        [hi[0], lo[1]],
        [lo[0], hi[1]],
        [hi[0], hi[1]],
        [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2],
    ];
    for (deg, step) in SHADOW_ELEVATIONS
        .iter()
        .flat_map(|&d| (0..72).map(move |s| (d, s)))
    {
        let e = deg.to_radians();
        let a = f64::from(step * 5).to_radians();
        let (dx, dy) = (a.cos(), a.sin());
        let shadowed = points.iter().all(|p| {
            let z0 = f64::from(hills.height(p[0], p[1])) + 1.0;
            (1..2048).any(|i| {
                let t = f64::from(i) * 2.0;
                let x = (f64::from(p[0]) + dx * t).round() as i32;
                let y = (f64::from(p[1]) + dy * t).round() as i32;
                f64::from(hills.height(x, y)) >= z0 + t * e.tan() + 8.0
            })
        });
        if shadowed {
            println!(
                "hills: the shadowing sun's elevation {deg} and azimuth {} degrees",
                step * 5
            );
            return [(e.cos() * dx) as f32, (e.cos() * dy) as f32, e.sin() as f32];
        }
    }
    panic!("rig fault: no sun of {SHADOW_ELEVATIONS:?} degrees shadows the held column");
}

/// The rig's frame: the lamp off, manual exposure 1, the sun `sun` over a sky whose zero
/// altitude is `ground_z`, the store's counters on.
fn lit_frame(device: &wgpu::Device, queue: &wgpu::Queue, sun: [f32; 3], ground_z: i32) -> Frame {
    let mut frame = Frame::new(device, queue, WIDTH, HEIGHT);
    frame.set_lod(svet_render::settings::LodSettings {
        r_full: R_FULL,
        forced_level: None,
    });
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(1.0),
        ..flythrough::default_lighting()
    });
    frame.set_sky(Some(Sky {
        altitude_zero_z: ground_z as f32,
        ..Sky::new(Body::sun(sun), Body::moon([0.0, 0.0, -1.0]))
    }));
    frame.set_dt(1.0 / 60.0);
    // The source words are written with the store's counters on.
    frame.light_mut().set_count_store(true);
    frame
}

/// The rig over `scene` at the fly-through's start: the near chunks resident and mirrored,
/// the far field placed, the coarsest level in view mirrored and the sun term drained
/// (`Run::place_far`); every other chunk still to arrive. With `coarsest`, levels 1 and 2 are
/// held out of the mirror over the held column ([`Rig::hold_level`]). `None` with no adapter.
fn start(scene: Scene, coarsest: bool) -> Option<Rig> {
    let Scene {
        source,
        held,
        split,
        eye,
        camera,
        sun,
        ground_z,
        workers,
        pace,
        top_span,
    } = scene;
    let residency = Residency {
        r_full: R_FULL,
        r_lod: R_FULL,
        hysteresis: 1,
        clip: Some(ClipResidency {
            levels: LEVELS,
            r_clip: R_CLIP,
            ..ClipResidency::default()
        }),
    };
    let budget = 1u64 << 30;
    let (device, queue) = support::software_device(budget)?;
    let source = Arc::new(Gated {
        inner: source,
        held,
        split,
        open: Mutex::new([false; 2]),
        permits: Mutex::new(pace.map(|_| 0)),
        wake: Condvar::new(),
    });
    let (_, res) = World::new(&flythrough::outdoor_materials()).into_writer();
    let world = Arc::clone(res.world());
    let streamer = Streamer::new(
        source.clone(),
        StreamConfig {
            residency,
            workers,
            persist: svet_world::persist::PersistConfig::default(),
        },
    );
    let gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: budget,
            record_chunks: Some(flythrough::stream_record_chunks(residency)),
            clip_window: R_CLIP + 1,
            clip_records: 4096 * u32::from(LEVELS),
            clip_quads: 8 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Follow {
                side: 2 * (R_FULL + 1) + 1,
            })
        },
    );
    let frame = lit_frame(&device, &queue, sun, ground_z);
    let ty = (camera.vfov / 2.0).tan();
    let half = (ty * WIDTH as f32 / HEIGHT as f32).hypot(ty).atan();
    let q14 = |v: f32| (v * 16384.0).round() as i32;
    let len = sun.iter().map(|v| v * v).sum::<f32>().sqrt();
    let view = svet_runtime::streaming::key_light_sweep(
        StreamView::new(camera.basis().0.to_array().map(q14), q14(half.cos())),
        Some(sun.map(|v| v / len)),
        top_span,
        SWITCH[3],
    );
    let mut rig = Rig {
        _open: OpenAtEnd(source.clone()),
        device,
        queue,
        gpu,
        frame,
        world,
        res,
        streamer,
        source,
        camera,
        eye,
        view,
        sun,
        held,
        pace,
        far: false,
        wait: false,
        holding: coarsest,
        far_pending: 0,
        frames: 0,
    };
    // The near residency, then the far field placed and its ground: the start's stages.
    let near = svet_runtime::startup::near_chunks(eye.chunk());
    assert!(
        near.iter().all(|c| [c.0[0], c.0[1]] != held),
        "the held column is one of the start's near chunks"
    );
    let mut ticks = 0;
    while !near
        .iter()
        .all(|&c| rig.gpu.is_mirrored(c) && !rig.gpu.is_lod(c))
    {
        rig.tick();
        ticks += 1;
        assert!(ticks < 200_000, "the near residency did not end");
    }
    rig.far = true;
    if coarsest {
        rig.gpu.set_far(LEVELS, SWITCH);
        rig.hold_level(1, true);
        rig.hold_level(2, true);
    }
    let mut ground = svet_runtime::startup::far_ground(LEVELS, R_CLIP, eye, &view);
    assert!(!ground.is_empty(), "no far ground in view");
    while !ground.is_empty() {
        rig.tick();
        ticks += 1;
        ground.retain(|&at| !debug::clip_mirrored(&rig.gpu, at));
        assert!(ticks < 400_000, "the far ground did not end: {ground:?}");
    }
    rig.frame.set_far_field(true, SWITCH);
    rig.frame.light_mut().start_bake_queue(
        &rig.gpu,
        svet_render::bake::queue_settings(),
        svet_render::bake::Slice::DEFAULT,
    );
    rig.frame.light_mut().set_bake_coarse(8, 2);
    let run = rig
        .frame
        .drain_sun_terms(&rig.gpu, rig.camera.position.to_array());
    println!(
        "start: eye {:?}, held column {held:?}, {ticks} ticks to the far ground, sun term drained {run:?}, {:?}",
        eye.0,
        debug::far_stats(&rig.gpu)
    );
    Some(rig)
}

/// One frame of the table: the frame from the landing (0 the first frame that shows the
/// column), the held column's pixels' counts by level, key source and sky source word, their
/// key value's least and mean, their direct part's mean, and the sun term's tiles and books.
struct Row {
    f: i64,
    px: Vec<Px>,
    tiles: Tiles,
    books: [usize; 3],
}

impl Row {
    fn line(&self, lit: &[usize]) -> String {
        let count = |keys: Vec<String>| {
            let mut m = std::collections::BTreeMap::<String, usize>::new();
            for k in keys {
                *m.entry(k).or_default() += 1;
            }
            m.iter()
                .map(|(k, n)| format!("{k}x{n}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let of = |f: &dyn Fn(&Px) -> String| count(lit.iter().map(|&i| f(&self.px[i])).collect());
        let keys: Vec<f32> = lit.iter().map(|&i| self.px[i].key.1).collect();
        let n = keys.len().max(1) as f32;
        format!(
            "{:>4} | level {} | sky word {} | key src {} | key min {:.3} mean {:.3} | direct {:.4} | near {} | L1 {} | L2 {} | L3 {} | stale {} never {}",
            self.f,
            of(&|p| p.level.to_string()),
            of(&|p| p.word.to_string()),
            of(&|p| p.key.0.to_string()),
            keys.iter().copied().fold(f32::INFINITY, f32::min),
            keys.iter().sum::<f32>() / n,
            lit.iter().map(|&i| self.px[i].direct).sum::<f32>() / n,
            tile_word(self.tiles[0]),
            tile_word(self.tiles[1]),
            tile_word(self.tiles[2]),
            tile_word(self.tiles[3]),
            self.books[0],
            self.books[1],
        )
    }
}

impl Row {
    /// The pixels `of` grouped by level, key source and key value to a tenth: each group's
    /// count, its direct part's mean, its shading normals' mean cosine on the sun and its
    /// hits' mean height and distance, a line a group.
    fn groups(&self, of: &[usize]) -> String {
        let mut m =
            std::collections::BTreeMap::<(u8, char, i32, u8), (usize, f32, f32, f32, f32)>::new();
        for &i in of {
            let p = self.px[i];
            let g = m
                .entry((p.level, p.key.0, (p.key.1 * 10.0).round() as i32, p.word))
                .or_default();
            g.0 += 1;
            g.1 += p.direct;
            g.2 += p.cos;
            g.3 += p.p[2];
            g.4 += p.p[3];
        }
        m.iter()
            .map(|((level, src, key, word), (n, d, c, z, t))| {
                let n = *n as f32;
                format!(
                    "{:>4} | level {level} | key {src} {:.1} | sky word {word} | {n} pixels | direct {:.1} | normal on the sun {:.3} | hit z {:.1}, {:.1} voxels along its ray",
                    self.f,
                    *key as f32 / 10.0,
                    d / n,
                    c / n,
                    z / n,
                    t / n
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// What [`landed_column`] read: the lowest reading of a lit pixel against its settled value
/// from the landing on, its frame and pixel, and the readings under their settled value less
/// 0.1.
struct Landing {
    worst: f32,
    at: i64,
    px: usize,
    under: usize,
    /// Of the pixels dark when settled (a key value under 0.5): the highest reading over its
    /// pixel's settled value, its frame and pixel, and the readings over it by more than 0.1.
    over: f32,
    over_at: i64,
    over_px: usize,
    above: usize,
}

/// Prints pixel `px`'s rows: the frames before the landing and the table's from it.
fn pixel_table(order: &str, before: &[Row], rows: &[Row], px: usize) {
    println!("table, {order}: pixel {px}, per frame from the landing");
    for r in before
        .iter()
        .chain(rows.iter().filter(|r| r.f < TABLE_FRAMES as i64))
    {
        let p = r.px[px];
        println!(
            "{:>4} | level {} | sky word {} | key {} {:.3} | direct {:.4} | hit ({:.1}, {:.1}, {:.1}) | near {}",
            r.f,
            p.level,
            p.word,
            p.key.0,
            p.key.1,
            p.direct,
            p.p[0],
            p.p[1],
            p.p[2],
            tile_word(r.tiles[0]),
        );
    }
}

/// The reading of pixels `of` farthest from their settled value in direction `sign` (1 over,
/// -1 under) over `rows`: its difference, frame and pixel, and the readings past it by 0.1.
fn farthest(rows: &[Row], of: &[usize], settled: &Row, sign: f32) -> (f32, i64, usize, usize) {
    let (mut far, mut at, mut px) = (f32::NEG_INFINITY, 0, of.first().copied().unwrap_or(0));
    let mut past = 0;
    for r in rows {
        for &i in of {
            let d = sign * (r.px[i].key.1 - settled.px[i].key.1);
            if d > far {
                (far, at, px) = (d, r.f, i);
            }
            past += usize::from(d > 0.1);
        }
    }
    (sign * far, at, px, past)
}

/// The hills ([`rig`]) streamed to rest with one column in view held at the source, the far
/// field whole over it; the column then lands in two parts, its top part (from the chunk of
/// its highest ground up) first with `top_first`, else its lower chunks first. The first part
/// lands and the world comes to rest again, so the sun term's pass has walked the column's
/// tile over that part's tops; the pass is then held (`debug::hold_sun_term`: a fill's busy
/// queue), the rest lands in one frame (frame 0), 90 frames are read, the pass is released
/// and the frames to rest are read. The table of the 8 frames before the landing and the
/// [`TABLE_FRAMES`] from it is printed for the pixels lit when settled, and the lowest
/// pixel's own rows after it.
fn landed_column(top_first: bool, shadowed: bool) -> Option<Landing> {
    let order = match (top_first, shadowed) {
        (true, false) => "the top part first",
        (false, false) => "the lower chunks first",
        (true, true) => "in shadow, the top part first",
        (false, true) => "in shadow, the lower chunks first",
    };
    let mut rig = start(hills(shadowed), false)?;
    // The fill: every chunk but the held column's, the far field whole, the queue idle.
    let held_jobs = rig.held_missing();
    assert!(held_jobs > 0, "the held column holds no full chunk");
    let fill = rig.rest(held_jobs, "the fill");
    assert_eq!(
        rig.held_missing(),
        held_jobs,
        "the held column landed early"
    );
    // The first part, to rest: the pass walks the tile over its tops.
    let left = rig.held_left(Some(!top_first));
    assert!(
        left > 0 && left < held_jobs,
        "rig fault: {left} of {held_jobs} held chunks in the second part"
    );
    rig.source.open_part(top_first);
    let first = rig.rest(left, "the first part");
    assert_eq!(rig.held_missing(), left, "the second part landed early");
    println!(
        "{order}: the fill at rest after {fill} frames, {held_jobs} chunks held; the first part at rest after {first} more, {left} chunks left; tiles {}",
        rig.tiles().map(tile_word).join(", ")
    );
    let row = |rig: &Rig, f: i64| Row {
        f,
        px: rig.read(),
        tiles: rig.tiles(),
        books: debug::sun_term_books(&rig.gpu),
    };
    let mut before = Vec::new();
    for f in -8..0 {
        rig.step();
        before.push(row(&rig, f));
    }
    // The landing: the pass held, the gate opened, each frame waits for the stream's idle.
    debug::hold_sun_term(&rig.gpu, true);
    rig.source.open();
    rig.wait = true;
    rig.step();
    assert_eq!(
        rig.held_missing(),
        0,
        "the held column did not land in one frame"
    );
    let mut rows = vec![row(&rig, 0)];
    let set: Vec<usize> = (0..rows[0].px.len())
        .filter(|&i| rig.in_held(rows[0].px[i].p, 4.0))
        .collect();
    assert!(
        set.len() >= 100,
        "rig fault: {} pixels on the column",
        set.len()
    );
    // 90 frames under the held pass, then to rest again, the table's frames at least.
    let mut rest_at = None;
    for f in 1..MAX_FRAMES as i64 {
        if f == HELD_FRAMES {
            debug::hold_sun_term(&rig.gpu, false);
        }
        let st = rig.step();
        rows.push(row(&rig, f));
        if rest_at.is_none() && f >= HELD_FRAMES && rig.at_rest(&st, 0) {
            rest_at = Some(f);
        }
        if rest_at.is_some_and(|r| f >= r + REST_FRAMES as i64 && f >= TABLE_FRAMES as i64) {
            break;
        }
    }
    let rest_at = rest_at.expect("the world came to rest after the landing");
    let settled = rows.last().expect("a settled row");
    let lit: Vec<usize> = set
        .iter()
        .copied()
        .filter(|&i| rig.in_held(settled.px[i].p, 0.0) && settled.px[i].key.1 >= 0.5)
        .collect();
    println!(
        "{order}: {} pixels on the column, {} lit when settled (frame {}, at rest from {rest_at})",
        set.len(),
        lit.len(),
        settled.f
    );
    let dark: Vec<usize> = set
        .iter()
        .copied()
        .filter(|&i| rig.in_held(settled.px[i].p, 0.0) && settled.px[i].key.1 < 0.5)
        .collect();
    println!("{order}: {} dark when settled", dark.len());
    if shadowed {
        assert!(dark.len() >= 100, "rig fault: {} dark pixels", dark.len());
    } else {
        assert!(lit.len() >= 100, "rig fault: {} lit pixels", lit.len());
    }
    println!("table, {order}: the lit pixels, per frame from the landing");
    for r in before
        .iter()
        .chain(rows.iter().filter(|r| r.f < TABLE_FRAMES as i64))
    {
        println!("{}", r.line(&lit));
    }
    println!("settled: {}", settled.line(&lit));
    println!(
        "groups, {order}: the column's pixels the frame before the landing, at it and settled"
    );
    for r in [&before[7], &rows[0], settled] {
        println!("{}", r.groups(&set));
    }
    // The highest reading of a dark pixel against its settled value, from the landing.
    let (over, over_at, over_px, above) = farthest(&rows, &dark, settled, 1.0);
    println!(
        "highest, {order}: pixel {over_px} at frame {over_at}: {over:+.3} against its settled value; {above} readings over it by 0.1"
    );
    if lit.is_empty() {
        return Some(Landing {
            worst: 0.0,
            at: 0,
            px: 0,
            under: 0,
            over,
            over_at,
            over_px,
            above,
        });
    }
    // The lowest reading against its pixel's settled value, over the frames from the landing.
    let (worst, at, px, under) = farthest(&rows, &lit, settled, -1.0);
    println!(
        "lowest, {order}: pixel {px} ({}, {}) at frame {at}: {worst:+.3} against its settled {:.3}",
        px % WIDTH as usize,
        px / WIDTH as usize,
        settled.px[px].key.1
    );
    pixel_table(order, &before, &rows, px);
    Some(Landing {
        worst,
        at,
        px,
        under,
        over,
        over_at,
        over_px,
        above,
    })
}

/// Plan 0145 Phase 1, written as Phase 5's claim: a chunk column that lands on open ground
/// under a high sun keeps its sun. In both orders of [`landed_column`], of the column's
/// pixels (hits at least 4 voxels inside the column's box on the landing's frame) those lit
/// when settled (a key value of at least 0.5 after the world is at rest again and
/// [`REST_FRAMES`] more) read, at every frame from the landing to that one, a key value no
/// lower than their settled value less 0.1.
///
/// Soak: the hills' fill and bake to rest on lavapipe, twice.
#[test]
#[ignore = "soak"]
fn a_landed_column_keeps_its_sun() {
    let mut lost = Vec::new();
    for top_first in [false, true] {
        let Some(l) = landed_column(top_first, false) else {
            return;
        };
        if l.worst < -0.1 {
            lost.push(format!(
                "{}: pixel {} at frame {} reads {:+.3} against its settled value; {} readings under their settled value less 0.1",
                if top_first { "the top part first" } else { "the lower chunks first" },
                l.px,
                l.at,
                l.worst,
                l.under
            ));
        }
    }
    assert!(
        lost.is_empty(),
        "a lit pixel of the landed column lost its sun: {lost:?}"
    );
}

/// Plan 0145 Phase 5's twin of [`a_landed_column_keeps_its_sun`]: the same landing in both
/// orders under [`shadowing_sun`] (the hills shadow the column's ground). Of the column's
/// pixels dark when settled (a key value under 0.5; at least 100), none reads, at any frame
/// from the landing to the settled one, a key value over its settled value plus 0.1.
///
/// Soak: the hills' fill and bake to rest on lavapipe, twice.
#[test]
#[ignore = "soak"]
fn a_landed_column_in_shadow_stays_dark() {
    let mut lit = Vec::new();
    for top_first in [false, true] {
        let Some(l) = landed_column(top_first, true) else {
            return;
        };
        if l.over > 0.1 {
            lit.push(format!(
                "{}: pixel {} at frame {} reads {:+.3} against its settled value; {} readings over it by 0.1",
                if top_first { "the top part first" } else { "the lower chunks first" },
                l.over_px,
                l.over_at,
                l.over,
                l.above
            ));
        }
    }
    assert!(
        lit.is_empty(),
        "a dark pixel of the landed column lit up: {lit:?}"
    );
}

/// Flat ground with one ridge: solid under [`Ridge::GROUND`], and a box on it, every face on
/// a full chunk's edge, so each full chunk is one material and a clip chunk costs no cell walk.
struct Ridge;

impl Ridge {
    /// The ground's top: solid under it.
    const GROUND: i32 = 64;
    /// The box's corners in voxels: 384 voxels over the ground, inside one level-3 clip chunk.
    const BOX: ([i32; 3], [i32; 3]) = ([64, -960, 64], [448, -704, 448]);
    /// The level-3 clip chunk that holds the box.
    const CHUNK: [i32; 3] = [0, -2, 0];

    /// The material of the full chunk whose least voxel is `lo`.
    fn plain(lo: [i32; 3]) -> svet_world::MaterialId {
        let boxed = (0..3).all(|k| lo[k] >= Self::BOX.0[k] && lo[k] < Self::BOX.1[k]);
        if lo[2] < Self::GROUND || boxed {
            flythrough::outdoor::SOIL
        } else {
            svet_world::AIR
        }
    }
}

impl WorldSource for Ridge {
    fn chunk(&self, coord: ChunkCoord, out: &mut svet_world::layout::Chunk) {
        let m = Self::plain(coord.min_voxel().0);
        for slot in 0..svet_world::layout::CHUNK_BRICKS {
            out.set_brick(slot, svet_world::layout::Brick::Uniform(m));
        }
    }

    fn coarse_chunk(
        &self,
        at: ClipCoord,
        _rule: MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> ClipFill {
        for full in at.full_chunks().coords() {
            svet_world::lod::write_uniform(out, at, full, Self::plain(full.min_voxel().0));
        }
        ClipFill::Cells
    }
}

/// The sun of [`ridge`]: 18 degrees up, on -y.
const LOW_SUN: [f32; 3] = [0.0, -0.951, 0.309];
/// [`ridge`]'s clip chunks generated a tick: a caster and the first finer chunk after it land
/// frames apart from a chunk taken 32 jobs later.
const RIDGE_PACE: usize = 32;

/// [`Ridge`] from 40 voxels over the flat ground, the eye looking along +y and down at the
/// ground 150 voxels ahead, the sun low behind it: the box, 704 voxels and more behind the
/// eye and out of the full radius, shadows the ground ahead to y 470. One worker and
/// [`RIDGE_PACE`] coarse calls a tick, so the clip chunks land over the frames in the order
/// they are taken. `top_span` is the sweep's
/// ([`Scene::top_span`]): the box's height, or 0 for no sweep.
fn ridge(top_span: f32) -> Scene {
    let eye = VoxelCoord([256, 0, Ridge::GROUND + 40]);
    Scene {
        source: Box::new(Ridge),
        held: [1 << 20, 1 << 20],
        split: 0,
        eye,
        camera: camera_at(eye, [256, 150, Ridge::GROUND]),
        sun: LOW_SUN,
        ground_z: Ridge::GROUND,
        workers: 1,
        pace: Some(RIDGE_PACE),
        top_span,
    }
}

/// What [`caster_run`] read: the frame the ridge's clip chunk was first mirrored at, the frame
/// a level-1 clip chunk in view was, and per frame the ground pixels' key value, least and
/// largest (from the first frame, 0).
struct CasterRun {
    ridge_at: Option<usize>,
    level1_at: Option<usize>,
    keys: Vec<[f32; 2]>,
    pixels: usize,
}

/// [`ridge`] from the start's first frame until a level-1 clip chunk in view and the ridge's
/// chunk are both mirrored, and [`REST_FRAMES`] more. The ground pixels are the first
/// frame's near hits on the ground top inside the box's shadow, 64 voxels from its edges.
fn caster_run(top_span: f32) -> Option<CasterRun> {
    let mut rig = start(ridge(top_span), false)?;
    let chunk = ClipCoord::new(LEVELS, Ridge::CHUNK);
    let focus = rig.eye.chunk();
    assert!(
        !rig.view.holds_clip(focus, chunk),
        "rig fault: the ridge's clip chunk is in view"
    );
    assert_eq!(
        rig.view.sweeps_clip(focus, chunk),
        top_span > 0.0,
        "rig fault: the ridge's clip chunk and the sweep"
    );
    let level1 = svet_runtime::startup::far_ground(1, R_CLIP, rig.eye, &rig.view);
    assert!(!level1.is_empty(), "rig fault: no level-1 chunk in view");
    let mut run = CasterRun {
        ridge_at: None,
        level1_at: None,
        keys: Vec::new(),
        pixels: 0,
    };
    let mut set = Vec::new();
    let mut end = MAX_FRAMES;
    for f in 0..MAX_FRAMES {
        if f > end {
            break;
        }
        rig.step();
        if run.ridge_at.is_none() && debug::clip_mirrored(&rig.gpu, chunk) {
            run.ridge_at = Some(f);
        }
        if run.level1_at.is_none() && level1.iter().any(|&at| debug::clip_mirrored(&rig.gpu, at)) {
            run.level1_at = Some(f);
        }
        if end == MAX_FRAMES && run.ridge_at.is_some() && run.level1_at.is_some() {
            end = f + REST_FRAMES;
        }
        let px = rig.read();
        if f == 0 {
            set = (0..px.len())
                .filter(|&i| {
                    let p = px[i].p;
                    px[i].level == 0
                        && p[3] < 1.0e30
                        && (p[2] - Ridge::GROUND as f32).abs() < 0.5
                        && (128.0..384.0).contains(&p[0])
                        && (16.0..280.0).contains(&p[1])
                })
                .collect();
            run.pixels = set.len();
        }
        let keys = set.iter().map(|&i| px[i].key.1);
        run.keys.push([
            keys.clone().fold(f32::INFINITY, f32::min),
            keys.fold(0.0, f32::max),
        ]);
    }
    println!(
        "caster run, top span {top_span}: the ridge's chunk mirrored at frame {:?}, a level-1 chunk in view at {:?}, {} ground pixels, {} frames, {:?}",
        run.ridge_at,
        run.level1_at,
        run.pixels,
        run.keys.len(),
        debug::far_stats(&rig.gpu).map(|f| (f.cells, f.pending)),
    );
    for (f, k) in run.keys.iter().enumerate() {
        println!("{f:>4} | key least {:.3} largest {:.3}", k[0], k[1]);
    }
    Some(run)
}

/// Plan 0145 Phase 3 (ADR-0119): a caster out of view lands before the finer levels. On
/// [`ridge`] with the view swept toward the sun by the box's height, the ridge's level-3
/// clip chunk is mirrored at a frame no later than the first level-1 clip chunk in view, and
/// the ground pixels in its shadow (at least 100) read a key value of 0.1 or less at every
/// frame from that one on. The control, with no sweep: the ridge's chunk comes after the
/// first level-1 chunk in view, and the ground pixels read lit (a key value of 0.9 or more)
/// at that frame. The ridge's chunk may land in the start's far ground stage, before the
/// first frame (0).
///
/// Soak: two streamed fills on lavapipe.
#[test]
#[ignore = "soak"]
fn a_caster_out_of_view_lands_before_the_finer_levels() {
    let Some(run) = caster_run((Ridge::BOX.1[2] - Ridge::BOX.0[2]) as f32) else {
        return;
    };
    assert!(run.pixels >= 100, "rig fault: {} ground pixels", run.pixels);
    let ridge_at = run.ridge_at.expect("the ridge's clip chunk was mirrored");
    let level1_at = run.level1_at.expect("a level-1 chunk in view was mirrored");
    assert!(
        ridge_at <= level1_at,
        "the ridge's chunk was mirrored at frame {ridge_at}, a level-1 chunk in view at {level1_at}"
    );
    let lit: Vec<usize> = (ridge_at..run.keys.len())
        .filter(|&f| run.keys[f][1] > 0.1)
        .collect();
    assert!(
        lit.is_empty(),
        "the shadowed ground reads over 0.1 at frames {lit:?}, the ridge mirrored at {ridge_at}"
    );
    let control = caster_run(0.0).expect("the adapter again");
    let (r, l) = (control.ridge_at, control.level1_at.expect("level 1"));
    assert!(
        r.is_none_or(|r| r > l),
        "the control: with no sweep the ridge's chunk was mirrored at {r:?}, level 1 at {l}"
    );
    let at = control.keys.get(ridge_at).copied();
    assert!(
        at.is_some_and(|k| k[0] >= 0.9),
        "the control: with no sweep the ground reads {at:?} at frame {ridge_at}"
    );
}

/// The hills' fill to rest with the held column held: [`Rig::rest`] on [`rig`].
fn hills_at_rest() -> Option<Rig> {
    let mut rig = rig(false)?;
    let held = rig.held_missing();
    let frames = rig.rest(held, "the fill");
    println!("fill: at rest after {frames} frames, {held} chunks held");
    Some(rig)
}

/// A hash of the last frame's key slot (the visibility pair's g, its bits) over every pixel
/// of the lighting grid, the pixels hashed, and their distinct values.
fn key_hash(rig: &Rig) -> (u64, usize, usize) {
    use std::hash::{Hash, Hasher};
    let pair = debug::read_rgba16f(&rig.device, &rig.queue, debug::visibility_pair(&rig.frame));
    let mut h = std::hash::DefaultHasher::new();
    let mut seen = std::collections::BTreeSet::new();
    for p in &pair {
        p[1].to_bits().hash(&mut h);
        seen.insert(p[1].to_bits());
    }
    (h.finish(), pair.len(), seen.len())
}

/// Plan 0145 Phase 3 (ADR-0119's Outcome): at rest no level tile carries the absent mark, so
/// the horizon walk reads the levels as it did before the fall-through. The hills filled to
/// rest (every clip chunk of every level's ball mirrored): the marks' reading is empty for
/// levels 1 to 3. The key slot's hash at rest is printed, the log's comparison with the
/// commit before the fall-through.
///
/// Soak: the hills' fill and bake to rest on lavapipe.
#[test]
#[ignore = "soak"]
fn the_filled_levels_carry_no_absent_mark() {
    let Some(rig) = hills_at_rest() else {
        return;
    };
    let (hash, n, distinct) = key_hash(&rig);
    println!("key slot at rest: {hash:#018x} over {n} pixels, {distinct} distinct values");
    let marked = debug::far_marked_tiles(&rig.gpu);
    assert!(
        marked.iter().all(Vec::is_empty),
        "level tiles marked at rest: {:?}",
        marked.map(|m| m.len())
    );
}

/// Flat ground under [`Plateau::GROUND`], a column at x `0..128`, y `512..640` rising to
/// [`Plateau::TOP`] across the clip-chunk boundary [`Plateau::SPLIT`] (`z` 512, a boundary of
/// levels 1, 2 and 3 alike), and a caster wall of the same height in the next level-3 column
/// toward `+x`: under [`PLATEAU_SUN`] the column's lower part at `SPLIT` is shadowed by the
/// wall, while its settled top at `TOP` stands clear in the sun.
struct Plateau;

impl Plateau {
    const GROUND: i32 = 64;
    const SPLIT: i32 = 512;
    const TOP: i32 = 960;

    fn plain(lo: [i32; 3]) -> svet_world::MaterialId {
        let column = (0..128).contains(&lo[0]) && (512..640).contains(&lo[1]) && lo[2] < Self::TOP;
        let wall = (512..640).contains(&lo[0]) && (0..1024).contains(&lo[1]) && lo[2] < Self::TOP;
        if lo[2] < Self::GROUND || column || wall {
            flythrough::outdoor::SOIL
        } else {
            svet_world::AIR
        }
    }
}

impl WorldSource for Plateau {
    fn chunk(&self, coord: ChunkCoord, out: &mut svet_world::layout::Chunk) {
        let m = Self::plain(coord.min_voxel().0);
        for slot in 0..svet_world::layout::CHUNK_BRICKS {
            out.set_brick(slot, svet_world::layout::Brick::Uniform(m));
        }
    }

    fn coarse_chunk(
        &self,
        at: ClipCoord,
        _rule: MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> ClipFill {
        let coords = at.full_chunks().coords();
        let m0 = Self::plain(coords[0].min_voxel().0);
        if coords.iter().all(|c| Self::plain(c.min_voxel().0) == m0) {
            return ClipFill::Uniform(m0);
        }
        for full in coords {
            svet_world::lod::write_uniform(out, at, full, Self::plain(full.min_voxel().0));
        }
        ClipFill::Cells
    }
}

/// 35 degrees up toward `+x`: shadows `z` 512 behind [`Plateau`]'s wall at `x` 512 (`512 + 512
/// tan 35° = 870 < 960`), and lights `z` 960 (`sin 35° = 0.574`).
const PLATEAU_SUN: [f32; 3] = [0.819_152, 0.0, 0.573_576];
const PLATEAU_SWITCH: [f32; 4] = [416.0, 704.0, 1000.0, 1200.0];

/// [`Plateau`]'s clip chunks over the column `(0..128, 512..640)` in levels `1..=max_level`
/// whose chunk `z` is in the top part (`>= SPLIT`, `top`) or the lower part (`!top`).
fn plateau_part(max_level: u8, top: bool) -> Vec<ClipCoord> {
    let mut out = Vec::new();
    for k in 1..=max_level {
        let split = Plateau::SPLIT >> (6 + k);
        let hi = (1024 >> (6 + k)).max(split + 1);
        let zs = if top { split..hi } else { 0..split };
        for z in zs {
            out.push(ClipCoord::new(k, [0, 512 >> (6 + k), z]));
        }
    }
    out
}

/// Runs one landing on [`Plateau`] over `world`: the clip chunks of `1..=max_level` in one part
/// land first and their sun tiles drain; then `debug::hold_sun_term` holds the pass, the other
/// part's clip chunks are released (`debug::hold_clip`), one frame is read, and the drained
/// settled frame is compared against it.
fn landed_level_column(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    world: &World,
    max_level: u8,
    top_first: bool,
) -> (f32, usize) {
    let eye = VoxelCoord([64, 0, 1120]);
    let camera = camera_at(eye, [64, 576, Plateau::TOP]);
    let mut gpu = GpuWorld::with_config(
        device,
        queue,
        GpuWorldConfig {
            budget_bytes: 256 << 20,
            clip_window: 5,
            clip_records: 4096,
            clip_quads: 1 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    frame.reset_history();
    gpu.set_focus(eye);
    gpu.set_far(LEVELS, PLATEAU_SWITCH);
    let second = plateau_part(max_level, !top_first);
    for &at in &second {
        debug::hold_clip(&mut gpu, at, true);
    }
    svet_render::test_support::sync_now(&mut gpu, world).expect("the first part fits");
    frame.drain_sun_terms(&gpu, camera.position.to_array());
    debug::hold_sun_term(&gpu, true);
    for &at in &second {
        debug::hold_clip(&mut gpu, at, false);
    }
    svet_render::test_support::sync_now(&mut gpu, world).expect("the second part fits");
    if !top_first {
        for k in 1..=max_level {
            assert_eq!(
                debug::sun_term_state(&gpu, k, [64, 576]).0,
                SunTileState::NeverComputed,
                "level {k} tile after its tops rose"
            );
        }
    }
    frame.render_once(&gpu, &camera, &LightSettings::default());
    if !top_first {
        assert!(debug::hit_walks(frame), "FAR_WALK on while never computed");
    }
    let held_hits = debug::read_rgba32f(device, queue, debug::light_hit_positions(frame));
    let held_info = debug::read_rgba16u(device, queue, debug::hit_records(frame));
    let held_pair = debug::read_rgba16f(device, queue, debug::visibility_pair(frame));
    debug::hold_sun_term(&gpu, false);
    frame.drain_sun_terms(&gpu, camera.position.to_array());
    frame.render_once(&gpu, &camera, &LightSettings::default());
    let settled_pair = debug::read_rgba16f(device, queue, debug::visibility_pair(frame));
    let mut worst = 0.0f32;
    let mut lit = 0usize;
    for i in 0..held_hits.len() {
        let p = held_hits[i];
        let level = ((held_info[i][3] >> 7) & 3) as u8;
        // Inset past the 16-voxel level-3 rim cell (whose settled store bevels toward +x).
        let on_top = level == 1
            && (20.0..108.0).contains(&p[0])
            && (532.0..620.0).contains(&p[1])
            && (p[2] - Plateau::TOP as f32).abs() < 1.0;
        let settled = key_slot(settled_pair[i][1]).1;
        if on_top && settled >= 0.5 {
            lit += 1;
            worst = worst.min(key_slot(held_pair[i][1]).1 - settled);
        }
    }
    println!(
        "plateau max_level {max_level} top_first {top_first}: {lit} lit level-1 pixels, worst {worst:+.3}"
    );
    (worst, lit)
}

/// Plan 0145 Phase 5's level twin of [`a_landed_column_keeps_its_sun`]: a clip-chunk column in
/// the level-1 ring lands in two parts with the sun term's pass held over the second, both when
/// level 1 alone is held (`lit_read` falls through to level 2) and when levels 1 to 3 all rise
/// together (`level_store` and level 3's store mips are cleared, and `FAR_WALK` walks the live
/// tops). In both orders no lit pixel reads under its settled value less 0.1.
///
/// Soak: four sun-term drains on lavapipe (69.6 s).
#[test]
#[ignore = "soak"]
fn a_landed_level_column_keeps_its_sun() {
    use svet_world::ChunkExtent;
    let Some((device, queue)) = support::software_device(256 << 20) else {
        return;
    };
    let world = World::generate(
        ChunkExtent::new([0, -1, 16], [2, 2, 19]),
        &Plateau,
        &flythrough::outdoor_materials(),
    );
    for (k, lo, hi) in [
        (1, [-2, -2, -1], [8, 10, 8]),
        (2, [-2, -2, -1], [5, 6, 4]),
        (3, [-3, -3, -1], [4, 4, 5]),
    ] {
        world.generate_clip(k, ChunkExtent::new(lo, hi), MipRule::Half, &Plateau, 4);
    }
    let mut frame = lit_frame(&device, &queue, PLATEAU_SUN, Plateau::GROUND);
    frame.set_far_field(true, PLATEAU_SWITCH);
    for max_level in [1, 3] {
        for top_first in [false, true] {
            let (worst, lit) =
                landed_level_column(&device, &queue, &mut frame, &world, max_level, top_first);
            assert!(
                lit >= 40,
                "rig fault: {lit} lit level-1 pixels (max_level {max_level}, top_first {top_first})"
            );
            assert!(
                worst >= -0.1,
                "max_level {max_level}, top_first {top_first}: a level-1 pixel read {worst:+.3} against settled"
            );
        }
    }
}

/// Plan 0145 Phase 1's reading, run by hand:
/// `--run-ignored only -E 'test(=reading::the_levels_standing_in_over_an_absent_column)'`.
mod reading {
    use super::*;

    /// The held column's pixels while each level stands in for its absent full chunks, and
    /// as each finer one lands over it: level 3 alone (levels 1 and 2 held out of the mirror
    /// over the column), level 2 released, level 1 released, then the column's own chunks.
    /// Per stage the frame before it, [`REST_FRAMES`] frames from it as the table's lines,
    /// and the pixels' groups at its first frame and its last. The pixels are those whose
    /// hit lies at least 4 voxels inside the column's box once the column has landed.
    #[test]
    #[ignore]
    fn the_levels_standing_in_over_an_absent_column() {
        let Some(mut rig) = rig(true) else {
            return;
        };
        let held_jobs = rig.held_missing();
        let fill = rig.rest(held_jobs, "the fill");
        println!("fill: at rest after {fill} frames, {held_jobs} chunks held");
        let row = |rig: &Rig, f: i64| Row {
            f,
            px: rig.read(),
            tiles: rig.tiles(),
            books: debug::sun_term_books(&rig.gpu),
        };
        let stages = [
            "level 3 alone",
            "level 2 lands",
            "level 1 lands",
            "the column lands",
        ];
        let mut read = Vec::new();
        for stage in stages {
            let before = row(&rig, -1);
            match stage {
                "level 2 lands" => rig.hold_level(2, false),
                "level 1 lands" => rig.hold_level(1, false),
                "the column lands" => {
                    rig.source.open();
                    rig.wait = true;
                }
                _ => {}
            }
            let mut rows = vec![before];
            for f in 0..REST_FRAMES as i64 {
                rig.step();
                rows.push(row(&rig, f));
            }
            let far = debug::far_stats(&rig.gpu).map(|f| (f.cells, f.pending));
            read.push((stage, rows, far));
        }
        let last = read[3].1.last().expect("the landed column's rows");
        let set: Vec<usize> = (0..last.px.len())
            .filter(|&i| rig.in_held(last.px[i].p, 4.0))
            .collect();
        println!("pixels: {} on the landed column", set.len());
        for (stage, rows, far) in &read {
            println!("stage: {stage}: the far field's cells and pending {far:?}");
            for r in rows {
                println!("{}", r.line(&set));
            }
            println!("groups: {stage}, its first frame and its last");
            println!("{}", rows[1].groups(&set));
            println!("{}", rows[REST_FRAMES].groups(&set));
        }
    }
}
