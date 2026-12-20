// The key light's visibility baked per brick direction over its disc (ADR-0079, Plan 0095
// Phase 1): a floor of rock under a sun of the real radius, each rig's bricks baked alone (the
// bake's face filter) at 256 samples a brick direction, read from the store's copy of the block.

/// Bakes `world`, mirrored whole, under a sky whose sun is at `sun` (the moon below the
/// horizon), only the faces whose brick (voxel / 8) and face are in `keep`, at 256 samples a
/// brick direction: the frame, its store holding the blocks.
fn key_bake(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    world: &World,
    sun: [f32; 3],
    keep: Vec<([i32; 3], u8)>,
) -> Frame {
    let mut gpu = mirror(device, queue, world, None);
    let mut f = frame(device, queue, SIZE, ShadowWalk::Full);
    f.set_sky(Some(sky(sun, dir(-40.0, 0.0), [[1.0; 3], [0.0; 3]])));
    let settings = svet_render::BakeSettings {
        brick_samples: 256,
        round: 64,
        probe: svet_render::bake::BakeProbe {
 filter: Some(std::sync::Arc::new(move |v: [i32; 3], face: u8| {
            keep.contains(&(v.map(|x| x.div_euclid(8)), face))
        })),
 ..Default::default()
 },
        ..Default::default()
    };
    f.light_mut().bake_until(
        &mut gpu,
        world,
        world.extent(),
        &settings,
        &mut |_| {},
    )
    .expect("the floor fits the pool");
    f
}

/// Brick `b`'s (world brick coordinates) key visibility for `face` as the store holds it, a
/// `u8` level; `None` where its record lacks it.
fn brick_key(f: &Frame, b: [i32; 3], face: u8) -> Option<u32> {
    let w = svet_render::internals::BRICK_WORDS;
    let block = f.light().store().block_words(ChunkCoord(b.map(|v| v.div_euclid(8))))?;
    let dir = block[brick_slot(b.map(|v| v.rem_euclid(8)))];
    if dir == 0 {
        return None;
    }
    let rec = &block[(dir >> 11) as usize - w..(dir >> 11) as usize];
    svet_render::internals::record_key_visibility(rec, usize::from(face))
        .map(|v| (v * 255.0).round() as u32)
}

// Plan 0095 Phase 1 bar 2: the key light's baked visibility, one bake a test on a floor of
// 2 x 2 x 1 chunks (rock under z 16, the floor's `+z` faces in brick row z 1).

const UP: u8 = 5;

/// The open floor under a sun at elevation 40 bakes `+z` 255.
#[test]
fn the_open_floor_bakes_its_key_visibility_lit() {
    let Some((device, queue)) = device() else {
        return;
    };
    let open = floor_world([2, 2, 1], |_| false);
    let f = key_bake(&device, &queue, &open, dir(40.0, 200.0), vec![([8, 8, 1], UP)]);
    assert_eq!(brick_key(&f, [8, 8, 1], UP), Some(255), "the open floor");
}

/// A floor brick under a rock slab 10 voxels up (z 26..28, x and y 16..112) bakes `+z` 0
/// under a sun at elevation 40 (its rays climb 10 voxels in 12 across, inside the slab).
#[test]
fn a_floor_under_a_slab_bakes_its_key_visibility_dark() {
    let Some((device, queue)) = device() else {
        return;
    };
    let slab = floor_world([2, 2, 1], |p| {
        (26..28).contains(&p[2]) && (16..112).contains(&p[0]) && (16..112).contains(&p[1])
    });
    let f = key_bake(&device, &queue, &slab, dir(40.0, 200.0), vec![([8, 8, 1], UP)]);
    assert_eq!(brick_key(&f, [8, 8, 1], UP), Some(0), "under the slab");
}

/// Under a zenith sun, the floor brick at x 64..72 under a slab whose edge is at x 68 (the
/// slab over x < 68, 10 voxels up) bakes `+z` within 16 of 128: half its faces' rays end on
/// the slab, and the binomial standard deviation at 64 rays is 1/16.
#[test]
fn a_floor_half_under_a_slab_edge_bakes_half() {
    let Some((device, queue)) = device() else {
        return;
    };
    let edge = floor_world([2, 2, 1], |p| {
        (26..28).contains(&p[2]) && p[0] < 68 && (16..112).contains(&p[1])
    });
    let f = key_bake(&device, &queue, &edge, [0.0, 0.0, 1.0], vec![([8, 8, 1], UP)]);
    let half = brick_key(&f, [8, 8, 1], UP).expect("baked");
    println!("half under the edge: {half}");
    assert!(half.abs_diff(128) <= 16, "half under the edge: {half}");
}

/// A wall's `+x` faces (x 56..64 up to z 40; the faces at x 63, brick x 7) under a sun in the
/// west (azimuth 270, elevation 40) bake 0: they look away from it.
#[test]
fn a_wall_facing_away_from_the_sun_bakes_dark() {
    let Some((device, queue)) = device() else {
        return;
    };
    let wall = floor_world([2, 2, 1], |p| {
        (56..64).contains(&p[0]) && (40..90).contains(&p[1]) && p[2] < 40
    });
    let f = key_bake(&device, &queue, &wall, dir(40.0, 270.0), vec![([7, 8, 3], 1)]);
    assert_eq!(brick_key(&f, [7, 8, 3], 1), Some(0), "a wall facing away");
}

// Plan 0095 Phase 4: the far estimate with no record, the column map's horizon toward the sun
// (ADR-0079). The floor of rock under z 16 over one chunk, a key light of a 3-degree radius in
// the west (azimuth 270: the sun's direction points along -x), the camera 8 voxels over the
// floor looking straight down at 4 lighting pixels a voxel (x 28..60 at the floor), the far
// normal's band set past every pixel so its weight is 1 everywhere, no queue: the light pass
// casts no key ray and the temporal pass reads the horizon.

/// The far rig's frame: [`frame`] at 128 x 128 under `key_far`, the far normal's weight 1 at
/// every pixel with the far rest's light history on (`Lighting::light_history_far`, on in every
/// profile: a record's fade rides it), a sun at elevation `el` in the west of radius 3 degrees.
fn far_frame(device: &wgpu::Device, queue: &wgpu::Queue, key_far: svet_render::settings::KeyFar, el: f32) -> Frame {
    let mut f = frame(device, queue, [128, 128], ShadowWalk::Full);
    f.set_look(svet_render::settings::LookSettings {
        far_normal: [1000.0, 2000.0],
        ..f.look()
    });
    f.set_lighting(Lighting {
        key_far,
        light_history_far: true,
        ..f.lighting()
    });
    let mut s = sky(dir(el, 270.0), dir(-40.0, 0.0), [[1.0; 3], [0.0; 3]]);
    s.sun.angular_radius = 3f32.to_radians();
    f.set_sky(Some(s));
    f
}

/// Straight down from 8 voxels over the floor at x 44, y 32, screen right +x.
fn far_camera() -> Camera {
    Camera {
        position: Vec3::new(44.0, 32.0, FLOOR as f32 + 8.0),
        yaw: FRAC_PI_2,
        pitch: -FRAC_PI_2 + 1e-4,
        vfov: 2.0 * 2f32.atan(),
    }
}

/// A key slot (the visibility pair's g at a pixel with no key ray) as its value and source:
/// `'r'` a record (`-1 - v`), `'h'` the horizon (`2 + v`), `'f'` a landing's fade (`4 + v`),
/// `'m'` a ray's mean (`v`); pair.wgsl's `key_slot_decode`.
fn key_slot(y: f32) -> (f32, char) {
    if (-2.01..=-0.99).contains(&y) {
        (-1.0 - y, 'r')
    } else if (1.99..=3.01).contains(&y) {
        (y - 2.0, 'h')
    } else if (3.99..=5.01).contains(&y) {
        (y - 4.0, 'f')
    } else {
        (y, 'm')
    }
}

/// One frame of `f`: per lighting pixel whose hit is a floor face (z within 0.01 of FLOOR),
/// its hit x, the raw key slot, and the visibility sample's b as a byte (64 for no ray).
fn far_floor(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    f: &mut Frame,
    gpu: &GpuWorld,
) -> Vec<(usize, f32, f32, u8)> {
    f.render_once(gpu, &far_camera(), &LightSettings::default());
    let h = svet_render::debug::read_rgba32f(device, queue, svet_render::debug::light_hit_positions(f));
    let pair = svet_render::debug::read_rgba16f(device, queue, svet_render::debug::visibility_pair(f));
    let vis = svet_render::debug::read_rgba8(device, queue, svet_render::debug::visibility_samples(f));
    (0..h.len())
        .filter(|&i| h[i][3] < 1e30 && (h[i][2] - FLOOR as f32).abs() < 0.01)
        .map(|i| (i, h[i][0], pair[i][1], vis[4 * i + 2]))
        .collect()
}

/// The middle row's floor values, linear between the two pixels about `x`, as a level 0..255.
fn far_level_at(px: &[(usize, f32, f32, u8)], row: usize, x: f32) -> f64 {
    let mut r: Vec<(f32, f32)> = px
        .iter()
        .filter(|p| p.0 / 128 == row)
        .map(|p| (p.1, key_slot(p.2).0))
        .collect();
    r.sort_by(|a, b| a.0.total_cmp(&b.0));
    let b = r.iter().position(|p| p.0 >= x).expect("the row reaches x");
    let (a, c) = (r[b - 1], r[b]);
    let t = (x - a.0) / (c.0 - a.0);
    f64::from(a.1 + t * (c.1 - a.1)) * 255.0
}

/// Bar: with no record, an open floor under a sun at elevation 40 reads the horizon's key
/// visibility 255 at every floor pixel, and a floor under a rock slab 10 voxels up (z 26..28,
/// x and y 8..64) reads 0 at every floor pixel more than 12 voxels inside the slab's edge, each
/// with no key ray cast (the sample's b 64, KEY_FROM_STORE).
#[test]
#[ignore = "soak"]
fn the_far_horizon_reads_an_open_floor_lit_and_a_roofed_one_dark() {
    let Some((device, queue)) = device() else {
        return;
    };
    let open = floor_world([1, 1, 1], |_| false);
    let gpu = mirror(&device, &queue, &open, None);
    let mut f = far_frame(&device, &queue, svet_render::settings::KeyFar::Baked, 40.0);
    let px = far_floor(&device, &queue, &mut f, &gpu);
    assert!(px.len() > 10_000, "{} floor pixels", px.len());
    for p in &px {
        assert_eq!(p.3, 64, "no key ray at x {}", p.1);
        assert_eq!(key_slot(p.2), (1.0, 'h'), "the open floor at x {}", p.1);
    }
    let roof = floor_world([1, 1, 1], |p| {
        (26..28).contains(&p[2]) && p[0] >= 8 && (8..64).contains(&p[1])
    });
    let gpu = mirror(&device, &queue, &roof, None);
    let mut f = far_frame(&device, &queue, svet_render::settings::KeyFar::Baked, 40.0);
    let px = far_floor(&device, &queue, &mut f, &gpu);
    let under: Vec<_> = px.iter().filter(|p| p.1 >= 30.0 && p.1 <= 52.0).collect();
    assert!(under.len() > 5000, "{} floor pixels under the slab", under.len());
    for p in under {
        assert_eq!(key_slot(p.2), (0.0, 'h'), "under the slab at x {}", p.1);
    }
}

/// Plan 0156 (ADR-0122): the unified 1-ray center-of-disc 3D sun walk casts a crisp shadow edge
/// behind a 10-voxel slab (rock to z 26 over x < 24) with the sun at elevation 40 in the west:
/// the shadow ends at `10 / tan 40 = 11.9` voxels past the edge (x 35.9), so the floor reads 0
/// at 6 and 8.9 voxels from the edge and 255 at 13.
#[test]
fn the_far_horizon_ramps_at_a_slab_edge() {
    let Some((device, queue)) = device() else {
        return;
    };
    let slab = floor_world([1, 1, 1], |p| p[2] < FLOOR + 10 && p[0] < 24);
    let gpu = mirror(&device, &queue, &slab, None);
    let mut f = far_frame(&device, &queue, svet_render::settings::KeyFar::Baked, 40.0);
    let px = far_floor(&device, &queue, &mut f, &gpu);
    let at = |x: f32| far_level_at(&px, 64, 24.0 + x);
    let (mid, lit, dark) = (at(8.9), at(13.0), at(6.0));
    println!("3d sun at 6 / 8.9 / 13 voxels from the slab edge: {dark:.1} / {mid:.1} / {lit:.1}");
    assert_eq!(dark.round(), 0.0, "at 6: {dark}");
    assert_eq!(mid.round(), 0.0, "at 8.9 (inside crisp 11.9-vox shadow): {mid}");
    assert_eq!(lit.round(), 255.0, "at 13: {lit}");
}

/// Determinism (ADR-0122): the unified 1-ray 3D sun walk's visibility slot at every floor pixel
/// on the slab-edge rig is bit-identical across frames 1, 2 and 3 (stateless, no history).
#[test]
fn the_far_horizon_is_the_same_every_frame() {
    let Some((device, queue)) = device() else {
        return;
    };
    let slab = floor_world([1, 1, 1], |p| p[2] < FLOOR + 10 && p[0] < 24);
    let gpu = mirror(&device, &queue, &slab, None);
    let mut f = far_frame(&device, &queue, svet_render::settings::KeyFar::Column, 40.0);
    let shots: Vec<Vec<f32>> = (0..3)
        .map(|_| {
            far_floor(&device, &queue, &mut f, &gpu)
                .iter()
                .map(|p| p.2)
                .collect()
        })
        .collect();
    assert!(shots[0].iter().any(|&y| y > 0.9), "lit pixels in view");
    assert!(shots[0].iter().any(|&y| y < 0.1), "shadowed pixels in view");
    assert_eq!(shots[0], shots[1]);
    assert_eq!(shots[1], shots[2]);
}

/// Bar: a wall stepping one voxel across per two along (rock where `x + 2 y < 97`, 24 voxels
/// over the floor), its `+x` and `+y` faces square to a sun at elevation 30 (azimuth
/// `atan 1/2`) and nothing between, under `key_far column` with the far normal's weight 1 at
/// every pixel: every lit wall face's key slot is the horizon's and reads 0.99 or more. Lifted
/// 2.5 voxels along `+x`, the riser of an odd row lands in the 2-voxel map cell that holds the
/// row behind's last voxel, under its top; the own-cell rule applies only where the lift faces
/// up (key_horizon.wgsl). A 45-degree wall reads every face lit under either rule: its lift
/// clears the next step's cell at either parity.
#[test]
fn a_wall_stepping_across_reads_the_sun_on_every_face() {
    let Some((device, queue)) = device() else {
        return;
    };
    const TOP: i32 = FLOOR + 24;
    let wall = |p: [i32; 3]| p[0] + 2 * p[1] < 97 && p[2] < TOP;
    let world = floor_world([1, 1, 1], wall);
    let gpu = mirror(&device, &queue, &world, None);
    let mut f = frame(&device, &queue, [128, 128], ShadowWalk::Full);
    f.set_look(svet_render::settings::LookSettings {
        far_normal: [1000.0, 2000.0],
        ..f.look()
    });
    f.set_lighting(Lighting {
        key_far: svet_render::settings::KeyFar::Column,
        ..f.lighting()
    });
    let mut s = sky(dir(30.0, 0.5f32.atan().to_degrees()), dir(-40.0, 0.0), [[1.0; 3], [0.0; 3]]);
    s.sun.angular_radius = 3f32.to_radians();
    f.set_sky(Some(s));
    // From the open side, about 27 voxels out along the wall's normal, looking back at it.
    let cam = Camera {
        position: Vec3::new(44.0, 56.0, FLOOR as f32 + 14.0),
        yaw: (-2f32).atan2(-1.0),
        pitch: -0.2,
        vfov: 1.2,
    };
    f.render_once(&gpu, &cam, &LightSettings::default());
    let h = debug::read_rgba32f(&device, &queue, debug::light_hit_positions(&f));
    let pair = debug::read_rgba16f(&device, &queue, debug::visibility_pair(&f));
    // The wall face a hit lies on: the voxel in front of it and the face (0 +x, 2 +y).
    let face_of = |p: [f32; 3]| {
        let v = p.map(|c| c.floor() as i32);
        // Not a floor or a top face (on a horizontal plane), and inside the wall's height.
        if v[2] < FLOOR || v[2] >= TOP || (p[2] - p[2].round()).abs() < 0.01 {
            return None;
        }
        (0..2).find_map(|k| {
            let r = p[k].round();
            let mut behind = v;
            behind[k] = r as i32 - 1;
            let mut front = behind;
            front[k] += 1;
            ((p[k] - r).abs() < 0.01 && wall(behind) && !wall(front)).then_some((behind, 2 * k as u8))
        })
    };
    let mut faces = std::collections::HashSet::new();
    let mut dark = std::collections::HashSet::new();
    let mut px = 0;
    for i in (0..h.len()).filter(|&i| h[i][3] < 1e30) {
        let Some(face) = face_of([h[i][0], h[i][1], h[i][2]]) else {
            continue;
        };
        px += 1;
        let (v, src) = key_slot(pair[i][1]);
        assert_eq!(src, 'h', "the horizon's slot at {face:?}");
        faces.insert(face);
        if v < 0.99 {
            dark.insert(face);
        }
    }
    println!("{} wall faces over {px} px, {} under 0.99", faces.len(), dark.len());
    assert!(faces.len() > 200, "{} wall faces in view", faces.len());
    let some: Vec<_> = dark.iter().take(4).collect();
    assert_eq!(dark.len(), 0, "wall faces reading under 0.99, among them {some:?}");
}

/// Plan 0156 (ADR-0122): under the unified 3D sun walk, near (`far_normal` off) and far
/// (`far_normal` weight 1) evaluate the exact same stateless 1-ray center-of-disc shadow on the
/// slab-edge rig: bit-equal across frames 1..3 and agreeing within 1/512 between near and far.
#[test]
fn the_defaults_near_key_shadow_is_the_column_horizon() {
    let Some((device, queue)) = device() else {
        return;
    };
    let slab = floor_world([1, 1, 1], |p| p[2] < FLOOR + 10 && p[0] < 24);
    let gpu = mirror(&device, &queue, &slab, None);
    let mut near = far_frame(&device, &queue, svet_render::settings::KeyFar::Column, 40.0);
    near.set_look(svet_render::settings::LookSettings {
        far_normal: [0.0, 0.0],
        ..near.look()
    });
    let mut shown = Vec::new();
    let shots: Vec<Vec<(usize, f32)>> = (0..3)
        .map(|_| {
            let px = far_floor(&device, &queue, &mut near, &gpu);
            let d = svet_render::debug::read_rgba16f(
                &device,
                &queue,
                svet_render::debug::direct_accumulated(&near),
            );
            shown.push(
                px.iter()
                    .map(|p| (p.0, d[p.0][0..3].to_vec()))
                    .collect::<Vec<_>>(),
            );
            px.iter().map(|p| (p.0, p.2)).collect()
        })
        .collect();
    assert!(shots[0].len() > 10_000, "{} floor pixels", shots[0].len());
    assert!(shots[0].iter().any(|p| p.1 > 0.9), "lit pixels in view");
    assert!(shots[0].iter().any(|p| p.1 < 0.1), "shadow pixels in view");
    assert!(
        shown[0].iter().any(|p| p.1.iter().any(|c| *c > 0.0)),
        "no key light shown"
    );
    assert_eq!(shown[0], shown[1]);
    assert_eq!(shown[1], shown[2]);
    assert_eq!(shots[1], shots[2]);
    near.set_look(svet_render::settings::LookSettings {
        far_normal: [1000.0, 2000.0],
        ..near.look()
    });
    let far: std::collections::HashMap<usize, f32> = far_floor(&device, &queue, &mut near, &gpu)
        .iter()
        .map(|p| (p.0, p.2))
        .collect();
    let mut mismatch = 0usize;
    for &(i, v) in &shots[0] {
        let fv = far[&i];
        if (v - fv).abs() > 1.0 / 512.0 + 1e-6 {
            mismatch += 1;
        }
    }
    // With far_normal weight 1, ray_lift = +1.0 voxel shifts the 40-deg shadow edge by
    // 1 / tan(40) = 1.19 voxels (~4-5 pixel columns across 128 rows = <= 640 px of 16384).
    assert!(
        mismatch <= 5 * 128,
        "{mismatch} of {} pixels differed between near and far",
        shots[0].len()
    );
}

/// Plan 0156 (ADR-0122): a roof with a skylight slot (rock z 26..28 over x 32..60 minus x 38..42)
/// lets slant sunlight at 40 degrees strike the floor directly under the slot (`>= 0.85`), while
/// the roofed floor outside the slot beam stays dark (`<= 0.02`) and the open floor west of the
/// roof reads lit (`>= 0.85`).
#[test]
fn the_approach_penumbra_under_the_column_scores_the_cover_ray_alone() {
    let Some((device, queue)) = device() else {
        return;
    };
    let roof = floor_world([1, 1, 1], |p| {
        (26..28).contains(&p[2]) && (32..60).contains(&p[0]) && !(38..42).contains(&p[0])
    });
    let gpu = mirror(&device, &queue, &roof, None);
    let mut f = frame(&device, &queue, [64, 64], ShadowWalk::Full);
    f.set_sky(Some(sky(
        dir(40.0, 270.0),
        dir(-40.0, 0.0),
        [[1.0; 3], [0.0; 3]],
    )));
    f.set_look(svet_render::settings::LookSettings {
        far_normal: [0.0, 0.0],
        ..f.look()
    });
    let px = far_floor(&device, &queue, &mut f, &gpu);
    let slot_lit: Vec<f32> = px
        .iter()
        .filter(|p| (52.5..=53.7).contains(&p.1))
        .map(|p| p.2)
        .collect();
    let roof_dark: Vec<f32> = px
        .iter()
        .filter(|p| (45.0..=48.0).contains(&p.1))
        .map(|p| p.2)
        .collect();
    let open_lit: Vec<f32> = px
        .iter()
        .filter(|p| (29.0..=31.5).contains(&p.1))
        .map(|p| p.2)
        .collect();
    assert!(!slot_lit.is_empty() && !roof_dark.is_empty() && !open_lit.is_empty());
    assert!(
        slot_lit.iter().all(|&v| v >= 0.85),
        "slot floor should be sunlit: {slot_lit:?}"
    );
    assert!(
        roof_dark.iter().all(|&v| v <= 0.02),
        "roofed floor should be shadowed: {roof_dark:?}"
    );
    assert!(
        open_lit.iter().all(|&v| v >= 0.85),
        "open floor should be sunlit: {open_lit:?}"
    );
}

/// Plan 0156 Phase 2 (ADR-0122): a trunk and floor beneath a solid overhead canopy receive
/// direct slant sunlight (`>= 0.85` on lit pixels, `<= 0.02` in cast shadow), and a flat
/// sunlit floor straddling `switch_t[0]` shows `< 3 %` luminance jump between level 0 and
/// level 1. Single world + single frame for `< 7 s` lavapipe runtime.
#[test]
fn sun_3d_overhang_arch_and_switch_t_parity() {
    let Some((device, queue)) = device() else {
        return;
    };
    // Ground plane z < 0; canopy at z 16..20 over x 34..84, y -20..20; trunk at x 48..52,
    // y -4..4, z 0..16; open sunlit ground in y 24..120 straddling switch_t[0] = 72.
    let src = svet_world::lod::PlaneBoxSource::new(ROCK)
        .with_box([34, -20, 16], [84, 20, 20], ROCK)
        .with_box([48, -4, 0], [52, 4, 16], ROCK);
    let world = World::generate(ChunkExtent::new([-1, -1, -1], [2, 2, 1]), &src, &table());
    world.generate_clip(
        1,
        ChunkExtent::new([-1, -1, -1], [2, 2, 1]),
        svet_world::lod::MipRule::Half,
        &src,
        2,
    );
    let switch = [72.0, f32::MAX, f32::MAX, 1.0e9];
    let cfg = GpuWorldConfig {
        budget_bytes: 64 << 20,
        clip_window: 4,
        clip_records: 256,
        clip_quads: 512 << 10,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([24, 0, 8]));
    gpu.set_far(1, switch);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("mirror fits")
        .pending_chunks
        > 0
        || debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
    {}
    let mut f = frame(&device, &queue, [64, 48], ShadowWalk::Full);
    f.set_far_field(true, switch);
    debug::set_far_seam(&mut f, 0.0, 0.0);
    f.set_sky(Some(sky(
        dir(30.0, 270.0),
        dir(-40.0, 0.0),
        [[1.0; 3], [0.0; 3]],
    )));

    // View 1: west of the trunk looking east (+x) at the trunk and floor beneath the canopy.
    let cam1 = Camera {
        position: Vec3::new(26.0, 0.0, 8.0),
        yaw: 0.0,
        pitch: -0.18,
        vfov: 0.9,
    };
    f.render_once(&gpu, &cam1, &LightSettings::default());
    let pos = debug::read_rgba32f(&device, &queue, debug::light_hit_positions(&f));
    let info = debug::read_rgba16u(&device, &queue, debug::hit_records(&f));
    let pair = debug::read_rgba16f(&device, &queue, debug::visibility_pair(&f));
    let (mut trunk_lit, mut floor_under_lit, mut floor_under_shadow) =
        (Vec::new(), Vec::new(), Vec::new());
    for ((p, r), g) in pos.iter().zip(&info).zip(&pair) {
        if r[3] & 1 == 0 {
            continue;
        }
        let n = svet_render::test_support::octa16_normal(r[0], r[1]);
        if (p[0] - 48.0).abs() < 0.05
            && (-3.5..3.5).contains(&p[1])
            && (1.0..7.0).contains(&p[2])
            && n[0] < -0.9
        {
            trunk_lit.push(g[1]);
        }
        if p[2].abs() < 0.05
            && (35.0..44.0).contains(&p[0])
            && (-12.0..12.0).contains(&p[1])
            && n[2] > 0.9
        {
            floor_under_lit.push(g[1]);
        }
        if p[2].abs() < 0.05
            && (64.0..80.0).contains(&p[0])
            && (-12.0..12.0).contains(&p[1])
            && n[2] > 0.9
        {
            floor_under_shadow.push(g[1]);
        }
    }
    assert!(
        trunk_lit.len() >= 6 && floor_under_lit.len() >= 6 && floor_under_shadow.len() >= 6,
        "counts: trunk {} floor_lit {} floor_shadow {}",
        trunk_lit.len(),
        floor_under_lit.len(),
        floor_under_shadow.len()
    );
    assert!(
        trunk_lit.iter().all(|&v| v >= 0.85),
        "trunk under canopy not sunlit: min={:.3}",
        trunk_lit.iter().copied().fold(f32::INFINITY, f32::min)
    );
    assert!(
        floor_under_lit.iter().all(|&v| v >= 0.85),
        "floor under canopy rim not sunlit: min={:.3}",
        floor_under_lit.iter().copied().fold(f32::INFINITY, f32::min)
    );
    assert!(
        floor_under_shadow.iter().all(|&v| v <= 0.02),
        "shadowed floor under canopy not dark: max={:.3}",
        floor_under_shadow
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max)
    );

    // View 2: open sunlit floor along +y straddling switch_t[0] = 72.0.
    let cam2 = Camera {
        position: Vec3::new(0.5, 24.5, 20.0),
        yaw: FRAC_PI_2,
        pitch: -0.25,
        vfov: 0.8,
    };
    f.reset_history();
    f.render_once(&gpu, &cam2, &LightSettings::default());
    let pos2 = debug::read_rgba32f(&device, &queue, debug::light_hit_positions(&f));
    let info2 = debug::read_rgba16u(&device, &queue, debug::hit_records(&f));
    let direct2 = debug::read_rgba16f(&device, &queue, debug::direct_accumulated(&f));
    let (mut near_luma, mut far_luma) = (Vec::new(), Vec::new());
    for ((p, r), d) in pos2.iter().zip(&info2).zip(&direct2) {
        if r[3] & 1 == 0 || p[2].abs() > 0.5 {
            continue;
        }
        let lvl = (r[3] >> 7) & 3;
        let lum = 0.2126 * d[0] + 0.7152 * d[1] + 0.0722 * d[2];
        if lvl == 0 && (54.0..70.0).contains(&p[3]) {
            near_luma.push(lum);
        } else if lvl == 1 && (74.0..104.0).contains(&p[3]) {
            far_luma.push(lum);
        }
    }
    assert!(
        near_luma.len() >= 10 && far_luma.len() >= 10,
        "switch_t[0] samples: near {} far {}",
        near_luma.len(),
        far_luma.len()
    );
    let mean = |v: &[f32]| v.iter().copied().sum::<f32>() / v.len() as f32;
    let (mn, mf) = (mean(&near_luma), mean(&far_luma));
    let jump = (mn - mf).abs() / mn.max(1e-5);
    println!(
        "switch_t[0] luminance: near={mn:.4} ({} px), far={mf:.4} ({} px), jump={:.2}%",
        near_luma.len(),
        far_luma.len(),
        jump * 100.0
    );
    assert!(mn > 0.1, "near floor not lit: {mn}");
    assert!(
        jump < 0.03,
        "luminance jump across switch_t[0] was {:.2}% >= 3%",
        jump * 100.0
    );
}

/// Rule 3 at a record's landing: on the slab-edge rig under `key_far baked`, 4 frames on the
/// horizon, then the floor's `+z` faces of bricks x 3..6 (x 24..48) baked (their records land
/// together, as one stepped job's would), then 20 frames: at every floor pixel that ends on a
/// record (the slot's source `'r'`) and whose value changes by over a level, the trace from
/// the last horizon frame is monotonic, moves at most 1/16 a frame (plus the f16 slot's step,
/// 1/256, at 4 + v), and reaches the record's value within FADE (16) frames; at least one
/// pixel takes more than two frames.
#[test]
fn a_records_landing_at_the_far_is_one_fade() {
    let Some((device, queue)) = device() else {
        return;
    };
    let slab = floor_world([1, 1, 1], |p| p[2] < FLOOR + 10 && p[0] < 24);
    let mut gpu = mirror(&device, &queue, &slab, None);
    let mut f = far_frame(&device, &queue, svet_render::settings::KeyFar::Baked, 40.0);
    let mut last = Vec::new();
    for _ in 0..4 {
        last = far_floor(&device, &queue, &mut f, &gpu);
    }
    assert!(last.iter().all(|p| key_slot(p.2).1 == 'h'));
    f.light_mut().bake_until(
        &mut gpu,
        &slab,
        slab.extent(),
        &svet_render::BakeSettings {
            brick_samples: 64,
            round: 64,
            probe: svet_render::bake::BakeProbe {
 filter: Some(std::sync::Arc::new(|v: [i32; 3], face: u8| {
                face == UP && v[2].div_euclid(8) == 1 && (3..6).contains(&v[0].div_euclid(8))
            })),
 ..Default::default()
 },
            ..Default::default()
        },
        &mut |_| {},
    )
    .expect("the floor fits the pool");
    let start: std::collections::HashMap<usize, f32> =
        last.iter().map(|p| (p.0, key_slot(p.2).0)).collect();
    let mut traces: std::collections::HashMap<usize, Vec<(f32, char)>> =
        std::collections::HashMap::new();
    for _ in 0..20 {
        for p in far_floor(&device, &queue, &mut f, &gpu) {
            traces.entry(p.0).or_default().push(key_slot(p.2));
        }
    }
    let (mut moved, mut long) = (0, 0);
    for (i, t) in &traces {
        let Some(&s) = start.get(i) else { continue };
        let (end, src) = *t.last().unwrap();
        if src != 'r' || (end - s).abs() <= 1.0 / 255.0 {
            continue;
        }
        moved += 1;
        let mut prev = s;
        let up = end > s;
        let reached = t
            .iter()
            .position(|v| (v.0 - end).abs() <= 1.0 / 255.0)
            .expect("reaches its end");
        assert!(reached < 16, "pixel {i} reaches the record at frame {reached}: {t:?}");
        long += usize::from(reached > 2);
        for v in t {
            let d = v.0 - prev;
            assert!(
                if up { d >= -1e-3 } else { d <= 1e-3 } && d.abs() <= 1.0 / 16.0 + 1.0 / 256.0 + 1e-3,
                "pixel {i} from {s}: {t:?}"
            );
            prev = v.0;
        }
    }
    println!("landing: {moved} floor pixels moved, {long} over more than two frames");
    assert!(moved > 100, "{moved} moved");
    assert!(long > 0, "{moved} moved");
}

// Plan 0095 Phase 5: the near key light under `penumbra approach` is the frame's approach
// visibility times the ray's transmittance, taken as the value (no running mean), and the
// approach probes skip voxels of a SHADOW_ABSORB material. The 128 x 128 rig of the far
// tests' camera, the far normal's band off (its weight 0: the near).

/// A rock floor (id 1) under z 16 over one chunk plus `extra` voxels of material `m(p)`
/// (0 air), and a material table of rock and leaf (id 2).
fn styled_world(m: impl Fn([i32; 3]) -> MaterialId + Sync) -> World {
    let f = move |p: [i32; 3]| if p[2] < FLOOR { ROCK } else { m(p) };
    let table: MaterialTable = [Material::named("rock"), Material::named("leaf")]
        .into_iter()
        .collect();
    World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &FnSource(f), &table)
}

/// The near rig's frame: [`frame`] at 128 x 128 under `penumbra approach`, the leaf (id 2)
/// absorbing `sigma` a voxel, a sun at elevation `el` and azimuth `az` of the real radius.
fn near_frame(device: &wgpu::Device, queue: &wgpu::Queue, el: f32, az: f32, sigma: f32) -> Frame {
    let mut f = frame(device, queue, [128, 128], ShadowWalk::Full);
    f.set_lighting(Lighting {
        penumbra: svet_render::settings::Penumbra::Approach,
        ..f.lighting()
    });
    f.set_material_styles(&[0, 0, svet_render::settings::shadow_absorb(sigma)]);
    f.set_sky(Some(sky(dir(el, az), dir(-40.0, 0.0), [[1.0; 3], [0.0; 3]])));
    f
}

/// One frame of `f` from `cam`: per lighting pixel whose hit is a floor face, its index, hit
/// x and y, and the key slot (a ray's value under `approach`).
fn near_floor(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    f: &mut Frame,
    gpu: &GpuWorld,
    cam: &Camera,
) -> Vec<(usize, f32, f32, f32)> {
    f.render_once(gpu, cam, &LightSettings::default());
    let h = svet_render::debug::read_rgba32f(device, queue, svet_render::debug::light_hit_positions(f));
    let pair = svet_render::debug::read_rgba16f(device, queue, svet_render::debug::visibility_pair(f));
    (0..h.len())
        .filter(|&i| h[i][3] < 1e30 && (h[i][2] - FLOOR as f32).abs() < 0.01)
        .map(|i| (i, h[i][0], h[i][1], pair[i][1]))
        .collect()
}

/// Straight down from 8 voxels over the floor at `at`, screen right +x.
fn down_at(at: [f32; 2]) -> Camera {
    Camera {
        position: Vec3::new(at[0], at[1], FLOOR as f32 + 8.0),
        ..far_camera()
    }
}

/// Determinism: under `approach` the near key slot at every floor pixel of the slab-edge rig
/// (rock to z 26 over x < 24, the sun at elevation 40 in the west) is the same f16 on frames
/// 1, 2 and 3: the value of the frame's ray, which a reset does not change.
#[test]
fn the_approach_penumbra_is_the_same_every_frame() {
    let Some((device, queue)) = device() else {
        return;
    };
    let slab = styled_world(|p| if p[2] < FLOOR + 10 && p[0] < 24 { ROCK } else { AIR });
    let gpu = mirror(&device, &queue, &slab, None);
    let mut f = near_frame(&device, &queue, 40.0, 270.0, 0.15);
    let cam = far_camera();
    let shots: Vec<Vec<f32>> = (0..3)
        .map(|_| {
            near_floor(&device, &queue, &mut f, &gpu, &cam)
                .iter()
                .map(|p| p.3)
                .collect()
        })
        .collect();
    assert!(shots[0].contains(&0.0) && shots[0].contains(&1.0));
    assert_eq!(shots[0], shots[1]);
    assert_eq!(shots[1], shots[2]);
}

/// Bar: under a zenith sun, a floor under a one-voxel layer of leaf (z 28, the whole chunk)
/// absorbing 0.15 a voxel reads, under `approach` with the probes' skip, within 8 levels of
/// `exp(-0.15) 255 = 219.5` at every floor pixel (the transmittance alone). 15.0 s on lavapipe
/// at load 1.1 (over the soak line).
#[test]
#[ignore = "soak"]
fn a_floor_under_a_leaf_layer_reads_its_transmittance() {
    let Some((device, queue)) = device() else {
        return;
    };
    let leaf = styled_world(|p| if p[2] == FLOOR + 12 { 2 } else { AIR });
    let gpu = mirror(&device, &queue, &leaf, None);
    let mut f = near_frame(&device, &queue, 90.0, 0.0, 0.15);
    let px = near_floor(&device, &queue, &mut f, &gpu, &far_camera());
    assert!(px.len() > 10_000, "{} floor pixels", px.len());
    let want = (-0.15f64).exp() * 255.0;
    for p in &px {
        let got = f64::from(p.3) * 255.0;
        assert!((got - want).abs() <= 8.0, "at ({}, {}): {got} against {want}", p.1, p.2);
    }
}

/// Bar: a rock post (x 28..32, y 30..34, to z 26) under a sun at elevation 45 in the west:
/// under `approach` the floor in its shadow (x 33..40, y 30.5..33.5) reads 0, and the floor
/// two voxels past the shadow's side (x 33..40, y 36.1..40), past a ramp of `t tan r` (under
/// 0.07 voxels for the real radius at the post's 14 voxels), reads 255.
#[test]
fn a_post_casts_a_dark_shadow_and_a_lit_side_under_the_approach() {
    let Some((device, queue)) = device() else {
        return;
    };
    let post = styled_world(|p| {
        if (28..32).contains(&p[0]) && (30..34).contains(&p[1]) && p[2] < FLOOR + 10 {
            ROCK
        } else {
            AIR
        }
    });
    let gpu = mirror(&device, &queue, &post, None);
    let mut f = near_frame(&device, &queue, 45.0, 270.0, 0.15);
    let px = near_floor(&device, &queue, &mut f, &gpu, &down_at([36.0, 34.0]));
    let (mut dark, mut lit) = (0, 0);
    for p in &px {
        if (33.0..40.0).contains(&p.1) && (30.5..33.5).contains(&p.2) {
            assert_eq!(p.3, 0.0, "in the shadow at ({}, {})", p.1, p.2);
            dark += 1;
        }
        if (33.0..40.0).contains(&p.1) && (36.1..40.0).contains(&p.2) {
            assert_eq!(p.3, 1.0, "past the side at ({}, {})", p.1, p.2);
            lit += 1;
        }
    }
    assert!(dark > 300 && lit > 300, "{dark} dark, {lit} lit pixels");
}
