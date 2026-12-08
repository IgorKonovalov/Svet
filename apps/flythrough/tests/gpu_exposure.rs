//! The eye's exposure on the level (ADR-0033), headless on the software adapter (lavapipe):
//! the lamp switched off in the cave and the exposure's measured curve.

mod support;

use support::*;
use svet_render::exposure::ExposureState;
use svet_render::test_support::FrameSetters;
use svet_render::{
    Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow,
    exposure::{AutoExposure, Exposure},
    settings::Lighting,
    wgpu,
};
use svet_world::*;

/// Frames with the lamp on, then with it off.
const LAMP_ON: usize = 600;
const LAMP_OFF: usize = 900;

/// A pose on the level out from an ore vein along its normal, looking at it from 1.5 voxels:
/// position, yaw and pitch in degrees. Its lamp-off meter (-5.53 EV on lavapipe) settles above
/// `max`'s clamp (-6.47 EV); from the fly-through's vein pose (`flythrough::scene::VEIN_POSE`,
/// 3.5 voxels further back on the same heading) it meters -11.07 EV, under the clamp
/// (`reading::vein_meter` prints the approach).
const VEIN_POSE: ([f32; 3], f32, f32) = ([724.37, 645.87, 208.5], 153.4, 0.0);

/// The level (seed 1, the ore emissive) mirrored whole on the software adapter.
struct Level {
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: GpuWorld,
    spawn: [f32; 3],
}

fn level() -> Option<Level> {
    let source = flythrough::cave::CaveSource::new(
        1,
        ChunkExtent::new([0, 0, 0], flythrough::cave::LEVEL_CHUNKS),
    );
    let world = World::generate(
        source.extent,
        &source,
        &flythrough::with_emissive_ore(&flythrough::cave_materials()),
    );
    let pool = flythrough::level_pool_units(&world, false) * svet_render::internals::UNIT_BYTES;
    let (device, queue) = software_device(pool)?;
    let cfg = GpuWorldConfig {
        budget_bytes: 256 << 20,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(source.spawn());
    for _ in 0..4 {
        gpu.sync_now(&world, &device, &queue)
            .expect("mirror fits the adapter");
    }
    Some(Level {
        device,
        queue,
        gpu,
        spawn: source.spawn().0.map(|v| v as f32 + 0.5),
    })
}

fn camera(position: [f32; 3], yaw_deg: f32, pitch_deg: f32) -> svet_render::Camera {
    svet_render::Camera {
        position: position.into(),
        yaw: yaw_deg.to_radians(),
        pitch: pitch_deg.to_radians(),
        vfov: 70f32.to_radians(),
    }
}

/// The exposure state after each of `LAMP_ON` frames with the lamp on and `LAMP_OFF` with it
/// off (switched through `Frame::set_lighting`), at 128 x 72 with `dt` 1/60, the
/// fly-through's lighting (indirect light on) and `exposure`.
fn lamp_off_states(
    level: &Level,
    camera: &svet_render::Camera,
    exposure: Exposure,
) -> Vec<ExposureState> {
    let lit = Lighting {
        lamp_bounce: true,
        exposure,
        ..Lighting::default()
    };
    let mut frame = Frame::new(&level.device, &level.queue, 128, 72);
    frame.set_lighting(lit);
    frame.set_dt(1.0 / 60.0);
    let light = LightSettings::default();
    let mut states = Vec::with_capacity(LAMP_ON + LAMP_OFF);
    for i in 0..LAMP_ON + LAMP_OFF {
        if i == LAMP_ON {
            frame.set_lighting(Lighting { lamp: false, ..lit });
        }
        frame.render_once(&level.gpu, camera, &light);
        states.push(ExposureState::from_bytes(&svet_render::debug::read_buffer(
            &level.device,
            &level.queue,
            svet_render::debug::exposure_state(&frame),
            0,
            32,
        )));
    }
    states
}

/// The eye these curves read: `AutoExposure::eye()` at strength 1, so the adapted level steps
/// toward the meter itself (ADR-0033's curve); the strength's pull toward the pivot is
/// `svet-render`'s `exposure::tests` to pin.
fn curve_eye() -> AutoExposure {
    AutoExposure {
        strength: 1.0,
        ..AutoExposure::eye()
    }
}

/// Plan 0040 Phase 4 bar 2 on one pose's lamp-off series under [`curve_eye`]. It prints
/// the metered EV before and after and `log2 e` at 0, 0.25, 0.5, 1, 2, 4, 8, 12 and 15 s, and
/// asserts: after the switch `log2 e` falls by no more than 0.01 EV between two frames; by
/// 15 s it is within 0.25 EV of its settled value (the key's exposure for the meter, or `max`);
/// from 1 s on it is within 0.1 EV of `AutoExposure::step` stepped over each frame's measured
/// meter. The distance from the closed form for the measured meters, which assumes the meter
/// steps in one frame, is a printed `reading:` line.
fn check_curve(name: &str, states: &[ExposureState]) {
    let eye = curve_eye();
    // The exposure frame LAMP_ON + k uses: the state after the frame before it.
    let used = |k: usize| f64::from(states[LAMP_ON - 1 + k].current).log2();
    let before = f64::from(states[LAMP_ON - 1].metered_log2);
    let after = f64::from(states[LAMP_ON + LAMP_OFF - 1].metered_log2);
    let a0 = f64::from(states[LAMP_ON - 1].adapted_log2);
    println!(
        "{name}: metered EV with the lamp on {before:.3}, off {after:.3} (cone floor {:.3}, max's meter {:.3}); adapted at the switch {a0:.3}",
        eye.floor_log2(),
        f64::from(eye.key).log2() - f64::from(eye.max).log2()
    );
    let meters: Vec<String> = (0..30)
        .map(|k| format!("{:.3}", states[LAMP_ON + k].metered_log2))
        .collect();
    println!(
        "{name}: metered EV over the first 30 frames off: {}",
        meters.join(" ")
    );
    let closed = |k: usize| eye.exposure(eye.step(a0, after, k as f64 / 60.0)).log2();
    // (a): the f64 model stepped over the measured meter of every frame.
    let mut a = a0;
    let mut stepped = vec![eye.exposure(a).log2()];
    for k in 0..LAMP_OFF {
        a = eye.step(a, f64::from(states[LAMP_ON + k].metered_log2), 1.0 / 60.0);
        stepped.push(eye.exposure(a).log2());
    }
    for t in [0.0, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 12.0, 15.0] {
        let k = ((t * 60.0) as usize).min(LAMP_OFF);
        println!(
            "{name}: t {t:>5.2} s: log2 e {:.3}, closed form {:.3}, stepped model {:.3}",
            used(k),
            closed(k),
            stepped[k]
        );
    }
    for k in 0..LAMP_OFF {
        assert!(
            used(k + 1) >= used(k) - 0.01,
            "{name}: frame {k} after the switch: {} then {}",
            used(k),
            used(k + 1)
        );
    }
    let settled = eye.exposure(after).log2();
    println!(
        "{name}: settled log2 e {settled:.3}; at 15 s {:.3}",
        used(LAMP_OFF)
    );
    assert!(
        (used(LAMP_OFF) - settled).abs() <= 0.25,
        "{name}: {} {settled}",
        used(LAMP_OFF)
    );
    let worst = |f: &dyn Fn(usize) -> f64| {
        (60..=LAMP_OFF)
            .map(|k| (used(k) - f(k)).abs())
            .fold(0.0, f64::max)
    };
    let worst_stepped = worst(&|k| stepped[k]);
    let worst_closed = worst(&closed);
    println!(
        "{name}: from 1 s on, largest |log2 e - stepped model| {worst_stepped:.4} EV, |log2 e - closed form| {worst_closed:.4} EV"
    );
    assert!(
        worst_stepped <= 0.1,
        "{name}: stepped model {worst_stepped}"
    );
    println!("reading: {name} closed-form distance from 1 s on {worst_closed:.4} EV");
}

/// On the level at its spawn pose, which sees no vein: the dark meter sits far under the clamp.
#[test]
#[ignore = "soak"]
fn the_caves_curve_after_the_lamp_goes_off() {
    let Some(level) = level() else {
        return;
    };
    let cam = camera(level.spawn, 0.0, 0.0);
    let states = lamp_off_states(&level, &cam, Exposure::Auto(curve_eye()));
    check_curve("spawn", &states);
}

/// From a pose facing a vein (VEIN_POSE), whose lamp-off meter settles above `max`'s clamp.
/// Highlight protection (Plan 0097 Phase 3a, `the_highlight_caps_the_eye_at_the_bright_tail`
/// in `svet-render`) is off here: the vein's glow is the view's bright tail, and the cap holds
/// the eye under it, outside the stepped model this test reads.
#[test]
#[ignore = "soak"]
fn the_curve_facing_a_vein_follows_the_stepped_model() {
    let Some(level) = level() else {
        return;
    };
    let (p, yaw, pitch) = VEIN_POSE;
    let states = lamp_off_states(
        &level,
        &camera(p, yaw, pitch),
        Exposure::Auto(AutoExposure {
            highlight_percentile: 0.0,
            ..curve_eye()
        }),
    );
    check_curve("vein", &states);
}

/// Readings run by hand (`--run-ignored only -E 'test(=reading::<name>)'`).
mod reading {
    use super::*;

    /// The first voxel the view ray of `pose` enters within 200 voxels: its material and
    /// distance, as a CPU raycast on the level's world.
    fn view_hit(world: &World, pose: ([f32; 3], f32, f32)) -> Option<(MaterialId, f32)> {
        let (p, yaw, pitch) = pose;
        let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
        let d = [
            yaw.cos() * pitch.cos(),
            yaw.sin() * pitch.cos(),
            pitch.sin(),
        ];
        let origin = Fixed3(p.map(|v| (v * 256.0) as i64));
        let dir = d.map(|v| (v * 256.0) as i64);
        let hit = world.raycast(origin, dir, 256 * 200).expect("in range")?;
        Some((hit.material, hit.t as f32 / 256.0))
    }

    /// The lamp-off meter along the vein's approach: from `VEIN_POSE`'s position stepped back
    /// 3.5 voxels along its heading (the pose before 2026-12-03) to it, the view ray's first
    /// voxel (a CPU raycast) and the metered level after 300 frames with the lamp off (the
    /// eye's auto exposure, highlight protection off, as the vein test runs), against `max`'s
    /// meter.
    #[test]
    #[ignore = "reading"]
    fn vein_meter() {
        let source = flythrough::cave::CaveSource::new(
            1,
            ChunkExtent::new([0, 0, 0], flythrough::cave::LEVEL_CHUNKS),
        );
        let world = World::generate(
            source.extent,
            &source,
            &flythrough::with_emissive_ore(&flythrough::cave_materials()),
        );
        let Some(level) = level() else {
            return;
        };
        let eye = AutoExposure::eye();
        println!(
            "max's meter {:.3} EV",
            f64::from(eye.key).log2() - f64::from(eye.max).log2()
        );
        let (p, yaw, pitch) = VEIN_POSE;
        let d = [yaw.to_radians().cos(), yaw.to_radians().sin(), 0.0];
        for back in [3.5f32, 2.0, 0.5, 0.0] {
            let at = [0, 1, 2].map(|k| p[k] - back * d[k]);
            let mut frame = Frame::new(&level.device, &level.queue, 128, 72);
            frame.set_lighting(Lighting {
                lamp: false,
                lamp_bounce: true,
                exposure: Exposure::Auto(AutoExposure {
                    highlight_percentile: 0.0,
                    ..eye
                }),
                ..Lighting::default()
            });
            frame.set_dt(1.0 / 60.0);
            let cam = camera(at, yaw, pitch);
            for _ in 0..300 {
                frame.render_once(&level.gpu, &cam, &LightSettings::default());
            }
            let s = ExposureState::from_bytes(&svet_render::debug::read_buffer(
                &level.device,
                &level.queue,
                svet_render::debug::exposure_state(&frame),
                0,
                32,
            ));
            println!(
                "{back} voxels back: {at:.2?}, view hit {:?}, lamp-off meter {:.3} EV",
                view_hit(&world, (at, yaw, pitch)),
                s.metered_log2
            );
        }
    }
}
