//! `castle_gate.png`: the castle's gate golden on the software adapter (lavapipe), from a
//! world built from only the castle tiles that meet its view; `castle_sun_nave.png` and
//! `castle_sun_ward.png`, the crusader fortress on the hills of seed 1 at noon, the same way.
//! `SVET_BLESS=1` rewrites them.

use flythrough::test_support as support;

use flythrough::castle;
use svet_render::test_support::FrameSetters;
use svet_world::VoxelCoord;

/// The gate golden's world: chunks x -1..4, y -4..5, z -1..4 around the spawn's view, built
/// from only the castle tiles that meet them.
fn gate_world() -> (svet_world::World, usize) {
    let extent = svet_world::ChunkExtent::new([-1, -4, -1], [4, 5, 4]);
    let (lo, hi) = (extent.min.0.map(|c| c * 64), extent.max.0.map(|c| c * 64));
    let file = castle::castle_vox_where(4, castle::tiles_meeting(lo, hi));
    let tiles = castle::tiles()
        .iter()
        .filter(|t| castle::tiles_meeting(lo, hi)(t))
        .count();
    let src = flythrough::hall_castle_source(
        1,
        castle::castle_prefabs(&file).expect("every index is mapped"),
    );
    drop(file);
    let table =
        flythrough::castle_materials(&flythrough::with_emissive_ore(&flythrough::cave_materials()));
    (svet_world::World::generate(extent, &src, &table), tiles)
}

/// The process's peak resident set in bytes from `/proc/self/status`, where there is one.
fn peak_rss() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: u64 = s
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kb * 1024)
}

/// `castle_gate.png`: the spawn pose facing the gate, the headlamp on and the torches lit,
/// after 16 frames of history, on lavapipe. The world holds only the 6 tiles that meet its
/// extent, and building it peaks under 300 MiB, read before a device opens: that peak is the
/// build's, and building every tile reads about 458 000 kB. The whole process's peak, which
/// is the frame's, is printed as a reading.
#[test]
fn castle_gate_golden() {
    use support::*;
    let (world, tiles) = gate_world();
    assert_eq!(tiles, 6);
    if let Some(peak) = peak_rss() {
        println!("castle_gate.png: build peak RSS {peak} B");
        assert!(peak < 300 << 20, "build peak RSS {peak} B");
    }
    let Some(img) = gate_image(&world, None) else {
        return;
    };
    assert_golden("castle_gate.png", &img);
    if let Some(peak) = peak_rss() {
        println!("castle_gate.png: process peak RSS {peak} B");
    }
}

/// The gate pose after 16 frames of history, the headlamp on and the torches lit, read back
/// as RGBA8; `None` without a software adapter. With `profile`, the frame renders at its
/// internal scale through FSR 2 and applies its `Live` and `Settle` fields, the exposure kept
/// at the golden's; its `Rebuild` fields do not reach the fixed mirror.
fn gate_image(world: &svet_world::World, profile: Option<svet_render::Profile>) -> Option<Vec<u8>> {
    use support::*;
    let mut rig = LookRig::new(world, None)?;
    if let Some(p) = profile {
        let mut s = svet_render::RenderSettings::profile(p);
        s.lighting.exposure = svet_render::exposure::Exposure::Manual(1.0);
        let output = [WIDTH, HEIGHT];
        rig.frame = svet_render::Frame::with_sizes(
            &rig.device,
            &rig.queue,
            s.scale.internal(output),
            output,
        );
        rig.frame
            .set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
                svet_render::settings::Fsr2Settings {
                    sharpness: s.fsr2.sharpness,
                    ..svet_render::settings::Fsr2Settings::default()
                },
            ));
        rig.frame.apply_settings(&s);
    }
    let (eye, yaw, pitch) = castle::CastleShot::Gate.pose();
    let camera = svet_render::Camera {
        position: eye.map(|v| v as f32 + 0.5).into(),
        yaw: (yaw as f32).to_radians(),
        pitch: (pitch as f32).to_radians(),
        vfov: 70f32.to_radians(),
    };
    rig.gpu.set_focus(VoxelCoord(eye));
    for _ in 0..4 {
        sync_now(&mut rig.gpu, world).expect("mirror fits the adapter");
    }
    // The store the cube faces read: the chunks around the eye's.
    rig.bake_around(world, eye, 1, 64);
    for _ in 0..16 {
        rig.frame
            .render_once(&rig.gpu, &camera, &svet_render::LightSettings::default());
    }
    let img = svet_render::debug::read_rgba8(&rig.device, &rig.queue, rig.frame.target());
    println!(
        "gate ({profile:?}): {} light samples, bins covering 1 %: {}",
        rig.gpu.light_samples(),
        bins_covering(&img, 0.01)
    );
    Some(img)
}

/// `profile_portable_gate.png`: the gate pose in the portable profile, held to the goldens'
/// floor (0.1 % of pixels over 2/255), and differing from the floor profile's image at the
/// same pose in more than that share, so the profile reached the frame. The gate holds the
/// torches and the lamp that portable's light cap and lamp bounce cut.
#[test]
#[ignore = "soak"]
fn portable_profile_golden() {
    use support::*;
    use svet_render::Profile;
    let (world, _) = gate_world();
    let Some(img) = gate_image(&world, Some(Profile::Portable)) else {
        return;
    };
    assert_golden("profile_portable_gate.png", &img);
    let floor = gate_image(&world, Some(Profile::Floor)).expect("the adapter rendered once");
    let f = fraction_differing(&img, &floor, 2);
    println!(
        "profile_portable_gate.png: {:.4} % of pixels differ from the floor's by more than 2/255",
        f * 100.0
    );
    assert!(
        f > 0.001,
        "portable: {:.4} % differ from the floor",
        f * 100.0
    );
}

/// The hills' castle at seed 1 over the castle-local box `lo..hi` (rounded out to chunks),
/// the hills' default sparse trees under it, built from only the castle tiles that meet it,
/// under the table `--source outdoor --castle` runs with; and the site.
fn sun_world(lo: [i32; 3], hi: [i32; 3]) -> (svet_world::World, castle::Site) {
    use flythrough::outdoor::OutdoorSource;
    use flythrough::trees::TreeDensity;
    let hills = OutdoorSource::new(1);
    let site = castle::Site::hills(|x, y| hills.height(x, y));
    let (wlo, whi) = (site.world(lo), site.world(hi));
    let extent = svet_world::ChunkExtent::new(
        wlo.map(|v| v.div_euclid(64)),
        whi.map(|v| (v + 63).div_euclid(64)),
    );
    let (clo, chi) = (extent.min.0.map(|c| c * 64), extent.max.0.map(|c| c * 64));
    let table = flythrough::outdoor_castle_materials();
    let stone = castle::stone_row(&table).expect("the castle's rows");
    let file = castle::fortress_vox_where(site.fortress, 4, site.tiles_meeting(clo, chi));
    let placements = castle::castle_prefabs_on(&file, &site, stone).expect("every index is mapped");
    drop(file);
    let forest = support::grown_set::forest(hills, TreeDensity::Sparse);
    let src = flythrough::castle_stamped(forest, &site, stone, placements);
    (svet_world::World::generate(extent, &src, &table), site)
}

/// `shot` at noon in `world`, at the outdoor goldens' picks (the
/// outdoor auto exposure with instant adaptation, the lamp off, the sky of 12:00): the store
/// baked over the eye's chunk and its neighbours, then 64 frames, read back as RGBA8; `None`
/// without a software adapter. The eye's exposure prints as a reading.
fn sun_image(
    world: &svet_world::World,
    site: &castle::Site,
    shot: castle::CastleShot,
) -> Option<Vec<u8>> {
    use flythrough::daylight::Clock;
    use support::*;
    use svet_render::exposure::{AutoExposure, Exposure};
    let mut rig = LookRig::new(world, None)?;
    while sync_now(&mut rig.gpu, world)
        .expect("mirror fits the adapter")
        .pending_chunks
        > 0
    {}
    rig.frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        exposure: Exposure::Auto(AutoExposure {
            min: flythrough::cli::OUTDOOR_MIN,
            ..AutoExposure::instant()
        }),
        ..svet_render::settings::Lighting::default()
    });
    let noon = Clock {
        minutes: 12.0 * 60.0,
        ..Clock::default()
    };
    rig.frame
        .set_sky(Some(noon.sky(flythrough::outdoor::BASE_Z as f32)));
    rig.frame.set_dt(1.0 / 60.0);
    let (eye, yaw, pitch) = shot.pose_on(site);
    let camera = svet_render::Camera {
        position: eye.map(|v| v as f32 + 0.5).into(),
        yaw: (yaw as f32).to_radians(),
        pitch: (pitch as f32).to_radians(),
        vfov: 70f32.to_radians(),
    };
    rig.gpu.set_focus(VoxelCoord(eye));
    rig.bake_around(world, eye, 1, 64);
    for _ in 0..64 {
        rig.frame
            .render_once(&rig.gpu, &camera, &svet_render::LightSettings::default());
    }
    let st = svet_render::debug::read_buffer(
        &rig.device,
        &rig.queue,
        svet_render::debug::exposure_state(&rig.frame),
        0,
        28,
    );
    let st = svet_render::exposure::ExposureState::from_bytes(&st);
    println!(
        "{} at noon: eye {:+.3} EV, {} light samples",
        shot.name(),
        st.current.log2(),
        rig.gpu.light_samples()
    );
    Some(svet_render::debug::read_rgba8(
        &rig.device,
        &rig.queue,
        rig.frame.target(),
    ))
}

/// `castle_sun_nave.png`: the hills' church at noon from the `nave` shot, looking west along
/// the vault at the rose, the light coming in through the lantern, the clerestory and the
/// glass. The world is the church's box from below its floor to over its spires' tops, so
/// no light ray leaves it through a wall the world cut off.
#[test]
#[ignore = "soak"]
fn castle_sun_nave_golden() {
    let (world, site) = sun_world([130, 140, -10], [530, 460, 650]);
    let Some(img) = sun_image(&world, &site, castle::CastleShot::Nave) else {
        return;
    };
    support::assert_golden("castle_sun_nave.png", &img);
}

/// `castle_sun_ward.png`: the hills' outer ward at noon from the `ward` shot, looking east
/// along the great hall's loggia, the outer wall's north-west corner behind the eye.
#[test]
#[ignore = "soak"]
fn castle_sun_ward_golden() {
    let (world, site) = sun_world([-170, -170, -60], [460, 60, 200]);
    let Some(img) = sun_image(&world, &site, castle::CastleShot::Ward) else {
        return;
    };
    support::assert_golden("castle_sun_ward.png", &img);
}

/// Mean linear RGB decoded from `rgba8unorm` (`pow(v / 255, 2.2)`) over `[x0..=x1] x [y0..=y1]`.
fn patch_linear_rgb(rgba: &[u8], width: u32, [x0, x1]: [u32; 2], [y0, y1]: [u32; 2]) -> [f32; 3] {
    let mut sum = [0.0f64; 3];
    let mut count = 0u64;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let idx = ((y * width + x) * 4) as usize;
            for k in 0..3 {
                sum[k] += (f64::from(rgba[idx + k]) / 255.0).powf(2.2);
            }
            count += 1;
        }
    }
    let inv = 1.0 / (count.max(1) as f64);
    sum.map(|v| (v * inv) as f32)
}

/// Plan 0181 Phase 2 (`< 9 s` on lavapipe): dusk castle processional-courtyard braziers driven
/// by `svet_runtime::media::ThermalEmitter` render bright warm fire cores, rising dark smoke
/// plumes against the twilight sky, and warm stone illumination/bounce on adjacent masonry.
#[test]
fn castle_dusk_courtyard_braziers_fire_smoke_and_bounce() {
    use flythrough::daylight::Clock;
    use flythrough::outdoor::OutdoorSource;
    use support::*;
    use svet_render::exposure::Exposure;
    use svet_render::settings::{LightHooks, Lighting, ToneMap};
    use svet_render::{MAX_LIGHTS, MAX_MEDIA_VOLUMES, VolumetricQuality};

    // Compact box strictly inside `Site::clear_box()` around the outer processional-way iron
    // brazier (`u = -102, v = 266`, floor `w = -1`, brazier rim `w = 13..15`, open dusk sky
    // above) so building + baking + rendering stays `< 9 s` on lavapipe.
    let hills = OutdoorSource::new(1);
    let site = castle::Site::hills(|x, y| hills.height(x, y));
    let (wlo, whi) = (site.world([-114, 250, -8]), site.world([-88, 304, 60]));
    let extent = svet_world::ChunkExtent::new(
        wlo.map(|v| v.div_euclid(64)),
        whi.map(|v| (v + 63).div_euclid(64)),
    );
    let (clo, chi) = (extent.min.0.map(|c| c * 64), extent.max.0.map(|c| c * 64));
    let table = flythrough::outdoor_castle_materials();
    let stone = castle::stone_row(&table).expect("the castle's rows");
    let file = castle::fortress_vox_where(site.fortress, 4, site.tiles_meeting(clo, chi));
    let placements = castle::castle_prefabs_on(&file, &site, stone).expect("every index is mapped");
    drop(file);
    let src = flythrough::castle_stamped(hills, &site, stone, placements);
    let world = svet_world::World::generate(extent, &src, &table);

    let Some(mut rig) = LookRig::new(&world, None) else {
        return;
    };
    while sync_now(&mut rig.gpu, &world)
        .expect("mirror fits the adapter")
        .pending_chunks
        > 0
    {}

    let settings = svet_render::RenderSettings {
        volumetrics: VolumetricQuality::Low,
        aerial: true,
        lighting: Lighting {
            lamp: false,
            lamp_bounce: true,
            filter: false,
            exposure: Exposure::Manual(0.75),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        },
        ..svet_render::RenderSettings::default()
    };
    rig.frame.apply_settings(&settings);
    rig.frame.light_mut().set_light_hooks(LightHooks {
        key_no_jitter: true,
        ..LightHooks::default()
    });
    // Equinox dusk twilight (`18:22`): twilight sky remains bright behind the rising dark smoke
    // column while courtyard limestone is dim enough for toned-down warm amber brazier firelight
    // (`~155`) and bounce to illuminate adjacent masonry cleanly without night whiteout.
    let dusk = Clock {
        minutes: 18.0 * 60.0 + 24.0,
        ..Clock::default()
    };
    rig.frame
        .set_sky(Some(dusk.sky(flythrough::outdoor::BASE_Z as f32)));
    rig.frame.set_dt(1.0 / 60.0);

    // Camera on the open paved processional way at `[-101, 296, 24]` looking due -Y (`2.9 m`
    // north of the iron brazier at `[-101, 267, 15]`): unobstructed line of sight between the
    // cypresses (`u = -116, -88`), with the fire core at lower-center, rising dark smoke against
    // the dusk sky at upper-center, and limestone courtyard paving directly below/beside it.
    let eye = site.world([-101, 296, 24]);
    let camera = svet_render::Camera {
        position: eye.map(|v| v as f32 + 0.5).into(),
        yaw: -90.0f32.to_radians(),
        pitch: 0.0,
        vfov: 70f32.to_radians(),
    };
    rig.gpu.set_focus(VoxelCoord(eye));

    // Control render: dusk courtyard with braziers extinguished (matched 2-frame settle).
    rig.frame.set_lights(&[]);
    rig.frame.set_media(&[]);
    rig.frame.reset_history();
    for _ in 0..2 {
        rig.frame
            .render_once(&rig.gpu, &camera, &svet_render::LightSettings::at_eye());
    }
    let off_rgba = svet_render::debug::read_rgba8(&rig.device, &rig.queue, rig.frame.target());

    // Live render: castle courtyard `ThermalEmitter` plumes + coupled flickering `Light::BOUNCE`.
    let emitters = flythrough::lights::castle_thermal_emitters(&site, world.voxel_size());
    let cam_m = eye.map(|v| v as f32 * world.voxel_size());
    let sampled = svet_runtime::media::sample_prioritized(
        &emitters,
        0.0,
        cam_m,
        world.voxel_size(),
        MAX_MEDIA_VOLUMES,
        MAX_LIGHTS,
    );
    assert!(!sampled.volumes.is_empty() && !sampled.lights.is_empty());
    rig.frame.set_lights(&sampled.lights);
    rig.frame.set_media(&sampled.volumes);
    rig.frame.reset_history();
    for _ in 0..2 {
        rig.frame
            .render_once(&rig.gpu, &camera, &svet_render::LightSettings::at_eye());
    }
    let on_rgba = svet_render::debug::read_rgba8(&rig.device, &rig.queue, rig.frame.target());

    let luma = |rgb: [f32; 3]| 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    // At `WIDTH=320, HEIGHT=180`, `vfov=70 deg`, `dy=2.9 m` (`half_h = 2.03 m`, `eye_z = 2.45 m`):
    // - Brazier flame core (`z = 1.65..2.05 m`): `px in [154, 166]`, `py in [108, 126]`.
    // - Upper rising smoke column (`z = 2.95..3.75 m` against twilight sky): `px in [152, 168]`, `py in [38, 66]`.
    // - Adjacent courtyard limestone paving beside the iron post: `px in [100, 140]`, `py in [156, 174]`.
    let off_core = patch_linear_rgb(&off_rgba, WIDTH, [154, 166], [108, 126]);
    let on_core = patch_linear_rgb(&on_rgba, WIDTH, [154, 166], [108, 126]);
    let off_smoke = patch_linear_rgb(&off_rgba, WIDTH, [152, 168], [38, 66]);
    let on_smoke = patch_linear_rgb(&on_rgba, WIDTH, [152, 168], [38, 66]);
    let off_stone = patch_linear_rgb(&off_rgba, WIDTH, [100, 140], [156, 174]);
    let on_stone = patch_linear_rgb(&on_rgba, WIDTH, [100, 140], [156, 174]);

    let off_core_y = luma(off_core);
    let on_core_y = luma(on_core);
    let off_smoke_y = luma(off_smoke);
    let on_smoke_y = luma(on_smoke);
    println!(
        "dusk castle courtyard brazier linear: core off={off_core:?} on={on_core:?}; smoke off={off_smoke:?} on={on_smoke:?}; stone off={off_stone:?} on={on_stone:?}"
    );
    assert!(
        on_core[0] > on_core[1] && on_core[1] > on_core[2] && on_core_y > off_core_y + 0.15,
        "dusk courtyard brazier must show bright warm fire core (R > G > B): off={off_core:?}, on={on_core:?}"
    );
    assert!(
        off_smoke_y > 0.01 && on_smoke_y < 0.85 * off_smoke_y,
        "rising dark smoke plume must visibly attenuate twilight sky above the brazier: off={off_smoke:?} (Y={off_smoke_y:.4}), on={on_smoke:?} (Y={on_smoke_y:.4})"
    );
    assert!(
        on_stone[0] > off_stone[0] + 0.03 && on_stone[0] > on_stone[2],
        "coupled thermal light must cast warm illumination/bounce onto adjacent courtyard masonry: off={off_stone:?}, on={on_stone:?}"
    );
}
