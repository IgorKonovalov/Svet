// `gpu_entities`'s sun shadow tests (Plan 0140, ADR-0117), included by `gpu_entities.rs` (kept
// apart for the file-size cap).

/// The sun of the sun-shadow rig: a unit direction about 43 degrees up, mostly along -x, so the
/// shadow falls toward the motion camera, in front of the block.
const SUN: [f32; 3] = [-0.688_247_2, 0.229_415_73, 0.688_247_2];

/// The sun-shadow rig's block: an 8-voxel cube centred here, 6 voxels over the floor.
const SUN_BLOCK: [f32; 3] = [60.0, 32.0, 12.0];

/// An open floor (rock below z 2 over the box's chunks) under a sun toward `sun` alone, no sky
/// ray, the filter off, and `lighting` over [`support::lights::box_lighting`].
fn sun_rig_under(
    sun: [f32; 3],
    lighting: impl FnOnce(&mut svet_render::settings::Lighting),
) -> Option<(Rig, MaterialId)> {
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
    let (t, red) = table();
    let floor = svet_world::FnSource(|p: [i32; 3]| if p[2] < 2 { ROCK } else { svet_world::AIR });
    let (writer, _residency) =
        World::generate(ChunkExtent::new([0, 0, 0], [2, 1, 1]), &floor, &t).into_writer();
    let mut rig = rig_on(writer, [W, H], None)?;
    let mut l = svet_render::settings::Lighting {
        filter: false,
        ..support::lights::box_lighting()
    };
    rig.frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    lighting(&mut l);
    rig.frame.set_lighting(l);
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    rig.frame.set_sky(Some(Sky {
        altitude_zero_z: 2.0,
        ..Sky::new(body(sun, [1.0; 3]), body([0.0, 0.0, -1.0], [0.0; 3]))
    }));
    Some((rig, red))
}

/// [`sun_rig_under`] [`SUN`], the key ray at the disc's centre wherever one is cast
/// (`LightHooks::key_no_jitter`: the frame after a history reset casts it).
fn sun_rig(
    lighting: impl FnOnce(&mut svet_render::settings::Lighting),
) -> Option<(Rig, MaterialId)> {
    let (mut rig, red) = sun_rig_under(SUN, lighting)?;
    rig.frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            key_no_jitter: true,
            sky_rays_off: true,
            ..Default::default()
        });
    Some((rig, red))
}

/// Whether the sun's centre ray from floor point `p` (from half a voxel above it, as the light
/// pass starts it) meets an 8-voxel cube at one of `cubes`.
fn sun_shadowed(p: [f32; 3], cubes: &[[f32; 3]]) -> bool {
    let o = [p[0], p[1], p[2] + 0.5];
    let far: [f32; 3] = std::array::from_fn(|k| o[k] + SUN[k] * 512.0);
    cubes
        .iter()
        .any(|&c| segment_meets(o, far, cube_box(c, 0.0)))
}

/// The floor pixels of the last frame against the cubes' silhouette projected along the sun:
/// (pixel, in the silhouette, on its edge), the edge a pixel with an 8-neighbour (a floor
/// pixel) on the other side of the silhouette.
fn sun_reference(rig: &Rig, cubes: &[[f32; 3]]) -> Vec<(usize, bool, bool)> {
    let mut inside = vec![None; (W * H) as usize];
    for (i, p, r) in hits(rig) {
        if world_hit(&r) && on_floor(p) {
            inside[i] = Some(sun_shadowed(p, cubes));
        }
    }
    let at = |x: i64, y: i64| {
        (x >= 0 && y >= 0 && x < i64::from(W) && y < i64::from(H))
            .then(|| inside[(y * i64::from(W) + x) as usize])
            .flatten()
    };
    (0..inside.len())
        .filter_map(|i| {
            let s = inside[i]?;
            let (x, y) = ((i as u32 % W) as i64, (i as u32 / W) as i64);
            let edge = (-1..=1)
                .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                .any(|(dx, dy)| at(x + dx, y + dy).is_some_and(|n| n != s));
            Some((i, s, edge))
        })
        .collect()
}

/// Frames [`sun_rig`]'s tests draw after a history reset before they read: the first casts
/// the key ray at every face (its history is invalid), from the second the far estimate
/// answers a floor face with no ray and the entities' walk takes its share.
const SUN_FRAMES: usize = 4;

/// The accumulated direct part of the [`SUN_FRAMES`]th frame after a history reset.
fn sun_frame(rig: &mut Rig, camera: &Camera) -> Vec<f32> {
    rig.frame.reset_history();
    for _ in 0..SUN_FRAMES {
        rig.step(camera);
    }
    direct_acc(&rig.device, &rig.queue, &rig.frame)
}

/// Plan 0140 Phase 4: an 8-voxel cube 6 voxels over an open floor under the sun at 45
/// degrees, the default `Lighting` (`EntitySunShadow::Hard`): the unified 3D sun walk (ADR-0122)
/// plus the entities' walk toward the disc's centre. On the [`SUN_FRAMES`]th frame
/// after a history reset, every floor pixel off the silhouette's one-pixel edge band reads a
/// direct part of exactly 0 inside the block's silhouette projected along the sun, and
/// outside it exactly the value of the same frame drawn with no entity (which is over 0). Off
/// the band 79 floor pixels are in the silhouette and 8061 outside it; 96 are on it. With the
/// row `off` every one of the 79 reads the no-entity frame's value: the shadow is the walk's.
#[test]
fn an_entity_casts_a_sun_shadow_on_the_floor() {
    let Some((mut rig, red)) = sun_rig(|_| {}) else {
        return;
    };
    let camera = motion_camera();
    let open = sun_frame(&mut rig, &camera);
    let cube = block([8; 3], red, 1);
    draw(
        &mut rig,
        &[(cube.clone(), posed(&cube, SUN_BLOCK, Quat::IDENTITY))],
    );
    let e = sun_frame(&mut rig, &camera);
    rig.frame.set_lighting(svet_render::settings::Lighting {
        entity_sun_shadow: svet_render::settings::EntitySunShadow::Off,
        ..rig.frame.lighting()
    });
    let off = sun_frame(&mut rig, &camera);
    let (mut dark, mut lit, mut band) = (0usize, 0usize, 0usize);
    for (i, inside, edge) in sun_reference(&rig, &[SUN_BLOCK]) {
        if edge {
            band += 1;
        } else if inside {
            dark += 1;
            assert_eq!(e[i], 0.0, "pixel {i} is in the silhouette");
            assert_eq!(off[i], open[i], "pixel {i} with the row off");
        } else {
            lit += 1;
            assert!(open[i] > 0.0, "pixel {i} is in the sun with no entity");
            assert_eq!(e[i], open[i], "pixel {i} is outside the silhouette");
        }
    }
    println!("{dark} dark, {lit} lit, {band} on the edge band");
    assert_eq!(
        (dark, lit, band),
        (79, 8061, 96),
        "the floor pixels in the silhouette, outside it and on the band"
    );
}

/// Plan 0140 Phase 4: the same cube, still, under the default `Lighting` with the key ray's
/// jitter on: the accumulated direct part of two successive frames is byte-equal at every
/// world pixel (the walk draws no random number and keeps no history), and some floor pixel
/// reads 0 in both.
#[test]
fn a_still_entitys_sun_shadow_is_the_same_every_frame() {
    let Some((mut rig, red)) = sun_rig_under(SUN, |_| {}) else {
        return;
    };
    let camera = motion_camera();
    let cube = block([8; 3], red, 1);
    draw(
        &mut rig,
        &[(cube.clone(), posed(&cube, SUN_BLOCK, Quat::IDENTITY))],
    );
    let a = sun_frame(&mut rig, &camera);
    rig.step(&camera);
    let b = direct_acc(&rig.device, &rig.queue, &rig.frame);
    let (mut world, mut dark) = (0usize, 0usize);
    for (i, p, r) in hits(&rig) {
        if !world_hit(&r) {
            continue;
        }
        world += 1;
        dark += usize::from(on_floor(p) && a[i] == 0.0);
        assert_eq!(
            a[i].to_bits(),
            b[i].to_bits(),
            "pixel {i} at {p:?}: {} then {}",
            a[i],
            b[i]
        );
    }
    println!("{world} world pixels, {dark} floor pixels in the shadow");
    assert!(world > 8000 && dark >= 79, "({world}, {dark})");
}

/// Plan 0140 Phase 4: two 8-voxel cubes under the default `Lighting`, one still 16 voxels up
/// the sun's direction from the other's place after its move and 4 aside, so half the moved
/// cube's shadow is of walks that meet both (the first-hit exit's path). The other stands
/// still for [`SUN_FRAMES`] frames, then moves 8 voxels along +x in one frame (the strip its
/// shadow leaves is wider than the two edge bands). On the frame of the move no floor pixel
/// off the band of the two cubes' silhouettes where they are now reads darker than the same
/// frame drawn with no entity, every one inside reads 0, and the pixels the shadow left read
/// 0 the frame before.
#[test]
fn a_moving_entity_leaves_no_stale_sun_shadow() {
    let Some((mut rig, red)) = sun_rig(|_| {}) else {
        return;
    };
    let camera = motion_camera();
    let open = sun_frame(&mut rig, &camera);
    let cube = block([8; 3], red, 1);
    let (was, now) = (part_center(0), part_center(2));
    let still: [f32; 3] = std::array::from_fn(|k| now[k] + 16.0 * SUN[k] + [0.0, 4.0, 0.0][k]);
    let (mut set, list) = draw(
        &mut rig,
        &[
            (cube.clone(), posed(&cube, was, Quat::IDENTITY)),
            (cube.clone(), posed(&cube, still, Quat::IDENTITY)),
        ],
    );
    rig.frame.reset_history();
    for _ in 0..SUN_FRAMES {
        rig.frame.set_entities(&set, &list);
        rig.step(&camera);
    }
    let before = direct_acc(&rig.device, &rig.queue, &rig.frame);
    let old: Vec<usize> = sun_reference(&rig, &[was, still])
        .into_iter()
        .filter(|&(_, inside, edge)| inside && !edge)
        .map(|(i, ..)| i)
        .collect();
    set.set_pose(list[0].0, posed(&cube, now, Quat::IDENTITY))
        .expect("the pose fits");
    rig.frame.set_entities(&set, &list);
    rig.step(&camera);
    assert!(rig.frame.entities_moved());
    let e = direct_acc(&rig.device, &rig.queue, &rig.frame);
    let (mut dark, mut lit, mut left) = (0usize, 0usize, 0usize);
    let reference = sun_reference(&rig, &[now, still]);
    for &(i, inside, edge) in &reference {
        if edge {
            continue;
        }
        if inside {
            dark += 1;
            assert_eq!(e[i], 0.0, "pixel {i} is in the silhouette now");
        } else {
            lit += 1;
            assert!(open[i] > 0.0, "pixel {i} is in the sun with no entity");
            assert!(
                e[i] >= open[i],
                "pixel {i} outside the silhouette reads {} under {}",
                e[i],
                open[i]
            );
            if old.contains(&i) {
                left += 1;
                assert_eq!(before[i], 0.0, "pixel {i} was in the silhouette");
            }
        }
    }
    println!(
        "{dark} dark, {lit} lit, {left} left by the moved cube's shadow of {} in the old one",
        old.len()
    );
    assert!(dark > 79 && left > 10, "({dark}, {left})");
}

/// Plan 0140 Phase 4: the walker in mid-stride on the open floor under the sun alone, behind
/// it and to its left as the camera sees it, so its shadow falls on the floor before it; the
/// default `Lighting`, 192 x 108, against the golden blessed once on lavapipe.
#[test]
fn walker_sun_shadow_golden() {
    let Some((mut rig, _)) = sun_rig_under([0.485_071_24, 0.485_071_24, 0.727_606_9], |_| {})
    else {
        return;
    };
    let camera = Camera {
        position: [80.0, 32.0, 14.0].into(),
        yaw: 0.0,
        pitch: -0.35,
        vfov: 1.2,
    };
    let (model, stride) = library::load_walker_clip(&rig.world.materials(), "walk", 10);
    let feet = [100.0, 32.0, 2.0];
    let pose = flythrough::viewer::placed(
        &stride,
        feet,
        entities::facing(feet, camera.position.to_array()),
    );
    draw(&mut rig, &[(model, pose)]);
    for _ in 0..8 {
        rig.step(&camera);
    }
    assert_golden_sized("walker_sun_shadow.png", &rig.display());
}
