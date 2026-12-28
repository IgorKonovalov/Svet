//! Plan 0182 Phase 5 Weather 2 goldens on the software adapter (lavapipe), 320 x 180, blessed
//! with `SVET_BLESS=1`:
//! - `storm_curtain_bolt.png`: outdoor canyon overlook under an approaching `StormFront` rain
//!   curtain, storm-darkened cumulus belly with internal 3D charge-pocket glow, and a live
//!   5-stage 3D forked lightning bolt (`t = 0.0 s`) + post-meter canyon flash.
//! - `storm_rainbow.png`: receding `StormFront` under low `10 deg` sun behind the viewer,
//!   drawing the `41.5 deg` antisolar primary rainbow + Alexander's band behind foreground rock.
//! - `cave_zone_drip_arcs.png`: sealed `60 m` megacave with `WeatherZoneKind::Drip` wet stone,
//!   floor puddle, underground `LIQUID` lake ripple rings, dry floor under a stone bridge, and
//!   a live 3D forked vault arc (`DirectedStrike`), plus byte-identical dry-cave identity check.

use flythrough::test_support as support;

use support::{HEIGHT, WIDTH, assert_golden, software_device, sync_now};
use svet_render::exposure::Exposure;
use svet_render::glam::Vec3;
use svet_render::settings::{Lighting, RenderScale, ToneMap, UpscalerChoice, WaterReflection};
use svet_render::sky::{Body, Sky};
use svet_render::test_support::FrameOnce;
use svet_render::{
    Camera, CloudQuality, Clouds, DirectedStrike, Frame, GpuWorld, GpuWorldConfig, LightSettings,
    MirrorWindow, RenderSettings, StormFront, VolumetricQuality, Weather, WeatherQuality,
    WeatherZone, WeatherZoneKind, wgpu,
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

fn weather2_settings(
    clouds: CloudQuality,
    weather: WeatherQuality,
    exposure: f32,
    lamp: bool,
) -> RenderSettings {
    RenderSettings {
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        volumetrics: VolumetricQuality::Off,
        aerial: false,
        clouds,
        weather,
        water_reflection: WaterReflection::Sky,
        lighting: Lighting {
            lamp,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(exposure),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        },
        ..RenderSettings::default()
    }
}

/// 1-chunk outdoor canyon ridge + foreground rock buttress for storm-curtain/bolt and rainbow.
fn valley_stage_world() -> World {
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        albedo: [0.32, 0.30, 0.27],
        roughness: 0.95,
        ..Material::named("canyon_rock")
    });
    let grass = table.push(Material {
        albedo: [0.22, 0.32, 0.16],
        roughness: 0.92,
        ..Material::named("ridge_grass")
    });
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            // Foreground ridge floor + left rock buttress (`y < 18`) that occludes sky/rainbow.
            let buttress = (38..56).contains(&x) && y < 20 && z < 44;
            if buttress {
                rock
            } else if z < 8 {
                if z == 7 && y >= 22 { grass } else { rock }
            } else {
                AIR
            }
        }),
        &table,
    )
}

/// Sealed `60 m` tall cavern (`1 x 1 x 1` chunk at `1.0 m` voxels = `64 x 64 x 64 m`) with a
/// sheltering bridge, closed floor puddle basin, and underground `LIQUID` pool.
fn megacave_golden_world() -> World {
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        albedo: [0.42, 0.40, 0.38],
        roughness: 0.96,
        ..Material::named("cavern_rock")
    });
    let water = table.push(Material::liquid(
        "cavern_water",
        LiquidOptics {
            ior: 1.333,
            absorption_m: [0.95, 0.55, 0.38],
            scattering_m: 0.02,
            wave_scale: 0.0,
        },
    ));
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z >= 60 {
                return rock;
            }
            if (4..60).contains(&x) && (4..60).contains(&y) {
                // Stone bridge at `z in 20..22` over `x in 28..42, y in 18..34`.
                if (28..42).contains(&x) && (18..34).contains(&y) && (20..22).contains(&z) {
                    return rock;
                }
                // Underground `LIQUID` pool at `x in 34..54, y in 34..52, z in 3..5`.
                if (34..54).contains(&x) && (34..52).contains(&y) {
                    if z < 3 {
                        return rock;
                    }
                    if z < 5 {
                        return water;
                    }
                    return AIR;
                }
                // Closed floor puddle depression at `x in 20..30, y in 34..46`.
                if (20..30).contains(&x) && (34..46).contains(&y) {
                    return if z < 4 { rock } else { AIR };
                }
                return if z < 5 { rock } else { AIR };
            }
            rock
        }),
        &table,
    )
    .with_voxel_size(1.0)
}

/// Plan 0182 Phase 5: approaching `StormFront` rain curtain, storm-cloud charge-pocket glow,
/// and a bright 3D forked lightning bolt (`t = 0.0 s`) + post-meter canyon ground flash.
#[test]
fn storm_curtain_bolt_golden() {
    let world = valley_stage_world();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let sun_dir = Vec3::new(0.45, 0.30, 0.42).normalize().to_array();
    let sky = Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)));
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 18.0),
        yaw: std::f32::consts::PI,
        pitch: 0.14,
        vfov: 60.0_f32.to_radians(),
    };

    let front = StormFront {
        origin_xy_m: [3.2, 3.2],
        bearing_rad: 0.0,
        span_m: 3300.0,
        duration_ticks: 1800,
        seed: 3,
    };
    let mut w = Weather::new(3);
    w.set_front_observer_xy_m([3.2, 3.2]);
    w.set_tick(390);
    w.set_storm_front(Some(front));
    w.trigger_bolt(
        390,
        [-240.0, 12.0, 165.0],
        [-240.0, 2.0, 1.0],
        [-240.0, 12.0, 1750.0],
        1.0,
    );

    frame.apply_settings(&weather2_settings(
        CloudQuality::Low,
        WeatherQuality::Medium,
        0.005,
        false,
    ));
    svet_render::debug::set_clouds_every_pixel(&mut frame, true);
    frame.set_sky(Some(sky));
    frame.set_clouds(Some(Clouds {
        coverage: 0.85,
        density: 0.04,
        base_m: 1500.0,
        thickness_m: 2400.0,
        ..Clouds::default()
    }));
    frame.set_weather(&w);
    frame.render(&gpu, &cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden("storm_curtain_bolt.png", &img);
}

/// Plan 0182 Phase 5: receding `StormFront` under low `10 deg` sun behind the viewer, drawing
/// the `41.5 deg` antisolar primary rainbow strictly behind the foreground canyon buttress.
#[test]
fn storm_rainbow_golden() {
    let world = valley_stage_world();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let sun_el = 10.0_f32.to_radians();
    let sun_dir = [-sun_el.cos(), 0.0, sun_el.sin()];
    let sky = Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)));
    let cam = Camera {
        position: Vec3::new(14.0, 32.0, 18.0),
        yaw: 0.0,
        pitch: 24.0_f32.to_radians(),
        vfov: 58.0_f32.to_radians(),
    };

    let front = StormFront {
        origin_xy_m: [1.4, 3.2],
        bearing_rad: 0.0,
        span_m: 3300.0,
        duration_ticks: 1800,
        seed: 5,
    };
    let mut w = Weather::new(5);
    w.set_front_observer_xy_m([1.4, 3.2]);
    w.set_tick(1380);
    w.set_storm_front(Some(front));

    frame.apply_settings(&weather2_settings(
        CloudQuality::Off,
        WeatherQuality::Medium,
        0.004,
        false,
    ));
    frame.set_sky(Some(sky));
    frame.set_clouds(None);
    frame.set_weather(&w);
    frame.render(&gpu, &cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden("storm_rainbow.png", &img);
}

/// Plan 0182 Phase 5: sealed `60 m` megacave with `WeatherZoneKind::Drip` (wet basin puddle,
/// underground `LIQUID` pool ripple rings, dry floor under stone bridge) + 3D forked vault
/// `DirectedStrike` arc, and dry-cave byte-identity check when zones are empty.
#[test]
fn cave_zone_drip_arcs_golden() {
    let world = megacave_golden_world();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let cam = Camera {
        position: Vec3::new(10.0, 34.0, 14.0),
        yaw: 0.14,
        pitch: -0.18,
        vfov: 68.0_f32.to_radians(),
    };
    let light = LightSettings::at_eye();

    // 1. Dry cave baseline: empty zones under WeatherQuality::Medium matches WeatherQuality::Off
    //    byte-identically with `+0 B` `frame_bytes`.
    frame.apply_settings(&weather2_settings(
        CloudQuality::Off,
        WeatherQuality::Off,
        0.55,
        true,
    ));
    frame.set_sky(None);
    frame.set_weather(&Weather::default());
    frame.set_weather_zones(&[]);
    frame.render(&gpu, &cam, &light);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let base_bytes = frame.frame_bytes();
    let dry_off = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    frame.apply_settings(&weather2_settings(
        CloudQuality::Off,
        WeatherQuality::Medium,
        0.55,
        true,
    ));
    frame.render(&gpu, &cam, &light);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    assert_eq!(
        frame.frame_bytes(),
        base_bytes,
        "dry cave with empty WeatherZones must allocate +0 B"
    );
    let dry_med = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        dry_med, dry_off,
        "dry cave with empty WeatherZones must stay byte-identical to WeatherQuality::Off"
    );

    // 2. Active cavern Drip zone (`ceiling_z_m: 58.0`) + vaulted 3D forked DirectedStrike arc.
    let drip_zone = WeatherZone {
        aabb_min_m: [4.0, 4.0, 2.0],
        ceiling_z_m: 58.0,
        aabb_max_m: [60.0, 60.0, 60.0],
        intensity: 1.0,
        wind_m_s: [0.0, 0.0],
        kind: WeatherZoneKind::Drip,
    };
    let mut w = Weather::new(7);
    w.set_tick(24);
    w.add_directed_strike(DirectedStrike {
        tick: 24,
        from_m: [42.0, 24.0, 34.0],
        to_m: [46.0, 46.0, 6.0],
        seed: 77,
        strength: 0.75,
        forks: 5,
    });
    frame.set_weather(&w);
    frame.set_weather_zones(&[drip_zone]);
    frame.render(&gpu, &cam, &light);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden("cave_zone_drip_arcs.png", &img);
}
