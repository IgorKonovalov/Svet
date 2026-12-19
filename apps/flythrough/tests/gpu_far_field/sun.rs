//! The far field's sun light: the far wall's shadow on the ground, the key's stillness, the
//! sun term's updates and its read (re-pointed at the prefiltered store, ADR-0112), and the
//! store's bake and read on a step and a ledge (Plan 0033 Phases 6 and 7).

use super::*;

/// Plan 0033 Phase 6's far wall: x 4000..4200, |y| < 2000, z 0..1000 voxels, aligned to every
/// level's cells.
const FAR_WALL: ([i32; 3], [i32; 3]) = ([4000, -2000, 0], [4200, 2000, 1000]);

/// `r_full` 4 and `r_clip` 22: level 1 from 128 voxels (the hard switch at 96), `s_2` 2560,
/// `s_3` 5120 and the far limit `(22 - 2) 64 8` = 10 240.
const WALL_SWITCH: [f32; 4] = [SWITCH_1, 2560.0, 5120.0, 10240.0];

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
            level: (r[3] >> 7) & 3,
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

/// Plan 0033 Phase 6 bar 6: a caster past 512 voxels shadows inside the window. The ground
/// pixels with hit x in [0, 60) see the wall's top edge at a tangent of 1.11 to 1.24: their key
/// visibility (the column horizon: the camera stands back, so each face is under 6 pixels)
/// reads 0 on all of them under the sun 45 degrees up from +x and non-zero on all at 55 degrees
/// (1.43). A tangent read at the step's distance (796) reads 0.80; the march to 512 voxels
/// reads none.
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
        let Some(mut rig) = rig_at(&world, false, &place, [f32::MAX; 4]) else {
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
        let horizon = ground
            .iter()
            .filter(|x| (2.0..=3.0).contains(&x.slot))
            .count();
        let lit = ground
            .iter()
            .filter(|x| key_slot(x.slot).is_some_and(|v| v > 0.0))
            .count();
        println!(
            "sun {el}: ground px in x 0..60 {}, horizon-tagged {horizon}, lit {lit}",
            ground.len()
        );
        assert!(ground.len() > 200, "{} ground pixels", ground.len());
        assert_eq!(
            horizon,
            ground.len(),
            "every pixel's key the column horizon"
        );
        if shadowed {
            assert_eq!(lit, 0, "lit ground pixels at {el} degrees");
        } else {
            assert_eq!(lit, ground.len(), "lit ground pixels at {el} degrees");
        }
    }
}

/// Plan 0033 brief 7b bar 3's ramp: rock under `z = x - 64` over x 64..2048 with |y| under 512
/// (a 45 degree face toward -x), a plateau at z 1984 past it, and the plane `z < 0` everywhere.
#[derive(Clone, Copy)]
struct Ramp;

impl Ramp {
    fn solid(v: [i32; 3]) -> bool {
        v[2] < 0 || ((-512..512).contains(&v[1]) && v[0] >= 64 && v[2] < v[0].min(2048) - 64)
    }

    /// The one material of the full chunk at `lo` when it has one.
    fn plain(lo: [i32; 3]) -> Option<MaterialId> {
        let hi = lo.map(|v| v + 63);
        let across = lo[1] >= -512 && hi[1] < 512;
        let off = lo[1] >= 512 || hi[1] < -512 || hi[0] < 64;
        if hi[2] < 0 || (across && lo[0] >= 64 && hi[2] < lo[0].min(2048) - 64) {
            Some(GROUND)
        } else if lo[2] >= 0 && (off || lo[2] >= hi[0].min(2048) - 64) {
            Some(svet_world::AIR)
        } else {
            None
        }
    }
}

impl svet_world::WorldSource for Ramp {
    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        svet_world::FnSource(|v| {
            if Self::solid(v) {
                GROUND
            } else {
                svet_world::AIR
            }
        })
        .chunk(coord, out);
    }

    fn coarse_chunk(
        &self,
        at: svet_world::lod::ClipCoord,
        rule: MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> svet_world::lod::ClipFill {
        for full in at.full_chunks().coords() {
            match Self::plain(full.min_voxel().0) {
                Some(m) => svet_world::lod::write_uniform(out, at, full, m),
                None => {
                    let mut chunk = svet_world::layout::Chunk::default();
                    self.chunk(full, &mut chunk);
                    let mips = svet_world::lod::ChunkMips::build_with(&chunk, rule);
                    svet_world::lod::write_mips(out, at, full, &mips);
                }
            }
        }
        svet_world::lod::ClipFill::Cells
    }
}

/// The eye of bar 3: 20 voxels over the ramp at x 150, so the window holds the ramp to about
/// x 245 and level 1 (from 128 voxels on) the rest.
const RAMP_EYE: [f32; 3] = [150.5, 0.5, 106.5];

/// The prefiltered store's mip-0 texels' bytes (brief 7e re-points the term's readers at the
/// store): the near map's, then the levels' three layers.
fn term_bytes(rig: &FarRig) -> Vec<u8> {
    let [near, levels, _] = svet_render::debug::sun_store_textures(&rig.gpu);
    [near, levels]
        .into_iter()
        .flat_map(|t| svet_render::debug::read_rgba32u_mip(&rig.device, &rig.queue, t, 0))
        .flat_map(|t| t.into_iter().flat_map(u32::to_le_bytes))
        .collect()
}

/// Plan 0033 brief 7b bar 3: the sun term is still under the jitter. On [`Ramp`] with the
/// window and level 1 at `r_full` 4, the sun 30 degrees up on the -x side and the camera still
/// at [`RAMP_EYE`] under FSR 2 (the hit pass jitters), over 16 frames the term textures' bytes
/// are equal and the pass writes 0 tiles; every clip pixel, and every window pixel at the far
/// normal's weight 1 (a voxel at most the band's 4 pixels) whose key slot is the horizon's,
/// with hit x in [200, 1900) and |y| under 400, holds visibility 1 (a clip pixel: the store's
/// lit value within 0.01 of 0.966, brief 7e) and a cosine on the sun within 0.01 of 0.966 (the
/// face's normal `(-1, 0, 1) / sqrt 2` on `(-cos 30, 0, sin 30)`); a pixel selected in every
/// frame holds one normal, bit for bit, in all 16. The bytes are the store's (brief 7e).
///
/// About 23 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn the_sun_term_is_still_under_jitter() {
    use svet_render::settings::{Fsr2Settings, UpscalerKind};
    let world = World::generate(
        ChunkExtent::new([-4, -4, -1], [4, 4, 3]),
        &Ramp,
        &cave_table(),
    );
    world.generate_clip(
        1,
        ChunkExtent::new([-2, -4, -1], [17, 4, 16]),
        MipRule::Half,
        &Ramp,
        4,
    );
    let place = Place {
        focus: VoxelCoord(RAMP_EYE.map(|v| v as i32)),
        levels: 1,
        clip_window: CLIP_WINDOW,
        clip_records: 4096,
        budget: 256 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, [SWITCH_1, f32::MAX, f32::MAX, 1.0e9]) else {
        return;
    };
    let e = 30f32.to_radians();
    let sun = [-e.cos(), 0.0, e.sin()];
    let _ = set_sun_dir(&mut rig, sun);
    rig.frame
        .set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    let camera = svet_render::Camera {
        pitch: 0.55,
        ..camera_looking_x(RAMP_EYE)
    };
    let bytes0 = term_bytes(&rig);
    let size = rig.frame.internal_size();
    let tan_x = 35f32.to_radians().tan() * size[0] as f32 / size[1] as f32;
    let want = (2f32.sqrt() / 2.0) * (e.cos() + e.sin());
    let mut picked: Vec<Vec<Option<(u32, u32)>>> = Vec::new();
    let (mut clip, mut window, mut written) = (0usize, 0usize, 0u32);
    for f in 0..16 {
        let px = key_frame(&mut rig, &camera, 1);
        written += svet_render::debug::sun_term_run(&rig.frame).tiles;
        let mut frame = Vec::with_capacity(px.len());
        for x in &px {
            let on = x.found && (200.0..1900.0).contains(&x.p[0]) && x.p[1].abs() < 400.0;
            let span = size[0] as f32 / (2.0 * tan_x * x.p[3].max(1e-3));
            let horizon = (2.0..=3.0).contains(&x.slot);
            let pick = on && (x.level > 0 || (horizon && span <= 4.0));
            if !pick {
                frame.push(None);
                continue;
            }
            if x.level > 0 {
                clip += 1;
            } else {
                window += 1;
            }
            let v = key_slot(x.slot);
            let cos = x.n[0] * sun[0] + x.n[1] * sun[1] + x.n[2] * sun[2];
            if x.level > 0 {
                // A clip pixel's slot holds the store's lit value: visibility 1 times the
                // cosine (brief 7e).
                let lit = v.expect("a key slot");
                assert!(
                    (lit - want).abs() <= 0.01,
                    "frame {f}: a picked clip pixel's lit value {lit}, slot {}",
                    x.slot
                );
            } else {
                assert_eq!(
                    v,
                    Some(1.0),
                    "frame {f}: a picked pixel's visibility, slot {}",
                    x.slot
                );
            }
            assert!(
                (cos - want).abs() <= 0.01,
                "frame {f}: a picked pixel's cosine {cos} (normal {:?}, level {})",
                x.n,
                x.level
            );
            frame.push(Some((x.n[0].to_bits(), x.n[2].to_bits())));
        }
        picked.push(frame);
    }
    let every: Vec<usize> = (0..picked[0].len())
        .filter(|&i| picked.iter().all(|f| f[i].is_some()))
        .collect();
    let moved = every
        .iter()
        .filter(|&&i| picked.iter().any(|f| f[i] != picked[0][i]))
        .count();
    println!(
        "ramp: internal {size:?}, picked clip px {clip}, window px {window} over 16 frames; in every frame {}, normal moved {moved}; tiles written {written}",
        every.len()
    );
    assert!(clip > 16 * 100, "{clip} clip pixels over 16 frames");
    assert!(window > 16 * 20, "{window} window pixels over 16 frames");
    assert_eq!(written, 0, "the pass's tiles at a still sun");
    assert_eq!(moved, 0, "pixels whose normal moved over the 16 frames");
    assert!(
        term_bytes(&rig) == bytes0,
        "the term's bytes over 16 frames"
    );
}

/// The visible fraction (0..63 over 63) of the store at world column `x` of `layer`, from
/// `bytes` ([`term_bytes`]); `None` where the layer does not hold it.
fn term_vis(rig: &FarRig, bytes: &[u8], layer: u8, x: [i32; 2]) -> Option<u32> {
    let v = term_texel(rig, bytes, layer, x)?;
    assert_eq!(v & 1, 1, "layer {layer} column {x:?}: not computed");
    Some((v >> 1) & 0x3F)
}

/// Per layer, the visibilities of the resident cells on the row y = 0 with x in `range` (a map
/// cell's step), as (cells, cells at `want`).
fn term_row(
    rig: &FarRig,
    bytes: &[u8],
    range: std::ops::Range<i32>,
    want: u32,
) -> [(usize, usize); 4] {
    let mut out = [(0, 0); 4];
    for (layer, o) in out.iter_mut().enumerate() {
        let step = 2 << layer;
        for x in range.clone().step_by(step) {
            if let Some(v) = term_vis(rig, bytes, layer as u8, [x, 0]) {
                o.0 += 1;
                o.1 += usize::from(v == want);
            }
        }
    }
    out
}

/// Frames of `rig` from `camera` until the sun term's pass writes no tile: the tiles written
/// and the frames that wrote some.
fn run_term_out(rig: &mut FarRig, camera: &svet_render::Camera) -> (u32, u32) {
    let (mut tiles, mut frames) = (0, 0);
    loop {
        rig.frame
            .render_once(&rig.gpu, camera, &LightSettings::default());
        let n = svet_render::debug::sun_term_run(&rig.frame).tiles;
        if n == 0 {
            return (tiles, frames);
        }
        tiles += n;
        frames += 1;
    }
}

/// The far read's footprint in render pixels at any lighting grid (`sun_term.wgsl`'s
/// `READ_FOOTPRINT_PX`, ADR-0113).
const READ_FOOTPRINT_PX: f32 = 2.0;

/// Bar 5's ledge: one level-1 cell (2 voxels) deep at x [192, 256), |y| under 64, on the wall
/// scene's ground, where level 1 draws it.
const LEDGE: ([i32; 3], [i32; 3]) = ([192, -64, 0], [256, 64, 2]);

/// The range `[lo, hi]` of the lit values the store's cells a read at up-face hit `p` (`dist`
/// voxels along its ray, `fp` voxels the read's footprint) can mix, under the sun toward `l`: the
/// 2 by 2 taps of `lit_layer` in the footprint's layer and the next coarser (`lit_read`'s
/// octave), each tap's up class its fraction times the cosine, each wall with area anything
/// from 0 to its fraction times its cosine (`store_frac` by the line). `None` where a tap is not
/// held or not computed.
fn ledge_range(
    rig: &FarRig,
    texels: &[Vec<[u32; 4]>; 4],
    p: [f32; 3],
    first: u32,
    fp: f32,
    l: [f32; 3],
) -> Option<(f32, f32)> {
    let u = (fp / 2.0).log2();
    let lay = (u.ceil().max(first as f32) as u32).min(3);
    let dot = |a: [f32; 3]| (a[0] * l[0] + a[1] * l[1] + a[2] * l[2]).max(0.0);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for layer in lay..=(lay + 1).min(3) {
        let e = (2u32 << layer) as f32;
        let b = [0, 1].map(|a| ((p[a] / e) - 0.5).floor() as i32);
        for i in 0..4 {
            let c = [b[0] + (i & 1), b[1] + (i >> 1)];
            let t = store_at(rig, texels, layer as u8, c.map(|v| v * e as i32))?;
            let (found, frac, _, g) = store_unpack(t);
            if !found {
                return None;
            }
            let up = frac * dot(g.up);
            (lo, hi) = (lo.min(up), hi.max(up));
            for k in 0..4 {
                if g.area[k] > 0.0 {
                    (lo, hi) = (lo.min(0.0), hi.max(frac * dot(g.walls[k])));
                }
            }
        }
    }
    Some((lo, hi))
}

/// Plan 0033 brief 7e bar 5, the store's read under the jitter. On the wall scene with
/// [`LEDGE`], under FSR 2's jitter and the key 30 degrees up from +x, every level-1 up-face
/// pixel over the ledge and the ground a level cell around it reads, at each of 16 jitter
/// phases, a lit value inside the range of the cells its read covers ([`ledge_range`]), and
/// between two phases where its hit stays on the same face and shifts by half a map cell of its
/// layer or less moves by at most that range times the shift in cells (x plus y) plus the footprint's octave and face
/// mixes (twice the change of `log2` of the footprint), each side within the key slot's step
/// (1/256). Enough pixels straddle the lip (a range of 0.1 or more) to bite.
///
/// About 34 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn the_store_read_is_bilinear_under_jitter() {
    use svet_render::settings::{Fsr2Settings, UpscalerKind};
    let source = PlaneBoxSource::new(GROUND)
        .with_box(FAR_WALL.0, FAR_WALL.1, GROUND)
        .with_box(LEDGE.0, LEDGE.1, GROUND);
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    for (k, lo, hi) in [
        (1, [-24, -8, -1], [23, 8, 8]),
        (2, [-12, -4, -1], [23, 4, 4]),
        (3, [-6, -2, -1], [21, 2, 2]),
    ] {
        world.generate_clip(k, ChunkExtent::new(lo, hi), MipRule::Half, &source, 4);
    }
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, WALL_SWITCH) else {
        return;
    };
    let l = sun_from_x(30.0);
    set_sun(&mut rig, 30.0);
    rig.frame
        .set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    // Over the ledge from 160 voxels up, so a jitter phase moves a hit by about half a
    // level-1 map cell rather than the several a grazing view moves it.
    let camera = svet_render::Camera {
        pitch: -0.6,
        ..camera_looking_x([EYE[0], EYE[1], 160.5])
    };
    let texels = store_texels(&rig);
    let size = rig.frame.internal_size();
    let tan_x = 35f32.to_radians().tan() * size[0] as f32 / size[1] as f32;
    let q = 1.0 / 256.0;
    let on = |x: &KeyPx| {
        let z = x.p[2].round();
        x.found
            && x.level == 1
            && (x.p[2] - z).abs() < 1e-3
            && (z == 0.0 || z == 2.0)
            && (LEDGE.0[0] - 8) as f32 <= x.p[0]
            && x.p[0] < (LEDGE.1[0] + 8) as f32
            && x.p[1].abs() < (LEDGE.1[1] + 8) as f32
    };
    // Per pixel of the last phase: its hit, lit value, cells' range and footprint.
    type Read = ([f32; 4], f32, f32, f32);
    let mut prev: Vec<Option<Read>> = Vec::new();
    let (mut read, mut pairs, mut lip, mut worst) = (0usize, 0usize, 0usize, 0f32);
    for f in 0..16 {
        let px = key_frame(&mut rig, &camera, 1);
        let mut now = Vec::with_capacity(px.len());
        for x in &px {
            if !on(x) {
                now.push(None);
                continue;
            }
            let fp = x.p[3] * 2.0 * tan_x / size[0] as f32 * READ_FOOTPRINT_PX;
            let lit = key_slot(x.slot).expect("a key slot");
            let (lo, hi) = ledge_range(&rig, &texels, [x.p[0], x.p[1], x.p[2]], 1, fp, l)
                .unwrap_or_else(|| panic!("frame {f}: a tap not held at {:?}", x.p));
            assert!(
                lo - q <= lit && lit <= hi + q,
                "frame {f}: lit {lit} at {:?} outside its cells' range [{lo}, {hi}]",
                x.p
            );
            read += 1;
            if hi - lo >= 0.1 {
                lip += 1;
            }
            now.push(Some((x.p, lit, hi - lo, fp)));
        }
        for (a, b) in prev.iter().zip(&now) {
            let (Some(a), Some(b)) = (a, b) else {
                continue;
            };
            let u = (a.3 / 2.0).log2().ceil().max(1.0) as u32;
            let e = (2u32 << u.min(3)) as f32;
            let shift = ((b.0[0] - a.0[0]).abs() + (b.0[1] - a.0[1]).abs()) / e;
            if a.0[2] != b.0[2] || shift > 0.5 {
                continue;
            }
            let octave = 2.0 * ((b.3 / a.3).log2()).abs();
            let range = a.2.max(b.2);
            let moved = (b.1 - a.1).abs();
            let bound = range * (shift + octave) + 2.0 * q;
            worst = worst.max(moved / bound);
            assert!(
                moved <= bound,
                "frame {f}: lit moved {moved} at {:?} -> {:?} over its bound {bound} (range {range}, \
                 shift {shift} cells)",
                a.0,
                b.0
            );
            pairs += 1;
        }
        prev = now;
    }
    println!(
        "ledge: {read} reads, {lip} on the lip, {pairs} pairs, the largest move {worst} of its bound"
    );
    assert!(lip >= 50, "{lip} reads on the lip");
    assert!(pairs >= 1000, "{pairs} pairs");
}

/// Plan 0033 brief 7b bar 4: the sun term updates on a sun step. On Phase 6 bar 1's wall (the
/// levels generated from x -3072, -3072 and -3072 voxels west, inside each window) under the
/// key 30 degrees up from +x, the resident cells of the near map and every level on y = 0 read
/// visibility 1 with x in [-3000, 2000) and 0 with x in [2400, 3900) (the wall's shadow starts at
/// 2268). At 28 degrees no tile is written and the bytes hold. At 10 degrees every stamped tile
/// is written once, within `ceil(tiles / 128)` frames; then x in [-3000, -2000) reads 1 and [0,
/// 3900) reads 0 (the shadow from -1671), and a clip pixel on the ground there reads key 0.
///
/// About 46 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn the_sun_term_updates_on_a_sun_step() {
    let world = wall_world_from([-24, -12, -6]);
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, WALL_SWITCH) else {
        return;
    };
    let stamped = set_sun_dir(&mut rig, sun_from_x(30.0));
    let camera = ground_camera();
    let b30 = term_bytes(&rig);
    let lit = term_row(&rig, &b30, -3000..2000, 63);
    let dark = term_row(&rig, &b30, 2400..3900, 0);
    println!("30 degrees: lit row {lit:?}, dark row {dark:?}");
    for (k, (all, at)) in lit.iter().chain(&dark).enumerate() {
        assert_eq!(
            all,
            at,
            "layer {}: cells off their value at 30 degrees",
            k % 4
        );
    }
    assert!(lit[1..].iter().all(|c| c.0 > 0) && dark[1..].iter().all(|c| c.0 > 0));
    assert!(lit[0].0 > 0, "no near cell on the lit row");
    turn_sun(&mut rig, sun_from_x(28.0));
    let (n28, _) = run_term_out(&mut rig, &camera);
    assert_eq!(n28, 0, "tiles written on a 2 degree turn at the key step");
    assert!(
        term_bytes(&rig) == b30,
        "the term's bytes after a 2 degree turn"
    );
    turn_sun(&mut rig, sun_from_x(10.0));
    let (n10, frames) = run_term_out(&mut rig, &camera);
    let books = svet_render::debug::sun_term_books(&rig.gpu);
    println!("10 degrees: {n10} tiles in {frames} frames, books {books:?}, {stamped} tiles");
    assert_eq!(n10, stamped, "every stamped tile written once");
    assert!(frames <= stamped.div_ceil(128), "{frames} frames");
    assert_eq!(books[0..2], [0, 0], "stale or uncomputed tiles left");
    let b10 = term_bytes(&rig);
    let lit = term_row(&rig, &b10, -3000..-2000, 63);
    let dark = term_row(&rig, &b10, 0..3900, 0);
    println!("10 degrees: lit row {lit:?}, dark row {dark:?}");
    for (k, (all, at)) in lit.iter().chain(&dark).enumerate() {
        assert_eq!(
            all,
            at,
            "layer {}: cells off their value at 10 degrees",
            k % 4
        );
    }
    assert!(lit[1..].iter().all(|c| c.0 > 0) && dark.iter().all(|c| c.0 > 0));
    let px = key_frame(&mut rig, &camera, 1);
    // The store's read is bilinear over the layer and the next coarser: a pixel within reach
    // of the generated ground's edge at |y| 1024 mixes the edge cell's lit side wall in, so
    // the shadowed ground is read two mip cells (128 voxels) inside it.
    const EDGE_IN: f32 = 1024.0 - 128.0;
    let clip: Vec<f32> = px
        .iter()
        .filter(|x| {
            x.found
                && x.level > 0
                && (0.0..3900.0).contains(&x.p[0])
                && x.p[1].abs() < EDGE_IN
                && x.p[2].abs() < 1e-3
        })
        .filter_map(|x| key_slot(x.slot))
        .collect();
    println!("10 degrees: clip ground pixels {}", clip.len());
    assert!(clip.len() > 100, "{} clip ground pixels", clip.len());
    assert!(
        clip.iter().all(|&v| v == 0.0),
        "a lit clip ground pixel at 10 degrees"
    );
}

/// The first word (`sun_term.wgsl`'s `Store`: bit 0 computed, bits 1..7 the fraction) of the
/// store at world column `x` of `layer`, from `bytes` ([`term_bytes`]); `None` where the layer
/// does not hold it.
fn term_texel(rig: &FarRig, bytes: &[u8], layer: u8, x: [i32; 2]) -> Option<u32> {
    let [near, levels, _] = svet_render::debug::sun_store_textures(&rig.gpu);
    let t = svet_render::debug::sun_term_texel(&rig.gpu, layer, x)?;
    let (w, h) = if layer == 0 {
        (near.width(), near.height())
    } else {
        (levels.width(), levels.height())
    };
    let base = if layer == 0 {
        0
    } else {
        (near.width() * near.height() + (u32::from(layer) - 1) * w * h) as usize
    };
    let i = 16 * (base + (t[1] * w + t[0]) as usize);
    Some(u32::from_le_bytes([
        bytes[i],
        bytes[i + 1],
        bytes[i + 2],
        bytes[i + 3],
    ]))
}

/// The two mips over level 3 (`sun_term.wgsl`'s `level_store_mips`, layers 4 and 5), each
/// read back with its width.
fn term_mips(rig: &FarRig) -> [(Vec<[u32; 4]>, u32); 2] {
    let [_, _, mips] = svet_render::debug::sun_store_textures(&rig.gpu);
    [0, 1].map(|m| {
        let w = (mips.width() >> m).max(1);
        (
            svet_render::debug::read_rgba32u_mip(&rig.device, &rig.queue, mips, m),
            w,
        )
    })
}

/// The first word of the store at world column `x` of mip layer `layer` (4 or 5) from `mips`
/// ([`term_mips`]): level 3's texel of the column shifted down by the layer's step over level
/// 3, as `sun_term.wgsl`'s `sun_tap` reads it.
fn mip_texel(
    rig: &FarRig,
    mips: &[(Vec<[u32; 4]>, u32); 2],
    layer: u8,
    x: [i32; 2],
) -> Option<u32> {
    let t = svet_render::debug::sun_term_texel(&rig.gpu, 3, x)?;
    let (texels, w) = &mips[usize::from(layer - 4)];
    let c = t.map(|v| v >> (layer - 3));
    texels.get((c[1] * w + c[0]) as usize).map(|t| t[0])
}

/// The key visibility `sun_term.wgsl`'s filtered read gives a ground hit at `p` (z 0, face
/// normal +z, under its column's top of height 0, so each tap's lit depth passes it and the
/// up face rule does not apply) of clip level `level`, `dist` voxels along its ray, the read's
/// footprint `px` voxels there per voxel of distance: bilinear over the four map cells around
/// its column in the finest layer whose map cell spans the footprint, mixed toward the next
/// coarser over the octave, through level 3 and its two mips (`mips`, [`term_mips`]). `None`
/// where a tap's cell is not held or not computed.
fn blended_ground_key(
    rig: &FarRig,
    bytes: &[u8],
    mips: &[(Vec<[u32; 4]>, u32); 2],
    p: [f32; 3],
    level: u8,
    px: f32,
) -> Option<f32> {
    let layer_vis = |layer: u8| -> Option<f32> {
        let e = (2i32 << layer) as f32;
        let q = [p[0] / e - 0.5, p[1] / e - 0.5];
        let b = q.map(|v| v.floor());
        let f = [q[0] - b[0], q[1] - b[1]];
        let mut v = 0.0;
        for i in 0..4 {
            let o = [i & 1, i >> 1];
            let w = (if o[0] == 1 { f[0] } else { 1.0 - f[0] })
                * (if o[1] == 1 { f[1] } else { 1.0 - f[1] });
            let c = [0, 1].map(|a| (b[a] as i32 + o[a]) * (2 << layer));
            let t = if layer <= 3 {
                term_texel(rig, bytes, layer, c)
            } else {
                mip_texel(rig, mips, layer, c)
            };
            let t = t.filter(|&t| t != 0)?;
            v += w * ((t >> 1) & 0x3F) as f32 / 63.0;
        }
        Some(v)
    };
    let u = (px / 2.0).log2();
    let l = (u.ceil().max(f32::from(level)) as u8).min(5);
    let w = if l >= 5 {
        0.0
    } else {
        (u - f32::from(l) + 1.0).clamp(0.0, 1.0)
    };
    let a = layer_vis(l)?;
    if w == 0.0 {
        return Some(a);
    }
    Some(a + (layer_vis(l + 1)? - a) * w)
}

/// Plan 0033 brief 7c bar 3: the term read is the blend of its cells. On bar 4's wall (the
/// levels from x -3072) under the key 30 degrees up from +x and the sun's own radius (0.2665
/// degrees; the shadow's line at x 2268, its penumbra 38 voxels), the camera still at (0.5,
/// 0.5, 1500.5) looking at the line with a 0.4 rad field of view under FSR 2 (the hit pass
/// jitters, the lighting at the internal size): in each of 16 frames every clip pixel of the
/// ground with hit x in [1900, 2700) and |y| under 400 holds the lit value the CPU blends from
/// the store's fractions read back ([`blended_ground_key`]) times the sun's height (the up
/// mean's cosine) within 2/255, and at least 100 of them read a visibility (the lit value over
/// that cosine) strictly between 0.1 and 0.9. Brief 7e re-points it at the store.
///
/// About 35 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn the_term_read_is_the_blend_of_its_cells() {
    use svet_render::settings::{Fsr2Settings, UpscalerKind};
    let world = wall_world_from([-24, -12, -6]);
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, WALL_SWITCH) else {
        return;
    };
    let _ = set_sun_dir(&mut rig, sun_from_x(30.0));
    rig.frame
        .set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    let eye = [0.5, 0.5, 1500.5];
    let vfov = 0.4f32;
    let camera = svet_render::Camera {
        pitch: -(1500.5f32 / 2267.5).atan(),
        vfov,
        ..camera_looking_x(eye)
    };
    let bytes = term_bytes(&rig);
    let mips = term_mips(&rig);
    let size = rig.frame.internal_size();
    // The read's footprint per voxel of distance: the view's width over its pixels, times the
    // footprint's render pixels.
    let per_t = 2.0 * (vfov * 0.5).tan() * size[0] as f32 / size[1] as f32 / size[0] as f32
        * READ_FOOTPRINT_PX;
    let (mut picked, mut off, mut worst, mut between_min) = (0usize, 0usize, 0f32, usize::MAX);
    for f in 0..16 {
        let px = key_frame(&mut rig, &camera, 1);
        let mut between = 0;
        for x in &px {
            let on = x.found
                && x.level > 0
                && (1900.0..2700.0).contains(&x.p[0])
                && x.p[1].abs() < 400.0
                && x.p[2].abs() < 1e-3
                && near(x.n, [0.0, 0.0, 1.0]);
            if !on {
                continue;
            }
            picked += 1;
            let want = blended_ground_key(
                &rig,
                &bytes,
                &mips,
                [x.p[0], x.p[1], x.p[2]],
                x.level as u8,
                x.p[3] * per_t,
            )
            .expect("every tap's cell computed");
            // The slot holds the store's lit value: the visibility times the up normal's
            // cosine on the sun (the flat ground's up mean is (0, 0, 1) exactly).
            let lz = sun_from_x(30.0)[2];
            let got = key_slot(x.slot).expect("a key slot");
            let d = (got - want * lz).abs();
            worst = worst.max(d);
            off += usize::from(d > 2.0 / 255.0);
            between += usize::from(got / lz > 0.1 && got / lz < 0.9);
        }
        between_min = between_min.min(between);
        println!("frame {f}: strictly between 0.1 and 0.9: {between}");
    }
    println!(
        "blend: internal {size:?}, {picked} ground pixel-frames, {off} off the blend by more than 2/255, worst {worst:.4}; at least {between_min} between 0.1 and 0.9 a frame"
    );
    assert!(picked > 16 * 500, "{picked} ground pixel-frames");
    assert_eq!(off, 0, "pixel-frames off the CPU's blend (worst {worst})");
    assert!(
        between_min >= 100,
        "{between_min} pixels between 0.1 and 0.9 in a frame"
    );
}

/// The step of brief 7e's store tests: a box of 8 voxels on the plane at x [128, 192), y [-32,
/// 32), aligned to level 3's map cell (16 voxels), so a level's cell is solid exactly where its
/// voxels are: a step of 8 near voxels, 4, 2 and 1 cells at levels 1, 2 and 3.
const STEP: ([i32; 3], [i32; 3]) = ([128, -32, 0], [192, 32, 8]);

/// [`wall_world_from`]'s extents with [`STEP`] in place of the wall.
fn step_world() -> World {
    let source = PlaneBoxSource::new(GROUND).with_box(STEP.0, STEP.1, GROUND);
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    for (k, lo, hi) in [
        (1, [-24, -8, -1], [23, 8, 8]),
        (2, [-12, -4, -1], [23, 4, 4]),
        (3, [-6, -2, -1], [21, 2, 2]),
    ] {
        world.generate_clip(k, ChunkExtent::new(lo, hi), MipRule::Half, &source, 4);
    }
    world
}

/// Whether layer `layer`'s cell `q` (cells of `2^layer` voxels) is solid in [`step_world`].
fn step_solid(layer: u8, q: [i32; 3]) -> bool {
    let s = |v: i32| v >> layer;
    q[2] < 0 || (0..3).all(|a| s(STEP.0[a]) <= q[a] && q[a] < s(STEP.1[a]))
}

/// The height (top voxel + 1) of map cell `c` of `layer` in [`step_world`].
fn step_top(layer: u8, c: [i32; 2]) -> i32 {
    let mut h = 0;
    for i in 0..4 {
        let col = [2 * c[0] + (i & 1), 2 * c[1] + (i >> 1)];
        if step_solid(layer, [col[0], col[1], 0]) {
            h = h.max((8 >> layer) << layer);
        }
    }
    h
}

/// `far_sun.wgsl`'s `layer_gradient` on the CPU.
fn step_gradient(layer: u8, q: [i32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let mut g = [0f32; 3];
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                if (x, y, z) != (0, 0, 0) && step_solid(layer, [q[0] + x, q[1] + y, q[2] + z]) {
                    g[0] += x as f32;
                    g[1] += y as f32;
                    g[2] += z as f32;
                }
            }
        }
    }
    let l = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
    if l < 1e-6 {
        fallback
    } else {
        g.map(|v| -v / l)
    }
}

/// One map cell's store geometry: the up mean, the four walls' means and areas (+x, -x, +y, -y).
#[derive(Debug, Clone, Copy, PartialEq)]
struct StoreGeo {
    up: [f32; 3],
    walls: [[f32; 3]; 4],
    area: [f32; 4],
}

const SIDES: [[i32; 2]; 4] = [[1, 0], [-1, 0], [0, 1], [0, -1]];

/// `far_sun.wgsl`'s `store_geometry` on the CPU, over [`step_world`].
fn step_geometry(layer: u8, c: [i32; 2]) -> StoreGeo {
    let own = step_top(layer, c);
    let zt = (own - 1) >> layer;
    let (mut up, mut n_up) = ([0f32; 3], 0.0);
    for i in 0..4 {
        let col = [2 * c[0] + (i & 1), 2 * c[1] + (i >> 1)];
        for dz in 0..4 {
            let q = [col[0], col[1], zt - dz];
            if step_solid(layer, q) {
                if !step_solid(layer, [q[0], q[1], q[2] + 1]) {
                    let n = step_gradient(layer, q, [0.0, 0.0, 1.0]);
                    (0..3).for_each(|a| up[a] += n[a]);
                    n_up += 1.0;
                }
                break;
            }
        }
    }
    let up = if n_up > 0.0 {
        up.map(|v| v / n_up)
    } else {
        [0.0, 0.0, 1.0]
    };
    let mut g = StoreGeo {
        up,
        walls: [[0.0; 3]; 4],
        area: [0.0; 4],
    };
    for (k, side) in SIDES.iter().enumerate() {
        let hn = step_top(layer, [c[0] + side[0], c[1] + side[1]]);
        let h = (own - hn) >> layer;
        if h <= 0 {
            continue;
        }
        let n = h.min(8);
        let first = [2 * c[0] + side[0].max(0), 2 * c[1] + side[1].max(0)];
        let along = [side[1].abs(), side[0].abs()];
        let face = [side[0] as f32, side[1] as f32, 0.0];
        let (mut sum, mut cnt) = ([0f32; 3], 0.0);
        for j in 0..n {
            let q = [
                first[0] + along[0] * (j & 1),
                first[1] + along[1] * (j & 1),
                zt - (j * h) / n,
            ];
            if step_solid(layer, q) && !step_solid(layer, [q[0] + side[0], q[1] + side[1], q[2]]) {
                let v = step_gradient(layer, q, face);
                (0..3).for_each(|a| sum[a] += v[a]);
                cnt += 1.0;
            }
        }
        g.area[k] = h as f32;
        g.walls[k] = if cnt > 0.0 { sum.map(|v| v / cnt) } else { up };
    }
    g
}

/// `sun_term.wgsl`'s `bits_get` on a store texel.
fn store_bits(t: [u32; 4], off: u32, n: u32) -> u32 {
    let (w, s) = ((off / 32) as usize, off % 32);
    let mut v = t[w] >> s;
    if s + n > 32 {
        v |= t[w + 1] << (32 - s);
    }
    v & ((1 << n) - 1)
}

/// A store texel unpacked: computed, the fraction, the line, and its geometry.
fn store_unpack(t: [u32; 4]) -> (bool, f32, u32, StoreGeo) {
    let vec = |off: u32, n: u32, m: f32| {
        [0, 1, 2].map(|a| (store_bits(t, off + a * n, n) as f32 - m) / m)
    };
    let g = StoreGeo {
        up: vec(33, 7, 63.0),
        walls: [0, 1, 2, 3].map(|i| vec(54 + 18 * i, 6, 31.0)),
        area: [0, 1, 2, 3].map(|i| store_bits(t, 17 + 4 * i, 4) as f32),
    };
    (
        t[0] & 1 == 1,
        store_bits(t, 1, 6) as f32 / 63.0,
        store_bits(t, 7, 10),
        g,
    )
}

/// The store's texels read back: the near map's, the levels' (three layers) and the two mips
/// over level 3.
fn store_texels(rig: &FarRig) -> [Vec<[u32; 4]>; 4] {
    let [near, levels, mips] = svet_render::debug::sun_store_textures(&rig.gpu);
    let r = |t, m| svet_render::debug::read_rgba32u_mip(&rig.device, &rig.queue, t, m);
    [r(near, 0), r(levels, 0), r(mips, 0), r(mips, 1)]
}

/// The store's texel of world column `x` in `layer` (0 near, `k` level `k`), from `texels`
/// ([`store_texels`]); `None` where the layer does not hold it.
fn store_at(rig: &FarRig, texels: &[Vec<[u32; 4]>; 4], layer: u8, x: [i32; 2]) -> Option<[u32; 4]> {
    let [near, levels, _] = svet_render::debug::sun_store_textures(&rig.gpu);
    let t = svet_render::debug::sun_term_texel(&rig.gpu, layer, x)?;
    Some(if layer == 0 {
        texels[0][(t[1] * near.width() + t[0]) as usize]
    } else {
        let (w, h) = (levels.width(), levels.height());
        texels[1][((u32::from(layer) - 1) * w * h + t[1] * w + t[0]) as usize]
    })
}

/// The map cells of `layer` over [`STEP`] and two cells around it.
fn step_cells(layer: u8) -> Vec<[i32; 2]> {
    let e = 2 << layer;
    let span = |a: usize| (STEP.0[a] / e - 2)..(STEP.1[a] / e + 2);
    span(1).flat_map(|y| span(0).map(move |x| [x, y])).collect()
}

/// The rig of [`step_world`] at [`wall_rig`]'s placement under the key `el` degrees up from +x.
fn step_rig(el: f32) -> Option<FarRig> {
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let mut rig = rig_at(&step_world(), true, &place, WALL_SWITCH)?;
    set_sun(&mut rig, el);
    Some(rig)
}

/// Plan 0033 brief 7e bar 3, the store's geometry. On [`STEP`] under the key 30 degrees up
/// from +x, every map cell of the near map and each level over the step and two cells around
/// it is computed and holds the geometry `far_sun.wgsl` bakes, summed on the CPU
/// ([`step_geometry`]): the areas exactly (a flat ground cell none, a cell over the step `8 /
/// 2^k` on its side) and each mean within one quantisation step an axis (1/63 up, 1/31 a
/// wall). A flat ground cell holds the up normal (0, 0, 1) at full length exactly.
///
/// About 29 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn the_store_holds_its_cells_geometry() {
    let Some(rig) = step_rig(30.0) else {
        return;
    };
    let texels = store_texels(&rig);
    let (mut cells, mut walled, mut flat) = (0, [0; 4], 0);
    for layer in 0..=3u8 {
        let e = 2 << layer;
        for c in step_cells(layer) {
            let t = store_at(&rig, &texels, layer, [c[0] * e, c[1] * e])
                .unwrap_or_else(|| panic!("layer {layer} cell {c:?} not held"));
            let (found, _, _, got) = store_unpack(t);
            assert!(found, "layer {layer} cell {c:?} not computed");
            let want = step_geometry(layer, c);
            assert_eq!(got.area, want.area, "layer {layer} cell {c:?} areas");
            let within =
                |a: [f32; 3], b: [f32; 3], q: f32| (0..3).all(|i| (a[i] - b[i]).abs() <= q + 1e-4);
            assert!(
                within(got.up, want.up, 1.0 / 63.0),
                "layer {layer} cell {c:?} up {:?} against {:?}",
                got.up,
                want.up
            );
            for k in 0..4 {
                assert!(
                    within(got.walls[k], want.walls[k], 1.0 / 31.0),
                    "layer {layer} cell {c:?} wall {k} {:?} against {:?}",
                    got.walls[k],
                    want.walls[k]
                );
            }
            if want.area == [0.0; 4] && want.up == [0.0, 0.0, 1.0] {
                assert_eq!(
                    got.up,
                    [0.0, 0.0, 1.0],
                    "layer {layer} cell {c:?}: a flat cell's up"
                );
                flat += 1;
            }
            if want.area[1] > 0.0 {
                assert_eq!(want.area[1], (8 >> layer) as f32);
                walled[usize::from(layer)] += 1;
            }
            cells += 1;
        }
    }
    println!(
        "store geometry: {cells} cells, {flat} flat, cells over the step's -x side by layer {walled:?}"
    );
    assert!(
        walled.iter().all(|&n| n >= 2) && flat > 100,
        "the scene's cells"
    );
}

/// Plan 0033 brief 7e bar 3, the mips and the turn. On [`STEP`] under the key 30 degrees up from
/// +x: each texel of the two mips over level 3 over the step is the mean of its four (sixteen)
/// level-3 texels, each wall mean premultiplied by its wall's share above the line, within one
/// quantisation step (areas rounded half to even, as WGSL rounds). A turn to 28 degrees (inside the 3 degree step) writes 0
/// tiles and leaves the store's bytes equal; a turn to 10 writes every tile again and leaves
/// every geometry bit (17 to 126) of the near map's and the levels' texels equal, while the
/// fraction or the line moves on some cell.
///
/// About 37 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn the_store_mips_are_means_and_a_turn_keeps_its_geometry() {
    let Some(mut rig) = step_rig(30.0) else {
        return;
    };
    let texels = store_texels(&rig);
    let [_, levels, mips] = svet_render::debug::sun_store_textures(&rig.gpu);
    let (lw, lh) = (levels.width(), levels.height());
    let mut checked = 0;
    for c in step_cells(3) {
        let Some(t) = svet_render::debug::sun_term_texel(&rig.gpu, 3, [c[0] * 16, c[1] * 16])
        else {
            continue;
        };
        for (m, n) in [(1u32, 2i32), (2, 4)] {
            if t[0] % (n as u32) != 0 || t[1] % (n as u32) != 0 || c[0] % n != 0 || c[1] % n != 0 {
                continue;
            }
            let mut want = (0f32, [0f32; 3], [[0f32; 3]; 4], [0f32; 4]);
            for dy in 0..n {
                for dx in 0..n {
                    let at = (2 * lw * lh + (t[1] + dy as u32) * lw + t[0] + dx as u32) as usize;
                    let (_, frac, line, g) = store_unpack(texels[1][at]);
                    want.0 += frac;
                    (0..3).for_each(|a| want.1[a] += g.up[a]);
                    for k in 0..4 {
                        let share = if line >= 1023 || g.area[k] <= 0.0 {
                            1.0
                        } else {
                            ((line as f32 + 0.5) * 8.0 / (g.area[k] * 8.0)).clamp(0.0, 1.0)
                        };
                        (0..3).for_each(|a| want.2[k][a] += g.walls[k][a] * share);
                        want.3[k] += g.area[k];
                    }
                }
            }
            let inv = 1.0 / (n * n) as f32;
            let mw = mips.width() >> (m - 1);
            let got = texels[1 + m as usize][((t[1] / n as u32) * mw + t[0] / n as u32) as usize];
            let (found, frac, line, g) = store_unpack(got);
            assert!(found && line == 1023, "mip {m} over {c:?}");
            assert!(
                (frac - want.0 * inv).abs() <= 1.0 / 63.0 + 1e-4,
                "mip {m} over {c:?} frac"
            );
            for a in 0..3 {
                assert!(
                    (g.up[a] - want.1[a] * inv).abs() <= 1.0 / 63.0 + 1e-4,
                    "mip {m} over {c:?} up"
                );
                for k in 0..4 {
                    assert!(
                        (g.walls[k][a] - want.2[k][a] * inv).abs() <= 1.0 / 31.0 + 1e-4,
                        "mip {m} over {c:?} wall {k}: {:?} against {:?}",
                        g.walls[k],
                        want.2[k].map(|v| v * inv)
                    );
                }
            }
            for k in 0..4 {
                assert_eq!(
                    g.area[k],
                    (want.3[k] * inv).round_ties_even(),
                    "mip {m} over {c:?} area {k}"
                );
            }
            checked += 1;
        }
    }
    println!("store mips: {checked} texels checked");
    assert!(checked >= 4, "{checked} mip texels over the step");
    let camera = ground_camera();
    turn_sun(&mut rig, sun_from_x(28.0));
    let (n28, _) = run_term_out(&mut rig, &camera);
    assert_eq!(n28, 0, "tiles written on a 2 degree turn");
    assert!(
        store_texels(&rig) == texels,
        "the store's bytes after a 2 degree turn"
    );
    turn_sun(&mut rig, sun_from_x(10.0));
    let (n10, _) = run_term_out(&mut rig, &camera);
    let after = store_texels(&rig);
    let geo = |t: [u32; 4]| [t[0] >> 17, t[1], t[2], t[3]];
    let (mut moved, mut total) = (0usize, 0usize);
    for k in 0..2 {
        for (a, b) in texels[k].iter().zip(&after[k]) {
            if a[0] & 1 == 1 {
                assert_eq!(geo(*a), geo(*b), "a geometry bit moved on the turn");
                total += 1;
                moved += usize::from(store_bits(*a, 1, 16) != store_bits(*b, 1, 16));
            }
        }
    }
    println!(
        "turn to 10 degrees: {n10} tiles, {moved} of {total} computed texels moved their fraction or line"
    );
    assert!(n10 > 0 && moved > 0, "the turn rewrote nothing");
}

/// Readings, run by hand (`--run-ignored only -E 'test(=sun::reading::<name>)'`).
mod reading {
    use super::*;

    #[allow(
        clippy::disallowed_methods,
        reason = "a reading of the sun term pass's wall time; nothing asserts on it"
    )]
    fn clock() -> std::time::Instant {
        std::time::Instant::now()
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "a reading of the sun term pass's wall time; nothing asserts on it"
    )]
    fn ms_since(t: std::time::Instant) -> f64 {
        t.elapsed().as_secs_f64() * 1e3
    }

    /// Brief 7e bar 3's reading: the sun term pass's wall time a tile (drain submitted and
    /// waited on, `SVET_TEST_ADAPTER`'s device) on [`wall_world_from`]`([-24, -12, -6])`: every
    /// tile fresh under the key 30 degrees up from +x (the store's geometry baked), then a turn
    /// to 10 degrees and back to 30 (the turn alone: the geometry kept), each drain three times
    /// from a fresh rig's books where it repeats (the turn pair alternates).
    #[test]
    #[ignore = "reading"]
    fn sun_pass_time_a_tile() {
        let world = wall_world_from([-24, -12, -6]);
        let place = Place {
            focus: VoxelCoord(EYE.map(|v| v as i32)),
            levels: 3,
            clip_window: 22,
            clip_records: 2048,
            budget: 256 << 20,
        };
        for run in 0..3 {
            let Some((device, queue, name)) = reading_device(place.budget) else {
                return;
            };
            let mut rig = rig_with(device, queue, &world, true, &place, WALL_SWITCH);
            rig.frame.set_lighting(svet_render::settings::Lighting {
                lamp: false,
                ..svet_render::settings::Lighting::default()
            });
            let drain = |rig: &mut FarRig, el: f32| {
                turn_sun(rig, sun_from_x(el));
                let _ = rig.device.poll(wgpu::PollType::wait_indefinitely());
                let t = clock();
                let n = rig.frame.drain_sun_terms(&rig.gpu, EYE).tiles;
                let _ = rig.device.poll(wgpu::PollType::wait_indefinitely());
                let ms = ms_since(t);
                (n, ms)
            };
            for (arm, el) in [("fresh", 30.0), ("turn", 10.0), ("turn", 30.0)] {
                let (n, ms) = drain(&mut rig, el);
                println!(
                    "sun pass {name} run {run} {arm} to {el}: {n} tiles in {ms:.1} ms, {:.2} us a tile",
                    ms * 1e3 / f64::from(n.max(1))
                );
            }
        }
    }
}

/// [`a_far_hit_with_no_sun_cell_reads_its_horizon`]'s sun elevation, degrees: the wall's top
/// shadows the ground from about x 285, and the up face's lit field `127 sin el` (32.87) lies
/// off a rounding edge.
const NO_CELL_EL: f32 = 15.0;

/// The display of [`wall_world`] from [`ground_camera`] under the sun [`NO_CELL_EL`] up from
/// +x with the sun term drained: the fnv hash of its rgba bytes on lavapipe, every sun cell
/// computed, so no pixel takes the no-cell walk (Plan 0141 Phase 2; updated for Plan 0153 folded
/// `level_columns` far sky and still-camera temporal blending).
const NO_CELL_SETTLED_HASH: u64 = 0xfdaa_c40e_7c61_1580;

/// Plan 0141 Phase 2: a far hit with no sun cell reads its horizon. [`wall_world`] under the
/// sun [`NO_CELL_EL`] up from +x, the sun term's pass held (`debug::hold_sun_term`) so no tile
/// is computed. The test's own horizon at a far ground pixel (z 0, normal +z, x in [0, 500)) is
/// the wall's top (z 1000) over its near face (x 4000), from the pixel lifted as the walk lifts
/// it (its level's map cell and half a voxel). Every pixel under it by more than the disc's ramp
/// (the disc's radius, the walk's widening and the map cell's tangent) has the record's lit
/// field 0, exact; every one in the open by more than the ramp has the up face's cosine,
/// `round(127 sin el)`, exact. Released and drained, the display is the one before the phase
/// ([`NO_CELL_SETTLED_HASH`]), exact.
///
/// Read on the tree before the phase (it bites): the pixels under the wall read the cosine.
/// About 38.5 s on lavapipe at the gate, over the soak line.
#[test]
#[ignore = "soak"]
fn a_far_hit_with_no_sun_cell_reads_its_horizon() {
    let world = wall_world();
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, WALL_SWITCH) else {
        return;
    };
    svet_render::debug::hold_sun_term(&rig.gpu, true);
    set_sun(&mut rig, NO_CELL_EL);
    let camera = ground_camera();
    for _ in 0..2 {
        rig.frame
            .render_once(&rig.gpu, &camera, &LightSettings::default());
    }
    let (d, q) = (&rig.device, &rig.queue);
    let pos = svet_render::debug::read_rgba32f(d, q, svet_render::debug::hit_positions(&rig.frame));
    let info = svet_render::debug::read_rgba16u(d, q, svet_render::debug::hit_records(&rig.frame));
    let tan_e = NO_CELL_EL.to_radians().tan();
    let r = svet_render::sky::SUN_ANGULAR_RADIUS.tan();
    let open_lit = (127.0 * NO_CELL_EL.to_radians().sin()).round() as u16;
    let (mut under, mut open, mut ramp) = (Vec::new(), Vec::new(), 0usize);
    for (p, rec) in pos.iter().zip(&info) {
        let level = (rec[3] >> 7) & 3;
        let n = svet_render::test_support::octa16_normal(rec[0], rec[1]);
        if rec[3] & 1 == 0
            || level == 0
            || !(0.0..500.0).contains(&p[0])
            || p[2].abs() > 1e-3
            || !near(n, [0.0, 0.0, 1.0])
        {
            continue;
        }
        let cell = f32::from(2u16 << level);
        let d = (FAR_WALL.0[0] as f32 - p[0]).max(1.0);
        let tan_h = (FAR_WALL.1[2] as f32 - (cell + 0.5)) / d;
        let margin = r + cell * tan_e / d + cell * FAR_WALL.1[2] as f32 / (d * d);
        let lit = rec[3] >> 9;
        if tan_h > tan_e + margin {
            under.push(lit);
        } else if tan_h < tan_e - margin {
            open.push(lit);
        } else {
            ramp += 1;
        }
    }
    let count = |v: &[u16], x: u16| v.iter().filter(|&&l| l == x).count();
    println!(
        "sun term held: far ground pixels under the wall {} (lit 0: {}), in the open {} (lit {open_lit}: {}), in the ramp {ramp}",
        under.len(),
        count(&under, 0),
        open.len(),
        count(&open, open_lit)
    );
    assert!(
        under.len() > 100,
        "{} far ground pixels under the wall",
        under.len()
    );
    assert!(
        open.len() > 100,
        "{} far ground pixels in the open",
        open.len()
    );
    assert_eq!(
        count(&under, 0),
        under.len(),
        "lit far ground under the wall"
    );
    assert_eq!(count(&open, open_lit), open.len(), "far ground in the open");

    svet_render::debug::hold_sun_term(&rig.gpu, false);
    set_sun(&mut rig, NO_CELL_EL);
    for _ in 0..2 {
        rig.frame
            .render_once(&rig.gpu, &camera, &LightSettings::default());
    }
    let hash = fnv(&rig.frame.read_rgba8());
    println!("released and drained: hash {hash:#018x}");
    assert_eq!(hash, NO_CELL_SETTLED_HASH, "the settled display");
}

/// Plan 0145 Phase 4's cliff: the plane `z < 0`, rock under z 256 where `x + y / 2 >= 300` (a
/// face 27 degrees off the grid, so its level-3 cells step along it), and a wall in front of
/// it, x 192..208 under z 120, whose shadow line crosses the cliff.
#[derive(Clone, Copy)]
struct Cliff;

impl Cliff {
    const TOP: i32 = 256;
    const WALL: ([i32; 2], i32) = ([192, 208], 120);

    fn solid(v: [i32; 3]) -> bool {
        v[2] < 0
            || (v[2] < Self::TOP && v[0] + v[1].div_euclid(2) >= 300)
            || (v[2] < Self::WALL.1 && (Self::WALL.0[0]..Self::WALL.0[1]).contains(&v[0]))
    }

    /// The one material of the full chunk at `lo` when it has one.
    fn plain(lo: [i32; 3]) -> Option<MaterialId> {
        let hi = lo.map(|v| v + 63);
        let wall = lo[0] < Self::WALL.0[1] && hi[0] >= Self::WALL.0[0] && lo[2] < Self::WALL.1;
        if hi[2] < 0 || (hi[2] < Self::TOP && lo[0] + lo[1].div_euclid(2) >= 300) {
            Some(GROUND)
        } else if lo[2] >= 0 && !wall && (lo[2] >= Self::TOP || hi[0] + hi[1].div_euclid(2) < 300) {
            Some(svet_world::AIR)
        } else {
            None
        }
    }
}

impl svet_world::WorldSource for Cliff {
    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        svet_world::FnSource(|v| {
            if Self::solid(v) {
                GROUND
            } else {
                svet_world::AIR
            }
        })
        .chunk(coord, out);
    }

    fn coarse_chunk(
        &self,
        at: svet_world::lod::ClipCoord,
        rule: MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> svet_world::lod::ClipFill {
        for full in at.full_chunks().coords() {
            match Self::plain(full.min_voxel().0) {
                Some(m) => svet_world::lod::write_uniform(out, at, full, m),
                None => {
                    let mut chunk = svet_world::layout::Chunk::default();
                    self.chunk(full, &mut chunk);
                    let mips = svet_world::lod::ChunkMips::build_with(&chunk, rule);
                    svet_world::lod::write_mips(out, at, full, &mips);
                }
            }
        }
        svet_world::lod::ClipFill::Cells
    }
}

/// The sun of the cliff's test: 31 degrees up, from -x and 21 degrees toward +y.
const CLIFF_SUN: [f32; 3] = [-0.8, 0.3, 0.52];

/// The cliff's lit pixels of one frame, by pixel row: the level-3 hits on the cliff's face
/// (off the plane and under the cliff's top by 8 voxels) at least 32 voxels over the wall's
/// shadow line at their column, each with its pixel's x and its key value.
fn cliff_lit_rows(px: &[KeyPx]) -> Vec<Vec<(u32, f32)>> {
    let len = CLIFF_SUN.iter().map(|v| v * v).sum::<f32>().sqrt();
    let s = CLIFF_SUN.map(|v| v / len);
    (0..HEIGHT)
        .map(|y| {
            (0..WIDTH)
                .filter_map(|x| {
                    let k = &px[(y * WIDTH + x) as usize];
                    // The wall's top edge at x 208 seen from the hit toward the sun.
                    let run = (k.p[0] - Cliff::WALL.0[1] as f32) / -s[0];
                    let line = Cliff::WALL.1 as f32 - run * s[2];
                    let on = k.found
                        && k.level == 3
                        && k.p[2] > 8.0
                        && k.p[2] < Cliff::TOP as f32 - 8.0
                        && k.p[0] > 240.0
                        && k.p[2] > line + 32.0;
                    on.then(|| (x, key_slot(k.slot).expect("a key value")))
                })
                .collect()
        })
        .collect()
}

/// Plan 0145 Phase 4: a stand-in cell shows no column stripe. [`Cliff`] with level 3 alone
/// generated past a near store of one chunk around the eye, so the cliff 300 voxels away is
/// level 3's cells inside level 3's start (1408). From 260 voxels up, looking down at the
/// cliff's face over the wall's shadow line through a 20 degree lens (a lighting pixel is 1.2
/// voxels there, under the cell's 8), no two neighbouring pixels of a row on the lit side
/// differ in key value by more than 0.05, and the lit side's key mean is within 0.05 of 0.644,
/// the cliff's wall read with the store's wall sample on its riser (the architect's code
/// reading of Plan 0145 Phase 4, RTX): a read that darkens the stand-in (a footprint of two
/// cells read 0.385) or keeps the up mean's normal on a riser (0.724) fails.
///
/// Read on the tree before the phase (RTX, `0c5cbd72`): the largest step 0.195, 1813 of 45 493
/// pairs over 0.05; with it, 0.096 and 862 (Plan 0145 Phase 4, the readings log).
#[test]
#[ignore = "soak"]
fn a_stand_in_cell_shows_no_column_stripe() {
    let world = World::generate(
        ChunkExtent::new([-1, -1, -1], [1, 1, 5]),
        &Cliff,
        &cave_table(),
    );
    world.generate_clip(
        3,
        ChunkExtent::new([-1, -1, -1], [2, 1, 1]),
        MipRule::Half,
        &Cliff,
        4,
    );
    let eye = [0.5, 0.5, 260.5];
    let place = Place {
        focus: VoxelCoord(eye.map(|v| v as i32)),
        levels: 3,
        clip_window: 8,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, [96.0, 704.0, 1408.0, 3072.0]) else {
        return;
    };
    let len = CLIFF_SUN.iter().map(|v| v * v).sum::<f32>().sqrt();
    set_sun_dir(&mut rig, CLIFF_SUN.map(|v| v / len));
    let camera = svet_render::Camera {
        pitch: -(130.0f32 / 300.0).atan(),
        vfov: 20f32.to_radians(),
        ..camera_looking_x(eye)
    };
    let px = key_frame(&mut rig, &camera, 4);
    let rows = cliff_lit_rows(&px);
    let (mut pairs, mut worst, mut sum, mut n) = (0usize, (0.0f32, 0u32, 0u32), 0.0f32, 0usize);
    let mut over = 0usize;
    for (y, row) in rows.iter().enumerate() {
        n += row.len();
        sum += row.iter().map(|p| p.1).sum::<f32>();
        for w in row.windows(2).filter(|w| w[1].0 == w[0].0 + 1) {
            pairs += 1;
            let step = (w[1].1 - w[0].1).abs();
            over += usize::from(step > 0.05);
            if step > worst.0 {
                worst = (step, w[0].0, y as u32);
            }
        }
    }
    let least = rows
        .iter()
        .flatten()
        .map(|p| p.1)
        .fold(f32::INFINITY, f32::min);
    let most = rows.iter().flatten().map(|p| p.1).fold(0.0, f32::max);
    println!(
        "cliff: {n} lit pixels, key mean {:.3}, least {least:.3}, largest {most:.3}; {pairs} neighbour pairs, {over} over 0.05, the largest step {:.3} at pixel ({}, {})",
        sum / n.max(1) as f32,
        worst.0,
        worst.1,
        worst.2
    );
    for y in (0..HEIGHT as usize).step_by(30) {
        let line: Vec<String> = rows[y].iter().map(|p| format!("{:.2}", p.1)).collect();
        println!("row {y}: {}", line.join(" "));
    }
    let around: Vec<String> = rows[worst.2 as usize]
        .iter()
        .filter(|p| p.0.abs_diff(worst.1) <= 12)
        .map(|p| format!("{}:{:.3}", p.0, p.1))
        .collect();
    println!("the worst step's row {}: {}", worst.2, around.join(" "));
    assert!(
        pairs >= 2000,
        "rig fault: {pairs} neighbour pairs on the lit side"
    );
    assert!(
        worst.0 <= 0.05,
        "a step of {:.3} between two neighbours at pixel ({}, {}); {over} of {pairs} pairs over 0.05",
        worst.0,
        worst.1,
        worst.2
    );
    let mean = sum / n as f32;
    assert!(
        (0.594..=0.694).contains(&mean),
        "the lit side's key mean {mean:.3}, not within 0.05 of 0.644"
    );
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
    let switch = [64.0, f32::MAX, f32::MAX, 1.0e9];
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
        sky_rays: 1,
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
            if r[3] & 1 == 0 || (r[3] >> 7) & 3 == 0 || p[3] < switch[0] + 64.0 {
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
