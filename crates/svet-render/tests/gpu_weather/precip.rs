//! Phase 3 / Phase 5 GPU integration tests for post-FSR 2 precipitation streaks, softened
//! drifting snow, zero ground-contact flashes on snow, rain splash jets and shoreline-checked
//! `LIQUID` ripple rings (`ADR-0031`, `Plan 0036`).

use svet_render::debug::{hit_positions, read_rgba32f};
use svet_render::exposure::Exposure;
use svet_render::settings::{Lighting, ToneMap};
use svet_render::sky::Sky;
use svet_render::test_support::{FrameSetters, WorldRig};
use svet_render::{
    Camera, CloudQuality, LightSettings, SurfaceMoisture, VolumetricQuality, Weather,
    WeatherQuality, WeatherState,
};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialFlags, MaterialTable, World};

fn cave_mouth_world() -> World {
    let mut table = MaterialTable::new();
    table.push(Material {
        albedo: [0.08, 0.08, 0.08],
        roughness: 1.0,
        ..Material::named("dark_rock")
    });
    // 3 x 1 x 1 chunks (192 x 64 x 64):
    // - Tunnel spans x in 0..60 (6.0 m; drip line at x = 60): floor z < 8, roof z in 40..48,
    //   side walls y < 14 or y >= 50 for z in 8..40.
    // - Open exterior x in 60..192 with floor z < 8 and dark backstop wall x >= 186.
    let src = FnSource(|[x, y, z]: [i32; 3]| {
        if z < 8
            || x >= 186
            || (x < 60
                && ((40..48).contains(&z) || ((8..40).contains(&z) && !(14..50).contains(&y))))
        {
            1
        } else {
            AIR
        }
    });
    World::generate(ChunkExtent::new([0, 0, 0], [3, 1, 1]), &src, &table)
}

#[test]
fn precip_cave_mouth_zero_inside_tunnel_wind_tilted_outside_and_deterministic() {
    // Camera at x = 24 (3.6 m inside the x = 60 drip line) looking out +x through the cave mouth.
    let cam = Camera {
        position: [24.0, 32.0, 24.0].into(),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 65f32.to_radians(),
    };
    let Some(mut rig) = WorldRig::new(cave_mouth_world(), [96, 96], [96, 96], cam) else {
        return;
    };
    rig.frame.set_clouds_quality(CloudQuality::Off);
    rig.frame.set_clouds(None);
    rig.frame.set_volumetrics(VolumetricQuality::Off);
    rig.frame.set_weather_quality(WeatherQuality::High);
    rig.frame.set_sky(Some(Sky::uniform(0.05)));
    rig.frame.set_lighting(Lighting {
        exposure: Exposure::Manual(1.0),
        tone_map: ToneMap::Identity,
        lamp: false,
        filter: false,
        lamp_bounce: false,
        ..Lighting::default()
    });
    let light = LightSettings::default();

    // Baseline: clear (0 precip, 0 moisture, 0 haze).
    rig.frame.set_weather(&Weather::default());
    rig.frame.restart_as_new();
    rig.step(&light);
    let base_img = rig.frame.read_rgba8();
    let hits = read_rgba32f(&rig.device, &rig.queue, hit_positions(&rig.frame));

    // Active rain = 1.0 with strong +y crosswind (moisture = 0, haze = 0 so ONLY precip writes).
    let mut w_pos = Weather::new(42);
    w_pos.set_state_immediate(WeatherState {
        rain: 1.0,
        wind_m_s: [0.0, 10.0],
        ..WeatherState::clear()
    });
    w_pos.step(120);
    w_pos.set_moisture(SurfaceMoisture::default());
    rig.frame.set_weather(&w_pos);
    rig.frame.restart_as_new();
    rig.step(&light);
    let rain_pos_1 = rig.frame.read_rgba8();

    // Repeat identical (seed, tick) -> must be 100% byte-identical.
    rig.frame.set_weather(&w_pos);
    rig.frame.restart_as_new();
    rig.step(&light);
    let rain_pos_2 = rig.frame.read_rgba8();
    assert_eq!(
        rain_pos_1, rain_pos_2,
        "precip must produce byte-identical pixels on repeated renders of the same (seed, tick)"
    );

    // Opposite crosswind (-y) to confirm streaks tilt with wind direction.
    let mut w_neg = Weather::new(42);
    w_neg.set_state_immediate(WeatherState {
        rain: 1.0,
        wind_m_s: [0.0, -10.0],
        ..WeatherState::clear()
    });
    w_neg.step(120);
    w_neg.set_moisture(SurfaceMoisture::default());
    rig.frame.set_weather(&w_neg);
    rig.frame.restart_as_new();
    rig.step(&light);
    let rain_neg = rig.frame.read_rgba8();

    let mut inside_covered = 0u32;
    let mut outside_covered = 0u32;
    let mut outside_wind_diff = 0u32;
    for y in 0..96usize {
        for x in 0..96usize {
            let idx = y * 96 + x;
            let h = hits[idx];
            let p_base = &base_img[idx * 4..idx * 4 + 3];
            let p_pos = &rain_pos_1[idx * 4..idx * 4 + 3];
            let p_neg = &rain_neg[idx * 4..idx * 4 + 3];
            let changed = p_pos != p_base;
            // Inside tunnel (> 0.5 m past the x = 60 drip line => hit x < 55).
            if h[3] < 1.0e20 && h[0] < 55.0 {
                if changed {
                    inside_covered += 1;
                }
            } else {
                if changed {
                    outside_covered += 1;
                }
                if p_pos != p_neg {
                    outside_wind_diff += 1;
                }
            }
        }
    }
    assert_eq!(
        inside_covered, 0,
        "precip must write 0 covered pixels inside tunnel (> 0.5 m past drip line)"
    );
    assert!(
        outside_covered >= 30,
        "precip must render visible rain streaks outside the cave mouth: got {outside_covered} pixels"
    );
    assert!(
        outside_wind_diff >= 30,
        "wind reversal must tilt exterior streaks onto different pixels: got {outside_wind_diff}"
    );
}

fn contacts_world() -> World {
    let mut table = MaterialTable::new();
    table.push(Material {
        albedo: [0.12, 0.12, 0.12],
        roughness: 1.0,
        ..Material::named("rock")
    });
    table.push(Material {
        albedo: [0.08, 0.22, 0.38],
        roughness: 0.05,
        flags: MaterialFlags::LIQUID | MaterialFlags::TRANSLUCENT,
        ..Material::named("water")
    });
    // 2 x 2 x 1 chunks (128 x 128 x 64):
    // - Open solid pad: x in 0..64, y in 0..64 (floor z < 8)
    // - Roofed floor: x in 64..128, y in 0..64 (floor z < 8, roof z in 44..48)
    // - Shoreline scene: x in 0..128, y in 64..128:
    //   * Dry bank y in 64..96 (z < 10) with roof z in 44..48 over y in 64..96 so direct rain
    //     cannot strike the bank; any pixel delta on y < 96 would be an overhanging lake decal!
    //   * Open LIQUID lake y in 96..128 (bed z < 6, water z in 6..10).
    let src = FnSource(|[x, y, z]: [i32; 3]| {
        if y < 64 {
            if z < 8 || (x >= 64 && (44..48).contains(&z)) {
                1
            } else {
                AIR
            }
        } else if y < 96 {
            if z < 10 || (44..48).contains(&z) {
                1
            } else {
                AIR
            }
        } else if z < 6 {
            1
        } else if z < 10 {
            2
        } else {
            AIR
        }
    });
    World::generate(ChunkExtent::new([0, 0, 0], [2, 2, 1]), &src, &table)
}

fn count_rgb_diff(a: &[u8], b: &[u8]) -> u32 {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(p, q)| p[0] != q[0] || p[1] != q[1] || p[2] != q[2])
        .count() as u32
}

fn render_at_zero(rig: &mut WorldRig, weather: &Weather, light: &LightSettings) -> Vec<u8> {
    rig.frame.set_weather(weather);
    rig.frame.set_frame_index(0);
    rig.frame.reset_history();
    rig.step(light);
    rig.frame.read_rgba8()
}

#[test]
fn precip_surface_contacts_splash_zero_snow_dots_zero_under_roof_and_liquid_rings() {
    let open_cam = Camera {
        position: [32.0, 32.0, 26.0].into(),
        yaw: 0.0,
        pitch: -1.45,
        vfov: 60f32.to_radians(),
    };
    let Some(mut rig) = WorldRig::new(contacts_world(), [64, 64], [64, 64], open_cam) else {
        return;
    };
    rig.frame.set_clouds_quality(CloudQuality::Off);
    rig.frame.set_clouds(None);
    rig.frame.set_volumetrics(VolumetricQuality::Off);
    rig.frame.set_weather_quality(WeatherQuality::High);
    rig.frame.set_sky(Some(Sky::uniform(0.25)));
    rig.frame.set_lighting(Lighting {
        exposure: Exposure::Manual(1.0),
        tone_map: ToneMap::Identity,
        lamp: false,
        filter: false,
        lamp_bounce: false,
        ..Lighting::default()
    });
    let light = LightSettings::default();

    let mut w_rain = Weather::new(7);
    w_rain.set_state_immediate(WeatherState {
        rain: 1.0,
        ..WeatherState::clear()
    });
    w_rain.step(60);
    w_rain.set_moisture(SurfaceMoisture::default());

    // 1. Open solid ground: rain = 1.0 emits upward splash jets (vs clear baseline).
    let open_base = render_at_zero(&mut rig, &Weather::default(), &light);
    let open_splash = render_at_zero(&mut rig, &w_rain, &light);
    let splash_px = count_rgb_diff(&open_base, &open_splash);
    assert!(
        splash_px >= 10,
        "open solid ground must receive splash jets in rain: got {splash_px} pixels"
    );

    // 2. Open snow-covered ground: snow = 1.0 settles silently with 0 ground-contact flashes
    // (camera close above snow floor where ground contacts would project if emitted), while
    // airborne drifting snowflakes render cleanly in open air.
    let mut w_snow_base = Weather::new(7);
    w_snow_base.set_moisture(SurfaceMoisture {
        snow_cover: 1.0,
        ..SurfaceMoisture::default()
    });
    let mut w_snow = Weather::new(7);
    w_snow.set_state_immediate(WeatherState {
        snow: 1.0,
        ..WeatherState::clear()
    });
    w_snow.step(60);
    w_snow.set_moisture(SurfaceMoisture {
        snow_cover: 1.0,
        ..SurfaceMoisture::default()
    });
    rig.camera = Camera {
        position: [32.0, 32.0, 12.2].into(),
        yaw: 0.0,
        pitch: -1.52,
        vfov: 60f32.to_radians(),
    };
    let snow_close_base = render_at_zero(&mut rig, &w_snow_base, &light);
    let snow_close = render_at_zero(&mut rig, &w_snow, &light);
    assert_eq!(
        count_rgb_diff(&snow_close_base, &snow_close),
        0,
        "snow-covered ground must emit 0 popping ground-contact flashes"
    );

    // Looking horizontally across the open snowfield confirms airborne flakes still render.
    rig.camera = Camera {
        position: [8.0, 32.0, 18.0].into(),
        yaw: 0.0,
        pitch: -0.05,
        vfov: 60f32.to_radians(),
    };
    let snow_air_base = render_at_zero(&mut rig, &w_snow_base, &light);
    let snow_air = render_at_zero(&mut rig, &w_snow, &light);
    let flake_px = count_rgb_diff(&snow_air_base, &snow_air);
    assert!(
        flake_px >= 10,
        "airborne drifting snowflakes must still render over open snowfield: got {flake_px} pixels"
    );

    // 3. Under roof (x = 96, y = 32, z = 26 looking down at roofed floor): 0 contacts written.
    rig.camera = Camera {
        position: [96.0, 32.0, 26.0].into(),
        yaw: 0.0,
        pitch: -1.45,
        vfov: 60f32.to_radians(),
    };
    let roof_base = render_at_zero(&mut rig, &Weather::default(), &light);
    let roof_rain = render_at_zero(&mut rig, &w_rain, &light);
    assert_eq!(
        count_rgb_diff(&roof_base, &roof_rain),
        0,
        "roofed floor must receive 0 contacts or streaks"
    );

    // 4. Shoreline-checked LIQUID ripple rings: camera looking straight down across the y = 96
    // shoreline (dry roofed bank y < 96, open LIQUID lake y >= 96).
    rig.camera = Camera {
        position: [64.0, 96.0, 36.0].into(),
        yaw: 0.0,
        pitch: -1.55,
        vfov: 60f32.to_radians(),
    };
    let shore_base = render_at_zero(&mut rig, &Weather::default(), &light);
    let shore_hits = read_rgba32f(&rig.device, &rig.queue, hit_positions(&rig.frame));
    let shore_rain = render_at_zero(&mut rig, &w_rain, &light);

    let mut bank_overhang_px = 0u32;
    let mut lake_ring_px = 0u32;
    for y in 0..64usize {
        for x in 0..64usize {
            let idx = y * 64 + x;
            let changed = shore_rain[idx * 4..idx * 4 + 3] != shore_base[idx * 4..idx * 4 + 3];
            if !changed {
                continue;
            }
            let hy = shore_hits[idx][1];
            if hy < 95.5 {
                bank_overhang_px += 1;
            } else if hy >= 96.5 {
                lake_ring_px += 1;
            }
        }
    }
    assert_eq!(
        bank_overhang_px, 0,
        "LIQUID ripple rings must leave 0 overhanging decals on dry shoreline banks"
    );
    assert!(
        lake_ring_px >= 10,
        "open LIQUID lake must receive concentric ripple rings: got {lake_ring_px} pixels"
    );
}
