//! The far field's goldens on the outdoor hills (Plan 0033 Phase 4 bar 5, written in Phase 10
//! against the window's picks): the `outside` spawn of seed 1 looking at the horizon at noon,
//! the near store within `r_full` chunks of the eye and levels 1 to 3 within `r_clip` level
//! chunks, each on the view's side (south, up to the eye's chunk row), the hard switch (band off), the gradient clip normal (window 0033k's pick), the
//! testbed's lighting at the half tier and its outdoor auto exposure. `far_field.png` is the
//! shaded frame and `far_levels.png` the same in the `levels` view; `far_field_default.png` is
//! the shaded frame at the defaults' radii, a soak test.

use super::*;
use flythrough::daylight::Clock;
use flythrough::outdoor::{BASE_Z, MAX_RISE, OutdoorSource, Spawn};
use flythrough::trees::{ForestSource, LEAF_FILL, TreeDensity};
use svet_render::exposure::{AutoExposure, Exposure};
use svet_render::settings::{Lighting, LightingResolution, LookSettings};

/// The view's azimuth from the spawn, degrees clockwise from north: south, over the hills to
/// the horizon (the spawn faces the hill's cut at +x), every level in view.
const AZIMUTH: f32 = 180.0;

/// The outdoor hills under their sparse forest, the near store and the three levels
/// mirrored around the `outside` spawn, drawn at `switch_t(r_full, r_clip, 3)`.
struct Hills {
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: GpuWorld,
    world: World,
    eye: VoxelCoord,
    switch: [f32; 4],
}

/// The fly-through's `switch_t`: level `k` from `s_k - w_k / 2` voxels, `s_1 = (r_full - 2) 64`,
/// `s_k = (r_clip - 2) 64 2^(k - 1)`, `w_k = 64 2^(k - 1)`; the far limit `(r_clip - 2) 64 8`.
fn switch_t(r_full: i32, r_clip: i32) -> [f32; 4] {
    let s = |k: u32, r: i32| ((r - 2) * 64 * (1 << (k - 1)) - (32 << (k - 1))) as f32;
    [
        s(1, r_full),
        s(2, r_clip),
        s(3, r_clip),
        ((r_clip - 2) * 64 * 8) as f32,
    ]
}

impl Hills {
    /// The hills drawn at `r_full` and `r_clip`, the near store generated within `near` chunks.
    fn new(r_full: i32, r_clip: i32, near: i32) -> Option<Self> {
        let source = ForestSource::new(OutdoorSource::new(1), TreeDensity::Sparse, LEAF_FILL);
        let (eye, _) = source.base().spawn(Spawn::Outside);
        // Chunks of edge `e` (voxels) whose z spans the surface's bound, one more each side.
        let rise = MAX_RISE as i32;
        let z = |e: i32| {
            [
                (BASE_Z - rise).div_euclid(e) - 1,
                (BASE_Z + rise).div_euclid(e) + 1,
            ]
        };
        let c = eye.chunk().0;
        let near = ChunkExtent::new(
            [c[0] - near, c[1] - near, z(64)[0]],
            [c[0] + near + 1, c[1] + 1, z(64)[1] + 1],
        );
        let world = World::generate(near, &source, &flythrough::outdoor_materials());
        for k in 1..=3u8 {
            let e = 64 << k;
            let at = eye.0.map(|v| v.div_euclid(e));
            let z = z(e);
            let lo = [at[0] - r_clip, at[1] - r_clip, z[0]];
            let hi = [at[0] + r_clip + 1, at[1] + 1, z[1] + 1];
            world.generate_clip(k, ChunkExtent::new(lo, hi), MipRule::Half, &source, 4);
        }
        let pool = flythrough::level_pool_units(&world, false) * svet_render::internals::UNIT_BYTES;
        // The fly-through's far reservation: 256 MiB of records and slots past the near's, and
        // 4096 records and 9.5 million quads a level (`run::far`).
        let quads = 3 * 9_500_000;
        let (device, queue) = software_device(pool.max(u64::from(quads) * 8))?;
        let cfg = GpuWorldConfig {
            budget_bytes: pool + (256 << 20),
            clip_window: r_clip + 1,
            clip_records: 3 * 4096,
            clip_quads: quads,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        };
        let switch = switch_t(r_full, r_clip);
        let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
        gpu.set_focus(eye);
        gpu.set_far(3, switch);
        loop {
            let near = svet_render::test_support::sync_now(&mut gpu, &world)
                .expect("the mirror fits")
                .pending_chunks;
            let far = svet_render::debug::far_stats(&gpu).expect("the far field is set");
            assert_eq!(far.deferred_syncs, 0, "the far field fits: {far:?}");
            if near == 0 && far.pending == 0 {
                break;
            }
        }
        println!("far field: {:?}", svet_render::debug::far_stats(&gpu));
        Some(Self {
            device,
            queue,
            gpu,
            world,
            eye,
            switch,
        })
    }

    /// The eye at its voxel's centre facing [`AZIMUTH`], level.
    fn camera(&self) -> svet_render::Camera {
        let p = self.eye.0.map(|v| v as f32 + 0.5);
        let a = AZIMUTH.to_radians();
        flythrough::camera_looking_at(p, [p[0] + a.sin(), p[1] + a.cos(), p[2]])
    }

    /// The frame at noon at the testbed's picks with the far field drawn, nothing rendered.
    fn frame(&self) -> Frame {
        let mut frame = Frame::new(&self.device, &self.queue, WIDTH, HEIGHT);
        frame.set_resolution(LightingResolution::Half);
        frame.set_lighting(Lighting {
            exposure: Exposure::Auto(AutoExposure {
                min: flythrough::cli::OUTDOOR_MIN,
                max: flythrough::cli::OUTDOOR_MAX,
                ..AutoExposure::instant()
            }),
            ..flythrough::default_lighting()
        });
        frame.set_look(LookSettings {
            far_normal: LookSettings::DEFAULT_FAR_NORMAL,
            ..LookSettings::default()
        });
        let noon = Clock {
            minutes: 12.0 * 60.0,
            ..Clock::default()
        };
        frame.set_sky(Some(noon.sky(BASE_Z as f32)));
        frame.set_dt(1.0 / 60.0);
        frame.set_far_field(true, self.switch);
        svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
        frame
    }

    /// [`Hills::frame`] with its store baked around the eye, its sun term drained, `frames`
    /// frames rendered.
    fn settled(&mut self, frames: u32) -> Frame {
        let mut frame = self.frame();
        bake_around(&mut self.gpu, &mut frame, &self.world, self.eye.0, 1, 64);
        let eye = self.eye.0.map(|v| v as f32 + 0.5);
        println!(
            "sun term drained {:?}",
            frame.drain_sun_terms(&self.gpu, eye)
        );
        self.render(&mut frame, frames);
        frame
    }

    fn render(&self, frame: &mut Frame, frames: u32) {
        let camera = self.camera();
        for _ in 0..frames {
            frame.render_once(&self.gpu, &camera, &LightSettings::default());
        }
    }

    fn image(&self, frame: &Frame) -> Vec<u8> {
        svet_render::debug::read_rgba8(&self.device, &self.queue, frame.target())
    }

    /// The hits per level in `frame`'s hit buffer, and the farthest hit's `t`.
    fn levels(&self, frame: &Frame) -> ([usize; 4], f32) {
        let pos = svet_render::debug::read_rgba32f(
            &self.device,
            &self.queue,
            svet_render::debug::hit_positions(frame),
        );
        let info = svet_render::debug::read_rgba16u(
            &self.device,
            &self.queue,
            svet_render::debug::hit_records(frame),
        );
        let mut by = [0usize; 4];
        let mut far = 0f32;
        for (p, r) in pos.iter().zip(&info) {
            if r[3] & 1 != 0 {
                by[usize::from((r[3] >> 7) & 3)] += 1;
                far = far.max(p[3]);
            }
        }
        (by, far)
    }
}

/// The goldens `shaded` and (when named) `levels` at `r_full` and `r_clip`, each after `frames`
/// frames: every level is hit, none past the far limit.
fn assert_far_goldens(r_full: i32, r_clip: i32, frames: u32, shaded: &str, levels: Option<&str>) {
    let Some(mut hills) = Hills::new(r_full, r_clip, r_full) else {
        return;
    };
    let mut frame = hills.settled(frames);
    let (by, far) = hills.levels(&frame);
    println!("hits by level {by:?}, the farthest at t {far}");
    assert!(by.iter().all(|&n| n > 0), "every level hit: {by:?}");
    assert!(
        far <= hills.switch[3],
        "a hit at t {far} past the far limit"
    );
    assert_golden(shaded, &hills.image(&frame));
    if let Some(name) = levels {
        svet_render::debug::set_far_levels_view(&mut frame, true);
        hills.render(&mut frame, frames);
        assert_golden(name, &hills.image(&frame));
    }
}

/// Plan 0033 Phase 4 bar 5: `far_field.png` and `far_levels.png` at `r_full` 4 and `r_clip` 6
/// (levels from 96, 448 and 896 voxels, the far limit 2048), 32 frames each. About 26 s on
/// lavapipe; `three_levels_switch_by_distance` is the gated test of every level's hit.
#[test]
#[ignore = "soak"]
fn far_field_goldens() {
    assert_far_goldens(4, 6, 32, "far_field.png", Some("far_levels.png"));
}

/// The smaller arm of [`far_field_goldens`]: the hills at `r_full` 4 and `r_clip` 4 (levels from
/// 96, 192 and 384 voxels, the far limit 1024), the near store within 2 chunks (past level 1's
/// start), one frame with no bake and no sun term: hits by level 0 to 3 are exactly 17 899,
/// 8 960, 6 128 and 3 560 (Plan 0033 Phase 10's reading), none past the far limit. About 10 s on
/// lavapipe, the frame's creation its floor; `three_levels_switch_by_distance` is the gated test
/// of every level's hit.
#[test]
#[ignore = "soak"]
fn the_hills_far_field_hits_every_level() {
    let Some(hills) = Hills::new(4, 4, 2) else {
        return;
    };
    let mut frame = hills.frame();
    hills.render(&mut frame, 1);
    let (by, far) = hills.levels(&frame);
    println!("hits by level {by:?}, the farthest at t {far}");
    assert_eq!(by, [17_899, 8_960, 6_128, 3_560], "hits by level");
    assert!(
        far <= hills.switch[3],
        "a hit at t {far} past the far limit"
    );
}

/// Plan 0033 Phase 4 bar 5: `far_field_default.png`, the view of [`far_field_goldens`] at the
/// defaults' radii, `r_full` 16 and `r_clip` 22 (the far limit 10 240 voxels).
#[test]
#[ignore = "soak"]
fn far_field_default_golden() {
    assert_far_goldens(16, 22, 32, "far_field_default.png", None);
}
