//! GPU integration tests for Z-up moving `StormFront`, distant 6-tap Beer-Lambert rain curtains
//! and antisolar primary rainbows (`ADR-0134`, `Plan 0182` Phase 1).

use svet_render::exposure::Exposure;
use svet_render::settings::{Lighting, RenderScale, ToneMap, UpscalerChoice, WaterReflection};
use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
use svet_render::test_support::WorldRig;
use svet_render::{
    Camera, CloudQuality, LightSettings, RenderSettings, StormFront, VolumetricQuality, Weather,
    WeatherQuality,
};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialTable, World};

/// 1-chunk world with a low floor (`z < 4`) and a dark rock pillar along `+X`
/// (`x in 44..56, y in 26..38, z < 60`). Looking `-X` sees unobstructed open sky for the
/// approaching rain-curtain check; looking `+X` sees the foreground rock pillar centered in
/// front of the antisolar primary rainbow arc.
fn storm_front_world() -> World {
    let mut table = MaterialTable::new();
    table.push(Material {
        albedo: [0.05, 0.05, 0.05],
        roughness: 1.0,
        ..Material::named("dark_rock")
    });
    let src = FnSource(|[x, y, z]: [i32; 3]| {
        if z < 4 || ((44..56).contains(&x) && (26..38).contains(&y) && z < 60) {
            1
        } else {
            AIR
        }
    });
    World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &src, &table)
}

fn luma_linear(rgba: &[u8], w: usize, x: usize, y: usize) -> f32 {
    let i = (y * w + x) * 4;
    let r = (f32::from(rgba[i]) / 255.0).powf(2.2);
    let g = (f32::from(rgba[i + 1]) / 255.0).powf(2.2);
    let b = (f32::from(rgba[i + 2]) / 255.0).powf(2.2);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn rgb_linear(rgba: &[u8], w: usize, x: usize, y: usize) -> [f32; 3] {
    let i = (y * w + x) * 4;
    [
        (f32::from(rgba[i]) / 255.0).powf(2.2),
        (f32::from(rgba[i + 1]) / 255.0).powf(2.2),
        (f32::from(rgba[i + 2]) / 255.0).powf(2.2),
    ]
}

fn check_approaching_rain_curtain(rig: &mut WorldRig, light: &LightSettings) {
    // Camera at `(3.2, 3.2, 2.0)` m looking upwind along `-X` (`yaw = PI`) slightly above horizon.
    rig.camera = Camera {
        position: [32.0, 32.0, 20.0].into(),
        yaw: std::f32::consts::PI,
        pitch: 0.14,
        vfov: 50f32.to_radians(),
    };
    let sun = Body {
        direction: [0.6, 0.3, 0.74],
        illuminance: [1.0, 0.96, 0.90],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let moon = Body {
        direction: [-0.6, -0.3, -0.74],
        illuminance: [0.0; 3],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    rig.frame.set_sky(Some(Sky::new(sun, moon)));

    // Baseline clear sky (no storm front).
    rig.frame.set_weather(&Weather::default());
    rig.step(light);
    let clear_img = rig.frame.read_rgba8();

    // Front moving along `+X` (`bearing = 0`): upwind `-X` at 800 m is raining at tick 390,
    // while observer at `(3.2, 3.2)` m has `rain == 0` and local precip == 0.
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
    let sample_here = w.storm_sample().expect("storm sample");
    let sample_800m = front.sample(390, 3.2 - 800.0, 3.2);
    assert_eq!(sample_here.rain, 0.0, "local precip must stay 0");
    assert!(
        sample_800m.rain > 0.9,
        "approaching cell 800 m off must be raining (got {})",
        sample_800m.rain
    );
    assert_eq!(w.state().rain, 0.0, "weather state rain must stay 0");
    assert_eq!(w.state().snow, 0.0, "weather state snow must stay 0");

    rig.frame.set_weather(&w);
    rig.frame.restart_as_new();
    rig.step(light);
    let curtain_img = rig.frame.read_rgba8();

    // Compare sky band near horizon looking toward the approaching 800 m rain curtain.
    let mut clear_sum = 0.0f32;
    let mut curt_sum = 0.0f32;
    let mut count = 0usize;
    for y in 20..44 {
        for x in 16..48 {
            clear_sum += luma_linear(&clear_img, 64, x, y);
            curt_sum += luma_linear(&curtain_img, 64, x, y);
            count += 1;
        }
    }
    let clear_mean = clear_sum / count as f32;
    let curt_mean = curt_sum / count as f32;
    assert!(
        curt_mean < clear_mean * 0.85,
        "approaching 800 m rain curtain must dim distant sky >= 15%: clear={clear_mean:.4}, curtain={curt_mean:.4}"
    );
}

fn check_receding_antisolar_rainbow(rig: &mut WorldRig, light: &LightSettings) {
    // Low sun behind the viewer toward `-X` at elevation 10 deg: antisolar point sits along `+X`
    // at -10 deg, placing the top of the 41.5 deg primary bow at +31.5 deg elevation.
    let sun_el = 10f32.to_radians();
    let sun_dir = [-sun_el.cos(), 0.0, sun_el.sin()];
    let sun = Body {
        direction: sun_dir,
        illuminance: [1.0, 1.0, 1.0],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let moon = Body {
        direction: [-sun_dir[0], 0.0, -sun_dir[2]],
        illuminance: [0.0; 3],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let pitch = 31.5f32.to_radians();
    let vfov = 36f32.to_radians();
    rig.camera = Camera {
        position: [12.0, 32.0, 20.0].into(),
        yaw: 0.0,
        pitch,
        vfov,
    };
    rig.frame.set_sky(Some(Sky::new(sun, moon)));

    // Baseline clear sky without rainbow.
    rig.frame.set_weather(&Weather::default());
    rig.frame.restart_as_new();
    rig.step(light);
    let base_img = rig.frame.read_rgba8();

    // Receding phase = 23.0 (tick 1380): local rain == 0, receding drops downwind along +X,
    // rainbow > 0.7.
    let front = StormFront {
        origin_xy_m: [1.2, 3.2],
        bearing_rad: 0.0,
        span_m: 3300.0,
        duration_ticks: 1800,
        seed: 5,
    };
    let mut w = Weather::new(5);
    w.set_front_observer_xy_m([1.2, 3.2]);
    w.set_tick(1380);
    w.set_storm_front(Some(front));
    assert!(w.rainbow() > 0.7, "receding front must activate rainbow");
    assert_eq!(w.state().rain, 0.0, "observer is past the rain core");

    // Isolate the rainbow dispersion against the clear baseline using the front's bow weight.
    let mut w_bow = Weather::new(5);
    w_bow.set_rainbow(w.rainbow());
    rig.frame.set_weather(&w_bow);
    rig.frame.restart_as_new();
    rig.step(light);
    let bow_img = rig.frame.read_rgba8();

    // Scan an unobstructed sky column (`x = 8`, left of the foreground pillar) per row `y`.
    let w_px = 64usize;
    let h_px = 64usize;
    let tan_half = (0.5 * vfov).tan();
    let fwd = glam::Vec3::new(pitch.cos(), 0.0, pitch.sin());
    let right = glam::Vec3::new(0.0, -1.0, 0.0);
    let up = right.cross(fwd).normalize();
    let sun_v = glam::Vec3::from_array(sun_dir).normalize();

    let sky_x = 8usize;
    let mut peak_luma = -1.0f32;
    let mut peak_deg = 0.0f32;
    let mut outer_rb_diff = 0.0f32;
    let mut inner_rb_diff = 0.0f32;
    let mut outer_n = 0usize;
    let mut inner_n = 0usize;

    for y in 2..(h_px - 2) {
        let ndc_x = ((sky_x as f32 + 0.5) / w_px as f32) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((y as f32 + 0.5) / h_px as f32) * 2.0;
        let dir = (fwd + right * (ndc_x * tan_half) + up * (ndc_y * tan_half)).normalize();
        let sun_cos = dir.dot(sun_v);
        if sun_cos >= -0.69 {
            continue;
        }
        let theta_deg = (-sun_cos).clamp(0.0, 1.0).acos().to_degrees();
        let b0 = rgb_linear(&base_img, w_px, sky_x, y);
        let b1 = rgb_linear(&bow_img, w_px, sky_x, y);
        let d = [b1[0] - b0[0], b1[1] - b0[1], b1[2] - b0[2]];
        let dl = 0.2126 * d[0] + 0.7152 * d[1] + 0.0722 * d[2];
        if dl > peak_luma {
            peak_luma = dl;
            peak_deg = theta_deg;
        }
        if (41.9..=42.8).contains(&theta_deg) {
            outer_rb_diff += d[0] - d[2];
            outer_n += 1;
        }
        if (39.6..=40.6).contains(&theta_deg) {
            inner_rb_diff += d[2] - d[0];
            inner_n += 1;
        }
    }

    assert!(
        peak_luma > 0.015,
        "antisolar rainbow must add measurable luminance above clear sky (got peak {peak_luma:.4} at {peak_deg:.2} deg)"
    );
    assert!(
        (peak_deg - 41.5).abs() <= 1.0,
        "rainbow luminance peak must land at 41.5 +- 1.0 deg (got {peak_deg:.2} deg)"
    );
    assert!(outer_n > 0 && inner_n > 0);
    assert!(
        outer_rb_diff / outer_n as f32 > 0.005,
        "outer rainbow band (~42.2 deg) must satisfy R > B (mean R-B = {:.4})",
        outer_rb_diff / outer_n as f32
    );
    assert!(
        inner_rb_diff / inner_n as f32 > 0.005,
        "inner rainbow band (~40.2 deg) must satisfy B > R (mean B-R = {:.4})",
        inner_rb_diff / inner_n as f32
    );

    // Foreground rock pillar occlusion check: center pixel `(32, 32)` hits the dark pillar
    // `~3.2 m` ahead and must stay bit-identical (zero rainbow glow on foreground rock).
    let rock_base = rgb_linear(&base_img, w_px, 32, 32);
    let rock_bow = rgb_linear(&bow_img, w_px, 32, 32);
    for c in 0..3 {
        assert!(
            (rock_bow[c] - rock_base[c]).abs() < 1e-4,
            "foreground rock must occlude rainbow strictly: ch {c} base={} bow={}",
            rock_base[c],
            rock_bow[c]
        );
    }
}

#[test]
fn storm_front_curtain_and_antisolar_rainbow() {
    let cam = Camera {
        position: [32.0, 32.0, 20.0].into(),
        yaw: std::f32::consts::PI,
        pitch: 0.14,
        vfov: 50f32.to_radians(),
    };
    let Some(mut rig) = WorldRig::new(storm_front_world(), [64, 64], [64, 64], cam) else {
        return;
    };
    rig.frame.apply_settings(&RenderSettings {
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        volumetrics: VolumetricQuality::Off,
        aerial: false,
        clouds: CloudQuality::Off,
        weather: WeatherQuality::Medium,
        water_reflection: WaterReflection::Sky,
        lighting: Lighting {
            exposure: Exposure::Manual(3.0),
            tone_map: ToneMap::Identity,
            lamp: false,
            filter: false,
            lamp_bounce: false,
            ..Lighting::default()
        },
        ..RenderSettings::default()
    });
    let light = LightSettings::default();
    check_approaching_rain_curtain(&mut rig, &light);
    check_receding_antisolar_rainbow(&mut rig, &light);
}
