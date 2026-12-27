//! GPU integration tests for cosmetic weather (`ADR-0031`, `Plan 0036`).

use svet_render::exposure::Exposure;
use svet_render::settings::{Lighting, LookSettings, SHADOW_AS_BRICK, ToneMap, ViewMode};
use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
use svet_render::test_support::{FrameSetters, WorldRig, camera_looking_x};
use svet_render::{
    Camera, CloudQuality, Clouds, LightSettings, SurfaceMoisture, VolumetricQuality, Weather,
    WeatherQuality, WeatherState,
};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialTable, World};

/// Build a 1-chunk open flat floor with rock (id 1, albedo 0.5, roughness 1.0) on `y < 32`
/// and foliage-styled material (id 2, albedo 0.5, roughness 1.0) on `y >= 32`.
fn floor_world() -> World {
    let mut table = MaterialTable::new();
    let rock = Material {
        albedo: [0.5, 0.5, 0.5],
        roughness: 1.0,
        ..Material::named("rock")
    };
    let foliage = Material {
        albedo: [0.5, 0.5, 0.5],
        roughness: 1.0,
        ..Material::named("foliage")
    };
    table.push(rock);
    table.push(foliage);
    let src = FnSource(|[_, y, z]: [i32; 3]| {
        if z < 8 {
            if y < 32 { 1 } else { 2 }
        } else {
            AIR
        }
    });
    World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &src, &table)
}

/// Build an open 25-chunk strip (`160 m` at `0.10 m` voxels) with a single vertical emissive
/// wall (`emission = [1, 1, 1]`, `albedo = [0, 0, 0]`) at `x >= 1540` for exact Koschmieder
/// transmittance readings at `75 m` (`cam x = 790`) and `150 m` (`cam x = 40`).
fn haze_corridor_world() -> World {
    let mut table = MaterialTable::new();
    let mut beacon = Material::named("beacon");
    beacon.albedo = [0.0, 0.0, 0.0];
    beacon.emission = [1.0, 1.0, 1.0];
    table.push(beacon);
    let src = FnSource(|[x, _, z]: [i32; 3]| {
        if x >= 1540 && (8..56).contains(&z) {
            1
        } else {
            AIR
        }
    });
    World::generate(ChunkExtent::new([0, 0, 0], [25, 1, 1]), &src, &table)
}

fn pixel_rgb_f32(rgba: &[u8], w: usize, x: usize, y: usize) -> [f32; 3] {
    let i = (y * w + x) * 4;
    [
        f32::from(rgba[i]) / 255.0,
        f32::from(rgba[i + 1]) / 255.0,
        f32::from(rgba[i + 2]) / 255.0,
    ]
}

#[test]
fn clear_weather_is_bit_identical_with_zero_vram_and_albedo_cover_matches_formulas() {
    let cam = Camera {
        position: [32.0, 32.0, 24.0].into(),
        yaw: 0.0,
        pitch: -1.1,
        vfov: 60f32.to_radians(),
    };
    let Some(mut rig) = WorldRig::new(floor_world(), [64, 64], [64, 64], cam) else {
        return;
    };
    rig.frame.set_clouds_quality(CloudQuality::Off);
    rig.frame.set_clouds(None);
    rig.frame.set_volumetrics(VolumetricQuality::Off);
    rig.frame.set_lighting(Lighting {
        exposure: Exposure::Manual(1.0),
        tone_map: ToneMap::Identity,
        lamp: false,
        filter: false,
        lamp_bounce: false,
        ..Lighting::default()
    });
    rig.frame.set_material_styles(&[0, 0, SHADOW_AS_BRICK]);
    rig.frame.set_sky(Some(Sky::uniform(std::f32::consts::PI)));

    // 1. Default WeatherState changes 0 pixels and adds +0 B frame_bytes.
    let light = LightSettings::default();
    let bytes_before = rig.frame.frame_bytes();
    rig.step(&light);
    let baseline = rig.frame.read_rgba8();
    assert_eq!(rig.frame.frame_bytes(), bytes_before);

    rig.frame.set_weather(&Weather::default());
    rig.frame.restart_as_new();
    rig.step(&light);
    let clear = rig.frame.read_rgba8();
    assert_eq!(
        baseline, clear,
        "WeatherState::default() must change 0 pixels"
    );
    assert_eq!(
        rig.frame.frame_bytes(),
        bytes_before,
        "WeatherState::default() must add +0 B frame_bytes"
    );

    // 2. Switch to ViewMode::Albedo to read linear weathered albedo directly.
    rig.frame.set_look(LookSettings {
        view: ViewMode::Albedo,
        ..LookSettings::default()
    });
    // Left half of image sees y > 32 (foliage, id 2); right half sees y < 32 (rock, id 1).
    let rock_px = (48usize, 48usize);
    let leaf_px = (16usize, 48usize);
    let tol = 2.0 / 255.0 + 1e-5;

    // wetness = 1.0, leaf_water = 0.0 -> rock darkens to 0.275, foliage stays 0.500.
    let mut w_rock = Weather::new(1);
    w_rock.set_moisture(SurfaceMoisture {
        wetness: 1.0,
        leaf_water: 0.0,
        ..SurfaceMoisture::default()
    });
    rig.frame.set_weather(&w_rock);
    rig.step(&light);
    let img_wet_rock = rig.frame.read_rgba8();
    let r_rgb = pixel_rgb_f32(&img_wet_rock, 64, rock_px.0, rock_px.1);
    let l_rgb = pixel_rgb_f32(&img_wet_rock, 64, leaf_px.0, leaf_px.1);
    for c in 0..3 {
        assert!(
            (r_rgb[c] - 0.275).abs() <= tol,
            "wet rock channel {c}: got {}, want 0.275 +- {tol}",
            r_rgb[c]
        );
        assert!(
            (l_rgb[c] - 0.500).abs() <= tol,
            "dry foliage channel {c} while rock is wet: got {}, want 0.500 +- {tol}",
            l_rgb[c]
        );
    }

    // wetness = 0.0, leaf_water = 1.0 -> foliage darkens to 0.275, rock stays 0.500.
    let mut w_leaf = Weather::new(1);
    w_leaf.set_moisture(SurfaceMoisture {
        wetness: 0.0,
        leaf_water: 1.0,
        ..SurfaceMoisture::default()
    });
    rig.frame.set_weather(&w_leaf);
    rig.step(&light);
    let img_wet_leaf = rig.frame.read_rgba8();
    let r_rgb2 = pixel_rgb_f32(&img_wet_leaf, 64, rock_px.0, rock_px.1);
    let l_rgb2 = pixel_rgb_f32(&img_wet_leaf, 64, leaf_px.0, leaf_px.1);
    for c in 0..3 {
        assert!(
            (r_rgb2[c] - 0.500).abs() <= tol,
            "dry rock channel {c}: got {}, want 0.500 +- {tol}",
            r_rgb2[c]
        );
        assert!(
            (l_rgb2[c] - 0.275).abs() <= tol,
            "wet foliage channel {c}: got {}, want 0.275 +- {tol}",
            l_rgb2[c]
        );
    }

    // 3. snow_cover = 1.0 -> [0.90, 0.90, 0.92] +- 2/255 on horizontal surfaces.
    let mut w_snow = Weather::new(1);
    w_snow.set_moisture(SurfaceMoisture {
        snow_cover: 1.0,
        ..SurfaceMoisture::default()
    });
    rig.frame.set_weather(&w_snow);
    rig.step(&light);
    let img_snow = rig.frame.read_rgba8();
    let s_rgb = pixel_rgb_f32(&img_snow, 64, rock_px.0, rock_px.1);
    let want_snow = [0.90f32, 0.90, 0.92];
    for c in 0..3 {
        assert!(
            (s_rgb[c] - want_snow[c]).abs() <= tol,
            "snow_cover=1 channel {c}: got {}, want {} +- {tol}",
            s_rgb[c],
            want_snow[c]
        );
    }
}

#[test]
fn koschmieder_haze_transmittance_matches_150m_range_at_75m_and_150m() {
    let cam75 = camera_looking_x([790.0, 32.0, 32.0]);
    let Some(mut rig) = WorldRig::new(haze_corridor_world(), [64, 64], [64, 64], cam75) else {
        return;
    };
    rig.frame.set_clouds_quality(CloudQuality::Off);
    rig.frame.set_clouds(None);
    rig.frame.set_sky(None);
    rig.frame.set_lighting(Lighting {
        exposure: Exposure::Manual(1.0),
        tone_map: ToneMap::Identity,
        lamp: false,
        filter: false,
        lamp_bounce: false,
        ..Lighting::default()
    });
    rig.frame.set_weather_quality(WeatherQuality::Medium);

    let mut hazy = Weather::new(1);
    hazy.set_state_immediate(WeatherState {
        haze: 1.0,
        ..WeatherState::clear()
    });
    hazy.set_moisture(SurfaceMoisture::default());
    rig.frame.set_weather(&hazy);

    let light = LightSettings::default();
    let expected_75 = (-3.912_023f32 * 75.0 / 150.0).exp(); // 0.14142
    let expected_150 = (-3.912_023f32 * 150.0 / 150.0).exp(); // 0.02000

    for vol in [VolumetricQuality::Off, VolumetricQuality::Medium] {
        rig.frame.set_volumetrics(vol);

        // 75 m reading.
        rig.camera = camera_looking_x([790.0, 32.0, 32.0]);
        rig.frame.restart_as_new();
        rig.step(&light);
        let px75 = pixel_rgb_f32(&rig.frame.read_rgba8(), 64, 32, 32);
        let t75 = px75[0].powf(2.2);
        assert!(
            (t75 - expected_75).abs() <= 2e-3,
            "{vol:?} at 75 m: got transmittance {t75:.5}, want {expected_75:.5} +- 2e-3"
        );

        // 150 m reading.
        rig.camera = camera_looking_x([40.0, 32.0, 32.0]);
        rig.frame.restart_as_new();
        rig.step(&light);
        let px150 = pixel_rgb_f32(&rig.frame.read_rgba8(), 64, 32, 32);
        let t150 = px150[0].powf(2.2);
        assert!(
            (t150 - expected_150).abs() <= 2e-3,
            "{vol:?} at 150 m: got transmittance {t150:.5}, want {expected_150:.5} +- 2e-3"
        );
    }
}

#[test]
fn joint_clouds_and_weather_active_together_produce_finite_pixels() {
    let cam = Camera {
        position: [32.0, 32.0, 20.0].into(),
        yaw: 0.0,
        pitch: 0.25,
        vfov: 65f32.to_radians(),
    };
    let Some(mut rig) = WorldRig::new(floor_world(), [64, 64], [64, 64], cam) else {
        return;
    };
    let sun = Body {
        direction: [0.3, 0.4, 0.866],
        illuminance: [1.0, 0.96, 0.90],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let moon = Body {
        direction: [-0.3, -0.4, -0.866],
        illuminance: [0.0; 3],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    rig.frame.set_sky(Some(Sky::new(sun, moon)));
    rig.frame.set_clouds_quality(CloudQuality::Medium);
    rig.frame.set_clouds(Some(Clouds {
        coverage: 0.85,
        wind_m_s: [10.0, 3.0],
        ..Clouds::default()
    }));
    rig.frame.set_weather_quality(WeatherQuality::Medium);
    let mut storm = Weather::new(9);
    storm.set_state_immediate(WeatherState::storm());
    storm.set_moisture(SurfaceMoisture {
        wetness: 0.9,
        leaf_water: 0.9,
        puddles: 0.8,
        snow_cover: 0.0,
        aerosol_washout: 0.5,
    });
    rig.frame.set_weather(&storm);

    let light = LightSettings::default();
    rig.step(&light);
    rig.step(&light);
    let rgba = rig.frame.read_rgba8();
    assert_eq!(rgba.len(), 64 * 64 * 4);
    assert!(
        rgba.chunks_exact(4)
            .any(|p| p[0] > 0 || p[1] > 0 || p[2] > 0),
        "joint clouds + weather frame must render non-black pixels"
    );
    // Also verify internal HDR hit/irradiance buffers hold 0 NaN/Inf values.
    let irr = svet_render::debug::read_rgba16f(
        &rig.device,
        &rig.queue,
        svet_render::debug::irradiance(&rig.frame),
    );
    assert!(
        irr.iter().all(|v| v.iter().all(|x| x.is_finite())),
        "joint clouds + weather irradiance must contain 0 NaN/Inf values"
    );
}
