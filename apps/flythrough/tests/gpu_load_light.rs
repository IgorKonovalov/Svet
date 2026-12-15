//! The key light over a chunk column that lands while the world loads (Plan 0145): the
//! outdoor hills with no trees streamed in process around a still eye, the far field's three
//! levels filling behind the first frame as the fly-through's start fills them, and one full
//! chunk column in view held back at the source until everything else is resident, mirrored
//! and at rest. The column then lands, and every frame reads its pixels' key slot (the
//! visibility pair's g), the sky term's source word and the sun term's tile states.
//!
//! The steps are a frame's, in the fly-through's order: the stream updated and taken, the
//! mirror synced with no byte budget, the live queue stepped, the frame rendered. Before the
//! landing the stream is polled and the rig waits on state (the source holds workers, so a
//! wait for an idle stream would not return); from the landing on each frame waits for the
//! stream's idle, so the held column lands whole in one frame.

mod support;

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
/// Frames of the table after the landing.
const TABLE_FRAMES: usize = 120;
/// Frames a wait on state gives up after.
const MAX_FRAMES: usize = 6000;
/// Frames rendered at rest before a read counts as settled: twice the landing's fade.
const REST_FRAMES: usize = 32;

/// The hills, the full chunks of one chunk column held until [`Gated::open`].
struct Gated {
    inner: flythrough::outdoor::OutdoorSource,
    held: [i32; 2],
    open: Mutex<bool>,
    wake: Condvar,
}

impl Gated {
    fn open(&self) {
        *self.open.lock().expect("the gate's lock") = true;
        self.wake.notify_all();
    }
}

/// Opens the gate when dropped: declared after the streamer, it goes first, so the workers
/// held in the column end before the streamer joins them, on a failed assertion too.
struct OpenAtEnd(Arc<Gated>);

impl Drop for OpenAtEnd {
    fn drop(&mut self) {
        self.0.open();
    }
}

impl WorldSource for Gated {
    fn chunk(&self, coord: ChunkCoord, out: &mut svet_world::layout::Chunk) {
        if [coord.0[0], coord.0[1]] == self.held {
            let mut open = self.open.lock().expect("the gate's lock");
            while !*open {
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
    /// The held column's chunk x and y.
    held: [i32; 2],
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
        let len = SUN.iter().map(|v| v * v).sum::<f32>().sqrt();
        (0..hits.len())
            .map(|i| Px {
                p: hits[i],
                level: ((info[i][3] >> 7) & 3) as u8,
                cos: svet_render::test_support::octa16_normal(info[i][0], info[i][1])
                    .iter()
                    .zip(SUN)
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
        let e = self.eye.chunk().0;
        (-R_FULL..=R_FULL)
            .map(|dz| ChunkCoord([self.held[0], self.held[1], e[2] + dz]))
            .filter(|c| {
                let d2: i32 = (0..3).map(|k| (c.0[k] - e[k]).pow(2)).sum();
                d2 <= R_FULL * R_FULL && !(self.gpu.is_mirrored(*c) && !self.gpu.is_lod(*c))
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

/// The rig at the fly-through's start: the near chunks resident and mirrored, the far field
/// placed, the coarsest level in view mirrored and the sun term drained
/// (`Run::place_far`); every other chunk still to arrive. With `coarsest`, levels 1 and 2 are
/// held out of the mirror over the held column ([`Rig::hold_level`]). `None` with no adapter.
fn rig(coarsest: bool) -> Option<Rig> {
    let hills = flythrough::outdoor::OutdoorSource::new(1);
    let [fx, fy] = flythrough::outdoor::FOREST;
    let held = [fx.div_euclid(64), fy.div_euclid(64) + HELD_AHEAD];
    // The eye looks at the ground at the held column's centre, from the lowest lift whose
    // line to it clears the hills between by 8 voxels.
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
    let to = [
        (aim[0] - eye.0[0]) as f32,
        (aim[1] - eye.0[1]) as f32,
        (hills.height(aim[0], aim[1]) - eye.0[2]) as f32,
    ];
    let camera = Camera {
        position: eye.0.map(|v| v as f32 + 0.5).into(),
        yaw: to[1].atan2(to[0]),
        pitch: to[2].atan2(to[0].hypot(to[1])),
        vfov: 70f32.to_radians(),
    };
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
        inner: hills,
        held,
        open: Mutex::new(false),
        wake: Condvar::new(),
    });
    let (_, res) = World::new(&flythrough::outdoor_materials()).into_writer();
    let world = Arc::clone(res.world());
    // The held column takes a worker a chunk until it lands: 19 at most, and 8 more.
    let streamer = Streamer::new(
        source.clone(),
        StreamConfig {
            residency,
            workers: 27,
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
    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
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
        altitude_zero_z: flythrough::outdoor::BASE_Z as f32,
        ..Sky::new(Body::sun(SUN), Body::moon([0.0, 0.0, -1.0]))
    }));
    frame.set_dt(1.0 / 60.0);
    // The source words are written with the store's counters on.
    frame.light_mut().set_count_store(true);
    let ty = (camera.vfov / 2.0).tan();
    let half = (ty * WIDTH as f32 / HEIGHT as f32).hypot(ty).atan();
    let q14 = |v: f32| (v * 16384.0).round() as i32;
    let view = StreamView::new(camera.basis().0.to_array().map(q14), q14(half.cos()));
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
        held,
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
        "start: eye {:?} (lift {lift}), held column {held:?}, {ticks} ticks to the far ground, sun term drained {run:?}, {:?}",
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

/// Plan 0145 Phase 1, written as Phase 5's claim: a chunk column that lands on open ground
/// under a high sun keeps its sun. The hills ([`rig`]) are streamed to rest with one column
/// in view held at the source, the far field whole over it; the column then lands in one
/// frame. Of its pixels (hits at least 4 voxels inside the column's box on the landing's
/// frame) those lit when settled (a key value of at least 0.5 after the world is at rest
/// again and [`REST_FRAMES`] more) read, at every frame from the landing to that one, a key
/// value no lower than their settled value less 0.1. The table of the 8 frames before the
/// landing and the [`TABLE_FRAMES`] after it is printed for the lit pixels, and the
/// lowest pixel's own rows after it.
///
/// Soak: the hills' fill and bake to rest on lavapipe.
#[test]
#[ignore = "soak"]
fn a_landed_column_keeps_its_sun() {
    let Some(mut rig) = rig(false) else {
        return;
    };
    // The fill: every chunk but the held column's, the far field whole, the queue idle.
    let held_jobs = rig.held_missing();
    assert!(held_jobs > 0, "the held column holds no full chunk");
    let fill = rig.rest(held_jobs, "the fill");
    assert_eq!(
        rig.held_missing(),
        held_jobs,
        "the held column landed early"
    );
    println!(
        "fill: at rest after {fill} frames, {held_jobs} chunks held, {:?}, {:?}",
        rig.streamer.stats(),
        debug::far_stats(&rig.gpu)
    );
    let mut rows = Vec::new();
    let row = |rig: &Rig, f: i64| Row {
        f,
        px: rig.read(),
        tiles: rig.tiles(),
        books: debug::sun_term_books(&rig.gpu),
    };
    for f in -8..0 {
        rig.step();
        rows.push(row(&rig, f));
    }
    // The landing: the gate opened, each frame waits for the stream's idle.
    rig.source.open();
    rig.wait = true;
    rig.step();
    assert_eq!(
        rig.held_missing(),
        0,
        "the held column did not land in one frame"
    );
    rows.push(row(&rig, 0));
    let set: Vec<usize> = (0..rows[8].px.len())
        .filter(|&i| rig.in_held(rows[8].px[i].p, 4.0))
        .collect();
    let centre = rows[8].px[(HEIGHT / 2 * WIDTH + WIDTH / 2) as usize];
    assert!(
        set.len() >= 100,
        "rig fault: {} pixels on the column; the centre pixel hits {:?} at level {}",
        set.len(),
        centre.p,
        centre.level
    );
    // To rest again, the table's frames at least.
    let mut rest_at = None;
    for f in 1..MAX_FRAMES as i64 {
        let st = rig.step();
        rows.push(row(&rig, f));
        if rest_at.is_none() && rig.at_rest(&st, 0) {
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
        "landing: {} pixels on the column, {} lit when settled (frame {}, at rest from {rest_at})",
        set.len(),
        lit.len(),
        settled.f
    );
    assert!(lit.len() >= 100, "rig fault: {} lit pixels", lit.len());
    println!("table: the lit pixels, per frame from the landing");
    for r in rows.iter().filter(|r| r.f < TABLE_FRAMES as i64) {
        println!("{}", r.line(&lit));
    }
    println!("settled: {}", settled.line(&lit));
    println!("groups: the column's pixels the frame before the landing, at it and settled");
    for r in [&rows[7], &rows[8], settled] {
        println!("{}", r.groups(&set));
    }
    // The lowest reading against its pixel's settled value, over the frames from the landing.
    let (mut worst, mut at, mut px) = (f32::INFINITY, 0, lit[0]);
    for r in rows.iter().filter(|r| r.f >= 0) {
        for &i in &lit {
            let d = r.px[i].key.1 - settled.px[i].key.1;
            if d < worst {
                (worst, at, px) = (d, r.f, i);
            }
        }
    }
    println!(
        "lowest: pixel {px} ({}, {}) at frame {at}: {worst:+.3} against its settled {:.3}",
        px % WIDTH as usize,
        px / WIDTH as usize,
        settled.px[px].key.1
    );
    println!("table: pixel {px}, per frame from the landing");
    for r in rows.iter().filter(|r| r.f < TABLE_FRAMES as i64) {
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
    let under: usize = rows
        .iter()
        .filter(|r| r.f >= 0)
        .map(|r| {
            lit.iter()
                .filter(|&&i| r.px[i].key.1 < settled.px[i].key.1 - 0.1)
                .count()
        })
        .sum();
    assert!(
        worst >= -0.1,
        "a lit pixel of the landed column lost its sun: pixel {px} at frame {at} reads {worst:+.3} against its settled value; {under} readings under their settled value less 0.1"
    );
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
