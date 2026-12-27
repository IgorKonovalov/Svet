//! Plan 0187 Phase 5 volumetric cloud, cirrus, sunset crepuscular shafts and lake reflection
//! goldens on the software adapter (lavapipe), 320 x 180, blessed with `SVET_BLESS=1`:
//! - `clouds_partly_cloudy.png`: outdoor default partly-cloudy cumulus (`coverage = 0.45`) +
//!   upper cirrus (`0.30`) over sunlit sky and terrain (`CloudQuality::Medium`), plus byte-exact
//!   `CloudQuality::Off` identity check.
//! - `clouds_sunset_shafts.png`: `10 deg` sunset cumulus + Beer Shadow Map crepuscular shafts
//!   through `sky_aerial` (`aerial = true`, `coverage = 0.55`).
//! - `clouds_lake_reflection.png`: flat `LIQUID` lake tile reflecting `192 x 64` `cloud_sky`
//!   cumulus + cirrus (`WaterReflection::Sky`).

use flythrough::test_support as support;

use support::{HEIGHT, WIDTH, assert_golden, software_device, sync_now};
use svet_render::exposure::Exposure;
use svet_render::glam::Vec3;
use svet_render::settings::{Lighting, RenderScale, ToneMap, UpscalerChoice, WaterReflection};
use svet_render::sky::{Body, Sky};
use svet_render::test_support::FrameOnce;
use svet_render::{
    Camera, CloudQuality, Clouds, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow,
    RenderSettings, VolumetricQuality, wgpu,
};
use svet_world::{AIR, ChunkExtent, FnSource, LiquidOptics, Material, MaterialTable, World};

fn setup_world(world: &World) -> Option<(wgpu::Device, wgpu::Queue, GpuWorld, Frame)> {
    let (device, queue) = software_device(64 << 20)?;
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig::new(MirrorWindow::Fixed(world.extent())),
    );
    sync_now(&mut gpu, world).expect("mirror fits");
    let frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    Some((device, queue, gpu, frame))
}

fn cloud_settings(clouds: CloudQuality, exposure: f32, aerial: bool) -> RenderSettings {
    RenderSettings {
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        volumetrics: VolumetricQuality::Off,
        aerial,
        clouds,
        water_reflection: WaterReflection::Sky,
        lighting: Lighting {
            lamp: false,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(exposure),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        },
        ..RenderSettings::default()
    }
}

fn floor_world() -> World {
    let mut table = MaterialTable::new();
    let grass = table.push(Material {
        albedo: [0.24, 0.36, 0.16],
        ..Material::named("grass")
    });
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[_, _, z]: [i32; 3]| if z < 8 { grass } else { AIR }),
        &table,
    )
}

fn lake_world() -> World {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.14, 0.16, 0.17],
        ..Material::named("stone")
    });
    let water = table.push(Material::liquid(
        "water",
        LiquidOptics {
            ior: 1.333,
            absorption_m: [0.95, 0.55, 0.38],
            scattering_m: 0.02,
            wave_scale: 0.0,
        },
    ));
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[_, _, z]: [i32; 3]| {
            if z < 2 {
                stone
            } else if z < 12 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
}

/// Plan 0187 Phase 5: `CloudQuality::Off` with `Some(Clouds::default())` stays byte-identical
/// to `set_clouds(None)` on lavapipe.
#[test]
fn clouds_off_byte_identical() {
    let world = floor_world();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let sun_dir = Vec3::new(0.45, 0.25, 0.86).normalize().to_array();
    let sky = Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)));
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 12.0),
        yaw: 0.0,
        pitch: 0.38,
        vfov: 70.0_f32.to_radians(),
    };
    let light = LightSettings::default();
    frame.apply_settings(&cloud_settings(CloudQuality::Off, 0.005, false));
    frame.set_sky(Some(sky));
    frame.set_clouds(None);
    frame.render(&gpu, &cam, &light);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let off_none = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    frame.set_clouds(Some(Clouds::default()));
    frame.render(&gpu, &cam, &light);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let off_some = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        off_some, off_none,
        "CloudQuality::Off must be byte-identical to set_clouds(None)"
    );
}

/// Plan 0187 Phase 5: default partly-cloudy cumulus (`coverage = 0.45`) + cirrus (`0.30`) over
/// sunlit terrain.
#[test]
fn clouds_partly_cloudy_golden() {
    let world = floor_world();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let sun_dir = Vec3::new(0.45, 0.25, 0.86).normalize().to_array();
    let sky = Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)));
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 12.0),
        yaw: 0.0,
        pitch: 0.38,
        vfov: 70.0_f32.to_radians(),
    };
    let light = LightSettings::default();
    frame.apply_settings(&cloud_settings(CloudQuality::Medium, 0.005, false));
    frame.set_sky(Some(sky));
    frame.set_clouds(Some(Clouds {
        seed: 7,
        ..Clouds::default()
    }));
    frame.render(&gpu, &cam, &light);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden("clouds_partly_cloudy.png", &img);
}

/// Plan 0187 Phase 5: low `10 deg` sunset cumulus + Beer Shadow Map crepuscular shafts through
/// `sky_aerial`.
#[test]
fn clouds_sunset_shafts_golden() {
    let world = floor_world();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let elev = 10.0_f32.to_radians();
    let sun_dir = Vec3::new(elev.cos(), 0.08, elev.sin())
        .normalize()
        .to_array();
    let mut sky = Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)));
    sky.haze = 3.0;
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 12.0),
        yaw: 0.0,
        pitch: 0.22,
        vfov: 70.0_f32.to_radians(),
    };
    frame.apply_settings(&cloud_settings(CloudQuality::Low, 0.008, true));
    frame.set_sky(Some(sky));
    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.55,
        density: 0.055,
        cirrus_coverage: 0.35,
        ..Clouds::default()
    }));
    frame.render(&gpu, &cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden("clouds_sunset_shafts.png", &img);
}

/// Plan 0187 Phase 5: flat `LIQUID` lake reflecting `192 x 64` `cloud_sky` cumulus + cirrus.
#[test]
fn clouds_lake_reflection_golden() {
    let world = lake_world();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let sun_dir = Vec3::new(0.45, 0.25, 0.86).normalize().to_array();
    let sky = Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)));
    let cam = Camera {
        position: Vec3::new(8.0, 32.0, 14.0),
        yaw: 0.0,
        pitch: -0.14,
        vfov: 65.0_f32.to_radians(),
    };
    frame.apply_settings(&cloud_settings(CloudQuality::Medium, 0.008, false));
    frame.set_sky(Some(sky));
    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.65,
        cirrus_coverage: 0.30,
        ..Clouds::default()
    }));
    frame.render(&gpu, &cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden("clouds_lake_reflection.png", &img);
}
