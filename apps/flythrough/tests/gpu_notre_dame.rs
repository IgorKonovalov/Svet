//! Headless GPU verification of `--source notre-dame` (`0.05 m` voxels, `Plan 0177 Phase 3`):
//! renders `parvis` and `nave` on the software/test adapter and verifies sunlit West Front
//! limestone masonry and daylight entering the `33 m`-vaulted Nave through the `12.9 m` West
//! Rose and high Clerestory stone bar tracery.

use flythrough::test_support as support;
use support::{software_device, sync_now};
use svet_render::exposure::{AutoExposure, Exposure};
use svet_render::test_support::FrameSetters;
use svet_render::{Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu};
use svet_world::{ChunkExtent, VoxelCoord, World};

/// Compact `160 x 90` render target so lavapipe renders both viewpoints well inside `< 9 s`.
const OUT_W: u32 = 160;
const OUT_H: u32 = 90;

/// Compact `0.05 m` chunk slice (`[-1, -5, -1] .. [10, 5, 11]`, `11 * 10 * 12 = 1,320` chunks)
/// enclosing the Parvis threshold, West Front portals, Gallery of Kings, `12.9 m` West Rose,
/// first two vaulted Nave double-bays, double aisles, tribunes, open Clerestory lancet/oculus
/// bar tracery and unbroken `33 m` (`z = 660`) sexpartite limestone rib vaults.
const EXTENT: ([i32; 3], [i32; 3]) = ([-1, -5, -1], [10, 5, 11]);

fn mean_luma(rgba: &[u8]) -> f32 {
    let px = (rgba.len() / 4).max(1) as f32;
    let sum: f32 = rgba
        .chunks_exact(4)
        .map(|p| 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]))
        .sum();
    sum / px
}

#[test]
fn parvis_and_nave_render_daylight_through_rose_and_clerestory_tracery() {
    let argv = [
        "--source",
        "notre-dame",
        "--shot",
        "parvis",
        "--profile",
        "floor",
    ]
    .map(String::from);
    let mut s = flythrough::cli::parse_args_from(argv)
        .expect("notre-dame flags parse")
        .render_settings();
    let Exposure::Auto(auto) = s.lighting.exposure else {
        panic!("notre-dame starts under auto exposure");
    };
    s.lighting.exposure = Exposure::Auto(AutoExposure {
        min: auto.min,
        max: auto.max,
        ..AutoExposure::instant()
    });

    let source = notre_dame::NotreDameSource::standalone(1);
    let world = World::generate(
        ChunkExtent::new(EXTENT.0, EXTENT.1),
        &source,
        &notre_dame::materials(),
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0); // 20 / 400 = 0.05 m exact

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(pool) else {
        return;
    };

    let cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    let parvis = source.shot("parvis").expect("parvis shot exists");
    let nave = source.shot("nave").expect("nave shot exists");
    gpu.set_focus(VoxelCoord(nave.eye));

    // Bounded mirror sync loop (never an unbounded `while`).
    let mut synced = false;
    for _ in 0..128 {
        if sync_now(&mut gpu, &world)
            .expect("notre-dame mirror fits")
            .pending_chunks
            == 0
        {
            synced = true;
            break;
        }
    }
    assert!(
        synced,
        "GpuWorld mirror sync did not converge within 128 steps"
    );

    let output = [OUT_W, OUT_H];
    let mut frame = Frame::with_sizes(&device, &queue, s.scale.internal(output), output);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(s.fsr2));
    frame.apply_settings(&s);

    // Afternoon West-Southwest sun shining onto the West Front AND directly through the open
    // `12.9 m` West Rose Window and South Clerestory bar tracery into the enclosed `33 m` Nave.
    let clock = flythrough::daylight::Clock {
        minutes: 15.5 * 60.0,
        ..flythrough::daylight::Clock::default()
    };
    let media = flythrough::hud::Media {
        level_z: (notre_dame::SEINE_WATER_Z + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    frame.set_sky(Some(media.on(clock.sky(notre_dame::PARVIS_Z as f32))));
    frame.set_dt(1.0 / 60.0);

    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);

    // 1. Render `parvis`: sunlit West Front portals, Gallery of Kings and 12.9 m West Rose.
    let parvis_cam = flythrough::camera_looking_at(center(parvis.eye), center(parvis.target));
    for _ in 0..2 {
        frame.render_once(&gpu, &parvis_cam, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let parvis_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let parvis_luma = mean_luma(&parvis_rgba);
    let parvis_warm_stone = parvis_rgba
        .chunks_exact(4)
        .filter(|p| p[0] > 70 && p[0] >= p[2] && p[1] > 60)
        .count();
    assert!(
        parvis_luma > 35.0 && parvis_warm_stone > 600,
        "parvis shot failed to render sunlit West Front masonry (luma={parvis_luma:.1}, stone_px={parvis_warm_stone})"
    );

    // 2. Render `nave` interior from `nave.eye` looking up across the North Clerestory lancets,
    // `33 m` sexpartite rib vaults and `12.9 m` West Rose: verify both bright daylight pixels
    // entering the open bar-tracery apertures AND illuminated interior limestone masonry under
    // the sealed `33 m` vault roof.
    support::bake_around(&mut gpu, &mut frame, &world, nave.eye, 0, 8);

    let nave_clerestory_cam =
        flythrough::camera_looking_at(center(nave.eye), center([580, 120, 480]));
    for _ in 0..2 {
        frame.render_once(&gpu, &nave_clerestory_cam, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let clerestory_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    let nave_rose_cam = flythrough::camera_looking_at(center(nave.eye), center([20, 0, 490]));
    for _ in 0..2 {
        frame.render_once(&gpu, &nave_rose_cam, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let rose_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    let bright_aperture_px = |img: &[u8]| {
        img.chunks_exact(4)
            .filter(|p| u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2]) > 420)
            .count()
    };
    let lit_masonry_px = |img: &[u8]| {
        img.chunks_exact(4)
            .filter(|p| {
                let sum = u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2]);
                (45..=400).contains(&sum)
            })
            .count()
    };

    let clerestory_bright = bright_aperture_px(&clerestory_rgba);
    let clerestory_stone = lit_masonry_px(&clerestory_rgba);
    let rose_bright = bright_aperture_px(&rose_rgba);
    let rose_stone = lit_masonry_px(&rose_rgba);

    assert!(
        clerestory_bright > 80 && clerestory_stone > 1500,
        "nave clerestory view missing daylight through lancet tracery or lit vault stone (bright={clerestory_bright}, stone={clerestory_stone})"
    );
    assert!(
        rose_bright > 120 && rose_stone > 1500,
        "nave rose view missing daylight through 12.9 m West Rose tracery or lit nave stone (bright={rose_bright}, stone={rose_stone})"
    );
}
