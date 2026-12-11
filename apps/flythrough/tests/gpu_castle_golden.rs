//! `castle_gate.png`: the castle's gate golden on the software adapter (lavapipe), from a
//! world built from only the castle tiles that meet its view; `castle_sun_nave.png` and
//! `castle_sun_ward.png`, the crusader fortress on the hills of seed 1 at noon, the same way.
//! `SVET_BLESS=1` rewrites them.

mod support;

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
        s.lighting.exposure = svet_render::settings::Lighting::default().exposure;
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
        rig.gpu
            .sync_now(world, &rig.device, &rig.queue)
            .expect("mirror fits the adapter");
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
    use flythrough::trees::{ForestSource, LEAF_FILL, TreeDensity};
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
    let forest = ForestSource::new(hills, TreeDensity::Sparse, LEAF_FILL);
    let src = flythrough::castle_stamped(forest, &site, stone, placements);
    (svet_world::World::generate(extent, &src, &table), site)
}

/// `shot` at noon in `world`, at the outdoor goldens' picks (the half lighting tier, the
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
    while rig
        .gpu
        .sync_now(world, &rig.device, &rig.queue)
        .expect("mirror fits the adapter")
        .pending_chunks
        > 0
    {}
    rig.frame
        .set_resolution(svet_render::settings::LightingResolution::Half);
    rig.frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        exposure: Exposure::Auto(AutoExposure {
            min: flythrough::cli::OUTDOOR_MIN,
            max: flythrough::cli::OUTDOOR_MAX,
            ..AutoExposure::instant()
        }),
        ..flythrough::default_lighting()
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
        32,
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
