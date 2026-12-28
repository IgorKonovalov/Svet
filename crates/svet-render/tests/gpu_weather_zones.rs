//! GPU integration tests for 5-stage 3D forked lightning, intra-cloud sheet lightning,
//! Schneider's 3D cloud-pocket afterglow, and subterranean `WeatherZone` micro-climates
//! (`ADR-0134`, `Plan 0182` Phase 2).

use svet_render::debug::{
    compute_passes, exposure_tiles, fall_map, read_buffer, set_clouds_every_pixel,
};
use svet_render::exposure::{AutoExposure, Exposure};
use svet_render::settings::{
    Lighting, LookSettings, RenderScale, ToneMap, UpscalerChoice, ViewMode, WaterReflection,
};
use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
use svet_render::test_support::{FrameSetters, WorldRig};
use svet_render::{
    Camera, CloudQuality, Clouds, DirectedStrike, GpuWorld, LightSettings, RenderSettings,
    VolumetricQuality, Weather, WeatherQuality, WeatherState, WeatherZone, WeatherZoneKind, wgpu,
};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialFlags, MaterialTable, World};

const W: usize = 32;

fn pixel_rgb(rgba: &[u8], w: usize, x: usize, y: usize) -> [f32; 3] {
    let i = (y * w + x) * 4;
    [
        f32::from(rgba[i]) / 255.0,
        f32::from(rgba[i + 1]) / 255.0,
        f32::from(rgba[i + 2]) / 255.0,
    ]
}

fn pixel_luma(rgba: &[u8], w: usize, x: usize, y: usize) -> f32 {
    let c = pixel_rgb(rgba, w, x, y);
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// 1-chunk open floor (`z < 6`) with a narrow foreground rock pillar (`x in 28..34, y in 30..35,
/// z < 56`) so depth-tested bolt ribbons pass beside/behind foreground geometry.
fn lightning_stage_world() -> World {
    let mut table = MaterialTable::new();
    table.push(Material {
        albedo: [0.25, 0.25, 0.25],
        roughness: 1.0,
        ..Material::named("rock")
    });
    let src = FnSource(|[x, y, z]: [i32; 3]| {
        if z < 6 || ((28..34).contains(&x) && (30..35).contains(&y) && z < 56) {
            1
        } else {
            AIR
        }
    });
    World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &src, &table)
}

/// Sealed `60 m` tall cavern (`1 x 2 x 1` chunks at `1.0 m` voxels = `64 x 128 x 64 m`):
/// - Solid ceiling seal at `z >= 60 m` (so open-sky rain never enters).
/// - Cavern interior in `x in 4..60, y in 4..60, z in 4..60`.
/// - Closed floor basin at `x in 24..26, y in 42..44` (`2 m x 2 m` depressed by `1 m` below rim).
/// - Underground `LIQUID` lake at `x in 32..46, y in 40..54, z in 3..5`.
/// - Stone bridge at `z in 20..22` over `x in 16..34, y in 48..58` sheltering floor beneath.
/// - Outside dry tunnel at `x in 22..38, y in 61..70, z in 5..18` (strictly outside `y <= 60`).
///
/// All four probes sit within `20 m` of `(26, 48)` so `WeatherQuality::Low` (`16` tiles/frame)
/// traces every probe on frame 1 with zero scroll frames.
fn megacave_world() -> World {
    let mut table = MaterialTable::new();
    table.push(Material {
        albedo: [0.46, 0.44, 0.42],
        roughness: 1.0,
        ..Material::named("cavern_rock")
    });
    table.push(Material {
        albedo: [0.08, 0.24, 0.36],
        roughness: 0.05,
        flags: MaterialFlags::LIQUID | MaterialFlags::TRANSLUCENT,
        ..Material::named("cavern_water")
    });
    let src = FnSource(|[x, y, z]: [i32; 3]| {
        if z >= 60 {
            return 1;
        }
        if (4..60).contains(&x) && (4..60).contains(&y) {
            if (16..34).contains(&x) && (48..58).contains(&y) && (20..22).contains(&z) {
                return 1;
            }
            if (28..38).contains(&x) && (36..44).contains(&y) {
                if z < 3 {
                    return 1;
                }
                if z < 5 {
                    return 2;
                }
                return AIR;
            }
            if (24..26).contains(&x) && (42..44).contains(&y) {
                return if z < 4 { 1 } else { AIR };
            }
            return if z < 5 { 1 } else { AIR };
        }
        if (22..38).contains(&x) && (61..70).contains(&y) && (5..18).contains(&z) {
            return AIR;
        }
        1
    });
    World::generate(ChunkExtent::new([0, 0, 0], [1, 2, 1]), &src, &table).with_voxel_size(1.0)
}

fn read_fall_texel(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    u_x_m: f32,
    u_y_m: f32,
) -> [f32; 2] {
    let w = tex.width();
    let h = tex.height();
    let row_bytes = w * 8;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("zone fall readback"),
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
    let gx = (u_x_m / 0.20).floor() as i32;
    let gy = (u_y_m / 0.20).floor() as i32;
    let tx_i = gx.rem_euclid(w as i32) as usize;
    let ty_i = gy.rem_euclid(h as i32) as usize;
    let off = ty_i * (padded as usize) + tx_i * 8;
    let r = f32::from_le_bytes([view[off], view[off + 1], view[off + 2], view[off + 3]]);
    let g = f32::from_le_bytes([view[off + 4], view[off + 5], view[off + 6], view[off + 7]]);
    drop(view);
    staging.unmap();
    [r, g]
}

fn count_luma_bright(img: &[u8], base: &[u8], w: usize, y_end: usize, thresh: f32) -> usize {
    let mut n = 0;
    for y in 0..y_end {
        for x in 0..w {
            if pixel_luma(img, w, x, y) > pixel_luma(base, w, x, y) + thresh {
                n += 1;
            }
        }
    }
    n
}

fn max_sky_blue(img: &[u8], w: usize, y_end: usize) -> f32 {
    let mut best = 0.0_f32;
    for y in 0..y_end {
        for x in 0..w {
            best = best.max(pixel_rgb(img, w, x, y)[2]);
        }
    }
    best
}

fn check_five_stage_bolt_and_cloud_pocket(rig: &mut WorldRig) {
    let sun = Body {
        direction: [-0.6, 0.3, -0.74],
        illuminance: [0.0; 3],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let moon = Body {
        direction: [0.4, 0.2, -0.1],
        illuminance: [0.15, 0.17, 0.22],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    rig.frame.set_sky(Some(Sky::new(sun, moon)));
    rig.frame.apply_settings(&RenderSettings {
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        volumetrics: VolumetricQuality::Off,
        aerial: false,
        clouds: CloudQuality::Off,
        weather: WeatherQuality::Low,
        water_reflection: WaterReflection::Sky,
        lighting: Lighting {
            exposure: Exposure::Manual(1.0),
            tone_map: ToneMap::Identity,
            lamp: false,
            filter: false,
            lamp_bounce: false,
            ..Lighting::default()
        },
        ..RenderSettings::default()
    });

    let light = LightSettings::default();
    let contact_tick = 100u64;
    let bolt_from = [18.0, 5.2, 11.0];
    let bolt_to = [18.0, 5.2, 0.6];
    let pocket_m = [5400.0, 1500.0, 1950.0];

    // Baseline frame (no lightning, clouds off).
    rig.frame.set_weather(&Weather::default());
    rig.frame.restart_as_new();
    rig.step(&light);
    let base_img = rig.frame.read_rgba8();
    let tiles_buf = exposure_tiles(&rig.frame);
    let base_tiles = read_buffer(&rig.device, &rig.queue, tiles_buf, 0, tiles_buf.size());
    let floor_base = pixel_luma(&base_img, W, 26, 30);

    // 1. t = -0.05 s: descending leader forks active without ground impact.
    let mut w_lead = Weather::new(7);
    w_lead.set_tick(contact_tick - 3);
    w_lead.trigger_bolt(contact_tick, bolt_from, bolt_to, pocket_m, 1.0);
    rig.frame.set_weather(&w_lead);
    rig.frame.restart_as_new();
    rig.step(&light);
    let lead_img = rig.frame.read_rgba8();
    let upper_lead_lit = count_luma_bright(&lead_img, &base_img, W, 14, 0.04);
    assert!(
        upper_lead_lit >= 3,
        "t=-0.05 s must draw visible descending leader forks (got {upper_lead_lit} lit px)"
    );
    let floor_lead = pixel_luma(&lead_img, W, 26, 30);
    assert!(
        (floor_lead - floor_base).abs() < 0.02,
        "t=-0.05 s must have zero ground impact (base={floor_base:.4}, lead={floor_lead:.4})"
    );

    // 2. t = 0.0 s: blazing 3D forked bolt ribbons + post-meter ground impact, meter_tiles 100 % unchanged.
    let mut w_hit = Weather::new(7);
    w_hit.set_tick(contact_tick);
    w_hit.trigger_bolt(contact_tick, bolt_from, bolt_to, pocket_m, 1.0);
    rig.frame.set_weather(&w_hit);
    rig.frame.restart_as_new();
    rig.step(&light);
    let hit_img = rig.frame.read_rgba8();
    let tiles_buf = exposure_tiles(&rig.frame);
    let hit_tiles = read_buffer(&rig.device, &rig.queue, tiles_buf, 0, tiles_buf.size());
    let bolt_px = count_luma_bright(&hit_img, &base_img, W, 24, 0.25);
    assert!(
        bolt_px >= 6,
        "t=0 s must draw bright 3D forked bolt ribbons (got {bolt_px} bright px)"
    );
    let floor_hit = pixel_luma(&hit_img, W, 26, 30);
    assert!(
        floor_hit > floor_base + 0.15,
        "t=0 s must brighten floor with post-meter impact glow (base={floor_base:.4}, hit={floor_hit:.4})"
    );
    assert_eq!(
        base_tiles, hit_tiles,
        "bolt ribbons and post-meter impact must leave meter_tiles bit-identical"
    );

    // DirectedStrike point-to-point arc also keeps meter_tiles bit-identical.
    let mut w_dir = Weather::new(7);
    w_dir.set_tick(contact_tick);
    w_dir.add_directed_strike(DirectedStrike {
        tick: contact_tick,
        from_m: bolt_from,
        to_m: bolt_to,
        seed: 7,
        strength: 1.0,
        forks: 4,
    });
    rig.frame.set_weather(&w_dir);
    rig.frame.restart_as_new();
    rig.step(&light);
    let tiles_buf = exposure_tiles(&rig.frame);
    let dir_tiles = read_buffer(&rig.device, &rig.queue, tiles_buf, 0, tiles_buf.size());
    assert_eq!(
        base_tiles, dir_tiles,
        "DirectedStrike bolt and impact must leave meter_tiles bit-identical"
    );

    // 3. Verify bolt occlusion behind the foreground rock pillar, uniform near-plane clipping
    //    (0 rogue pixels), and untimed AutoExposure `"lightning"` pass-order parity.
    check_bolt_occlusion_near_plane_and_auto_exposure(
        rig,
        &light,
        contact_tick,
        bolt_from,
        bolt_to,
        pocket_m,
        &base_img,
    );

    // 4. Enable clouds (`Low`, 16 x 16 quarter-res) to verify t = 0.6 s 3D cloud-pocket afterglow,
    //    non-pocket sky invariance, and pure intra-cloud ("sheet") lightning with +0 B light volume.
    check_cloud_pocket_and_sheet(
        rig,
        &light,
        contact_tick,
        bolt_from,
        bolt_to,
        pocket_m,
        floor_base,
    );
}

fn check_bolt_occlusion_near_plane_and_auto_exposure(
    rig: &mut WorldRig,
    light: &LightSettings,
    contact_tick: u64,
    bolt_from: [f32; 3],
    bolt_to: [f32; 3],
    pocket_m: [f32; 3],
    base_img: &[u8],
) {
    // (a) Horizontal bolt crossing strictly behind the foreground rock pillar (`x = 2.8..3.4 m`,
    //     `y = 3.0..3.5 m`, `z < 5.6 m`) at `t = -1/60 s` (`impact = 0`, `leader ~ 0.85`):
    //     open sky on both sides lights up while the foreground pillar stays completely occluded.
    let mut w_occ = Weather::new(7);
    w_occ.set_tick(contact_tick - 1);
    w_occ.add_directed_strike(DirectedStrike {
        tick: contact_tick,
        from_m: [300.0, -90.0, 75.0],
        to_m: [300.0, 120.0, 75.0],
        seed: 13,
        strength: 1.0,
        forks: 0,
    });
    rig.frame.set_weather(&w_occ);
    rig.frame.restart_as_new();
    rig.step(light);
    let occ_img = rig.frame.read_rgba8();
    let left_lit = (0..18)
        .flat_map(|y| (0..10).map(move |x| (x, y)))
        .filter(|&(x, y)| pixel_luma(&occ_img, W, x, y) > pixel_luma(base_img, W, x, y) + 0.25)
        .count();
    let right_lit = (0..18)
        .flat_map(|y| (22..W).map(move |x| (x, y)))
        .filter(|&(x, y)| pixel_luma(&occ_img, W, x, y) > pixel_luma(base_img, W, x, y) + 0.25)
        .count();
    let pillar_delta = (0..20)
        .flat_map(|y| (15..=16).map(move |x| (x, y)))
        .map(|(x, y)| (pixel_luma(&occ_img, W, x, y) - pixel_luma(base_img, W, x, y)).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        left_lit >= 3 && right_lit >= 3,
        "bolt behind pillar must remain bright in open sky on both sides (left={left_lit}, right={right_lit})"
    );
    assert!(
        pillar_delta < 0.01,
        "foreground rock pillar must occlude bolt behind it (max pillar delta={pillar_delta:.4})"
    );

    // (d1) Near-plane straddling off-frustum segment (`z_a = -200.4 m`, `z_b = +499.6 m`, `y = 1000 m`):
    //      uniform spine clip produces 0 rogue stretched triangles across the viewport at full peak.
    let mut w_straddle = Weather::new(7);
    w_straddle.set_tick(contact_tick);
    w_straddle.add_directed_strike(DirectedStrike {
        tick: contact_tick,
        from_m: [-200.0, 1000.0, 1.2],
        to_m: [500.0, 1000.0, 1.2],
        seed: 29,
        strength: 1.0,
        forks: 0,
    });
    rig.frame.set_weather(&w_straddle);
    rig.frame.restart_as_new();
    rig.step(light);
    let straddle_img = rig.frame.read_rgba8();
    let rogue_sky_px = (0..18)
        .flat_map(|y| (0..12).chain(20..W).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            (pixel_luma(&straddle_img, W, x, y) - pixel_luma(base_img, W, x, y)).abs() > 0.01
        })
        .count();
    assert_eq!(
        rogue_sky_px, 0,
        "near-plane straddling off-frustum segment must produce 0 rogue sky pixels at peak stroke (got {rogue_sky_px})"
    );
    w_straddle.set_tick(contact_tick - 1);
    rig.frame.set_weather(&w_straddle);
    rig.frame.restart_as_new();
    rig.step(light);
    let straddle_lead = rig.frame.read_rgba8();
    assert_eq!(
        straddle_lead, base_img,
        "near-plane straddling off-frustum segment must produce 0 rogue pixels across full viewport"
    );

    // (d2) Untimed AutoExposure `"lightning"` pass-order parity and exposure_now scaling:
    //      frame 0 latches `ex = 0.03`, frame 1 transitions `"exposure"` to `2.0` AFTER `"lightning"`,
    //      so untimed frame 1 must match `Manual(0.03)` byte-identically (and open 2 compute passes,
    //      while idle clear weather keeps the 1-pass coalesced path).
    let make_auto = |val: f32| {
        Exposure::Auto(AutoExposure {
            min: val,
            max: val,
            tau_light: 0.0,
            tau_cone: 0.0,
            rate_ev_s: 0.0,
            ..AutoExposure::default()
        })
    };
    let set_exp = |frame: &mut svet_render::Frame, exposure: Exposure| {
        let mut s = frame.settings();
        s.lighting.exposure = exposure;
        frame.apply_settings(&s);
    };
    let mut w_bolt = Weather::new(7);
    w_bolt.set_tick(contact_tick);
    w_bolt.trigger_bolt(contact_tick, bolt_from, bolt_to, pocket_m, 1.0);

    set_exp(&mut rig.frame, Exposure::Manual(0.03));
    rig.frame.set_weather(&w_bolt);
    rig.frame.restart_as_new();
    rig.step(light);
    let manual_lo = rig.frame.read_rgba8();

    set_exp(&mut rig.frame, make_auto(0.03));
    rig.frame.set_weather(&Weather::default());
    rig.frame.restart_as_new();
    rig.step(light);
    assert_eq!(
        compute_passes(&rig.frame),
        1,
        "idle untimed encode must keep 1 coalesced ComputePass"
    );
    set_exp(&mut rig.frame, make_auto(2.0));
    rig.frame.set_weather(&w_bolt);
    rig.step(light);
    let auto_transition = rig.frame.read_rgba8();
    assert_eq!(
        compute_passes(&rig.frame),
        2,
        "untimed encode with lightning must split before exposure (2 ComputePasses)"
    );
    let sky_bolt_diff = (0..18)
        .flat_map(|y| (0..12).chain(20..W).map(move |x| (x, y)))
        .map(|(x, y)| {
            (pixel_luma(&auto_transition, W, x, y) - pixel_luma(&manual_lo, W, x, y)).abs()
        })
        .fold(0.0_f32, f32::max);
    assert!(
        sky_bolt_diff < 0.01,
        "untimed AutoExposure lightning must run before exposure and match Manual(0.03) (max diff={sky_bolt_diff:.4})"
    );

    // Next frame reads the `2.0` exposure written by the previous frame's `"exposure"` pass.
    rig.step(light);
    let auto_hi = rig.frame.read_rgba8();
    let lo_sl: &[u8] = &auto_transition;
    let hi_sl: &[u8] = &auto_hi;
    let sum_lo: f32 = (0..20)
        .flat_map(|y| (0..W).map(move |x| pixel_luma(lo_sl, W, x, y)))
        .sum();
    let sum_hi: f32 = (0..20)
        .flat_map(|y| (0..W).map(move |x| pixel_luma(hi_sl, W, x, y)))
        .sum();
    assert!(
        sum_hi > sum_lo * 1.5,
        "lightning HDR radiance must scale with exposure_state.current (lo={sum_lo:.2}, hi={sum_hi:.2})"
    );
    set_exp(&mut rig.frame, Exposure::Manual(1.0));
}

fn check_cloud_pocket_and_sheet(
    rig: &mut WorldRig,
    light: &LightSettings,
    contact_tick: u64,
    bolt_from: [f32; 3],
    bolt_to: [f32; 3],
    pocket_m: [f32; 3],
    floor_base: f32,
) {
    rig.frame.set_clouds_quality(CloudQuality::Low);
    set_clouds_every_pixel(&mut rig.frame, true);
    rig.frame.set_clouds(Some(Clouds {
        coverage: 0.85,
        density: 0.04,
        base_m: 1500.0,
        thickness_m: 2500.0,
        ..Clouds::default()
    }));
    rig.frame.set_weather(&Weather::default());
    rig.frame.restart_as_new();
    rig.step(light);
    let cloud_base_img = rig.frame.read_rgba8();
    let base_sky_b = max_sky_blue(&cloud_base_img, W, 16);
    let bytes_with_clouds = rig.frame.frame_bytes();

    let mut w_glow = Weather::new(7);
    w_glow.set_tick(contact_tick + 36);
    w_glow.trigger_bolt(contact_tick, bolt_from, bolt_to, pocket_m, 1.0);
    rig.frame.set_weather(&w_glow);
    rig.frame.restart_as_new();
    rig.step(light);
    let glow_img = rig.frame.read_rgba8();
    let floor_glow = pixel_luma(&glow_img, W, 26, 30);
    assert!(
        (floor_glow - floor_base).abs() < 0.03,
        "t=0.6 s ground impact must be gone (base={floor_base:.4}, glow={floor_glow:.4})"
    );
    let glow_sky_b = max_sky_blue(&glow_img, W, 16);
    assert!(
        glow_sky_b > base_sky_b + 0.15,
        "t=0.6 s afterglow must illuminate cloud's 3D charge pocket (base_b={base_sky_b:.4}, glow_b={glow_sky_b:.4})"
    );
    // (b) Non-pocket sky far from `pocket_m` (right edge `x in 26..W`, > 3 km off-axis) stays invariant.
    let non_pocket_delta = (0..16)
        .flat_map(|y| (26..W).map(move |x| (x, y)))
        .map(|(x, y)| {
            (pixel_rgb(&glow_img, W, x, y)[2] - pixel_rgb(&cloud_base_img, W, x, y)[2]).abs()
        })
        .fold(0.0_f32, f32::max);
    assert!(
        non_pocket_delta < 0.015,
        "t=0.6 s cloud-pocket afterglow must leave distant non-pocket sky invariant (max delta={non_pocket_delta:.4})"
    );

    let mut w_sheet = Weather::new(7);
    w_sheet.set_tick(contact_tick + 3);
    w_sheet.trigger_sheet_lightning(contact_tick, pocket_m, 1.0);
    rig.frame.set_weather(&w_sheet);
    rig.frame.restart_as_new();
    rig.step(light);
    let sheet_img = rig.frame.read_rgba8();
    let floor_sheet = pixel_luma(&sheet_img, W, 26, 30);
    assert!(
        (floor_sheet - floor_base).abs() < 0.03,
        "sheet lightning must not trigger ground impact (base={floor_base:.4}, sheet={floor_sheet:.4})"
    );
    let sheet_sky_b = max_sky_blue(&sheet_img, W, 16);
    assert!(
        sheet_sky_b > base_sky_b + 0.25,
        "sheet lightning must illuminate cloud 3D charge pocket (base_b={base_sky_b:.4}, sheet_b={sheet_sky_b:.4})"
    );
    assert_eq!(
        rig.frame.frame_bytes(),
        bytes_with_clouds,
        "cloud-pocket lightning must allocate +0 B extra 3D light volume"
    );
}

fn check_sealed_60m_cavern_zones(rig: &mut WorldRig) {
    let cave_world = megacave_world();
    let mut gpu = GpuWorld::new(
        &rig.device,
        &rig.queue,
        ChunkExtent::new([0, 0, 0], [1, 2, 1]),
    );
    let mut enc = rig
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&cave_world, &mut enc).expect("sync megacave");
    rig.queue.submit([enc.finish()]);
    rig.world = std::sync::Arc::new(cave_world);
    rig.gpu = gpu;

    rig.frame.set_sky(None);
    rig.frame.set_clouds(None);
    rig.frame.set_clouds_quality(CloudQuality::Off);
    rig.frame.apply_settings(&RenderSettings {
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        volumetrics: VolumetricQuality::Off,
        aerial: false,
        clouds: CloudQuality::Off,
        weather: WeatherQuality::Low,
        water_reflection: WaterReflection::Sky,
        lighting: Lighting {
            exposure: Exposure::Manual(1.0),
            tone_map: ToneMap::Identity,
            lamp: true,
            filter: false,
            lamp_bounce: false,
            ..Lighting::default()
        },
        ..RenderSettings::default()
    });
    let light = LightSettings::at_eye();

    // Camera inside the cavern aimed at the closed floor basin `(25, 43, 4)` while keeping
    // basin, lake `(38, 46)`, bridge `(24, 52)` and outside tunnel `(28, 64)` inside frame 1's
    // `16` nearest `FallMap` tiles (`+-19 m` around `(25, 49)`).
    let basin_cam = Camera {
        position: [20.0, 43.0, 10.0].into(),
        yaw: 0.0,
        pitch: -0.88,
        vfov: 60f32.to_radians(),
    };
    let tunnel_cam = Camera {
        position: [28.0, 62.5, 11.0].into(),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.45,
        vfov: 60f32.to_radians(),
    };

    // Baseline dry cave (no zones).
    rig.frame.set_look(LookSettings {
        view: ViewMode::Albedo,
        ..LookSettings::default()
    });
    rig.frame.set_weather(&Weather::default());
    rig.frame.set_weather_zones(&[]);
    rig.camera = basin_cam;
    rig.step(&light);
    let dry_basin_alb = pixel_rgb(&rig.frame.read_rgba8(), W, 16, 16)[0];

    rig.camera = tunnel_cam;
    rig.step(&light);
    let dry_tunnel_img = rig.frame.read_rgba8();

    // 1. Drip zone (`ceiling_z_m: 58.0`): forms basin puddle, shelters floor under z = 20 m
    //    bridge, catches underground LIQUID lake, keeps outside tunnel 100 % dry.
    let drip_zone = WeatherZone {
        aabb_min_m: [4.0, 4.0, 2.0],
        ceiling_z_m: 58.0,
        aabb_max_m: [60.0, 60.0, 60.0],
        intensity: 1.0,
        wind_m_s: [0.0, 0.0],
        kind: WeatherZoneKind::Drip,
    };
    rig.camera = basin_cam;
    rig.frame.set_weather_zones(&[drip_zone]);
    rig.step(&light);

    let fm = fall_map(&rig.frame).expect("active zone fall map");
    let basin_fm = read_fall_texel(&rig.device, &rig.queue, &fm, 25.0, 43.0);
    let bridge_fm = read_fall_texel(&rig.device, &rig.queue, &fm, 24.0, 52.0);
    let lake_fm = read_fall_texel(&rig.device, &rig.queue, &fm, 30.0, 40.0);
    assert!(
        (basin_fm[0] - 4.0).abs() < 0.35 && (basin_fm[1] - basin_fm[0]) >= 0.4,
        "cavern Drip basin must trace floor at 4 m with closing depth >= 0.4 m (got {basin_fm:?})"
    );
    assert!(
        (bridge_fm[0] - 22.0).abs() < 0.35,
        "z = 20..22 m bridge must shelter floor beneath (got z_top={:.2})",
        bridge_fm[0]
    );
    assert!(
        (lake_fm[0] - 5.0).abs() < 0.35,
        "underground LIQUID lake must catch FallMap at water surface z=5 m (got {lake_fm:?})"
    );
    let wet_basin_alb = pixel_rgb(&rig.frame.read_rgba8(), W, 16, 16)[0];
    assert!(
        wet_basin_alb < dry_basin_alb * 0.55,
        "Drip zone closed basin must darken to puddle albedo (dry={dry_basin_alb:.3}, wet={wet_basin_alb:.3})"
    );

    rig.camera = Camera {
        position: [24.0, 42.0, 10.0].into(),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.46,
        vfov: 55f32.to_radians(),
    };
    rig.step(&light);
    let under_bridge_alb = pixel_rgb(&rig.frame.read_rgba8(), W, 16, 16)[0];
    assert!(
        (under_bridge_alb - dry_basin_alb).abs() < 0.03,
        "floor under z=20 m bridge must stay dry (dry={dry_basin_alb:.3}, under={under_bridge_alb:.3})"
    );

    rig.camera = tunnel_cam;
    rig.step(&light);
    assert_eq!(
        rig.frame.read_rgba8(),
        dry_tunnel_img,
        "outside tunnel must stay 100 % dry when Drip zone is active"
    );

    // 2. Wind-slanted (`slant = [0.5, 0.0]`) 60 m WeatherZone ceiling trace.
    check_slanted_cavern_zone(rig, &light, drip_zone);

    // 3. Snow zone: cavern floor frosts white (`~0.90`).
    rig.camera = basin_cam;
    rig.frame.set_weather_zones(&[WeatherZone {
        kind: WeatherZoneKind::Snow,
        ..drip_zone
    }]);
    rig.step(&light);
    let frost_alb = pixel_rgb(&rig.frame.read_rgba8(), W, 16, 16)[0];
    assert!(
        frost_alb > 0.84,
        "Snow zone cavern floor must coat with frost albedo (~0.90, got {frost_alb:.3})"
    );

    // 4. Shaded view: cavern lake Drip rings, Spores bioluminescence, and Arcs vault 3D lightning.
    check_cavern_spores_and_arcs(rig, &light, drip_zone);
}

fn check_slanted_cavern_zone(rig: &mut WorldRig, light: &LightSettings, drip_zone: WeatherZone) {
    // `u_x = 61.0 m` sits past `aabb_max_m.x = 60.0` in slanted coords, yet its world ceiling
    // start `p_xy = (61 - 0.5*58, 56) = (32, 56)` sits inside the cavern and lands at z = 5 m;
    // conversely `(53, 62)` sits outside `y <= 60` and hits the solid roof (`z > 59 m`).
    let mut w_slant = Weather::new(7);
    w_slant.set_state_immediate(WeatherState {
        wind_m_s: [6.0, 0.0],
        ..WeatherState::clear()
    });
    rig.frame.set_weather(&w_slant);
    rig.camera = Camera {
        position: [48.0, 56.0, 10.0].into(),
        yaw: 0.0,
        pitch: -0.45,
        vfov: 60f32.to_radians(),
    };
    rig.frame.set_weather_zones(&[drip_zone]);
    rig.frame.restart_as_new();
    rig.step(light);
    let fm_slant = fall_map(&rig.frame).expect("slanted zone fall map");
    let slanted_in = read_fall_texel(&rig.device, &rig.queue, &fm_slant, 61.0, 56.0);
    let slanted_out = read_fall_texel(&rig.device, &rig.queue, &fm_slant, 53.0, 62.0);
    assert!(
        (slanted_in[0] - 5.0).abs() < 0.35,
        "wind-slanted 60 m WeatherZone ceiling trace must reach cavern floor at z=5 m (got {slanted_in:?})"
    );
    assert!(
        slanted_out[0] > 59.0,
        "wind-slanted ray starting outside zone ceiling must not enter cavern (got {slanted_out:?})"
    );
    rig.frame.set_weather(&Weather::default());
    rig.frame.restart_as_new();
}

fn check_cavern_spores_and_arcs(rig: &mut WorldRig, light: &LightSettings, drip_zone: WeatherZone) {
    rig.frame.set_look(LookSettings {
        view: ViewMode::Shaded,
        ..LookSettings::default()
    });
    // (c) Shaded cavern underground LIQUID lake (`x in 28..38, y in 36..44, z = 5 m`) Drip rings.
    let dim_lake_light = LightSettings {
        intensity: 2.0,
        ..*light
    };
    rig.camera = Camera {
        position: [33.0, 38.0, 9.5].into(),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -1.30,
        vfov: 60f32.to_radians(),
    };
    rig.frame.set_weather(&Weather::default());
    rig.frame.set_weather_zones(&[]);
    rig.step(&dim_lake_light);
    let lake_dry = rig.frame.read_rgba8();

    let mut w_drip = Weather::new(7);
    w_drip.set_tick(24);
    rig.frame.set_weather(&w_drip);
    rig.frame.set_weather_zones(&[drip_zone]);
    rig.step(&dim_lake_light);
    let lake_drip = rig.frame.read_rgba8();
    let ring_px = (0..W)
        .flat_map(|y| (0..W).map(move |x| (x, y)))
        .filter(|&(x, y)| pixel_luma(&lake_drip, W, x, y) > pixel_luma(&lake_dry, W, x, y) + 0.04)
        .count();
    assert!(
        ring_px >= 4,
        "shaded cavern Drip zone must draw concentric ripple rings on underground LIQUID lake (got {ring_px} px)"
    );
    rig.frame.set_weather(&Weather::default());

    rig.camera = Camera {
        position: [10.0, 32.0, 28.0].into(),
        yaw: 0.0,
        pitch: 0.05,
        vfov: 70f32.to_radians(),
    };
    rig.frame.set_weather_zones(&[]);
    rig.step(light);
    let shaded_base = rig.frame.read_rgba8();

    rig.frame.set_weather_zones(&[WeatherZone {
        kind: WeatherZoneKind::Spores,
        ..drip_zone
    }]);
    rig.step(light);
    let spore_img = rig.frame.read_rgba8();
    let spore_px = (0..(W * W))
        .filter(|&i| f32::from(spore_img[4 * i + 1]) - f32::from(shaded_base[4 * i + 1]) > 18.0)
        .count();
    assert!(
        spore_px >= 3,
        "Spores zone must render glowing bioluminescent spores inside the cavern (got {spore_px} px)"
    );

    let mut w_arc = Weather::new(7);
    w_arc.set_tick(7);
    rig.frame.set_weather(&w_arc);
    rig.frame.set_weather_zones(&[WeatherZone {
        kind: WeatherZoneKind::Arcs,
        ..drip_zone
    }]);
    rig.step(light);
    let arc_img = rig.frame.read_rgba8();
    let arc_px = (0..(W * W))
        .filter(|&i| f32::from(arc_img[4 * i + 2]) - f32::from(shaded_base[4 * i + 2]) > 40.0)
        .count();
    assert!(
        arc_px >= 4,
        "Arcs zone must render vault 3D lightning arcs inside the cavern (got {arc_px} px)"
    );
}

#[test]
fn five_stage_3d_bolt_cloud_pocket_sheet_and_sealed_60m_cavern_zones() {
    let cam = Camera {
        position: [4.0, 32.0, 12.0].into(),
        yaw: 0.0,
        pitch: 0.05,
        vfov: 60f32.to_radians(),
    };
    let Some(mut rig) = WorldRig::new(
        lightning_stage_world(),
        [W as u32, W as u32],
        [W as u32, W as u32],
        cam,
    ) else {
        return;
    };
    check_five_stage_bolt_and_cloud_pocket(&mut rig);
    check_sealed_60m_cavern_zones(&mut rig);
}
