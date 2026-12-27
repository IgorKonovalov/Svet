//! GPU integration tests for cosmetic weather (`ADR-0031`, `Plan 0036`).

use std::sync::Arc;

use svet_entity::{EntitySet, Model, Part, Pose, Quat};
use svet_render::debug::{
    FALL_CELL_M, FALL_MAP_BYTES, FALL_MAP_RES, FALL_SCRATCH_BYTES, FALL_TILE_SIZE, FALL_TILES_EDGE,
    exposure_tiles, fall_map, fall_map_stats, read_buffer, read_rgba8,
};
use svet_render::exposure::Exposure;
use svet_render::settings::{
    Fsr2Settings, Lighting, LookSettings, SHADOW_AS_BRICK, ToneMap, UpscalerKind, ViewMode,
};
use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
use svet_render::test_support::{FrameSetters, WorldRig, camera_looking_x};
use svet_render::{
    Camera, CloudQuality, Clouds, LightSettings, SurfaceMoisture, VolumetricQuality, Weather,
    WeatherQuality, WeatherState, wgpu,
};
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, Material, MaterialFlags, MaterialTable,
    Mode, Prefab, World,
};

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

/// Reads back a `1024 x 1024` `Rg32Float` `FallMap` texture as row-major `[z_top_m, close_z_m]`.
fn read_fall_map(device: &wgpu::Device, queue: &wgpu::Queue, tex: &wgpu::Texture) -> Vec<[f32; 2]> {
    let w = tex.width();
    let h = tex.height();
    let row_bytes = w * 8;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fall map readback"),
        size: u64::from(padded * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(h),
            },
        },
        tex.size(),
    );
    queue.submit([enc.finish()]);
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });
    rx.recv().expect("map signal").expect("map ok");
    let view = slice.get_mapped_range().expect("mapped view");
    let mut out = Vec::with_capacity((w * h) as usize);
    for row in view.chunks_exact(padded as usize) {
        for px in row[..row_bytes as usize].chunks_exact(8) {
            let r = f32::from_le_bytes([px[0], px[1], px[2], px[3]]);
            let g = f32::from_le_bytes([px[4], px[5], px[6], px[7]]);
            out.push([r, g]);
        }
    }
    drop(view);
    staging.unmap();
    out
}

fn fall_texel_at(data: &[[f32; 2]], u_x_m: f32, u_y_m: f32) -> [f32; 2] {
    let gx = (u_x_m / FALL_CELL_M).floor() as i32;
    let gy = (u_y_m / FALL_CELL_M).floor() as i32;
    let tx = gx.rem_euclid(FALL_MAP_RES as i32) as usize;
    let ty = gy.rem_euclid(FALL_MAP_RES as i32) as usize;
    data[ty * (FALL_MAP_RES as usize) + tx]
}

fn roof_world() -> World {
    let mut table = MaterialTable::new();
    table.push(Material {
        albedo: [0.5, 0.5, 0.5],
        roughness: 1.0,
        ..Material::named("rock")
    });
    // Floor at z < 8 (0.8 m); roof slab at z in 48..52 (5.2 m) over x in 16..56, y in 16..108.
    let src = FnSource(|[x, y, z]: [i32; 3]| {
        if z < 8 || ((48..52).contains(&z) && (16..56).contains(&x) && (16..108).contains(&y)) {
            1
        } else {
            AIR
        }
    });
    World::generate(ChunkExtent::new([0, 0, 0], [2, 2, 1]), &src, &table)
}

#[test]
fn fall_map_vertical_and_slanted_shelter_and_roof_carve_preserves_untouched_tiles() {
    let cam = Camera {
        position: [64.0, 64.0, 30.0].into(),
        yaw: 0.0,
        pitch: -0.9,
        vfov: 60f32.to_radians(),
    };
    let (mut writer, _residency) = roof_world().into_writer();
    let Some(mut rig) = WorldRig::new(Arc::clone(writer.world()), [64, 64], [64, 64], cam) else {
        return;
    };
    rig.frame.set_clouds_quality(CloudQuality::Off);
    rig.frame.set_clouds(None);
    rig.frame.set_volumetrics(VolumetricQuality::Off);
    rig.frame.set_weather_quality(WeatherQuality::Medium);
    rig.frame.set_look(LookSettings {
        view: ViewMode::Albedo,
        ..LookSettings::default()
    });
    let light = LightSettings::default();

    // 1. Vertical fall (s = (0, 0)): roof at x in [1.6, 5.6) m shelters directly beneath, while
    // downwind ground at x = 7.0 m stays exposed.
    let mut w_vert = Weather::new(1);
    w_vert.set_state_immediate(WeatherState {
        rain: 1.0,
        wind_m_s: [0.0, 0.0],
        ..WeatherState::clear()
    });
    w_vert.set_moisture(SurfaceMoisture {
        wetness: 1.0,
        ..SurfaceMoisture::default()
    });
    rig.frame.set_weather(&w_vert);
    rig.step(&light);

    let st_vert = fall_map_stats(&rig.frame);
    assert!(st_vert.active);
    assert_eq!(st_vert.active_slant, [0.0, 0.0]);
    assert_eq!(st_vert.last_dispatched_tiles, 64);
    let fm_vert = read_fall_map(
        &rig.device,
        &rig.queue,
        &fall_map(&rig.frame).expect("active fall map"),
    );
    let under_roof_v = fall_texel_at(&fm_vert, 3.6, 6.4)[0];
    let downwind_v = fall_texel_at(&fm_vert, 7.0, 6.4)[0];
    assert!(
        (under_roof_v - 5.2).abs() < 0.25,
        "vertical fall under roof: got z_top={under_roof_v}, want ~5.2 m"
    );
    assert!(
        (downwind_v - 0.8).abs() < 0.25,
        "vertical fall downwind outside roof: got z_top={downwind_v}, want ~0.8 m"
    );

    // 2. Slanted fall (s = (0.5, 0.0), wind_m_s = [6.0, 0.0]): roof at x in [1.6, 5.6) m,
    // z = 5.2 m shifts shelter downwind by 0.5 * (5.2 - 0.8) = +2.2 m onto floor x in [3.8, 7.8) m.
    let mut w_slant = Weather::new(1);
    w_slant.set_state_immediate(WeatherState {
        rain: 1.0,
        wind_m_s: [6.0, 0.0],
        ..WeatherState::clear()
    });
    w_slant.set_moisture(SurfaceMoisture {
        wetness: 1.0,
        ..SurfaceMoisture::default()
    });
    rig.frame.set_weather(&w_slant);
    rig.frame.restart_as_new();
    rig.step(&light);

    let st_slant = fall_map_stats(&rig.frame);
    assert_eq!(st_slant.active_slant, [0.5, 0.0]);
    let fm_slant = read_fall_map(
        &rig.device,
        &rig.queue,
        &fall_map(&rig.frame).expect("active fall map"),
    );
    // Floor at (x = 7.0 m, z = 0.8 m) projects to u_x = 7.0 + 0.5 * 0.8 = 7.4 m -> sheltered!
    let downwind_s = fall_texel_at(&fm_slant, 7.0 + 0.5 * 0.8, 6.4)[0];
    // Floor under upwind roof edge at (x = 2.2 m, z = 0.8 m) -> u_x = 2.6 m -> exposed!
    let upwind_s = fall_texel_at(&fm_slant, 2.2 + 0.5 * 0.8, 6.4)[0];
    assert!(
        (downwind_s - 5.2).abs() < 0.25,
        "slanted fall (s=(0.5,0)) must shelter downwind floor x=7.0 m: got z_top={downwind_s}"
    );
    assert!(
        (upwind_s - 0.8).abs() < 0.25,
        "slanted fall (s=(0.5,0)) must expose upwind lip x=2.2 m: got z_top={upwind_s}"
    );

    // 3. Radius-8 roof carve at (32, 32, 50) (strictly inside chunk (0,0,0) and tile (0,0)):
    // opens only texels under its projected box while untouched traced tiles stay bit-identical.
    rig.frame.set_weather(&w_vert);
    rig.frame.restart_as_new();
    rig.step(&light);
    let before_carve = read_fall_map(
        &rig.device,
        &rig.queue,
        &fall_map(&rig.frame).expect("active fall map"),
    );
    assert!(
        (fall_texel_at(&before_carve, 3.2, 3.2)[0] - 5.2).abs() < 0.25,
        "pre-carve roof center must be 5.2 m"
    );

    let edit_op = EditOp::sphere(Fixed3::voxels([32, 32, 50]), 8 * FIXED_ONE, Mode::Carve);
    let _edit_res = writer.apply(&edit_op).expect("carve roof");
    let mut enc = rig
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    rig.gpu.sync(&rig.world, &mut enc).expect("sync carve");
    rig.queue.submit([enc.finish()]);
    rig.frame.invalidate([24, 24, 42], [40, 40, 58]);
    rig.step(&light);

    let after_carve = read_fall_map(
        &rig.device,
        &rig.queue,
        &fall_map(&rig.frame).expect("active fall map"),
    );
    let carved_center = fall_texel_at(&after_carve, 3.2, 3.2)[0];
    let intact_roof = fall_texel_at(&after_carve, 5.0, 5.0)[0];
    assert!(
        (carved_center - 0.8).abs() < 0.25,
        "radius-8 roof carve must open texels at (3.2, 3.2) m: got z_top={carved_center}"
    );
    assert!(
        (intact_roof - 5.2).abs() < 0.25,
        "roof outside radius-8 carve must stay at 5.2 m: got z_top={intact_roof}"
    );
    // Tile (0, 1) (x in [0, 6.4) m, y in [6.4, 12.8) m) and tile (1, 0) (x in [6.4, 12.8) m,
    // y in [0, 6.4) m) were traced on frame 1 and lie outside the carve's projected box:
    // every single texel in those tiles must remain 100% bit-identical.
    for &(tx, ty) in &[(0i32, 1i32), (1, 0), (1, 1)] {
        let bx = tx.rem_euclid(FALL_TILES_EDGE as i32) as usize * (FALL_TILE_SIZE as usize);
        let by = ty.rem_euclid(FALL_TILES_EDGE as i32) as usize * (FALL_TILE_SIZE as usize);
        for ly in 0..FALL_TILE_SIZE as usize {
            for lx in 0..FALL_TILE_SIZE as usize {
                let idx = (by + ly) * (FALL_MAP_RES as usize) + (bx + lx);
                assert_eq!(
                    before_carve[idx][0].to_bits(),
                    after_carve[idx][0].to_bits(),
                    "untouched tile ({tx},{ty}) texel ({lx},{ly}) .r changed after roof carve"
                );
                assert_eq!(
                    before_carve[idx][1].to_bits(),
                    after_carve[idx][1].to_bits(),
                    "untouched tile ({tx},{ty}) texel ({lx},{ly}) .g changed after roof carve"
                );
            }
        }
    }
}

fn basin_world() -> World {
    let mut table = MaterialTable::new();
    table.push(Material {
        albedo: [0.5, 0.5, 0.5],
        roughness: 1.0,
        ..Material::named("rock")
    });
    // Flat stone slab z < 10 (1.0 m) with a 20 x 20 x 1-voxel open basin at x in 22..42,
    // y in 22..42, z == 9 (floor 0.9 m, rim 1.0 m -> 0.10 m depression, 10x10 FallMap texels).
    let src = FnSource(|[x, y, z]: [i32; 3]| {
        if z < 9 || (z == 9 && !((22..42).contains(&x) && (22..42).contains(&y))) {
            1
        } else {
            AIR
        }
    });
    World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &src, &table)
}

#[test]
fn open_basin_forms_sky_fresnel_puddle_at_wetness_1_and_dries_to_porous_rock_at_0_5() {
    // Grazing camera looking across the 20 x 20 x 1 basin center (32, 32, 9) at ~10 deg so
    // water dielectric Fresnel F(n = 1.333) is strong (~0.35).
    let grazing_cam = Camera {
        position: [4.0, 32.0, 14.0].into(),
        yaw: 0.0,
        pitch: -0.175,
        vfov: 40f32.to_radians(),
    };
    let Some(mut rig) = WorldRig::new(basin_world(), [64, 64], [64, 64], grazing_cam) else {
        return;
    };
    rig.frame.set_clouds_quality(CloudQuality::Off);
    rig.frame.set_clouds(None);
    rig.frame.set_volumetrics(VolumetricQuality::Off);
    rig.frame.set_weather_quality(WeatherQuality::Medium);
    rig.frame.set_sky(Some(Sky::uniform(1.0)));
    rig.frame.set_lighting(Lighting {
        exposure: Exposure::Manual(1.0),
        tone_map: ToneMap::Identity,
        lamp: false,
        filter: false,
        lamp_bounce: false,
        ..Lighting::default()
    });
    let light = LightSettings::default();

    // 1. wetness = 1.0: FallMap 17x17 closing detects basin depth (~0.10 m) and forms a
    // Sky-Fresnel puddle (brighter at grazing than steep, and darkened 0.15 diffuse albedo).
    let mut w_wet = Weather::new(1);
    w_wet.set_moisture(SurfaceMoisture {
        wetness: 1.0,
        ..SurfaceMoisture::default()
    });
    rig.frame.set_weather(&w_wet);
    rig.step(&light);

    let fm = read_fall_map(
        &rig.device,
        &rig.queue,
        &fall_map(&rig.frame).expect("active fall map"),
    );
    let basin_cell = fall_texel_at(&fm, 3.2, 3.2);
    let rim_cell = fall_texel_at(&fm, 1.0, 3.2);
    let basin_depth = basin_cell[1] - basin_cell[0];
    let rim_depth = rim_cell[1] - rim_cell[0];
    assert!(
        basin_depth >= 0.08,
        "20x20x1 basin must yield close_z - z_top >= 0.08 m, got {basin_depth:.4} ({basin_cell:?})"
    );
    assert!(
        rim_depth < 0.01,
        "flat rim outside basin must have close_z == z_top, got {rim_depth:.4} ({rim_cell:?})"
    );

    let img_grazing = rig.frame.read_rgba8();
    let grazing_luma = pixel_rgb_f32(&img_grazing, 64, 32, 32)[0].powf(2.2);

    // Steep view straight down into the same basin: Fresnel F drops from ~0.35 to ~0.0204.
    let steep_cam = Camera {
        position: [32.0, 32.0, 24.0].into(),
        yaw: 0.0,
        pitch: -1.52,
        vfov: 40f32.to_radians(),
    };
    rig.camera = steep_cam;
    rig.step(&light);
    let img_steep = rig.frame.read_rgba8();
    let steep_luma = pixel_rgb_f32(&img_steep, 64, 32, 32)[0].powf(2.2);
    assert!(
        grazing_luma > steep_luma + 0.15,
        "puddle at wetness=1.0 must show dielectric Fresnel angle rise: grazing={grazing_luma:.4}, steep={steep_luma:.4}"
    );

    // Albedo view at wetness = 1.0: basin center switches to 0.30 diffuse rock (0.15) while
    // flat wet rim stays Lagarde porous rock (0.275).
    rig.frame.set_look(LookSettings {
        view: ViewMode::Albedo,
        ..LookSettings::default()
    });
    rig.step(&light);
    let alb_wet = rig.frame.read_rgba8();
    let basin_alb_wet = pixel_rgb_f32(&alb_wet, 64, 32, 32)[0];
    assert!(
        (basin_alb_wet - 0.15).abs() <= 3.0 / 255.0,
        "puddle diffuse albedo at wetness=1.0: got {basin_alb_wet:.4}, want 0.15"
    );

    // 2. wetness = 0.5: basin dries cleanly to Lagarde porous rock (0.5 * (1 - 0.45 * 0.5) = 0.3875)
    // and loses Fresnel angle dependence.
    let mut w_damp = Weather::new(1);
    w_damp.set_moisture(SurfaceMoisture {
        wetness: 0.5,
        ..SurfaceMoisture::default()
    });
    rig.frame.set_weather(&w_damp);
    rig.step(&light);
    let alb_damp = rig.frame.read_rgba8();
    let basin_alb_damp = pixel_rgb_f32(&alb_damp, 64, 32, 32)[0];
    assert!(
        (basin_alb_damp - 0.3875).abs() <= 3.0 / 255.0,
        "dried basin albedo at wetness=0.5: got {basin_alb_damp:.4}, want 0.3875"
    );

    rig.frame.set_look(LookSettings {
        view: ViewMode::Shaded,
        ..LookSettings::default()
    });
    rig.step(&light);
    let damp_steep = pixel_rgb_f32(&rig.frame.read_rgba8(), 64, 32, 32)[0].powf(2.2);
    rig.camera = grazing_cam;
    rig.step(&light);
    let damp_grazing = pixel_rgb_f32(&rig.frame.read_rgba8(), 64, 32, 32)[0].powf(2.2);
    assert!(
        (damp_grazing - damp_steep).abs() < 0.04,
        "dried basin at wetness=0.5 must be diffuse porous rock (no Fresnel): grazing={damp_grazing:.4}, steep={damp_steep:.4}"
    );
}

fn snow_features_world() -> (World, MaterialTable) {
    let mut table = MaterialTable::new();
    table.push(Material {
        albedo: [0.40, 0.35, 0.30],
        roughness: 1.0,
        ..Material::named("rock")
    });
    table.push(Material {
        albedo: [0.10, 0.30, 0.50],
        roughness: 0.05,
        flags: MaterialFlags::LIQUID | MaterialFlags::TRANSLUCENT,
        ..Material::named("water")
    });
    // 2 x 2 x 1 chunks (128 x 128 x 64):
    // - 15-deg stair in x in 16..56, y in 12..36: h = 8 + (x - 16) * 268 / 1000
    // - 70-deg cliff in x in 16..34, y in 44..68: h = 8 + (x - 16) * 2747 / 1000
    // - roofed floor in x in 16..56, y in 76..112: floor z < 8, roof z in 32..36
    // - flat open pad in x in 76..112, y in 12..48 for HIT_ENTITY cube
    // - liquid pool in x in 76..112, y in 76..112: bed z < 6, water z in 6..10
    let src = FnSource(|[x, y, z]: [i32; 3]| {
        if (16..56).contains(&x) && (12..36).contains(&y) {
            let h = 8 + ((x - 16) * 268) / 1000;
            if z < h { 1 } else { AIR }
        } else if (16..34).contains(&x) && (44..68).contains(&y) {
            let h = 8 + ((x - 16) * 2747) / 1000;
            if z < h { 1 } else { AIR }
        } else if (16..56).contains(&x) && (76..112).contains(&y) {
            if z < 8 || (32..36).contains(&z) {
                1
            } else {
                AIR
            }
        } else if (76..112).contains(&x) && (76..112).contains(&y) {
            if z < 6 {
                1
            } else if z < 10 {
                2
            } else {
                AIR
            }
        } else if z < 8 {
            1
        } else {
            AIR
        }
    });
    let world = World::generate(ChunkExtent::new([0, 0, 0], [2, 2, 1]), &src, &table);
    (world, table)
}

fn place_rock_cube_entity(rig: &mut WorldRig, table: &MaterialTable, at: [i64; 3]) {
    let one = FIXED_ONE as i32;
    let model = Arc::new(
        Model::new(vec![Part {
            volume: Arc::new(Prefab::new([8, 8, 8], vec![1; 512], None)),
            parent: None,
            pivot: [4 * one, 4 * one, 4 * one],
            detail: 1,
            coarse: 1,
        }])
        .expect("valid entity model"),
    );
    let handle = rig
        .frame
        .entity_mirror_mut()
        .upload_model(&model, table)
        .expect("upload model");
    let mut set = EntitySet::new();
    let mut pose = Pose::rest(&model);
    pose.root = [at[0] * FIXED_ONE, at[1] * FIXED_ONE, at[2] * FIXED_ONE].into();
    pose.root_q = Quat::IDENTITY;
    let eid = set.insert(Arc::clone(&model), pose).expect("insert entity");
    rig.frame.set_entities(&set, &[(eid, handle)]);
}

#[test]
fn snow_blankets_15deg_stair_and_leaves_70deg_cliff_roof_liquid_and_entity_untouched() {
    let (world, table) = snow_features_world();
    let start_cam = Camera {
        position: [12.0, 24.0, 22.0].into(),
        yaw: 0.0,
        pitch: -0.45,
        vfov: 50f32.to_radians(),
    };
    let Some(mut rig) = WorldRig::new(world, [64, 64], [64, 64], start_cam) else {
        return;
    };
    rig.frame.set_clouds_quality(CloudQuality::Off);
    rig.frame.set_clouds(None);
    rig.frame.set_volumetrics(VolumetricQuality::Off);
    rig.frame.set_weather_quality(WeatherQuality::Medium);
    rig.frame.set_sky(Some(Sky::uniform(1.0)));
    rig.frame.set_lighting(Lighting {
        exposure: Exposure::Manual(1.0),
        tone_map: ToneMap::Identity,
        lamp: false,
        filter: false,
        lamp_bounce: false,
        ..Lighting::default()
    });
    rig.frame.set_look(LookSettings {
        view: ViewMode::Albedo,
        ..LookSettings::default()
    });
    place_rock_cube_entity(&mut rig, &table, [92, 30, 12]);

    let mut w_snow = Weather::new(1);
    w_snow.set_state_immediate(WeatherState::snow());
    w_snow.set_moisture(SurfaceMoisture {
        snow_cover: 1.0,
        ..SurfaceMoisture::default()
    });
    rig.frame.set_weather(&w_snow);
    let light = LightSettings::default();
    let rock = [0.40f32, 0.35, 0.30];
    let snow = [0.90f32, 0.90, 0.92];
    let tol = 4.0 / 255.0;

    // 1. 15-deg stair (looking across both treads and risers): blanketed by 27-count gradient.
    rig.step(&light);
    let stair_img = rig.frame.read_rgba8();
    let mut snow_hits = 0u32;
    let mut total = 0u32;
    for y in 24..44 {
        for x in 20..44 {
            let rgb = pixel_rgb_f32(&stair_img, 64, x, y);
            total += 1;
            if (rgb[0] - snow[0]).abs() <= tol
                && (rgb[1] - snow[1]).abs() <= tol
                && (rgb[2] - snow[2]).abs() <= tol
            {
                snow_hits += 1;
            }
        }
    }
    assert!(
        snow_hits * 100 >= total * 95,
        "15-deg stair must blanket cleanly (treads + risers): {snow_hits}/{total} snow pixels"
    );

    // 2. 70-deg cliff: camera facing cliff face horizontally -> bare rock untouched.
    rig.camera = Camera {
        position: [8.0, 56.0, 26.0].into(),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 40f32.to_radians(),
    };
    rig.step(&light);
    let cliff_rgb = pixel_rgb_f32(&rig.frame.read_rgba8(), 64, 32, 32);
    for c in 0..3 {
        assert!(
            (cliff_rgb[c] - rock[c]).abs() <= tol,
            "70-deg cliff channel {c}: got {:.4}, want bare rock {:.4}",
            cliff_rgb[c],
            rock[c]
        );
    }

    // 3. Roofed floor (> 0.5 m inside drip line: center (36, 94, 8), 2.0 m inside roof): bare rock.
    rig.camera = Camera {
        position: [36.0, 94.0, 22.0].into(),
        yaw: 0.0,
        pitch: -1.45,
        vfov: 40f32.to_radians(),
    };
    rig.step(&light);
    let roofed_rgb = pixel_rgb_f32(&rig.frame.read_rgba8(), 64, 32, 32);
    for c in 0..3 {
        assert!(
            (roofed_rgb[c] - rock[c]).abs() <= tol,
            "roofed floor channel {c}: got {:.4}, want bare rock {:.4}",
            roofed_rgb[c],
            rock[c]
        );
    }

    // 4. HIT_ENTITY top face in open sky: stays bare entity albedo.
    rig.camera = Camera {
        position: [92.0, 30.0, 28.0].into(),
        yaw: 0.0,
        pitch: -1.52,
        vfov: 30f32.to_radians(),
    };
    rig.step(&light);
    let ent_rgb = pixel_rgb_f32(&rig.frame.read_rgba8(), 64, 32, 32);
    for c in 0..3 {
        assert!(
            (ent_rgb[c] - rock[c]).abs() <= tol,
            "HIT_ENTITY channel {c}: got {:.4}, want bare rock {:.4}",
            ent_rgb[c],
            rock[c]
        );
    }

    // 5. LIQUID pool surface in ViewMode::Shaded: untouched by snow_cover = 1.0 vs 0.0
    // (match frame index + reset history so stochastic sky samples match without wiping water_bathy).
    rig.frame.set_look(LookSettings {
        view: ViewMode::Shaded,
        ..LookSettings::default()
    });
    rig.camera = Camera {
        position: [94.0, 94.0, 24.0].into(),
        yaw: 0.0,
        pitch: -1.52,
        vfov: 40f32.to_radians(),
    };
    rig.frame.set_frame_index(0);
    rig.frame.reset_history();
    rig.step(&light);
    let liq_snow = rig.frame.read_rgba8();

    let mut w_nosnow = Weather::new(1);
    w_nosnow.set_state_immediate(WeatherState::snow());
    w_nosnow.set_moisture(SurfaceMoisture::default());
    rig.frame.set_weather(&w_nosnow);
    rig.frame.set_frame_index(0);
    rig.frame.reset_history();
    rig.step(&light);
    let liq_bare = rig.frame.read_rgba8();
    assert_eq!(
        pixel_rgb_f32(&liq_snow, 64, 32, 32),
        pixel_rgb_f32(&liq_bare, 64, 32, 32),
        "LIQUID surface must be untouched by snow_cover"
    );
}

#[test]
fn forced_flash_preserves_meter_tiles_and_marks_only_open_ground_reactive_in_fsr2() {
    // 1 x 1 x 1 chunk: flat floor z < 8, half-roof z in 36..40 covering y < 32, open sky y >= 32.
    let mut table = MaterialTable::new();
    table.push(Material {
        albedo: [0.4, 0.4, 0.4],
        roughness: 1.0,
        ..Material::named("rock")
    });
    let src = FnSource(|[_, y, z]: [i32; 3]| {
        if z < 8 || ((36..40).contains(&z) && y < 32) {
            1
        } else {
            AIR
        }
    });
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &src, &table);
    let cam = Camera {
        position: [32.0, 32.0, 20.0].into(),
        yaw: 0.0,
        pitch: -0.85,
        vfov: 60f32.to_radians(),
    };
    let Some(mut rig) = WorldRig::new(world, [32, 32], [32, 32], cam) else {
        return;
    };
    rig.frame.set_clouds_quality(CloudQuality::Off);
    rig.frame.set_clouds(None);
    rig.frame.set_volumetrics(VolumetricQuality::Off);
    rig.frame.set_weather_quality(WeatherQuality::Medium);
    rig.frame.set_sky(Some(Sky::uniform(0.3)));
    rig.frame.set_lighting(Lighting {
        exposure: Exposure::Manual(1.0),
        tone_map: ToneMap::Identity,
        lamp: false,
        filter: false,
        lamp_bounce: false,
        ..Lighting::default()
    });
    rig.frame
        .set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    let light = LightSettings::default();

    let mut base_weather = Weather::new(7);
    base_weather.set_state_immediate(WeatherState {
        rain: 0.5,
        ..WeatherState::clear()
    });
    base_weather.set_moisture(SurfaceMoisture {
        wetness: 0.5,
        ..SurfaceMoisture::default()
    });

    // Run 1: two frames WITHOUT flash.
    rig.frame.set_weather(&base_weather);
    rig.frame.restart_as_new();
    rig.step(&light);
    rig.step(&light);
    let tiles_buf = exposure_tiles(&rig.frame);
    let meter_no_flash = read_buffer(&rig.device, &rig.queue, tiles_buf, 0, tiles_buf.size());
    let img_no_flash = rig.frame.read_rgba8();
    let reactive_no_flash = read_rgba8(
        &rig.device,
        &rig.queue,
        rig.frame.fsr2().expect("fsr2 active").reactive(),
    );

    // Run 2: identical warm-up frame 1, then forced flash on frame 2.
    rig.frame.set_weather(&base_weather);
    rig.frame.restart_as_new();
    rig.step(&light);
    let mut flash_weather = base_weather.clone();
    flash_weather.trigger_flash(1.0);
    rig.frame.set_weather(&flash_weather);
    rig.step(&light);
    let tiles_buf = exposure_tiles(&rig.frame);
    let meter_flash = read_buffer(&rig.device, &rig.queue, tiles_buf, 0, tiles_buf.size());
    let img_flash = rig.frame.read_rgba8();
    let reactive_flash = read_rgba8(
        &rig.device,
        &rig.queue,
        rig.frame.fsr2().expect("fsr2 active").reactive(),
    );

    // 1. meter_tiles must be 100% bit-identical (post-meter flash never pumps AutoExposure).
    assert_eq!(
        meter_no_flash, meter_flash,
        "forced flash must leave meter_tiles bit-identical"
    );

    // Left side (x = 6, y = 24) sees open sky-exposed ground (y > 32);
    // Right side (x = 26, y = 24) sees sheltered floor under the roof (y < 32).
    let open_px = (6usize, 24usize);
    let roof_px = (26usize, 24usize);
    let open_no = pixel_rgb_f32(&img_no_flash, 32, open_px.0, open_px.1)[0];
    let open_fl = pixel_rgb_f32(&img_flash, 32, open_px.0, open_px.1)[0];
    let roof_no = pixel_rgb_f32(&img_no_flash, 32, roof_px.0, roof_px.1)[0];
    let roof_fl = pixel_rgb_f32(&img_flash, 32, roof_px.0, roof_px.1)[0];
    assert!(
        open_fl > open_no + 0.10,
        "forced flash must brighten open ground: before={open_no:.4}, flash={open_fl:.4}"
    );
    assert!(
        (roof_fl - roof_no).abs() <= 2.0 / 255.0,
        "forced flash must not brighten sheltered floor: before={roof_no:.4}, flash={roof_fl:.4}"
    );

    let r_open_no = reactive_no_flash[(open_px.1 * 32 + open_px.0) * 4];
    let r_open_fl = reactive_flash[(open_px.1 * 32 + open_px.0) * 4];
    let r_roof_no = reactive_no_flash[(roof_px.1 * 32 + roof_px.0) * 4];
    let r_roof_fl = reactive_flash[(roof_px.1 * 32 + roof_px.0) * 4];
    assert!(
        r_open_fl >= 200 && r_open_no < 10,
        "forced flash must mark open ground reactive in FSR 2: no_flash={r_open_no}, flash={r_open_fl}"
    );
    assert_eq!(
        r_roof_fl, r_roof_no,
        "forced flash must leave sheltered floor reactive mask untouched: no_flash={r_roof_no}, flash={r_roof_fl}"
    );
}

#[test]
#[ignore = "soak"]
fn fall_map_full_1024_tile_16_frame_fill_and_slant_swap() {
    let cam = Camera {
        position: [32.0, 32.0, 24.0].into(),
        yaw: 0.0,
        pitch: -0.9,
        vfov: 60f32.to_radians(),
    };
    let Some(mut rig) = WorldRig::new(floor_world(), [64, 64], [64, 64], cam) else {
        return;
    };
    rig.frame.set_clouds_quality(CloudQuality::Off);
    rig.frame.set_clouds(None);
    rig.frame.set_volumetrics(VolumetricQuality::Off);
    rig.frame.set_weather_quality(WeatherQuality::Medium);
    let light = LightSettings::default();

    let clear_bytes = rig.frame.frame_bytes();
    let mut w = Weather::new(1);
    w.set_state_immediate(WeatherState {
        rain: 1.0,
        wind_m_s: [0.0, 0.0],
        ..WeatherState::clear()
    });
    rig.frame.set_weather(&w);

    for f in 1..=16 {
        rig.step(&light);
        let st = fall_map_stats(&rig.frame);
        assert_eq!(
            st.last_dispatched_tiles, 64,
            "frame {f} must trace 64 tiles"
        );
        assert_eq!(st.pending_active_tiles, (16 - f) * 64);
    }
    assert_eq!(
        rig.frame.frame_bytes() - clear_bytes,
        FALL_MAP_BYTES + FALL_SCRATCH_BYTES,
        "active FallMap must add exactly FALL_MAP_BYTES + FALL_SCRATCH_BYTES"
    );

    // Switch quantized wind slant to s = (0.5, 0.0): rebuilds into inactive map across 16 frames
    // and swaps atomically on frame 16.
    w.set_state_immediate(WeatherState {
        rain: 1.0,
        wind_m_s: [6.0, 0.0],
        ..WeatherState::clear()
    });
    rig.frame.set_weather(&w);
    let idx_before = fall_map_stats(&rig.frame).active_idx;
    for f in 1..=15 {
        rig.step(&light);
        let st = fall_map_stats(&rig.frame);
        assert_eq!(st.active_slant, [0.0, 0.0], "frame {f} must not swap early");
        assert_eq!(st.active_idx, idx_before);
        assert!(!st.swapped_last_frame);
        assert_eq!(st.pending_rebuild_tiles, (16 - f) * 64);
    }
    rig.step(&light);
    let st_swap = fall_map_stats(&rig.frame);
    assert!(st_swap.swapped_last_frame);
    assert_eq!(st_swap.active_slant, [0.5, 0.0]);
    assert_eq!(st_swap.active_idx, 1 - idx_before);
    assert_eq!(st_swap.pending_rebuild_tiles, 0);
}

#[path = "gpu_weather/precip.rs"]
mod precip;
