//! The far field's sun light: the far wall's shadow on the ground, the key's stillness, the
//! sun term's updates and its read (re-pointed at the prefiltered store, ADR-0112), and the
//! store's bake and read on a step and a ledge (Plan 0033 Phases 6 and 7).

use super::*;

/// Plan 0033 Phase 6's far wall: x 4000..4200, |y| < 2000, z 0..1000 voxels, aligned to every
/// level's cells.
const FAR_WALL: ([i32; 3], [i32; 3]) = ([4000, -2000, 0], [4200, 2000, 1000]);

/// `r_full` 4 and `r_clip` 22: level 1 from 128 voxels (the hard switch at 96), `s_2` 2560,
/// `s_3` 5120 and the far limit `(22 - 2) 64 8` = 10 240.
const WALL_SWITCH: [f32; 6] = [SWITCH_1, 2560.0, 5120.0, f32::MAX, f32::MAX, 10240.0];

/// The plane with [`FAR_WALL`], the near store over [`NEAR`] and the three levels generated
/// over what the views and the horizon toward +x cross: |y| under 1024 voxels, x from the eye
/// to each level's window's end (`r_clip` 22) and z to the wall's top. Level 3 reaches z 1536,
/// over the cameras at z 1500.5: a ray from an eye in an absent entry of the coarsest level
/// crosses it first and carries the far haze (Plan 0141 Phase 5), so no far hit would show.
fn wall_world() -> World {
    wall_world_from([-4, -2, -1])
}

/// [`wall_world`] with each level's clip chunks generated from x `west[k - 1]` (its chunks).
fn wall_world_from(west: [i32; 3]) -> World {
    let source = PlaneBoxSource::new(GROUND).with_box(FAR_WALL.0, FAR_WALL.1, GROUND);
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    for (k, lo, hi) in [
        (1, [west[0], -8, -1], [23, 8, 8]),
        (2, [west[1], -4, -1], [23, 4, 4]),
        (3, [west[2], -2, -1], [21, 2, 3]),
    ] {
        world.generate_clip(k, ChunkExtent::new(lo, hi), MipRule::Half, &source, 4);
    }
    world
}

/// The sun's direction `el` degrees up from +x.
fn sun_from_x(el: f32) -> [f32; 3] {
    let e = el.to_radians();
    [e.cos(), 0.0, e.sin()]
}

/// `rig`'s frame under the sun `el` degrees up from +x (no moon), the lamp off, manual
/// exposure, the far normal's default band (so a face of a voxel under 6 pixels takes the far
/// estimate), its history dropped and its sun term computed.
pub(super) fn set_sun(rig: &mut FarRig, el: f32) {
    set_sun_dir(rig, sun_from_x(el));
}

/// [`set_sun`] with the sun toward the unit `dir`; the tiles the drain wrote.
fn set_sun_dir(rig: &mut FarRig, dir: [f32; 3]) -> u32 {
    use svet_render::settings::LookSettings;
    rig.frame.set_look(LookSettings {
        far_normal: LookSettings::DEFAULT_FAR_NORMAL,
        ..LookSettings::default()
    });
    rig.frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        exposure: svet_render::exposure::Exposure::Manual(4.0),
        ..svet_render::settings::Lighting::default()
    });
    turn_sun(rig, dir);
    rig.frame.reset_history();
    // The sun term run to empty, as `Run::place_far` runs it at the pre-roll's end (ADR-0112).
    let run = rig.frame.drain_sun_terms(&rig.gpu, EYE);
    println!("sun {dir:?}: sun term drained {run:?}");
    run.tiles
}

/// The sky of `rig`'s frame with the sun toward the unit `dir` (no moon), and nothing else
/// changed: no history dropped, no sun term computed.
fn turn_sun(rig: &mut FarRig, dir: [f32; 3]) {
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    rig.frame.set_sky(Some(Sky {
        altitude_zero_z: 0.0,
        ..Sky::new(body(dir, [1.0; 3]), body([-1.0, 0.0, -0.2], [0.0; 3]))
    }));
}

/// The key slot's value (`pair.wgsl`'s `key_slot_decode`): a mean in 0..1, a record as
/// `-1 - v`, the horizon as `2 + v`, a fade as `4 + v`; `None` between them.
fn key_slot(y: f32) -> Option<f32> {
    let e = 1.0 / 512.0;
    [(0.0, false), (-2.0, true), (2.0, false), (4.0, false)]
        .into_iter()
        .find(|&(lo, _)| y >= lo - e && y <= lo + 1.0 + e)
        .map(|(lo, record)| if record { -1.0 - y } else { y - lo }.clamp(0.0, 1.0))
}

/// One pixel of a frame of [`key_frame`]: its hit, normal and level, and its key slot's raw
/// value.
struct KeyPx {
    p: [f32; 4],
    n: [f32; 3],
    level: u16,
    found: bool,
    slot: f32,
}

/// `frames` frames of `rig` from `camera` (the lighting at the full size), the last one's
/// pixels.
fn key_frame(rig: &mut FarRig, camera: &svet_render::Camera, frames: usize) -> Vec<KeyPx> {
    for _ in 0..frames {
        rig.frame
            .render_once(&rig.gpu, camera, &LightSettings::default());
    }
    let (d, q) = (&rig.device, &rig.queue);
    let pos = svet_render::debug::read_rgba32f(d, q, svet_render::debug::hit_positions(&rig.frame));
    let info = svet_render::debug::read_rgba16u(d, q, svet_render::debug::hit_records(&rig.frame));
    let pair =
        svet_render::debug::read_rgba16f(d, q, svet_render::debug::visibility_pair(&rig.frame));
    assert_eq!(pos.len(), pair.len(), "the lighting at the full size");
    pos.iter()
        .zip(&info)
        .zip(&pair)
        .map(|((p, r), g)| KeyPx {
            p: *p,
            n: svet_render::test_support::octa16_normal(r[0], r[1]),
            level: (r[3] >> 7) & 7,
            found: r[3] & 1 != 0,
            slot: g[1],
        })
        .collect()
}

/// The rig of [`wall_world`]: levels 1 to 3 placed around the eye at `r_clip` 22, drawn when
/// `on`, under the sun `el` degrees up from +x.
fn wall_rig(world: &World, on: bool, el: f32) -> Option<FarRig> {
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let mut rig = rig_at(world, on, &place, WALL_SWITCH)?;
    set_sun(&mut rig, el);
    Some(rig)
}

/// The eye looking +x and down at the ground before it.
fn ground_camera() -> svet_render::Camera {
    svet_render::Camera {
        pitch: -0.4,
        ..camera_looking_x(EYE)
    }
}

/// The key visibility of every ground pixel (z = 0, normal +z) with hit x in [0, 500): the
/// pixel's level and its decoded slot.
fn ground_keys(px: &[KeyPx]) -> Vec<(u16, Option<f32>)> {
    px.iter()
        .filter(|x| {
            x.found
                && (0.0..500.0).contains(&x.p[0])
                && x.p[2].abs() < 1e-3
                && near(x.n, [0.0, 0.0, 1.0])
        })
        .map(|x| (x.level, key_slot(x.slot)))
        .collect()
}

/// Plan 0033 Phase 6 bar 1: a far wall shadows the ground at the camera. The wall's top stands
/// over the ground from x = 4000 - 1000 / tan(el): from -1671 at 10 degrees, from 2268 at 30.
/// So every ground pixel with hit x in [0, 500), near or far, reads a key visibility of 0 at 10
/// degrees, and non-zero at 30 degrees and at 10 with the far field off. The wall is 200 voxels
/// thick, under the last steps' spacing: a march that steps over it reads it lit.
///
/// About 64 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn a_far_wall_shadows_the_ground_at_the_camera() {
    let world = wall_world();
    for (on, el, shadowed) in [
        (true, 10.0, true),
        (true, 30.0, false),
        (false, 10.0, false),
    ] {
        let Some(mut rig) = wall_rig(&world, on, el) else {
            return;
        };
        let keys = ground_keys(&key_frame(&mut rig, &ground_camera(), 2));
        let by_level = (0..4u16)
            .map(|k| keys.iter().filter(|x| x.0 == k).count())
            .collect::<Vec<_>>();
        let lit = keys.iter().filter(|x| x.1.is_some_and(|v| v > 0.0)).count();
        let none = keys.iter().filter(|x| x.1.is_none()).count();
        println!(
            "far field {on}, sun {el}: ground px in x 0..500 {} (by level {by_level:?}), lit {lit}, no key slot {none}",
            keys.len()
        );
        assert!(keys.len() > 2000, "{} ground pixels", keys.len());
        assert_eq!(none, 0, "ground pixels with no key slot");
        if on {
            assert!(by_level[1] > 500, "level-1 ground pixels {by_level:?}");
        }
        if shadowed {
            assert_eq!(lit, 0, "lit ground pixels of {}", keys.len());
        } else {
            assert_eq!(lit, keys.len(), "lit ground pixels");
        }
    }
}

/// [`a_far_top_face_does_not_shadow_itself`]'s vertical field of view, radians: the top's
/// 0.0059 rad over about half the rows.
const TOP_VFOV: f32 = 0.012;

/// Plan 0033 Phase 6 bar 2: a far top face does not shadow itself. From (0.5, 0.5, 1500.5)
/// looking at [`FAR_WALL`]'s top (z = 1000, normal +z, level-2 hits) under the sun 10 degrees
/// up from +x, every top pixel is lit. The top spans 0.0059 rad of pitch from there (500.5 over
/// 4000 to 4200 voxels), under one row at the rig's field of view, so the view narrows to
/// [`TOP_VFOV`] about the top's centre.
///
/// About 24 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn a_far_top_face_does_not_shadow_itself() {
    let world = wall_world();
    let Some(mut rig) = wall_rig(&world, true, 10.0) else {
        return;
    };
    let eye = [0.5, 0.5, 1500.5];
    let camera = svet_render::Camera {
        pitch: -(500.5f32 / 4099.5).atan(),
        vfov: TOP_VFOV,
        ..camera_looking_x(eye)
    };
    let px = key_frame(&mut rig, &camera, 2);
    let top: Vec<&KeyPx> = px
        .iter()
        .filter(|x| x.found && (x.p[2] - 1000.0).abs() < 1e-3 && x.n[2] > 0.99)
        .collect();
    let levels = (0..4u16)
        .map(|k| top.iter().filter(|x| x.level == k).count())
        .collect::<Vec<_>>();
    let lit = top
        .iter()
        .filter(|x| key_slot(x.slot).is_some_and(|v| v > 0.0))
        .count();
    println!("top pixels {} (by level {levels:?}), lit {lit}", top.len());
    assert!(top.len() > 500, "{} top pixels", top.len());
    assert_eq!(levels[2], top.len(), "every top pixel a level-2 hit");
    assert_eq!(lit, top.len(), "lit top pixels");
}

/// Plan 0033 Phase 6 bar 3: the probe rays walk no clip level. In Phase 1's scene with the lamp
/// and its bounce on, the probe volume's bytes are equal with level 1 resident and drawn and
/// with no clip level.
///
/// About 20 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn probe_rays_walk_no_clip_level() {
    let world = far_world();
    let mut volumes = Vec::new();
    for levels in [1u8, 0] {
        let Some(mut rig) = far_rig(&world, true, levels) else {
            return;
        };
        rig.frame.set_lighting(svet_render::settings::Lighting {
            lamp: true,
            lamp_bounce: true,
            lamp_reach: 0.0,
            ..rig.frame.lighting()
        });
        let camera = svet_render::Camera {
            pitch: -0.4,
            ..camera_looking_x(EYE)
        };
        for _ in 0..8 {
            rig.frame
                .render_once(&rig.gpu, &camera, &LightSettings::at_eye());
        }
        let data = rig.frame.probes().data();
        let bytes = svet_render::debug::read_buffer(&rig.device, &rig.queue, data, 0, data.size());
        let traced = svet_render::debug::traced_probe_rays(&rig.frame);
        println!(
            "levels {levels}: probe bytes {}, non-zero {}, rays traced {traced}",
            bytes.len(),
            bytes.iter().filter(|&&b| b != 0).count()
        );
        assert!(traced > 0, "no probe ray traced");
        volumes.push(bytes);
    }
    assert!(
        volumes[0] == volumes[1],
        "the probe volume with level 1 against none"
    );
}

/// Plan 0033 Phase 6 bars 4 and 5: in bar 1's scene under the sun 10 degrees up with the store
/// baked and counted, no face misses it and every clip pixel's emissive sample is 0; at the still
/// camera two consecutive frames' key slots are bit-equal on every far record (the horizon
/// over the column tiles, no ray and no history).
///
/// About 27 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn far_keys_are_still_and_the_store_rule_holds_with_the_sky() {
    let world = wall_world();
    let Some(mut rig) = wall_rig(&world, true, 10.0) else {
        return;
    };
    bake_around(
        &mut rig.gpu,
        &mut rig.frame,
        &world,
        EYE.map(|v| v as i32),
        4,
        64,
    );
    rig.frame.light_mut().set_count_store(true);
    let camera = ground_camera();
    let a = key_frame(&mut rig, &camera, 2);
    let stats = rig.frame.light().read_store_stats();
    let light = svet_render::debug::read_float(
        &rig.device,
        &rig.queue,
        svet_render::debug::irradiance(&rig.frame),
    );
    let b = key_frame(&mut rig, &camera, 1);
    let mut far = 0;
    for (i, x) in b.iter().enumerate() {
        if x.found && x.level > 0 {
            far += 1;
            assert_eq!(
                [light[i][0], light[i][1], light[i][2]],
                [0.0; 3],
                "pixel {i}'s emissive sample"
            );
        }
    }
    let far_differ = a
        .iter()
        .zip(&b)
        .filter(|(x, y)| x.found && x.level > 0 && x.slot.to_bits() != y.slot.to_bits())
        .count();
    let differ = a
        .iter()
        .zip(&b)
        .filter(|(x, y)| x.slot.to_bits() != y.slot.to_bits())
        .count();
    println!(
        "missing {}, far pixels {far}, far key slots differing {far_differ}, all key slots differing {differ}",
        stats.missing
    );
    assert_eq!(stats.missing, 0, "store_missing");
    assert!(far > 1000, "{far} far pixels");
    assert_eq!(
        far_differ, 0,
        "far key slots differing between two still frames"
    );
}

/// Plan 0033 Phase 6 bar 6's ground plane with a wall at x 576..640, |y| < 2000, z 0..640
/// inside the mirror window, no clip level: the near store over x -6..11, y -2..2, z -1..10
/// chunks.
fn near_wall_world() -> World {
    let source = PlaneBoxSource::new(GROUND).with_box([576, -2000, 0], [640, 2000, 640], GROUND);
    World::generate(
        ChunkExtent::new([-6, -2, -1], [11, 2, 10]),
        &source,
        &cave_table(),
    )
}

/// Plan 0033 Phase 6 bar 6 (updated for ADR-0122): a caster past 512 voxels shadows inside the
/// window. The ground pixels with hit x in [0, 60) see the wall's top edge at a tangent of 1.11 to
/// 1.24: their unified 3D sun visibility (`visibility_pair.g` in `[0.0, 1.0]`) reads `<= 0.02` on
/// all of them under the sun 45 degrees up from +x and `>= 0.85` on all at 55 degrees (1.43).
///
/// About 14 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn a_caster_past_512_voxels_shadows_inside_the_window() {
    let world = near_wall_world();
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 0,
        clip_window: 0,
        clip_records: 0,
        budget: 256 << 20,
    };
    let camera = svet_render::Camera {
        pitch: -0.6,
        ..camera_looking_x([-40.5, 0.5, 40.5])
    };
    for (el, shadowed) in [(45.0, true), (55.0, false)] {
        let Some(mut rig) = rig_at(&world, false, &place, [f32::MAX; 6]) else {
            return;
        };
        set_sun(&mut rig, el);
        let px = key_frame(&mut rig, &camera, 2);
        let ground: Vec<&KeyPx> = px
            .iter()
            .filter(|x| {
                x.found
                    && (0.0..60.0).contains(&x.p[0])
                    && x.p[2].abs() < 1e-3
                    && near(x.n, [0.0, 0.0, 1.0])
            })
            .collect();
        let in_range = ground
            .iter()
            .filter(|x| (0.0..=1.0).contains(&x.slot))
            .count();
        let shadowed_px = ground.iter().filter(|x| x.slot <= 0.02).count();
        let lit = ground.iter().filter(|x| x.slot >= 0.85).count();
        println!(
            "sun {el}: ground px in x 0..60 {}, in [0,1] {in_range}, shadowed {shadowed_px}, lit {lit}",
            ground.len()
        );
        assert!(ground.len() > 200, "{} ground pixels", ground.len());
        assert_eq!(
            in_range,
            ground.len(),
            "every pixel's key visibility in [0.0, 1.0]"
        );
        if shadowed {
            assert_eq!(
                shadowed_px,
                ground.len(),
                "shadowed ground pixels at {el} degrees (lit {lit})"
            );
        } else {
            assert_eq!(
                lit,
                ground.len(),
                "lit ground pixels at {el} degrees (shadowed {shadowed_px})"
            );
        }
    }
}

/// Plan 0153 Phase 2: a far canyon floor and wall past `switch_t[0]` flanked by taller
/// `level_columns` walls reads strictly lower sky visibility (`<= 0.70`) than an open plateau
/// (`>= 0.95`). Uses `Sky::uniform(1.0)` and a compact single-clip-level world (< 9 s lavapipe).
#[test]
fn far_canyon_reads_lower_sky_visibility_than_open_plateau() {
    use svet_render::sky::Sky;
    let source = PlaneBoxSource::new(GROUND)
        .with_box([128, -128, 0], [384, -32, 160], GROUND)
        .with_box([128, 32, 0], [384, 128, 160], GROUND);
    let world = World::generate(
        ChunkExtent::new([-1, -1, -1], [1, 1, 1]),
        &source,
        &cave_table(),
    );
    world.generate_clip(
        1,
        ChunkExtent::new([-3, -1, -1], [3, 1, 2]),
        MipRule::Half,
        &source,
        4,
    );
    let eye = [0.5f32, 0.5, 40.5];
    let Some((device, queue)) = software_device(64 << 20) else {
        return;
    };
    let switch = [64.0, f32::MAX, f32::MAX, f32::MAX, f32::MAX, 1.0e9];
    let cfg = GpuWorldConfig {
        budget_bytes: 64 << 20,
        clip_window: 8,
        clip_records: 256,
        clip_quads: 1 << 16,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(eye.map(|v| v as i32)));
    gpu.set_far(1, switch);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("the mirror fits")
        .pending_chunks
        > 0
        || svet_render::debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
    {}
    let mut frame = Frame::new(&device, &queue, 64, 36);
    frame.set_far_field(true, switch);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        filter: false,
        exposure: svet_render::exposure::Exposure::Manual(1.0),
        ..svet_render::settings::Lighting::default()
    });
    frame.set_sky(Some(Sky::uniform(1.0)));
    let sample_sky = |frame: &mut Frame, yaw: f32| -> (Vec<f32>, Vec<f32>) {
        let cam = svet_render::Camera {
            yaw,
            pitch: -0.2,
            ..camera_looking_x(eye)
        };
        frame.reset_history();
        frame.render_once(&gpu, &cam, &LightSettings::default());
        use svet_render::debug::{
            hit_positions, hit_records, read_rgba16f, read_rgba16u, read_rgba32f, visibility_pair,
        };
        let pos = read_rgba32f(&device, &queue, hit_positions(frame));
        let info = read_rgba16u(&device, &queue, hit_records(frame));
        let pair = read_rgba16f(&device, &queue, visibility_pair(frame));
        let (mut floor, mut wall) = (Vec::new(), Vec::new());
        for ((p, r), g) in pos.iter().zip(&info).zip(&pair) {
            if r[3] & 1 == 0 || (r[3] >> 7) & 7 == 0 || p[3] < switch[0] + 64.0 {
                continue;
            }
            let n = svet_render::test_support::octa16_normal(r[0], r[1]);
            if p[2].abs() < 2.0 && n[2] > 0.8 {
                if ((160.0..360.0).contains(&p[0]) && p[1].abs() < 28.0)
                    || ((-360.0..-128.0).contains(&p[0]) && p[1].abs() < 100.0)
                {
                    floor.push(g[0]);
                }
            } else if (160.0..360.0).contains(&p[0])
                && (12.0..140.0).contains(&p[2])
                && n[1].abs() > 0.6
            {
                wall.push(g[0]);
            }
        }
        (floor, wall)
    };
    let (canyon_floor, canyon_wall) = sample_sky(&mut frame, 0.0);
    let (plateau_floor, _) = sample_sky(&mut frame, std::f32::consts::PI);
    let mean = |v: &[f32]| v.iter().copied().sum::<f32>() / v.len().max(1) as f32;
    let (cf, cw, pf) = (
        mean(&canyon_floor),
        mean(&canyon_wall),
        mean(&plateau_floor),
    );
    println!(
        "far sky visibility: canyon floor {cf:.3} ({} px), canyon wall {cw:.3} ({} px), open plateau {pf:.3} ({} px)",
        canyon_floor.len(),
        canyon_wall.len(),
        plateau_floor.len()
    );
    assert!(canyon_floor.len() >= 15 && canyon_wall.len() >= 30 && plateau_floor.len() >= 30);
    assert!(cf <= 0.70, "canyon floor sky {cf:.3} > 0.70");
    assert!(cw <= 0.45, "canyon wall sky {cw:.3} > 0.45");
    assert!(pf >= 0.95, "open plateau sky {pf:.3} < 0.95");
    assert!(
        cf < pf,
        "canyon floor {cf:.3} not strictly below plateau {pf:.3}"
    );
}
