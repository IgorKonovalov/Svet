//! Plan 0037 Phase 5 & Plan 0209 Phase 2 night-sky goldens on the software adapter (lavapipe),
//! 320 x 180, blessed with `SVET_BLESS=1`:
//! - `night_stars.png`: dark-sky J2000 Earth constellations (`StarCatalog::earth()`, Orion &
//!   Taurus/Pleiades) + bold Milky Way arch + Purkinje `NightTint`.
//! - `night_moon_full.png`: full moon (`--moon-phase 0`, `00:00`) with LRO `MoonMap::earth()`
//!   Maria/Tycho albedo contrast, decoupled warm `Night::moon_disc` radiance and `NightTint` disc
//!   mask (ADR-0148).
//! - `night_moon_quarter.png`: waxing western quarter moon (`--moon-phase 90`, `20:30`) with
//!   Lommel-Seeliger terminator, LRO `MoonMap::earth()` albedo + LOLA crater relief, earthshine
//!   and surrounding stars (ADR-0148).
//! - `dusk_comet.png`: nautical dusk sky (`18:45`) with `SkyBody` comet (`TailAxis::AwayFromSun`)
//!   and early stars.
//! - `ruins_lake_night.png`: ruins-material night canyon lake reflecting real constellations and
//!   the Great Rift Milky Way on rippled `LIQUID` water (`liquid.wgsl`, ADR-0029 & ADR-0032).

use flythrough::test_support as support;

use flythrough::daylight::Clock;
use flythrough::night::{SkyBodiesPreset, configure_night_frame};
use support::{HEIGHT, WIDTH, assert_golden, software_device, sync_now};
use svet_render::exposure::Exposure;
use svet_render::glam::Vec3;
use svet_render::settings::{Lighting, WaterReflection};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, LiquidParams, MirrorWindow, wgpu,
};
use svet_world::*;

fn render_empty_night(clock: Clock, bodies: SkyBodiesPreset, camera: &Camera) -> Option<Vec<u8>> {
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|_| AIR),
        &flythrough::outdoor_materials(),
    );
    let (device, queue) = software_device(64 << 20)?;
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig::new(MirrorWindow::Fixed(world.extent())),
    );
    sync_now(&mut gpu, &world).expect("the mirror fits");
    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(16.0),
        ..Lighting::default()
    });
    let mut sky = clock.sky(0.0);
    let mut uploaded = false;
    let mut last_bodies = SkyBodiesPreset::Off;
    let applied = configure_night_frame(
        &clock,
        bodies,
        &mut sky,
        &mut frame,
        &mut uploaded,
        &mut last_bodies,
    );
    assert!(applied, "expected night sky to be active for {clock:?}");
    frame.set_sky(Some(sky));
    frame.render(&gpu, camera, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    Some(svet_render::debug::read_rgba8(
        &device,
        &queue,
        frame.target(),
    ))
}

fn camera_toward(dir: [f32; 3], vfov_deg: f32) -> Camera {
    let d = Vec3::from(dir).normalize();
    Camera {
        position: Vec3::new(32.0, 32.0, 32.0),
        yaw: d.y.atan2(d.x),
        pitch: d.z.clamp(-0.999, 0.999).asin(),
        vfov: vfov_deg.to_radians(),
    }
}

/// Plan 0037 Phase 5: `night_stars.png` — dark-sky `00:00` new moon with `StarCatalog::earth()`
/// (Orion + Taurus/Pleiades) and the procedural Milky Way arch.
#[test]
fn night_stars_golden() {
    let clock = Clock {
        minutes: 0.0,
        moon_phase_deg: 180.0,
        ..Clock::default()
    };
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 32.0),
        yaw: 0.0,
        pitch: 18.0_f32.to_radians(),
        vfov: 70.0_f32.to_radians(),
    };
    let Some(img) = render_empty_night(clock, SkyBodiesPreset::Off, &cam) else {
        return;
    };
    // At 320 x 180 each pixel spans 9x the solid angle of 960 x 540, so the brightest Orion
    // and Taurus beacons exceed 140 while dozens of Milky Way and constellation pixels exceed 90.
    let bright = img
        .chunks_exact(4)
        .filter(|p| p[0] > 90 || p[1] > 90 || p[2] > 90)
        .count();
    let beacons = img
        .chunks_exact(4)
        .filter(|p| p[0] > 140 || p[1] > 140 || p[2] > 140)
        .count();
    assert!(
        bright >= 40 && beacons >= 4,
        "expected visible stars and Milky Way, got bright={bright} beacons={beacons}"
    );
    assert_golden("night_stars.png", &img);
}

/// Plan 0209 Phase 2: `night_moon_full.png` — unclipped full moon (`00:00`, `--moon-phase 0`)
/// showing NASA LRO WAC Maria, Tycho rays, warm buff-silver regolith untouched by Purkinje
/// `NightTint`, and surrounding constellations.
#[test]
fn night_moon_full_golden() {
    let clock = Clock {
        minutes: 0.0,
        moon_phase_deg: 0.0,
        ..Clock::default()
    };
    let sky = clock.sky(0.0);
    let cam = camera_toward(sky.moon.direction, 16.0);
    let Some(img) = render_empty_night(clock, SkyBodiesPreset::Off, &cam) else {
        return;
    };
    let (fwd, right, up) = cam.basis();
    let hv = (cam.vfov * 0.5).tan();
    let aspect = WIDTH as f32 / HEIGHT as f32;
    let moon_dir = Vec3::from(sky.moon.direction).normalize();
    let sin_r = sky.moon.angular_radius.sin();
    let mut lumas = Vec::new();
    let mut clipped = 0usize;
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let nx = ((x as f32 + 0.5) / WIDTH as f32) * 2.0 - 1.0;
            let ny = ((y as f32 + 0.5) / HEIGHT as f32) * 2.0 - 1.0;
            let d = (fwd + right * (nx * hv * aspect) - up * (ny * hv)).normalize();
            let perp = d - moon_dir * d.dot(moon_dir);
            let dx = perp.dot(right) / sin_r;
            let dy = perp.dot(up) / sin_r;
            if dx * dx + dy * dy <= 0.85 * 0.85 {
                let p = &img[((y * WIDTH + x) as usize) * 4..];
                let y_srgb =
                    0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]);
                lumas.push(y_srgb);
                if p[0] > 248 || p[1] > 248 || p[2] > 248 {
                    clipped += 1;
                }
            }
        }
    }
    assert!(
        lumas.len() >= 400,
        "expected >= 400 lit interior full-moon pixels, got {}",
        lumas.len()
    );
    let clip_frac = clipped as f64 / lumas.len() as f64;
    let mean = lumas.iter().sum::<f64>() / lumas.len() as f64;
    let var = lumas.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / lumas.len() as f64;
    let std_dev = var.sqrt();
    println!(
        "night_moon_full_golden: interior={} px, clipped>248={:.2}%, mean={mean:.1}, std_dev={std_dev:.2}",
        lumas.len(),
        clip_frac * 100.0
    );
    assert!(
        clip_frac < 0.15,
        "full-moon clipped fraction {:.2}% >= 15%",
        clip_frac * 100.0
    );
    assert!(
        std_dev >= 18.0,
        "full-moon interior sRGB luma std_dev {std_dev:.2} < 18.0"
    );
    assert_golden("night_moon_full.png", &img);
}

/// Plan 0037 Phase 5 / Plan 0209 Phase 2: `night_moon_quarter.png` — waxing western quarter moon
/// (`20:30`, `--moon-phase 90`) showing Lommel-Seeliger terminator, LRO Maria, LOLA crater relief,
/// earthshine and stars.
#[test]
fn night_moon_quarter_golden() {
    let clock = Clock {
        minutes: 20.5 * 60.0,
        moon_phase_deg: 90.0,
        ..Clock::default()
    };
    let sky = clock.sky(0.0);
    let cam = camera_toward(sky.moon.direction, 18.0);
    let Some(img) = render_empty_night(clock, SkyBodiesPreset::Off, &cam) else {
        return;
    };
    let lit = img
        .chunks_exact(4)
        .filter(|p| p[0] > 140 && p[1] > 130 && p[2] > 110)
        .count();
    assert!(lit >= 80, "expected lit quarter moon disc, got {lit} px");
    assert_golden("night_moon_quarter.png", &img);
}

/// Plan 0037 Phase 5: `dusk_comet.png` — nautical dusk (`18:45`, `sun_dir.z < 0`) with the
/// testbed comet (`TailAxis::AwayFromSun`) and twilight stars.
#[test]
fn dusk_comet_golden() {
    let clock = Clock {
        minutes: 18.75 * 60.0,
        moon_phase_deg: 180.0,
        ..Clock::default()
    };
    let cam = camera_toward([-0.42, 0.76, 0.49], 55.0);
    let Some(img) = render_empty_night(clock, SkyBodiesPreset::Comet, &cam) else {
        return;
    };
    let tail_glow = img
        .chunks_exact(4)
        .filter(|p| p[2] > 150 && p[2] > p[0])
        .count();
    assert!(
        tail_glow >= 20,
        "expected glowing blue comet tail at dusk, got {tail_glow} px"
    );
    assert_golden("dusk_comet.png", &img);
}

/// Plan 0037 Phase 5: `ruins_lake_night.png` — compact ruins-palette canyon lake (`ruins::materials`)
/// at `00:00` dark sky reflecting real J2000 stars and the Great Rift Milky Way on rippled
/// `LIQUID` water (`liquid.wgsl`, kept `<= 10 s` on lavapipe).
#[test]
fn ruins_lake_night_golden() {
    let table = ruins::materials();
    let rows = ruins::Rows::from_table(&table).expect("ruins materials present");
    let stone = rows.stone;
    let sand = rows.sand;
    let water = rows.water;

    // 3 x 3 x 1 chunks (192 x 192 x 64 voxels): central lake bowl (`z < 18`) framed by left
    // and right canyon rim banks opening to a western (`-x`) sky V + ruin pillars on the bank.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [3, 3, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 4 {
                return stone;
            }
            let dy = (y - 96).abs();
            let bank_h = if dy > 32 {
                18 + ((dy - 32) * 3 / 4).min(38)
            } else {
                0
            };
            let far_lip = if x < 18 { 20 + (dy / 3).min(24) } else { 0 };
            let shore = if x > 148 { 20 } else { 0 };
            let ground = bank_h.max(far_lip).max(shore);
            // Two ruin columns standing on the left (south) bank.
            let pillar = ((x - 86).abs() <= 3 && (y - 58).abs() <= 3 && z < 44)
                || ((x - 104).abs() <= 3 && (y - 54).abs() <= 3 && z < 38);
            if pillar {
                return stone;
            }
            if z < ground {
                return if z >= ground - 2 && dy <= 44 {
                    sand
                } else {
                    stone
                };
            }
            if z < 18 { water } else { AIR }
        }),
        &table,
    );

    let (device, queue) = match software_device(128 << 20) {
        Some(pair) => pair,
        None => return,
    };
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig::new(MirrorWindow::Fixed(world.extent())),
    );
    sync_now(&mut gpu, &world).expect("the mirror fits");

    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    let mut settings = frame.settings();
    settings.water_foam = 0.0;
    frame.apply_settings(&settings);
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(16.0),
        ..Lighting::default()
    });
    frame.set_water_reflection(WaterReflection::Sky);
    frame.set_liquid(&LiquidParams::wind_waves(0.0, [0.866, 0.5], 3.5));

    let clock = Clock {
        minutes: 0.0,
        moon_phase_deg: 180.0,
        ..Clock::default()
    };
    let mut sky = clock.sky(0.0);
    let mut uploaded = false;
    let mut last_bodies = SkyBodiesPreset::Off;
    configure_night_frame(
        &clock,
        SkyBodiesPreset::Off,
        &mut sky,
        &mut frame,
        &mut uploaded,
        &mut last_bodies,
    );
    frame.set_sky(Some(sky));

    // Camera on the east shore looking west (`-x`) across the lake and through the canyon V.
    let cam = flythrough::camera_looking_at([168.5, 96.5, 32.5], [40.5, 96.5, 19.5]);
    frame.render(&gpu, &cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    // Confirm both sky gap (upper band) and rippled water reflection (lower-middle band) carry
    // non-zero night sky radiance.
    let w = WIDTH as usize;
    let h = HEIGHT as usize;
    let px = &img;
    let sky_lit = (0..h / 3)
        .flat_map(|y| (w / 4..3 * w / 4).map(move |x| px[(y * w + x) * 4 + 2]))
        .filter(|&b| b > 60)
        .count();
    let water_lit = (h / 2..5 * h / 6)
        .flat_map(|y| (w / 4..3 * w / 4).map(move |x| px[(y * w + x) * 4 + 2]))
        .filter(|&b| b > 25)
        .count();
    assert!(
        sky_lit >= 50 && water_lit >= 20,
        "expected night sky ({sky_lit}) and lake water reflection ({water_lit})"
    );
    assert_golden("ruins_lake_night.png", &img);
}
