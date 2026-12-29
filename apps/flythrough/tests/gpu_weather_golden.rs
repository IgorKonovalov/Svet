//! Plan 0036 Phase 5 weather goldens on the software adapter (lavapipe), 320 x 180, blessed with
//! `SVET_BLESS=1`:
//! - `weather_off_and_clear_byte_identical`: verifies `WeatherQuality::Off` (with active storm)
//!   and `Weather::default()` (with `WeatherQuality::Medium`) are byte-identical to clear+off
//!   with `+0 B` `frame_bytes`.
//! - `weather_cave_mouth.png`: cave tunnel looking out at rain-swept wet stone, closed-basin
//!   puddle, slanted rain streaks and splash jets while the sheltered tunnel floor stays dry.
//! - `weather_snow_hillside.png`: `15`-deg stepped hillside next to a steep cliff and roofed
//!   alcove under overcast snowfall (`27`-count slope snow cover, softened drifting flakes, `0`
//!   ground-contact dots).
//! - `weather_lake_rings.png`: `LIQUID` lake shoreline with stone bank under rain (`WaterReflection::Sky`,
//!   shoreline-checked concentric ripple rings strictly on water, wet stone bank, rain streaks).

use flythrough::test_support as support;

use support::{HEIGHT, WIDTH, assert_golden, software_device, sync_now};
use svet_render::exposure::Exposure;
use svet_render::glam::Vec3;
use svet_render::settings::{Lighting, RenderScale, ToneMap, UpscalerChoice, WaterReflection};
use svet_render::sky::{Body, Sky};
use svet_render::test_support::FrameOnce;
use svet_render::{
    Camera, CloudQuality, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow,
    RenderSettings, SurfaceMoisture, VolumetricQuality, Weather, WeatherQuality, WeatherState,
    wgpu,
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

fn weather_settings(weather: WeatherQuality, exposure: f32, aerial: bool) -> RenderSettings {
    RenderSettings {
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        volumetrics: VolumetricQuality::Off,
        aerial,
        clouds: CloudQuality::Off,
        weather,
        water_reflection: WaterReflection::Sky,
        // Sheltered inland rainy lake (not open ocean surf, Plan 0207 Phase 5).
        water_foam: 0.0,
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

fn overcast_sky() -> Sky {
    let sun_dir = Vec3::new(0.45, 0.25, 0.86).normalize().to_array();
    let mut sky = Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)));
    sky.haze = 2.0;
    sky
}

fn cave_mouth_scene() -> World {
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        albedo: [0.36, 0.34, 0.31],
        roughness: 0.95,
        ..Material::named("rock")
    });
    let grass = table.push(Material {
        albedo: [0.22, 0.32, 0.16],
        roughness: 0.92,
        ..Material::named("grass")
    });
    // 2 x 1 x 1 chunks (128 x 64 x 64):
    // - Sheltered stone tunnel x in 0..52 (floor z < 8, roof z in 34..42, side walls y < 14 / y >= 50)
    // - Open courtyard x in 52..128 with a shallow 1-voxel closed basin puddle (x in 66..92, y in 20..44)
    //   and a grass berm around the far edge (x >= 112).
    World::generate(
        ChunkExtent::new([0, 0, 0], [2, 1, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if x < 52 {
                if z < 8
                    || (34..42).contains(&z)
                    || ((8..34).contains(&z) && !(14..50).contains(&y))
                {
                    rock
                } else {
                    AIR
                }
            } else {
                let in_basin = (66..92).contains(&x) && (20..44).contains(&y);
                let floor_z = if in_basin { 7 } else { 8 };
                if z < floor_z {
                    if x >= 106 { grass } else { rock }
                } else if x >= 118 && z < 18 {
                    rock
                } else {
                    AIR
                }
            }
        }),
        &table,
    )
}

fn snow_hillside_scene() -> World {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.34, 0.33, 0.32],
        roughness: 0.95,
        ..Material::named("stone")
    });
    let soil = table.push(Material {
        albedo: [0.26, 0.22, 0.17],
        roughness: 0.95,
        ..Material::named("soil")
    });
    // 2 x 1 x 1 chunks (128 x 64 x 64):
    // - Gentle ~15-deg stepped hillside across y in 0..42 rising along +x (z = 8 + x/4).
    // - Steep ~70-deg vertical rock cliff wall along y in 42..64 (z < 36) that sheds snow.
    // - Small roofed shelter slab at x in 38..62, y in 6..24, z in 28..32 keeping ground beneath bare.
    World::generate(
        ChunkExtent::new([0, 0, 0], [2, 1, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if y >= 42 {
                if z < 8 || (x >= 44 && z < 38) {
                    stone
                } else {
                    AIR
                }
            } else {
                let slope_z = 8 + (x.max(20) - 20) / 4;
                if z < slope_z {
                    if z + 2 >= slope_z { soil } else { stone }
                } else if (38..62).contains(&x) && (6..24).contains(&y) && (28..32).contains(&z) {
                    stone
                } else {
                    AIR
                }
            }
        }),
        &table,
    )
}

fn lake_shore_scene() -> World {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.30, 0.29, 0.27],
        roughness: 0.95,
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
    // 2 x 1 x 1 chunks (128 x 64 x 64):
    // - Wet stone bank on x in 0..38 (z < 11) with a stepped shoreline edge into
    // - Open LIQUID lake across x in 38..128 (bed z < 4, water z in 4..10).
    World::generate(
        ChunkExtent::new([0, 0, 0], [2, 1, 1]),
        &FnSource(move |[x, _, z]: [i32; 3]| {
            if x < 38 {
                if z < 11 { stone } else { AIR }
            } else if z < 4 {
                stone
            } else if z < 10 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
}

/// Plan 0036 Phase 5: `WeatherQuality::Off` with active storm and `Weather::default()` with
/// `WeatherQuality::Medium` stay byte-identical to clear+off with `+0 B` `frame_bytes`.
#[test]
fn weather_off_and_clear_byte_identical() {
    let world = cave_mouth_scene();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let cam = Camera {
        position: Vec3::new(22.0, 32.0, 20.0),
        yaw: 0.0,
        pitch: -0.10,
        vfov: 65.0_f32.to_radians(),
    };
    let light = LightSettings::default();
    frame.apply_settings(&weather_settings(WeatherQuality::Off, 0.006, false));
    frame.set_sky(Some(overcast_sky()));
    frame.set_weather(&Weather::default());
    frame.render(&gpu, &cam, &light);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let base_bytes = frame.frame_bytes();
    let off_clear = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    // Active storm under WeatherQuality::Off must be byte-identical with +0 B frame_bytes.
    let mut storm = Weather::new(7);
    storm.set_state_immediate(WeatherState::storm());
    storm.set_moisture(SurfaceMoisture {
        wetness: 1.0,
        leaf_water: 1.0,
        puddles: 1.0,
        snow_cover: 0.0,
        aerosol_washout: 0.7,
    });
    frame.set_weather(&storm);
    frame.render(&gpu, &cam, &light);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    assert_eq!(
        frame.frame_bytes(),
        base_bytes,
        "WeatherQuality::Off must allocate +0 B"
    );
    let off_storm = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        off_storm, off_clear,
        "WeatherQuality::Off must stay byte-identical under active storm"
    );

    // Clear weather under WeatherQuality::Medium must also be byte-identical with +0 B.
    frame.apply_settings(&weather_settings(WeatherQuality::Medium, 0.006, false));
    frame.set_weather(&Weather::default());
    frame.render(&gpu, &cam, &light);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    assert_eq!(
        frame.frame_bytes(),
        base_bytes,
        "clear weather under WeatherQuality::Medium must allocate +0 B"
    );
    let med_clear = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        med_clear, off_clear,
        "Weather::default() under WeatherQuality::Medium must stay byte-identical to Off"
    );
}

/// Plan 0036 Phase 5: cave mouth looking out into heavy rain, wet stone, closed-basin puddle,
/// slanted rain streaks and ground splashes while the sheltered tunnel interior stays dry.
#[test]
fn weather_cave_mouth_golden() {
    let world = cave_mouth_scene();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let cam = Camera {
        position: Vec3::new(22.0, 32.0, 20.0),
        yaw: 0.0,
        pitch: -0.14,
        vfov: 68.0_f32.to_radians(),
    };
    let mut w = Weather::new(42);
    w.set_state_immediate(WeatherState {
        rain: 1.0,
        wind_m_s: [0.0, 6.0],
        cloud_coverage: 0.92,
        haze: 0.30,
        ..WeatherState::clear()
    });
    w.step(120);
    w.set_moisture(SurfaceMoisture {
        wetness: 1.0,
        leaf_water: 1.0,
        puddles: 0.90,
        snow_cover: 0.0,
        aerosol_washout: 0.65,
    });
    frame.apply_settings(&weather_settings(WeatherQuality::Medium, 0.006, true));
    frame.set_sky(Some(overcast_sky()));
    frame.set_weather(&w);
    frame.render(&gpu, &cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden("weather_cave_mouth.png", &img);
}

/// Plan 0036 Phase 5: overcast snowfall over a `15`-deg hillside, bare `70`-deg cliff face and
/// sheltered alcove with softened drifting flakes and zero popping ground-contact dots.
#[test]
fn weather_snow_hillside_golden() {
    let world = snow_hillside_scene();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let cam = Camera {
        position: Vec3::new(10.0, 22.0, 24.0),
        yaw: 0.22,
        pitch: -0.16,
        vfov: 65.0_f32.to_radians(),
    };
    let mut w = Weather::new(17);
    w.set_state_immediate(WeatherState::snow());
    w.step(120);
    w.set_moisture(SurfaceMoisture {
        wetness: 0.10,
        leaf_water: 0.0,
        puddles: 0.0,
        snow_cover: 0.95,
        aerosol_washout: 0.25,
    });
    frame.apply_settings(&weather_settings(WeatherQuality::Medium, 0.005, true));
    frame.set_sky(Some(overcast_sky()));
    frame.set_weather(&w);
    frame.render(&gpu, &cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden("weather_snow_hillside.png", &img);
}

/// Plan 0036 Phase 5: open `LIQUID` lake shoreline under steady rain with concentric
/// shoreline-checked ripple rings strictly on water, wet darkened stone bank, and rain streaks.
#[test]
fn weather_lake_rings_golden() {
    let world = lake_shore_scene();
    let Some((device, queue, gpu, mut frame)) = setup_world(&world) else {
        return;
    };
    let cam = Camera {
        position: Vec3::new(18.0, 32.0, 24.0),
        yaw: 0.0,
        pitch: -0.34,
        vfov: 65.0_f32.to_radians(),
    };
    let mut w = Weather::new(7);
    w.set_state_immediate(WeatherState::storm());
    w.step(90);
    w.set_moisture(SurfaceMoisture {
        wetness: 1.0,
        leaf_water: 1.0,
        puddles: 0.85,
        snow_cover: 0.0,
        aerosol_washout: 0.70,
    });
    frame.apply_settings(&weather_settings(WeatherQuality::Medium, 0.006, true));
    frame.set_sky(Some(overcast_sky()));
    frame.set_weather(&w);
    frame.render(&gpu, &cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden("weather_lake_rings.png", &img);
}
