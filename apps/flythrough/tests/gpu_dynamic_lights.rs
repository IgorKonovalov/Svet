//! The list of analytic lights (ADR-0044) on a hand-built closed box: the slot rule and the
//! change detection against the frame's API, the direct part each light gives against its
//! analytic term (a point, a shadow, the reach, a flight, colour), and the faults the owner's
//! window found (rings, shadow rays, the ore pulse's mask). Not the emissive light-sample
//! mirror (`gpu_lights.rs`).

use flythrough::test_support as support;

use flythrough::cave::ROCK;
use support::bake::Rig;
use support::lights::*;
use svet_render::debug;
use svet_render::test_support::FrameSetters;
use svet_render::{Camera, Light, settings::Lighting};
use svet_world::{EditOp, FIXED_ONE, Fixed3, Mode};

/// The slot rule at sixteen (owner, 2026-11-14): with the lamp on, sixteen given keep fifteen
/// and one is over; with it off all sixteen are kept; a seventeenth is over in both.
#[test]
fn the_slots_follow_the_lamp() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let lights: Vec<Light> = (0..17)
        .map(|i| Light::point([6.0 + 7.0 * i as f32, 32.0, 22.0], 600.0))
        .collect();
    let lamp_on = |rig: &mut Rig, on: bool| {
        rig.frame.set_lighting(Lighting {
            lamp: on,
            ..rig.frame.lighting()
        });
    };
    rig.frame.set_lights(&lights[..16]);
    lamp_on(&mut rig, true);
    assert_eq!(
        debug::lights_over_cap(&rig.frame),
        1,
        "sixteen beside the lamp: one over"
    );
    lamp_on(&mut rig, false);
    assert_eq!(
        debug::lights_over_cap(&rig.frame),
        0,
        "sixteen with the lamp off: none over"
    );
    rig.frame.set_lights(&lights);
    assert_eq!(
        debug::lights_over_cap(&rig.frame),
        1,
        "a seventeenth with the lamp off"
    );
    lamp_on(&mut rig, true);
    assert_eq!(
        debug::lights_over_cap(&rig.frame),
        2,
        "a seventeenth beside the lamp"
    );
}

/// ADR-0044's term (Plan 0058), computed here apart from the renderer: `PI * intensity * max(n .
/// l, 0) / d^2` on the floor (normal +z) times ADR-0044's window `(1 - (d / r)^4)^2`, `r =
/// sqrt(intensity / floor)` (no window at floor 0), for a point light at manual exposure 1.
fn analytic(light: &Light, floor: f32, p: [f32; 3]) -> f32 {
    let d2: f32 = (0..3).map(|k| (light.pos[k] - p[k]).powi(2)).sum();
    let d = d2.sqrt();
    let cos = ((light.pos[2] - p[2]) / d).max(0.0);
    let window = if floor > 0.0 {
        let r = (light.intensity / floor).sqrt();
        (1.0 - (d / r).powi(4)).max(0.0).powi(2)
    } else {
        1.0
    };
    std::f32::consts::PI * light.intensity * cos / d2 * window
}

/// Asserts `got` within `tol` (relative) of `want`.
fn within(name: &str, got: f32, want: f32, tol: f32) {
    let err = (got / want - 1.0).abs();
    println!(
        "{name}: {got:.4} against {want:.4} ({:+.3} %)",
        (got / want - 1.0) * 100.0
    );
    assert!(err <= tol, "{name}: {got} against {want}");
}

/// The direct target's `a` (the direct luminance) per lighting texel.
fn alpha(rig: &Rig, tex: &svet_render::wgpu::Texture) -> Vec<f32> {
    debug::read_float(&rig.device, &rig.queue, tex)
        .iter()
        .map(|p| p[3])
        .collect()
}

/// The texel's rgb of `tex` at the floor pixel nearest `(x, y)` on the last frame, and that
/// pixel's hit.
fn rgb_at(rig: &Rig, tex: &svet_render::wgpu::Texture, x: f32, y: f32) -> ([f32; 3], [f32; 3]) {
    let hits = floor_hits(rig);
    let (i, p) = nearest(&hits, x, y);
    let v = debug::read_float(&rig.device, &rig.queue, tex)[i];
    ([v[0], v[1], v[2]], p)
}

/// Plan 0058's figures for a light of 1200 at 20 voxels over the floor at floor 0.1: 9.40
/// directly below, 3.30 at 20 voxels aside (the term above, at those points).
#[test]
fn the_plans_figures_are_the_term() {
    let light = Light::point([64.0, 32.0, 22.0], 1200.0);
    within(
        "under",
        analytic(&light, 0.1, [64.0, 32.0, 2.0]),
        9.40,
        0.005,
    );
    within(
        "20 aside",
        analytic(&light, 0.1, [84.0, 32.0, 2.0]),
        3.30,
        0.005,
    );
    within(
        "64 aside",
        analytic(&light, 0.1, [128.0, 32.0, 2.0]),
        0.185,
        0.005,
    );
}

/// Phase 1 done-when 1: on the closed dark box (albedo 0.5, no emitter, lamp off, full tier,
/// manual exposure 1, no jitter) one list light of 1200 at 20 voxels above the floor: on the
/// first frame the direct part at the floor pixel under it reads the term (9.40 at the point
/// below) within 2 %, and at the pixel 20 voxels aside the term there (3.30 at x 84) within 2 %.
/// The term is taken at each pixel's own hit.
#[test]
fn a_point_light_gives_the_analytic_irradiance_on_the_floor() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let floor = rig.frame.lighting().light_floor;
    let light = Light::point([64.0, 32.0, 22.0], 1200.0);
    rig.frame.set_lights(&[light]);
    step(&mut rig, &box_camera());
    let hits = floor_hits(&rig);
    let e = alpha(&rig, debug::direct(&rig.frame));
    for (name, x) in [("under", 64.0), ("20 aside", 84.0)] {
        let (i, p) = nearest(&hits, x, 32.0);
        assert!((p[0] - x).abs() < 0.5, "{name}: the pixel's hit {p:?}");
        within(name, e[i], analytic(&light, floor, p), 0.02);
    }
}

/// Phase 1 done-when 2: a wall across the box (x 74..76, 12 voxels high) between the light of
/// 1200 at (64, 32, 22) and the floor beyond it, seen from the box's far end: a floor pixel in
/// its shadow (x 82) reads 0 direct, one past the shadow's edge (x 96) its term within 2 %, and
/// with `SHADOWS` clear the shadowed pixel reads its term within 2 % too. (A wall, not a slab
/// over half the floor: a slab hides the floor it shadows from a camera above.)
#[test]
fn a_slab_between_the_light_and_the_floor_casts_a_hard_shadow() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let floor = rig.frame.lighting().light_floor;
    let light = Light::point([64.0, 32.0, 22.0], 1200.0);
    rig.writer
        .apply(&EditOp::box_(
            Fixed3([74, 2, 2].map(|v: i64| v * FIXED_ONE)),
            Fixed3([76, 62, 14].map(|v: i64| v * FIXED_ONE)),
            Mode::Fill(ROCK),
        ))
        .expect("resident");
    for _ in 0..2 {
        svet_render::test_support::sync_now(&mut rig.gpu, &rig.world).expect("fits");
    }
    let far = Camera {
        position: [120.0, 32.0, 45.0].into(),
        yaw: std::f32::consts::PI,
        pitch: -0.9,
        vfov: 1.2,
    };
    for shadows in [true, false] {
        let flags = if shadows {
            Light::ON | Light::SHADOWS
        } else {
            Light::ON
        };
        rig.frame.set_lights(&[Light { flags, ..light }]);
        rig.frame.reset_history();
        step(&mut rig, &far);
        let hits = floor_hits(&rig);
        let e = alpha(&rig, debug::direct(&rig.frame));
        let (i, p) = nearest(&hits, 82.0, 32.0);
        assert!((p[0] - 82.0).abs() < 0.5, "the shadowed pixel's hit {p:?}");
        if shadows {
            assert_eq!(e[i], 0.0, "in the wall's shadow at {p:?}");
            let (j, q) = nearest(&hits, 96.0, 32.0);
            assert!((q[0] - 96.0).abs() < 0.5, "the lit pixel's hit {q:?}");
            within(
                "past the shadow's edge",
                e[j],
                analytic(&light, floor, q),
                0.02,
            );
        } else {
            within(
                "in the shadow, SHADOWS clear",
                e[i],
                analytic(&light, floor, p),
                0.02,
            );
        }
    }
}

/// Phase 1 done-when 4: in the `steps` view (the light pass counts the shadow rays a pixel
/// casts in the irradiance's `a`), a light of 1200 at (10, 32, 49) (reach 109.5 at floor
/// 0.1): the floor pixel 121.7 voxels from it casts 0 rays and the one 61.8 voxels away 1; at
/// floor 0.025 (reach 219) both cast 1. (62 and 122 voxels are the nearest and farthest floor
/// the box shows, in place of Plan 0058 Phase 1's 50 and 150.)
#[test]
fn a_light_beyond_its_reach_casts_no_shadow_ray() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let camera = box_camera();
    let mut look = rig.frame.look();
    look.view = svet_render::settings::ViewMode::Steps;
    rig.frame.set_look(look);
    let light = Light::point([10.0, 32.0, 49.0], 1200.0);
    rig.frame.set_lights(&[light]);
    for (floor, want) in [(0.1, [1.0, 0.0]), (0.025, [1.0, 1.0])] {
        rig.frame.set_lighting(Lighting {
            light_floor: floor,
            ..rig.frame.lighting()
        });
        step(&mut rig, &camera);
        let hits = floor_hits(&rig);
        let rays = alpha(&rig, debug::irradiance(&rig.frame));
        for (target, want) in [61.8f32, 121.7].into_iter().zip(want) {
            let dz: f32 = 49.0 - FLOOR_Z;
            let (i, p) = nearest(&hits, 10.0 + (target * target - dz * dz).sqrt(), 32.0);
            let d = dist(p, light.pos);
            println!("floor {floor}: {d:.1} voxels away, {} shadow rays", rays[i]);
            assert!((d - target).abs() < 1.0, "the pixel's hit {p:?}");
            assert_eq!(rays[i], want, "floor {floor}, {d:.1} voxels away");
        }
    }
}

/// Phase 1 done-when 6: an unchanged list leaves the change bit clear over 32 frames; after
/// them a light moved by 10 voxels sets it and, on that frame, the accumulated direct part at
/// the floor pixel under its new position equals the term there within 2 % (the sample taken
/// as it is, no blend); the frame after clears it; turning the lamp on sets it for one frame.
#[test]
fn a_changed_light_takes_this_frames_sample() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let camera = box_camera();
    let floor = rig.frame.lighting().light_floor;
    let mut light = Light::point([60.0, 32.0, 22.0], 1200.0);
    rig.frame.set_lights(&[light]);
    step(&mut rig, &camera);
    for i in 0..32 {
        step(&mut rig, &camera);
        assert!(!debug::lights_changed(&rig.frame), "still frame {i}");
    }
    light.pos[0] += 10.0;
    rig.frame.set_lights(&[light]);
    step(&mut rig, &camera);
    assert!(debug::lights_changed(&rig.frame), "the light moved");
    let (got, p) = rgb_at(&rig, debug::direct_accumulated(&rig.frame), 70.0, 32.0);
    assert!((p[0] - 70.0).abs() < 0.5, "the pixel's hit {p:?}");
    within(
        "moved by 10, that frame",
        got[0],
        analytic(&light, floor, p),
        0.02,
    );
    step(&mut rig, &camera);
    assert!(
        !debug::lights_changed(&rig.frame),
        "the frame after the move"
    );
    rig.frame.set_lighting(Lighting {
        lamp: true,
        ..rig.frame.lighting()
    });
    step(&mut rig, &camera);
    assert!(debug::lights_changed(&rig.frame), "the lamp switched on");
    step(&mut rig, &camera);
    assert!(!debug::lights_changed(&rig.frame), "the frame after");
}

/// Phase 1 done-when 11's flight on the box, straight down over the floor from x 42 to 121: a
/// light of 1200 and `color` at (50, 32, 22) held still for 32 frames, then moved 4 voxels a
/// frame along +x for 16 frames. Each flight frame, `check` gets the frame's index, the light
/// and the accumulated direct rgb with its hit under the start position and under the light.
fn fly(
    rig: &mut Rig,
    color: [f32; 3],
    mut check: impl FnMut(&Rig, usize, &Light, ([f32; 3], [f32; 3]), ([f32; 3], [f32; 3])),
) {
    let camera = Camera {
        position: [82.0, 32.0, 49.0].into(),
        yaw: 0.0,
        pitch: -1.56,
        vfov: 1.4,
    };
    let mut light = Light {
        color,
        ..Light::point([50.0, 32.0, 22.0], 1200.0)
    };
    let start = light.pos;
    rig.frame.set_lights(&[light]);
    for _ in 0..32 {
        step(rig, &camera);
    }
    for f in 0..16 {
        light.pos[0] += 4.0;
        rig.frame.set_lights(&[light]);
        step(rig, &camera);
        let at_start = rgb_at(rig, debug::direct_accumulated(&rig.frame), start[0], 32.0);
        let under = rgb_at(
            rig,
            debug::direct_accumulated(&rig.frame),
            light.pos[0],
            32.0,
        );
        check(rig, f, &light, at_start, under);
    }
    step(rig, &camera);
    step(rig, &camera);
    assert!(
        !debug::lights_changed(&rig.frame),
        "the second frame after the flight"
    );
}

/// Phase 1 done-when 11: on every frame of the flight ([`fly`]) the accumulated direct part at
/// the floor pixel under the start position and under the light equals that frame's term
/// within 2 % (no trail), `lights_changed()` is true on each flight frame and false on the
/// second frame after it; on the last frame the start pixel reads 0.185 within 2 % (64 voxels
/// aside), down from 9.40.
#[test]
fn a_light_in_flight_leaves_no_trail_in_the_direct_part() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let floor = rig.frame.lighting().light_floor;
    fly(&mut rig, [1.0; 3], |rig, f, light, (s, sp), (u, up)| {
        assert!(debug::lights_changed(&rig.frame), "flight frame {f}");
        for (name, got, p) in [("start", s, sp), ("under", u, up)] {
            let want = analytic(light, floor, p);
            assert!(
                (got[0] / want - 1.0).abs() <= 0.02,
                "frame {f}, {name} at {p:?}: {} against {want}",
                got[0]
            );
        }
        if f == 15 {
            assert!((sp[0] - 50.0).abs() < 0.5, "the start pixel's hit {sp:?}");
            within("the start pixel, the last frame", s[0], 0.185, 0.02);
        }
    });
}

/// Phase 2 done-when 8: [`fly`] with the light red: on every frame the accumulated direct part
/// at the pixel under the light reads `(E, 0, 0)`, `E` that frame's term within 2 % and green
/// and blue exactly 0, and on the last frame the start pixel reads `(0.185, 0, 0)` within 2 %.
#[test]
fn a_colored_light_in_flight_lights_its_channel_only() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let floor = rig.frame.lighting().light_floor;
    fly(&mut rig, [1.0, 0.0, 0.0], |_, f, light, (s, _), (u, up)| {
        let want = analytic(light, floor, up);
        assert!(
            (u[0] / want - 1.0).abs() <= 0.02,
            "frame {f} under the light at {up:?}: red {} against {want}",
            u[0]
        );
        assert_eq!([u[1], u[2]], [0.0, 0.0], "frame {f}: green and blue");
        if f == 15 {
            within("the start pixel's red, the last frame", s[0], 0.185, 0.02);
            assert_eq!([s[1], s[2]], [0.0, 0.0], "the start pixel's green and blue");
        }
    });
}

/// Phase 1 done-when 13: the lamp off and one list light of 1200 at (64, 32, 22), 32 still
/// frames: on every frame the direct part at the floor's lighting texel under
/// the light reads its term within 2 % after the temporal pass (the lamp-off store-only path
/// did not drop it), and after the filter it is non-zero (the early-out did not pass it
/// around). The filtered value's ratio to the term is printed, not held to 2 % (owner,
/// 2026-11-15): the a-trous lowers the smooth peak under the light by 2 to 2.5 %.
#[test]
fn a_list_light_with_the_lamp_off_survives_the_lamp_off_skips() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let camera = box_camera();
    let floor = rig.frame.lighting().light_floor;
    let light = Light::point([64.0, 32.0, 22.0], 1200.0);
    rig.frame.set_lights(&[light]);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for f in 0..32 {
        step(&mut rig, &camera);
        // The light pass's hit buffer.
        let pos = debug::read_rgba32f(
            &rig.device,
            &rig.queue,
            debug::light_hit_positions(&rig.frame),
        );
        let acc = alpha(&rig, debug::direct_accumulated(&rig.frame));
        let filt = debug::read_float(&rig.device, &rig.queue, debug::filtered(&rig.frame));
        let i = (0..pos.len())
            .filter(|&i| pos[i][3] > 0.0 && (pos[i][2] - FLOOR_Z).abs() < 1e-3)
            .min_by(|&a, &b| {
                let d = |p: [f32; 4]| (p[0] - 64.0).powi(2) + (p[1] - 32.0).powi(2);
                d(pos[a]).total_cmp(&d(pos[b]))
            })
            .expect("the floor is in view");
        let want = analytic(&light, floor, [pos[i][0], pos[i][1], pos[i][2]]);
        assert!(
            (acc[i] / want - 1.0).abs() <= 0.02,
            "frame {f}, accumulated: {} against {want}",
            acc[i]
        );
        assert!(filt[i][0] > 0.0, "frame {f}, filtered: 0");
        lo = lo.min(filt[i][0] / want);
        hi = hi.max(filt[i][0] / want);
    }
    println!("filtered / term over 32 frames in [{lo:.4}, {hi:.4}]");
}

/// Phase 2 done-when 1: a red light (1, 0, 0) and a blue light (0, 0, 1) of 1200 each at 20
/// voxels above the floor and 20 apart, (54, 32, 22) and (74, 32, 22): on the first frame the
/// floor pixel under the red one reads direct `(9.40, 0, 3.30)` and the one under the blue one
/// `(3.30, 0, 9.40)`, each light's term at the pixel's hit within 2 % per channel and green 0.
#[test]
fn two_colored_lights_sum_per_channel() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let floor = rig.frame.lighting().light_floor;
    let red = Light {
        color: [1.0, 0.0, 0.0],
        ..Light::point([54.0, 32.0, 22.0], 1200.0)
    };
    let blue = Light {
        color: [0.0, 0.0, 1.0],
        ..Light::point([74.0, 32.0, 22.0], 1200.0)
    };
    rig.frame.set_lights(&[red, blue]);
    step(&mut rig, &box_camera());
    for (name, x) in [("under red", 54.0), ("under blue", 74.0)] {
        let (got, p) = rgb_at(&rig, debug::direct(&rig.frame), x, 32.0);
        assert!((p[0] - x).abs() < 0.5, "{name}: the pixel's hit {p:?}");
        within(
            &format!("{name}, red"),
            got[0],
            analytic(&red, floor, p),
            0.02,
        );
        assert_eq!(got[1], 0.0, "{name}, green");
        within(
            &format!("{name}, blue"),
            got[2],
            analytic(&blue, floor, p),
            0.02,
        );
    }
}

/// Phase 2 done-when 3: one still light of 1200 at (64, 32, 22); after 8 frames the camera
/// steps sideways 0.5 voxel a frame for 32 frames, and at the floor pixels nearest x 56, 64 and
/// 72 the accumulated direct part never differs from the term at the pixel's hit by more than
/// 2 % (the reprojected blend never sees a sample that differs).
#[test]
fn a_dropped_light_holds_still_while_the_camera_moves() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let mut camera = box_camera();
    let floor = rig.frame.lighting().light_floor;
    let light = Light::point([64.0, 32.0, 22.0], 1200.0);
    rig.frame.set_lights(&[light]);
    for _ in 0..8 {
        step(&mut rig, &camera);
    }
    for f in 0..32 {
        camera.position.y += 0.5;
        step(&mut rig, &camera);
        let hits = floor_hits(&rig);
        let acc = alpha(&rig, debug::direct_accumulated(&rig.frame));
        for x in [56.0, 64.0, 72.0] {
            let (i, p) = nearest(&hits, x, 32.0);
            let want = analytic(&light, floor, p);
            assert!(
                (acc[i] / want - 1.0).abs() <= 0.02,
                "frame {f} at {p:?}: {} against {want}",
                acc[i]
            );
        }
    }
}

/// The a-trous iterations follow `Lighting::atrous_iterations`: a frame at 1, 2 and 4 records
/// that many a-trous dispatches (0 with the filter off), and the composite on the box with one
/// light at 1 and at 2 differs from the frame at 4 (the composite reads the last iteration's
/// target).
#[test]
fn the_atrous_count_follows_the_setting() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    let camera = box_camera();
    rig.frame
        .set_lights(&[Light::point([64.0, 32.0, 22.0], 1200.0)]);
    let mut images = Vec::new();
    for n in [4u32, 2, 1] {
        rig.frame.set_lighting(Lighting {
            atrous_iterations: n,
            ..rig.frame.lighting()
        });
        rig.frame.reset_history();
        for _ in 0..4 {
            step(&mut rig, &camera);
        }
        assert_eq!(debug::atrous_dispatches(&rig.frame), n, "at {n}");
        images.push(debug::read_rgba8(
            &rig.device,
            &rig.queue,
            rig.frame.target(),
        ));
    }
    assert_ne!(images[1], images[0], "2 against 4");
    assert_ne!(images[2], images[0], "1 against 4");
    rig.frame.set_lighting(Lighting {
        filter: false,
        ..rig.frame.lighting()
    });
    step(&mut rig, &camera);
    assert_eq!(debug::atrous_dispatches(&rig.frame), 0, "the filter off");
}

/// Whether the CPU's exact walk (`World::raycast`) finds rock on the segment from `o` to `end`,
/// and whether that rock holds `o` itself.
fn cpu_blocked(world: &svet_world::World, o: [f32; 3], end: [f32; 3]) -> (bool, bool) {
    let origin = Fixed3(o.map(|v| (f64::from(v) * FIXED_ONE as f64).round() as i64));
    let dir: [i64; 3] =
        std::array::from_fn(|k| (f64::from(end[k] - o[k]) * FIXED_ONE as f64).round() as i64);
    let hit = world.raycast(origin, dir, 256).expect("in range");
    (hit.is_some(), hit.is_some_and(|h| h.face.is_none()))
}

/// A staircase on the light box's far wall (step k over x 110 + 2k..126, y 40..62, z 2..6 +
/// 4k), synced to the rig's mirror.
fn add_steps(rig: &mut Rig) {
    for k in 0..8i64 {
        rig.writer
            .apply(&EditOp::box_(
                Fixed3([110 + 2 * k, 40, 2].map(|v| v * FIXED_ONE)),
                Fixed3([126, 62, 6 + 4 * k].map(|v| v * FIXED_ONE)),
                Mode::Fill(ROCK),
            ))
            .expect("resident");
    }
    for _ in 0..2 {
        svet_render::test_support::sync_now(&mut rig.gpu, &rig.world).expect("fits");
    }
}

/// A light 2 voxels off a surface (the fly-through's `SURFACE_GAP`) shadows as the exact ray
/// does (Plan 0058 Phase 5c): a white light of 600 two voxels off a riser of a staircase, the
/// default (coarse) shadow walk; on the first frame every hit within 24 voxels facing the
/// light is lit in the light pass exactly when the CPU's exact walk from its shadow origin
/// (half a voxel off the face) to the light finds no rock. Left out: a hit whose CPU walk
/// starts inside rock, and a grazing one (its CPU verdict flips when the light moves 0.02
/// voxel along an axis).
#[test]
fn a_light_beside_steps_shadows_as_the_exact_ray_does() {
    let Some(mut rig) = box_rig() else {
        return;
    };
    add_steps(&mut rig);
    let camera = Camera {
        position: [96.0, 46.0, 30.0].into(),
        yaw: 0.6,
        pitch: -0.5,
        vfov: 1.2,
    };
    let at = [116.0, 51.0, 20.0];
    rig.frame.set_lights(&[Light::point(at, 600.0)]);
    step(&mut rig, &camera);
    let direct = debug::read_float(&rig.device, &rig.queue, debug::direct(&rig.frame));
    let info = debug::read_rgba16u(&rig.device, &rig.queue, debug::hit_records(&rig.frame));
    let eye = camera.position.to_array();
    let (mut checked, mut wrong) = (0, Vec::new());
    for (i, p, _) in hits_of(&rig, &rig.frame) {
        // The entry face's normal: the hit record's axis (flags bits 3..4, minus one) against
        // the view ray, as `shadow_normal_of`.
        let axis = i32::from((info[i][3] >> 3) & 3) - 1;
        if axis < 0 || dist(p, at) > 24.0 {
            continue;
        }
        let mut n = [0.0f32; 3];
        n[axis as usize] = -(p[axis as usize] - eye[axis as usize]).signum();
        if (0..3).map(|k| n[k] * (at[k] - p[k])).sum::<f32>() <= 0.0 {
            continue;
        }
        let o: [f32; 3] = std::array::from_fn(|k| p[k] + n[k] * 0.5);
        let (dark, inside) = cpu_blocked(&rig.world, o, at);
        let grazing = (0..6).any(|j| {
            let mut a = at;
            a[j / 2] += if j % 2 == 0 { 0.02 } else { -0.02 };
            cpu_blocked(&rig.world, o, a).0 != dark
        });
        if inside || grazing {
            continue;
        }
        checked += 1;
        if (direct[i][3] == 0.0) != dark {
            wrong.push((p, dark));
        }
    }
    println!(
        "{checked} facing hits checked, {} against the CPU",
        wrong.len()
    );
    assert!(checked > 10_000, "{checked} hits");
    assert!(
        wrong.is_empty(),
        "{} hits disagree with the exact ray, first {:?} (CPU dark: the second)",
        wrong.len(),
        wrong.first()
    );
}

/// The widened ring rig of Plan 0058 Phase 5b, toward the window where the rings showed: the
/// light box's far wall seen square-on from (110, 32, 26), a light of 600 at (124, 32, 26)
/// (`SURFACE_GAP` 2 off it), lamp off, the identity tone map, manual exposure 16 (auto's +4 EV
/// limit, where the level settled), no light floor, and a dim white
/// light of 30 at (60, 32, 26) in every frame (the level's baked light: the wall's other
/// channels small but not zero). The final image after 32 still frames with `color` (none:
/// the dim light alone), native at 192 x 108 or FSR 2 at 1.5 from 128 x 72.
fn ring_rig_image(rig: &Rig, native: bool, color: Option<[f32; 3]>) -> Vec<u8> {
    let f = ring_rig_frame(rig, native, color);
    debug::read_rgba8(&rig.device, &rig.queue, f.target())
}

/// [`ring_rig_image`]'s frame after its 32 still frames.
fn ring_rig_frame(rig: &Rig, native: bool, color: Option<[f32; 3]>) -> svet_render::Frame {
    use svet_render::{
        exposure::Exposure,
        settings::{ToneMap, UpscalerKind},
    };
    let mut f = if native {
        box_frame(&rig.device, &rig.queue, [192, 108], [192, 108], None)
    } else {
        box_frame(
            &rig.device,
            &rig.queue,
            [128, 72],
            [192, 108],
            Some(UpscalerKind::Fsr2(
                svet_render::settings::Fsr2Settings::default(),
            )),
        )
    };
    f.set_lighting(Lighting {
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(16.0),
        light_floor: 0.0,
        ..f.lighting()
    });
    let mut lights = vec![Light::point([60.0, 32.0, 26.0], 30.0)];
    if let Some(c) = color {
        lights.push(Light {
            color: c,
            ..Light::point([124.0, 32.0, 26.0], 600.0)
        });
    }
    f.set_lights(&lights);
    let camera = Camera {
        position: [110.0, 32.0, 26.0].into(),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.2,
    };
    for _ in 0..32 {
        step_frame(rig, &mut f, &camera);
    }
    f
}

/// Phase 5b's bars on [`ring_rig_image`] for one arm and one saturated colour (its channel
/// `k`): (1) the other two channels equal the no-light frame's within 2/255 at every pixel (no
/// pink in red, no magenta in blue); (2) its own channel equals the white frame's within 2/255
/// at 99.9 % of pixels or more at native, within 4/255 at 99.5 % or more under FSR 2.
fn no_rings(rig: &Rig, native: bool, name: &str, color: [f32; 3], k: usize) -> Vec<String> {
    // The three images are independent, each on its own thread (`support::joined`).
    let (none, white, c) = std::thread::scope(|s| {
        let none = s.spawn(|| ring_rig_image(rig, native, None));
        let white = s.spawn(|| ring_rig_image(rig, native, Some([1.0; 3])));
        let c = s.spawn(|| ring_rig_image(rig, native, Some(color)));
        (
            support::joined(none),
            support::joined(white),
            support::joined(c),
        )
    });
    let px = c.len() / 4;
    let (mut other_max, mut other_n) = (0u8, 0usize);
    let (tol, share) = if native { (2, 99.9) } else { (4, 99.5) };
    let mut own_in = 0usize;
    for i in 0..px {
        for j in (0..3).filter(|&j| j != k) {
            let d = c[4 * i + j].abs_diff(none[4 * i + j]);
            other_max = other_max.max(d);
            other_n += usize::from(d > 2);
        }
        own_in += usize::from(c[4 * i + k].abs_diff(white[4 * i + k]) <= tol);
    }
    let own = own_in as f64 * 100.0 / px as f64;
    let arm = if native { "native" } else { "fsr2 1.5" };
    println!(
        "{arm} {name}: others against no light max {other_max}/255, {other_n} past 2; own channel within {tol}/255 of white at {own:.3} %"
    );
    let mut faults = Vec::new();
    if other_n > 0 {
        faults.push(format!(
            "{arm} {name}: the other channels move by up to {other_max}/255"
        ));
    }
    if own < share {
        faults.push(format!(
            "{arm} {name}: own channel within {tol}/255 of white at {own:.3} %"
        ));
    }
    faults
}

/// A saturated light near a wall draws no rings (Plan 0058 Phase 5b): red and blue, native and
/// FSR 2 at 1.5, on the widened ring rig ([`no_rings`]). The soak tier's; its gate
/// variant is red under FSR 2.
#[test]
#[ignore = "soak"]
fn a_saturated_light_near_a_wall_draws_no_rings() {
    let Some(rig) = box_rig() else {
        return;
    };
    let mut faults = Vec::new();
    for native in [true, false] {
        faults.extend(no_rings(&rig, native, "red", [1.0, 0.0, 0.0], 0));
        faults.extend(no_rings(&rig, native, "blue", [0.0, 0.0, 1.0], 2));
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// [`a_saturated_light_near_a_wall_draws_no_rings`]'s gate variant: red under FSR 2, where
/// the rings showed.
#[test]
fn a_red_light_near_a_wall_draws_no_rings_under_fsr2() {
    let Some(rig) = box_rig() else {
        return;
    };
    let faults = no_rings(&rig, false, "red", [1.0, 0.0, 0.0], 0);
    assert!(faults.is_empty(), "{faults:#?}");
}
