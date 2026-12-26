//! The record by rule (ADR-0080 rule 1) through the live queue on the software adapter: the
//! zero record of a chunk buried under the column map with no emitter in reach, a chunk with no
//! exposed face, the stream workers' no-face verdict, and the re-listing of a zeroed chunk by a
//! dig to the sky. Beside them the bake's key ray at its end (ADR-0084): a key ray that ends in
//! air under a roof is not lit, one that leaves the window's side above every top is.
//!
//! Every world here is the buried rig's 7 x 7 x 7 chunks at test counts; the rigs are
//! `support::queue`'s.

use flythrough::test_support as support;

use svet_render::test_support::LightSetters;

use flythrough::cave::ROCK;
use svet_world::{ChunkCoord, Mode};

/// A sky over the buried rig whose sun is at elevation `el` degrees (the moon under the
/// horizon).
fn sun_sky(el: f32) -> svet_render::sky::Sky {
    let e = el.to_radians();
    svet_render::sky::Sky::new(
        svet_render::sky::Body::sun([0.3 * e.cos(), -(0.91f32).sqrt() * e.cos(), e.sin()]),
        svet_render::sky::Body::moon([0.0, 0.0, -1.0]),
    )
}

/// A 7 x 7 x 7-chunk world of rock under air from z 320 (a flat surface), with a cave of air
/// over chunks (2..=4, 3, 1) under it, no emitter; the live queue at light radius 2 over a
/// sun at elevation 40, the camera above the surface; `rule` sets the queue's zero rule.
fn buried_rig(rule: bool) -> Option<support::queue::Q> {
    buried_rig_of(buried_world(), rule)
}

/// [`buried_rig`]'s world.
fn buried_world() -> svet_world::WorldWriter {
    use support::queue::{box_op, world_of};
    let (mut writer, _residency) = world_of([7, 7, 7], ROCK).into_writer();
    for (min, max) in [
        ([0, 0, 320], [448, 448, 448]),
        ([140, 200, 80], [300, 250, 120]),
    ] {
        writer
            .apply(&box_op(min, max, Mode::Carve))
            .expect("the box is resident");
    }
    writer
}

/// [`buried_rig`] over `writer`'s world (the buried world, changed before the mirror's first
/// sync).
fn buried_rig_of(writer: svet_world::WorldWriter, rule: bool) -> Option<support::queue::Q> {
    use support::queue::{Setup, rig};
    let mut q = rig(writer, &Setup::at([224.0, 224.0, 400.0]))?;
    q.frame.set_sky(Some(sun_sky(40.0)));
    q.frame
        .light_mut()
        .set_bake_queue(move |q| q.zero_rule = rule);
    Some(q)
}

/// The cave's chunks, under the surface with their reach boxes (top z 255) under every
/// column's top (319).
const CAVE: [[i32; 3]; 3] = [[2, 3, 1], [3, 3, 1], [4, 3, 1]];

/// Plan 0096 Phase 2 bar 1 (ADR-0080): the cave's chunks, buried under the column map with no
/// emitter in reach, take the rule's zero record with no GPU job, and those records equal byte
/// for byte the records the same queue writes with the rule off (each a GPU job at the full
/// count), under a sun (the sky's and the key light's flags set).
#[test]
fn a_buried_chunk_with_no_emitter_in_reach_gets_the_bakes_bytes_without_a_job() {
    let Some(mut ruled) = buried_rig(true) else {
        return;
    };
    ruled.settle();
    let Some(mut baked) = buried_rig(false) else {
        return;
    };
    baked.settle();
    for c in CAVE {
        assert!(ruled.q().zeroed(ChunkCoord(c)), "{c:?} took no zero record");
        assert!(!baked.q().zeroed(ChunkCoord(c)));
        let (a, b) = (ruled.target(c), baked.target(c));
        assert!(a.is_some(), "{c:?} holds no block");
        assert_eq!(a, b, "{c:?}: the rule's record against the GPU's");
    }
    assert!(ruled.q().stats().zeroed >= CAVE.len() as u64);
    assert_eq!(baked.q().stats().zeroed, 0);
}

/// Steps `q` until `done` holds after a step (at most [`support::queue::MAX_STEPS`]), asserting
/// after every step that no cave chunk is in a GPU job (a job's chunk holds its `job_coarse` mark
/// from its listing to its placement, a step later at the earliest; a ruled record is placed in
/// its listing's step).
fn step_with_no_cave_job(
    q: &mut support::queue::Q,
    what: &str,
    mut done: impl FnMut(&support::queue::Q) -> bool,
) {
    for _ in 0..support::queue::MAX_STEPS {
        q.step();
        for c in CAVE {
            let t = q.q().tracks(ChunkCoord(c));
            assert!(!t.contains(&"job_coarse"), "{what}: {c:?} in a job: {t:?}");
        }
        if done(q) {
            return;
        }
    }
    panic!(
        "{what}: not done in {} steps: {:?}",
        support::queue::MAX_STEPS,
        q.q().stats()
    );
}

/// [`step_with_no_cave_job`] for [`AFTER_STEPS`] more steps, to a queue with no job open or
/// pending. (The streamed rigs never empty: the chunks by the window's top and sides, whose
/// reach leaves the window inside the full radius, wait for chunks no streamer brings.)
fn steps_on_with_no_cave_job(q: &mut support::queue::Q, what: &str) {
    let mut n = 0;
    step_with_no_cave_job(q, what, |q| {
        n += 1;
        n >= AFTER_STEPS && q.q().stats().jobs == 0
    });
}

/// The steps a streamed rig runs on after the cave's records, for a job that would follow them.
const AFTER_STEPS: usize = 120;

/// The cave's records in `ruled` against the whole world's GPU bake with the rule off: each
/// zeroed, flagged neither provisional nor partial, and equal byte for byte.
fn assert_cave_ruled_as_baked(ruled: &support::queue::Q, what: &str) {
    let Some(mut baked) = buried_rig(false) else {
        return;
    };
    baked.settle();
    for c in CAVE {
        let t = ruled.q().tracks(ChunkCoord(c));
        assert!(
            t.contains(&"zeroed"),
            "{what}: {c:?} took no zero record: {t:?}"
        );
        for flag in ["provisional", "job_provisional", "partial", "job_partial"] {
            assert!(!t.contains(&flag), "{what}: {c:?} is {flag}: {t:?}");
        }
        let (a, b) = (ruled.target(c), baked.target(c));
        assert!(a.is_some(), "{what}: {c:?} holds no block");
        assert_eq!(a, b, "{what}: {c:?}: the rule's record against the GPU's");
    }
    assert_eq!(ruled.q().stats().zero_relisted, 0, "{what}");
}

/// The chunk over the cave's middle column left out of the world (air, above the cave's reach
/// boxes and under the camera's chunk) in [`the_cave_under_a_column_waiting_to_upload_is_ruled`].
const WAITING: [i32; 3] = [3, 3, 5];

fn not_waiting(c: ChunkCoord) -> bool {
    c.0 != WAITING
}

fn every(_: ChunkCoord) -> bool {
    true
}

/// Plan 0101 Phase 2, done-when (4), the column not final: the buried rig with the rule on as a
/// streamed world whose streamer holds every chunk within 8 of the camera's, [`WAITING`] not yet
/// in the world (so neither mirrored nor pending) at the openings that list the cave, the column
/// wait off and the partial reach (the cave's reach crosses the window's floor, past a full
/// radius of 6). The cave's chunks take the zero record with no GPU job; [`WAITING`] arrives and
/// no job follows; their records equal the whole world's GPU bake with the rule off, and they
/// are neither provisional nor partial. Soak: 25.2 s on lavapipe at load 19 (two settles of the
/// 7 x 7 x 7-chunk rig and 120 steps on), over the gate's 10 s line.
#[test]
#[ignore = "soak"]
fn the_cave_under_a_column_waiting_to_upload_is_ruled() {
    let w = ChunkCoord(WAITING);
    let writer = buried_world();
    let chunk = writer.world().store().remove(w).expect("the rig's chunk");
    let Some(mut q) = buried_rig_of(writer, true) else {
        return;
    };
    q.resident = Some(not_waiting);
    q.lod_radius = Some(8);
    q.full_radius = Some(6);
    q.frame
        .light_mut()
        .set_bake_reach(svet_render::bake::ReachMode::Partial);
    let cave_zeroed = |q: &support::queue::Q| CAVE.iter().all(|&c| q.q().zeroed(ChunkCoord(c)));
    step_with_no_cave_job(&mut q, "waiting", cave_zeroed);
    assert!(
        !q.gpu.is_mirrored(w) && !q.gpu.is_pending(w),
        "the chunk over the cave is still waiting"
    );
    let provisional = q.q().stats().provisional_opened;
    println!(
        "waiting: the cave zeroed, {provisional} jobs opened provisional, {:?}",
        q.q().stats()
    );
    assert!(provisional > 0, "columns not final over the rig's chunks");
    q.world
        .store()
        .insert(w, chunk.read().expect("the chunk's lock").clone());
    q.resident = Some(every);
    step_with_no_cave_job(&mut q, "arrived", |q| q.gpu.is_mirrored(w));
    steps_on_with_no_cave_job(&mut q, "arrived");
    assert_cave_ruled_as_baked(&q, "waiting");
}

/// The full radius [`the_cave_whose_reach_crosses_the_full_radius_is_ruled`] shrinks to, in
/// chunks about the camera's chunk (3, 3, 6): the cave's chunks lie within it (at most 26 in
/// squared distance), chunks of their reach past it (the window's floor's (1, 3, 0) at 40).
const FULL_RADIUS: i32 = 6;

fn within_full_radius(c: ChunkCoord) -> bool {
    let d = [c.0[0] - 3, c.0[1] - 3, c.0[2] - 6];
    d.iter().map(|v| v * v).sum::<i32>() <= FULL_RADIUS * FULL_RADIUS
}

/// Plan 0101 Phase 2, done-when (4), the partial reach: the buried rig with the rule on as a
/// streamed world whose full radius is [`FULL_RADIUS`], every chunk past it LOD-only, under the
/// partial reach mode, so the cave's reach crosses the full radius and is not whole. The cave's
/// chunks take the zero record with no GPU job; their records equal the whole world's GPU bake
/// with the rule off, and they are neither provisional nor partial. Soak: 16.1 s on lavapipe at
/// load 19, over the gate's 10 s line.
#[test]
#[ignore = "soak"]
fn the_cave_whose_reach_crosses_the_full_radius_is_ruled() {
    let writer = buried_world();
    support::make_lod(writer.world(), |c| !within_full_radius(c));
    let Some(mut q) = buried_rig_of(writer, true) else {
        return;
    };
    q.resident = Some(within_full_radius);
    q.full_radius = Some(FULL_RADIUS);
    q.frame
        .light_mut()
        .set_bake_reach(svet_render::bake::ReachMode::Partial);
    let cave_zeroed = |q: &support::queue::Q| CAVE.iter().all(|&c| q.q().zeroed(ChunkCoord(c)));
    step_with_no_cave_job(&mut q, "partial", cave_zeroed);
    steps_on_with_no_cave_job(&mut q, "partial");
    let st = q.q().stats();
    println!("partial: {st:?}");
    assert!(
        st.partial_opened > 0,
        "chunks of the rig bake from partial reaches"
    );
    for c in CAVE {
        assert!(q.gpu.is_mirrored(ChunkCoord(c)) && !q.gpu.is_lod(ChunkCoord(c)));
    }
    assert_cave_ruled_as_baked(&q, "partial");
}

/// Plan 0096 Phase 2 bar 4: a uniform rock chunk inside the rock (5, 5, 2), every neighbour
/// rock, and a uniform air chunk over the surface (3, 3, 6) hold no record: the rock is marked faceless, and the store
/// holds no block of either. (A lavapipe test: the store needs a device.)
#[test]
fn a_chunk_with_no_exposed_face_holds_no_record() {
    let Some(mut q) = buried_rig(true) else {
        return;
    };
    q.settle();
    let (rock, air) = ([5, 5, 2], [3, 3, 6]);
    assert!(q.target(rock).is_none(), "the rock chunk's record");
    assert!(q.target(air).is_none(), "the air chunk's record");
    assert!(
        q.q().tracks(ChunkCoord(rock)).contains(&"faceless"),
        "{:?}",
        q.q().tracks(ChunkCoord(rock))
    );
    assert!(!q.q().zeroed(ChunkCoord(rock)));
}

/// Plan 0096 Phase 2 as amended: the stream workers' no-face verdict. Every chunk of the buried
/// rig's world goes through the workers' hook ([`svet_render::internals::FacePrep`]) before the
/// queue's first step, in slot order, so a chunk's neighbours arrive before and after it. The
/// rock chunk (5, 5, 2), all six neighbours rock, is sealed by the verdicts and never listed
/// (no `faceless` mark, no record); the corner chunk (0, 0, 0), whose three outer neighbours
/// never stream, reads open there and is listed (the listing finds no face: absent is rock);
/// a cave chunk is neither. A carve into the sealed chunk clears its verdict and it takes a
/// record.
#[test]
fn the_workers_seal_a_chunk_with_no_face_and_an_edit_opens_it() {
    use svet_world::stream::ChunkPrep;
    let Some(mut q) = buried_rig(true) else {
        return;
    };
    let prep = svet_render::internals::FacePrep::new(std::sync::Arc::new(
        svet_render::internals::face_classes(&q.world.materials()),
    ));
    let mut results = Vec::new();
    for z in 0..7 {
        for y in 0..7 {
            for x in 0..7 {
                let c = ChunkCoord([x, y, z]);
                let chunk = q.world.store().get(c).expect("resident");
                let chunk = chunk.read().expect("unpoisoned");
                results.push((c, prep.prepare(c, &chunk)));
            }
        }
    }
    q.frame.light_mut().take_prepared(&results, &q.world);
    q.settle();
    let (rock, corner, cave) = ([5, 5, 2], [0, 0, 0], CAVE[1]);
    let tracks = |q: &support::queue::Q, c| q.q().tracks(ChunkCoord(c));
    assert_eq!(tracks(&q, rock), vec!["sealed"], "the rock chunk");
    assert!(q.target(rock).is_none());
    assert_eq!(tracks(&q, corner), vec!["faceless"], "the corner chunk");
    assert!(!tracks(&q, cave).contains(&"sealed"));
    assert!(q.target(cave).is_some(), "the cave's record");
    // A carve into the rock chunk's middle: its verdict goes and the dig bakes it.
    q.edit(&support::queue::box_op(
        [340, 340, 150],
        [350, 350, 160],
        Mode::Carve,
    ));
    q.settle();
    assert!(
        !tracks(&q, rock).contains(&"sealed"),
        "{:?}",
        tracks(&q, rock)
    );
    assert!(q.target(rock).is_some(), "the dug chunk's record");
}

/// ADR-0080 rule 1's re-listing, through the queue's steps: the buried rig with the rule on,
/// stepped until the step whose opening lists the last of the cave's chunks by the rule (the
/// rule read the column tops over their footprints at that opening). In the very next step a
/// shaft carved from the cave's roof to the sky over chunk column (4, 3) lowers that column's
/// top under the cave's reach boxes: the step re-lists all three cave chunks
/// (`zero_relisted` 3), reading the column tops after the edit, not the opening's.
#[test]
fn a_dig_to_the_sky_the_step_after_the_rule_was_read_relists_the_cave() {
    let Some(mut q) = buried_rig(true) else {
        return;
    };
    let mut steps = 0;
    while !CAVE.iter().all(|&c| q.q().zeroed(ChunkCoord(c))) {
        q.step();
        steps += 1;
        assert!(steps < support::queue::MAX_STEPS, "the cave is zeroed");
    }
    assert_eq!(q.q().stats().zero_relisted, 0);
    println!("the cave's last zero record at step {steps}");
    q.edit(&support::queue::box_op(
        [260, 210, 110],
        [270, 220, 330],
        Mode::Carve,
    ));
    let st = q.step();
    assert_eq!(st.zero_relisted, 3, "{st:?}");
    for c in CAVE {
        assert!(!q.q().zeroed(ChunkCoord(c)), "{c:?} still zeroed");
    }
}

const CORPSE_W: u32 = 192;
const CORPSE_H: u32 = 108;
const CORPSE_SUN: [f32; 3] = [-0.350_823_2, -0.551_293_6, 0.757_778_1];
const HIT_FOUND: u16 = 1;
const HIT_ENTITY: u16 = 32;

fn assert_corpse_golden(name: &str, rgba: &[u8]) {
    let path = support::golden_path(name);
    if std::env::var("SVET_BLESS").as_deref() == Ok("1") {
        support::write_png(&path, rgba, CORPSE_W, CORPSE_H);
        println!("blessed {path:?}");
        return;
    }
    let (golden, w, h) = support::read_png(&path);
    assert_eq!((w, h), (CORPSE_W, CORPSE_H));
    let f = support::fraction_differing(rgba, &golden, 2);
    println!(
        "{name}: {:.4} % of pixels differ by more than 2/255",
        f * 100.0
    );
    assert!(f <= 0.001, "{name}: {:.4} % of pixels differ", f * 100.0);
}

struct CorpseRig {
    device: svet_render::wgpu::Device,
    queue: svet_render::wgpu::Queue,
    writer: svet_world::WorldWriter,
    world: std::sync::Arc<svet_world::World>,
    gpu: svet_render::GpuWorld,
    frame: svet_render::Frame,
    walkers: flythrough::entities::Walkers,
    camera: svet_render::Camera,
    floor_mat: svet_world::MaterialId,
}

impl CorpseRig {
    fn new() -> Option<Self> {
        use std::path::Path;
        use std::sync::Arc;

        use flythrough::entities::{Walkers, library};
        use flythrough::showcase_materials;
        use flythrough::viewer::Viewer;
        use svet_render::exposure::Exposure;
        use svet_render::settings::{EntitySunShadow, LightHooks, Lighting};
        use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
        use svet_render::test_support::FrameSetters;
        use svet_render::{Camera, Frame, GpuWorld, GpuWorldConfig, MirrorWindow};
        use svet_world::{AIR, ChunkExtent, FnSource, VoxelCoord, World};

        let (device, queue) = support::software_device(64 << 20)?;
        let table = library::with_entity_materials(&showcase_materials());
        let floor_mat = flythrough::viewer::material(&table, "rubble").expect("rubble row");
        let floor = FnSource(|p: [i32; 3]| if p[2] < 2 { floor_mat } else { AIR });
        let extent = ChunkExtent::new([0, 0, 0], [3, 2, 1]);
        let (writer, _residency) = World::generate(extent, &floor, &table).into_writer();
        let world = Arc::clone(writer.world());

        let base_cfg = GpuWorldConfig::new(MirrorWindow::Fixed(extent));
        let mut gpu = GpuWorld::with_config(
            &device,
            &queue,
            GpuWorldConfig {
                budget_bytes: 64 << 20,
                sync_budget_bytes: 1,
                ..base_cfg
            },
        );
        gpu.set_focus(VoxelCoord([0, 0, 0]));
        while gpu.pending_chunks() > 0 || gpu.mirrored_chunks() < 6 {
            support::sync_now(&mut gpu, &world).expect("initial floor syncs");
        }

        let mut frame = Frame::new(&device, &queue, CORPSE_W, CORPSE_H);
        frame.set_dt(1.0 / 60.0);
        frame.set_lighting(Lighting {
            lamp: false,
            lamp_bounce: false,
            filter: false,
            entity_sun_shadow: EntitySunShadow::Hard,
            exposure: Exposure::Manual(1.5),
            ..support::lights::box_lighting()
        });
        frame.light_mut().set_light_hooks(LightHooks {
            key_no_jitter: true,
            sky_rays_off: true,
            ..Default::default()
        });
        let body = |direction, illuminance| Body {
            direction,
            illuminance,
            angular_radius: SUN_ANGULAR_RADIUS,
        };
        frame.set_sky(Some(Sky {
            altitude_zero_z: 2.0,
            ..Sky::new(body(CORPSE_SUN, [1.2; 3]), body([0.0, 0.0, -1.0], [0.0; 3]))
        }));

        let rig_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/entities/spider/spider.rig");
        let mut viewer = Viewer::open(&rig_path, Some("death".into())).expect("spider.rig opens");
        assert_eq!(viewer.build_pending(&table), None, "spider.rig builds");
        let mut walkers = Walkers::default().with_viewer(Some(viewer));
        let feet = [96.0, 68.0, 2.0];
        let camera = Camera {
            position: [84.0, 26.0, 34.0].into(),
            yaw: 1.29,
            pitch: -0.56,
            vfov: 1.0,
        };
        let id = walkers
            .place_selected(&table, feet, camera.position.to_array())
            .expect("spider places");
        walkers.placed[0].mover = None;
        walkers.step(2.0);
        assert_eq!(walkers.select_variant("dead").as_deref(), Ok("dead"));
        assert_eq!(walkers.set.variant(id), Some(2));

        Some(Self {
            device,
            queue,
            writer,
            world,
            gpu,
            frame,
            walkers,
            camera,
            floor_mat,
        })
    }

    fn render_step(
        &mut self,
        do_sync: bool,
    ) -> (Option<svet_render::SyncStats>, Vec<[u16; 4]>, Vec<[f32; 4]>) {
        let mut enc = self
            .device
            .create_command_encoder(&svet_render::wgpu::CommandEncoderDescriptor::default());
        let st = if do_sync {
            Some(self.gpu.sync(&self.world, &mut enc).expect("sync fits"))
        } else {
            None
        };
        self.walkers
            .retire_synced_stamps(|c| self.gpu.is_pending(c));
        flythrough::entities::feed(
            &mut self.walkers,
            &self.world,
            self.camera.position.to_array(),
            &mut self.frame,
        );
        self.frame.advance();
        let params = self.frame.params(
            &self.gpu,
            &self.camera,
            &svet_render::LightSettings::default(),
        );
        self.frame.encode(&mut enc, &self.gpu, &params, None);
        self.queue.submit([enc.finish()]);
        let info = svet_render::debug::read_rgba16u(
            &self.device,
            &self.queue,
            svet_render::debug::hit_records(&self.frame),
        );
        let pos = svet_render::debug::read_rgba32f(
            &self.device,
            &self.queue,
            svet_render::debug::hit_positions(&self.frame),
        );
        (st, info, pos)
    }
}

/// Interior 4-connected pixel of `entity_px` nearest its 2D screen centroid.
fn interior_torso_pixel(info: &[[u16; 4]], entity_px: &[usize]) -> usize {
    let w_usize = CORPSE_W as usize;
    let (sum_x, sum_y) = entity_px.iter().fold((0usize, 0usize), |(sx, sy), &i| {
        (sx + (i % w_usize), sy + (i / w_usize))
    });
    let cx = sum_x as f32 / entity_px.len() as f32;
    let cy = sum_y as f32 / entity_px.len() as f32;
    let is_ent = |i: usize| (info[i][3] & (HIT_FOUND | HIT_ENTITY)) == (HIT_FOUND | HIT_ENTITY);
    *entity_px
        .iter()
        .filter(|&&i| {
            let (x, y) = (i % w_usize, i / w_usize);
            x > 0
                && x + 1 < w_usize
                && y > 0
                && y + 1 < CORPSE_H as usize
                && is_ent(i - 1)
                && is_ent(i + 1)
                && is_ent(i - w_usize)
                && is_ent(i + w_usize)
        })
        .min_by(|&&a, &&b| {
            let da = ((a % w_usize) as f32 - cx).hypot((a / w_usize) as f32 - cy);
            let db = ((b % w_usize) as f32 - cx).hypot((b / w_usize) as f32 - cy);
            da.total_cmp(&db)
        })
        .expect("spider has interior torso pixels")
}

/// Plan 0192 Phase 2 done-when on the software adapter (ADR-0069):
/// 1. Live `spider.rig` at end of `death` (`tick = 36`) in `dead` variant transitions through
///    `Walkers::{prepare_world_stamp, commit_world_stamp, note_stamp_applied, retire_synced_stamps}`
///    with zero 1-frame vanish (both before tick apply and across a `sync_budget_bytes = 1`
///    deferred `GpuWorld::sync` frame) and zero 1-frame double-draw on the exact chunk-sync frame;
/// 2. Stamped corpse pixels flip from `HIT_FOUND | HIT_ENTITY` to `HIT_FOUND` (`!HIT_ENTITY`) with
///    world-hit distance parity;
/// 3. Matches `spider_corpse.png` (`spider_corpse_golden`);
/// 4. Subsequent sphere carve digs cleanly through the stamped corpse voxels into the floor behind.
#[test]
fn spider_corpse_golden() {
    use svet_world::{EditOp, FIXED_ONE, Fixed3, Rot, StampPolicy};

    let Some(mut rig) = CorpseRig::new() else {
        return;
    };

    // Frame 0: live `dead` spider entity before world-stamp handoff.
    rig.frame.reset_history();
    let (_, info0, pos0) = rig.render_step(false);
    assert_eq!(rig.frame.entity_mirror().entities_drawn(), 1);
    let entity_px0: Vec<usize> = info0
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            ((r[3] & (HIT_FOUND | HIT_ENTITY)) == (HIT_FOUND | HIT_ENTITY)).then_some(i)
        })
        .collect();
    assert!(
        entity_px0.len() >= 150,
        "live dead spider covers >= 150 pixels, got {}",
        entity_px0.len()
    );
    let torso_px = interior_torso_pixel(&info0, &entity_px0);
    let t_live = pos0[torso_px][3];
    let hit_pt = [pos0[torso_px][0], pos0[torso_px][1], pos0[torso_px][2]];

    // Frame 1 (pre-tick hold): `commit_world_stamp` removes from `placed` before server tick
    // applies the stamp (`touched == None`); entity stays drawn with zero 1-frame vanish.
    let (k, _, baked) = rig.walkers.prepare_world_stamp().expect("bakes");
    rig.walkers.commit_world_stamp(k, 7);
    assert!(rig.walkers.placed.is_empty());
    assert_eq!(rig.walkers.stamping.len(), 1);
    let (_, info1, pos1) = rig.render_step(true);
    assert_eq!(
        rig.frame.entity_mirror().entities_drawn(),
        1,
        "entity must stay drawn before stamp op applies"
    );
    assert_eq!(
        info1[torso_px][3] & (HIT_FOUND | HIT_ENTITY),
        HIT_FOUND | HIT_ENTITY
    );
    assert!((pos1[torso_px][3] - t_live).abs() < 1e-4);

    // Frame 2 (deferred `GpuWorld::sync` hold): apply a 1-voxel floor edit in focus chunk [0,0,0]
    // (behind the camera) plus the spider `IntoAir` stamp in chunk [1,1,0]. With
    // `sync_budget_bytes = 1`, `GpuWorld::sync` uploads [0,0,0] and keeps [1,1,0] pending, so the
    // frozen entity stays drawn (zero vanish!).
    rig.writer
        .apply(&EditOp::box_(
            Fixed3([2 * FIXED_ONE, 2 * FIXED_ONE, FIXED_ONE]),
            Fixed3([3 * FIXED_ONE, 3 * FIXED_ONE, 2 * FIXED_ONE]),
            Mode::Fill(rig.floor_mat),
        ))
        .unwrap();
    let stamp_res = rig
        .writer
        .stamp_with(
            &baked.prefab,
            baked.origin,
            Rot::IDENTITY,
            StampPolicy::IntoAir,
            None,
        )
        .unwrap();
    assert!(
        stamp_res.skipped > 0,
        "collapsed spider legs touching z < 2 floor skip rock: {stamp_res:?}"
    );
    let spider_chunk = ChunkCoord([1, 1, 0]);
    assert!(stamp_res.touched.contains(&spider_chunk));
    assert!(rig.walkers.note_stamp_applied(7, stamp_res.touched.clone()));
    assert!(
        rig.walkers.set.is_empty(),
        "authoritative CPU EntitySet drops the entity on the apply tick"
    );

    let (st2, info2, pos2) = rig.render_step(true);
    let st2 = st2.unwrap();
    assert!(
        st2.pending_chunks >= 1 && rig.gpu.is_pending(spider_chunk),
        "spider chunk must remain pending on Frame 2: {st2:?}"
    );
    assert_eq!(
        rig.frame.entity_mirror().entities_drawn(),
        1,
        "frozen entity must remain drawn while its stamped chunk is pending in GpuWorld"
    );
    assert_eq!(
        info2[torso_px][3] & (HIT_FOUND | HIT_ENTITY),
        HIT_FOUND | HIT_ENTITY,
        "zero 1-frame vanish while chunk upload is deferred"
    );
    assert!((pos2[torso_px][3] - t_live).abs() < 1e-4);

    // Frame 3 (exact sync commit handoff): drain up to the last pending touched chunk, then upload
    // it on Frame 3 so the entity retires in the exact same submission (zero 1-frame double-draw!).
    while stamp_res
        .touched
        .iter()
        .filter(|&&c| rig.gpu.is_pending(c))
        .count()
        > 1
    {
        support::sync_now(&mut rig.gpu, &rig.world).unwrap();
    }
    rig.frame.reset_history();
    let (_, info3, pos3) = rig.render_step(true);
    assert!(
        stamp_res.touched.iter().all(|&c| !rig.gpu.is_pending(c)),
        "all stamped chunks committed on Frame 3"
    );
    assert!(rig.walkers.stamping.is_empty());
    assert_eq!(
        rig.frame.entity_mirror().entities_drawn(),
        0,
        "zero 1-frame double-draw: entity retires on the exact chunk-sync frame"
    );
    assert!(
        info3.iter().all(|r| (r[3] & HIT_ENTITY) == 0),
        "no pixel may carry HIT_ENTITY once synced"
    );
    assert_eq!(info3[torso_px][3] & (HIT_FOUND | HIT_ENTITY), HIT_FOUND);
    let t_world = pos3[torso_px][3];
    assert!(
        (t_world - t_live).abs() <= 1.25,
        "stamped world corpse hit distance {t_world:.3} must match live entity {t_live:.3}"
    );

    let rgba = svet_render::debug::read_rgba8(&rig.device, &rig.queue, rig.frame.target());
    assert_corpse_golden("spider_corpse.png", &rgba);

    // Frame 4: subsequent sphere carve digs directly through the stamped spider corpse voxels.
    let carve_center = Fixed3(hit_pt.map(|c| (c * FIXED_ONE as f32).round() as i64));
    let carve_res = rig
        .writer
        .apply(&EditOp::sphere(carve_center, 5 * FIXED_ONE, Mode::Carve))
        .unwrap();
    assert!(
        !carve_res.changed_from.is_empty(),
        "sphere carve must dig stamped corpse voxels"
    );
    while rig.gpu.pending_chunks() > 0 {
        support::sync_now(&mut rig.gpu, &rig.world).unwrap();
    }
    rig.frame.reset_history();
    let (_, info4, pos4) = rig.render_step(true);
    assert_eq!(info4[torso_px][3] & (HIT_FOUND | HIT_ENTITY), HIT_FOUND);
    assert!(
        pos4[torso_px][3] > t_world + 2.5,
        "sphere carve opened the corpse torso ({:.3} -> {:.3})",
        t_world,
        pos4[torso_px][3]
    );
}
