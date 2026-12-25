// Plan 0172 Phase 5 regression: nearby entities (`far_normal_weight < 1.0`) underneath an
// outdoor world arch overhang in sun shadow must cast sky rays and accumulate temporal sky
// visibility instead of locking to `column_estimate == 0`, and downward-facing (`-Z`) entity
// soffits must receive soft ground-reflected skylight outdoors while staying strictly black in
// a sealed unlit cave.

fn decode_hit_normal(r: &[u16; 4]) -> [f32; 3] {
    let px = (r[0] as i16) as f32 / 32767.0;
    let py = (r[1] as i16) as f32 / 32767.0;
    let z = 1.0 - px.abs() - py.abs();
    let (x, y) = if z < 0.0 {
        (
            (1.0 - py.abs()) * if px >= 0.0 { 1.0 } else { -1.0 },
            (1.0 - px.abs()) * if py >= 0.0 { 1.0 } else { -1.0 },
        )
    } else {
        (px, py)
    };
    let len = (x * x + y * y + z * z).sqrt().max(1e-6);
    [x / len, y / len, z / len]
}

fn entity_sky_overhang_rig() -> Option<(Rig, MaterialId)> {
    use svet_render::settings::{Lighting, LookSettings};
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};

    let (t, _red) = table();
    // Outdoor floor (z < 2) plus a wide overhead stone arch roof [48..76) x [16..48) x [24..28)
    // so both test entities sit strictly under the world column (`above_column == false`) and
    // in complete sun shadow while open sky surrounds the overhang on all four sides.
    let src = svet_world::FnSource(|p: [i32; 3]| {
        if p[2] < 2 {
            return ROCK;
        }
        if (48..76).contains(&p[0]) && (16..48).contains(&p[1]) && (24..28).contains(&p[2]) {
            return ROCK;
        }
        svet_world::AIR
    });
    let writer = World::generate(ChunkExtent::new([0, 0, 0], [2, 1, 1]), &src, &t)
        .into_writer()
        .0;
    let mut rig = rig_on(writer, [W, H], None)?;
    rig.frame.set_lighting(Lighting {
        filter: true,
        ..support::lights::box_lighting()
    });
    // Ensure entities at t ~ 15..25 voxels (1.5..2.5 m) have `far_normal_weight == 0.0 < 1.0`.
    rig.frame.set_look(LookSettings {
        far_normal: [0.5, 2.0],
        ..LookSettings::default()
    });
    let sun_dir = [0.05_f32, 0.05, 0.997_5];
    let len = (sun_dir[0] * sun_dir[0] + sun_dir[1] * sun_dir[1] + sun_dir[2] * sun_dir[2]).sqrt();
    let sun_dir = sun_dir.map(|v| v / len);
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    // Sun illuminance 15.0 under `Manual(1.0)` puts shaded outdoor stone into mid-grey sRGB
    // (~50-100/255), matching auto-exposed outdoor scenes while keeping exposure deterministic.
    rig.frame.set_sky(Some(Sky {
        altitude_zero_z: 2.0,
        ..Sky::new(body(sun_dir, [15.0; 3]), body([0.0, 0.0, -1.0], [0.0; 3]))
    }));
    Some((rig, ROCK))
}

fn luma_u8(rgb: [u8; 3]) -> f32 {
    0.2126 * f32::from(rgb[0]) + 0.7152 * f32::from(rgb[1]) + 0.0722 * f32::from(rgb[2])
}

fn seal_rig_into_cave_and_assert_black(rig: &mut Rig, camera: &Camera) {
    // Seal roof and all four perimeter walls in place to reuse the compiled pipelines.
    for (lo, hi) in [
        ([0, 0, 50], [128, 64, 64]),
        ([0, 0, 2], [2, 64, 50]),
        ([126, 0, 2], [128, 64, 50]),
        ([0, 0, 2], [128, 2, 50]),
        ([0, 62, 2], [128, 64, 50]),
    ] {
        support::bake::fill(&mut rig.writer, lo, hi, ROCK);
    }
    for _ in 0..4 {
        svet_render::test_support::sync_now(&mut rig.gpu, &rig.world).expect("fits");
    }
    rig.frame.reset_history();
    for _ in 0..16 {
        rig.step(camera);
    }
    let cave_img = rig.display();
    let cave_pair = svet_render::debug::read_float(
        &rig.device,
        &rig.queue,
        svet_render::debug::visibility_pair(&rig.frame),
    );
    let mut cave_entity_px = 0usize;
    for &(i, _, r) in &hits(rig) {
        if entity_hit(0)(&r) || entity_hit(1)(&r) {
            cave_entity_px += 1;
            assert_eq!(
                cave_pair[i][0], 0.0,
                "cave entity pixel {i} leaked sky visibility {}",
                cave_pair[i][0]
            );
            assert_eq!(
                rgb(&cave_img, i),
                [0, 0, 0],
                "cave entity pixel {i} leaked light {:?}",
                rgb(&cave_img, i)
            );
        }
    }
    assert!(
        cave_entity_px >= 60,
        "too few cave entity pixels checked: {cave_entity_px}"
    );
}

/// Plan 0172 Phase 5 regression: a tilted pier and a floating arch block placed `< 3 m`
/// (`far_normal_weight == 0.0 < 1.0`) underneath an outdoor stone arch overhang in sun shadow
/// receive smooth non-zero ambient skylight on both side/top faces under the overhang and on
/// downward-facing `-Z` soffits (zero `#000000` blackout), while the identical scene sealed
/// into an unlit cave stays strictly black (`0.0` sky visibility, `RGB == (0, 0, 0)`).
#[test]
fn near_entities_under_overhang_and_downward_soffits_receive_ambient_sky_only_outdoors() {
    let camera = Camera {
        position: [38.0, 32.0, 10.0].into(),
        yaw: 0.0,
        pitch: 0.06,
        vfov: 1.2,
    };

    // 1. Outdoor arch overhang: entities are under `above_column == false` and sun-shadowed.
    let Some((mut rig, stone)) = entity_sky_overhang_rig() else {
        return;
    };
    let pier = block([6, 6, 8], stone, 1);
    let lintel = block([8, 8, 4], stone, 1);
    draw(
        &mut rig,
        &[
            (
                pier.clone(),
                posed(&pier, [60.0, 26.0, 7.0], entities::turn(0, 0.44)),
            ),
            (
                lintel.clone(),
                posed(&lintel, [60.0, 37.0, 16.0], Quat::IDENTITY),
            ),
        ],
    );
    rig.frame.reset_history();
    for _ in 0..16 {
        rig.step(&camera);
    }

    let img = rig.display();
    let vis = svet_render::debug::read_rgba8(
        &rig.device,
        &rig.queue,
        svet_render::debug::visibility_samples(&rig.frame),
    );
    let pair = svet_render::debug::read_float(
        &rig.device,
        &rig.queue,
        svet_render::debug::visibility_pair(&rig.frame),
    );
    let dir = direct_acc(&rig.device, &rig.queue, &rig.frame);
    let all_hits = hits(&rig);

    let mut pier_luma = Vec::new();
    let mut pier_pair = Vec::new();
    let mut soffit_luma = Vec::new();
    let mut soffit_pair = Vec::new();

    for &(i, p, r) in &all_hits {
        if entity_hit(0)(&r) {
            // Confirm under the overhang and in sun shadow (`direct == 0`).
            assert!(
                (48.0..76.0).contains(&p[0]) && (16.0..48.0).contains(&p[1]),
                "pier hit {p:?} outside overhang footprint"
            );
            assert!(
                dir[i] < 1e-3,
                "pier hit {p:?} expected in sun shadow, got direct {}",
                dir[i]
            );
            assert_ne!(vis[4 * i + 3], 0, "pier pixel {i} missing sky cast flag");
            pier_pair.push(pair[i][0]);
            pier_luma.push(luma_u8(rgb(&img, i)));
        } else if entity_hit(1)(&r) {
            let n = decode_hit_normal(&r);
            if n[2] < -0.9 {
                assert_ne!(vis[4 * i + 3], 0, "soffit pixel {i} missing sky cast flag");
                soffit_pair.push(pair[i][0]);
                soffit_luma.push(luma_u8(rgb(&img, i)));
            }
        }
    }

    assert!(
        pier_luma.len() >= 40,
        "too few tilted-pier pixels under overhang: {}",
        pier_luma.len()
    );
    assert!(
        soffit_luma.len() >= 20,
        "too few -Z soffit pixels on floating lintel: {}",
        soffit_luma.len()
    );

    pier_luma.sort_by(f32::total_cmp);
    pier_pair.sort_by(f32::total_cmp);
    soffit_luma.sort_by(f32::total_cmp);
    soffit_pair.sort_by(f32::total_cmp);

    let med = |v: &[f32]| v[v.len() / 2];
    println!(
        "outdoor under-overhang pier ({} px): pair med {:.3}, luma min {:.1} med {:.1}; \
         -Z soffit ({} px): pair med {:.3}, luma min {:.1} med {:.1}",
        pier_luma.len(),
        med(&pier_pair),
        pier_luma[0],
        med(&pier_luma),
        soffit_luma.len(),
        med(&soffit_pair),
        soffit_luma[0],
        med(&soffit_luma),
    );
    assert!(
        med(&pier_pair) > 0.25,
        "tilted pier under overhang stuck dark: pair med {:.3}",
        med(&pier_pair)
    );
    assert!(
        pier_luma[0] > 20.0 && med(&pier_luma) > 45.0,
        "tilted pier under overhang has black pixels: min {:.1}, med {:.1}",
        pier_luma[0],
        med(&pier_luma)
    );
    assert!(
        med(&soffit_pair) > 0.20,
        "floating arch -Z soffit sky probe dark: pair med {:.3}",
        med(&soffit_pair)
    );
    assert!(
        soffit_luma[0] > 12.0 && med(&soffit_luma) > 18.0,
        "floating arch -Z soffit has black outline: min {:.1}, med {:.1}",
        soffit_luma[0],
        med(&soffit_luma)
    );

    // 2. Seal the same world into an unlit cave with identical Sky + Lighting: zero sky leak.
    seal_rig_into_cave_and_assert_black(&mut rig, &camera);
}

/// Regression: an articulated `.rig` (`walker.rig`) posed mid-stride (`walk`, tick 10) under
/// outdoor sun + sky has overlapping rotated hip and shoulder joints; shadow and sky rays
/// leaving those entity surfaces must skip the `t == 0` initial solid run of an interpenetrating
/// sibling part (`entity_skip_origin_solid`) so zero pixels on the walker collapse to pitch-black
/// joint patches.
#[test]
fn walker_mid_stride_has_no_black_joint_overlap_pixels() {
    use svet_render::settings::{Lighting, LookSettings};
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};

    let (t, _) = table();
    let floor = svet_world::FnSource(|p: [i32; 3]| if p[2] < 2 { ROCK } else { svet_world::AIR });
    let writer = World::generate(ChunkExtent::new([0, 0, 0], [2, 1, 1]), &floor, &t)
        .into_writer()
        .0;
    let Some(mut rig) = rig_on(writer, [W, H], None) else {
        return;
    };
    rig.frame.set_lighting(Lighting {
        filter: true,
        ..support::lights::box_lighting()
    });
    rig.frame.set_look(LookSettings {
        far_normal: [0.5, 2.0],
        ..LookSettings::default()
    });
    let sun_dir = [-0.45_f32, -0.35, 0.82];
    let len = (sun_dir[0] * sun_dir[0] + sun_dir[1] * sun_dir[1] + sun_dir[2] * sun_dir[2]).sqrt();
    let sun_dir = sun_dir.map(|v| v / len);
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    rig.frame.set_sky(Some(Sky {
        altitude_zero_z: 2.0,
        ..Sky::new(body(sun_dir, [15.0; 3]), body([0.0, 0.0, -1.0], [0.0; 3]))
    }));

    let (model, stride) = library::load_walker_clip(&rig.world.materials(), "walk", 10);
    let feet = [64.0, 32.0, 2.0];
    let camera = Camera {
        position: [44.0, 24.0, 14.0].into(),
        yaw: (32.0_f32 - 24.0).atan2(64.0 - 44.0),
        pitch: -0.18,
        vfov: 0.9,
    };
    let pose = flythrough::viewer::placed(
        &stride,
        feet,
        entities::facing(feet, camera.position.to_array()),
    );
    draw(&mut rig, &[(model, pose)]);
    rig.frame.reset_history();
    for _ in 0..16 {
        rig.step(&camera);
    }

    let img = rig.display();
    let all_hits = hits(&rig);
    let mut walker_luma = Vec::new();
    let mut black_px = Vec::new();
    for &(i, p, r) in &all_hits {
        if !world_hit(&r) {
            let c = rgb(&img, i);
            let y = luma_u8(c);
            walker_luma.push(y);
            if y < 8.0 {
                black_px.push((i, p, c, y));
            }
        }
    }
    walker_luma.sort_by(f32::total_cmp);
    assert!(
        walker_luma.len() >= 150,
        "too few walker pixels visible: {}",
        walker_luma.len()
    );
    let med = walker_luma[walker_luma.len() / 2];
    println!(
        "walker mid-stride ({} px): luma min {:.1}, p05 {:.1}, med {:.1}, black(<8)={}",
        walker_luma.len(),
        walker_luma[0],
        walker_luma[walker_luma.len() / 20],
        med,
        black_px.len(),
    );
    assert!(
        black_px.is_empty(),
        "walker mid-stride has {} pitch-black joint-overlap pixels (first 5: {:?})",
        black_px.len(),
        &black_px[..black_px.len().min(5)]
    );
}

