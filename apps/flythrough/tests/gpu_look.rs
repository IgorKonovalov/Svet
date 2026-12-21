//! The surface-look harness on the software adapter (lavapipe): normal error in a carved sphere,
//! silhouette error of a rock ball, the far normal, every mode, and the look's flag bits leaving
//! the goldens alone. `SVET_BLESS=1` rewrites the look goldens.

use flythrough::test_support as support;

use support::look::*;
use support::*;
use svet_render::test_support::FrameSetters;

use svet_render::{
    LightSettings,
    settings::{LookSettings, NormalMode, ViewMode},
};

#[test]
fn face_normals_baseline() {
    let Some((normal_error, silhouette)) = metrics(NormalMode::Face) else {
        return;
    };
    assert!(
        (15.0..=45.0).contains(&normal_error),
        "face normal error {normal_error:.2} degrees"
    );
    assert!(
        (100..=800).contains(&silhouette),
        "face silhouette error {silhouette} pixels"
    );
}

/// The decoded `view = Normals` value at the image centre of the occluder scene, whose
/// centre ray meets the slab's -x face.
fn occluder_center_normal(mode: NormalMode) -> Option<[f32; 3]> {
    let world = occluder_world();
    let mut rig = LookRig::new(&world, None)?;
    let img = rig.render(
        &occluder_camera(),
        &LightSettings::at_eye(),
        look(mode, ViewMode::Normals),
    );
    let i = ((HEIGHT / 2) * WIDTH + WIDTH / 2) as usize * 4;
    let n = decode_normal(&img[i..i + 4]).to_array();
    println!("{}: occluder centre normal {n:?}", mode.name());
    Some(n)
}

#[test]
fn a_wall_facing_minus_x_reads_minus_x_in_face_mode() {
    let Some(n) = occluder_center_normal(NormalMode::Face) else {
        return;
    };
    for (k, want) in [-1.0f32, 0.0, 0.0].into_iter().enumerate() {
        assert!(
            (n[k] - want).abs() <= 1.0 / 255.0 + 1e-6,
            "channel {k}: {} against {want}",
            n[k]
        );
    }
}

/// `primary.png`, `headlamp.png` and `lod.png` render byte for byte with the look at its
/// default: shaded, face normals.
#[test]
fn the_default_look_leaves_the_goldens_byte_for_byte() {
    if std::env::var("SVET_BLESS").as_deref() == Ok("1") {
        return;
    }
    let default = LookSettings {
        normal_mode: NormalMode::Face,
        view: ViewMode::Shaded,
        translucent_layers: 4,
        cutaway: false,
        far_normal: [0.0; 2],
    };
    assert_eq!(default, LookSettings::default());
    let world = carved_world();
    let Some(mut rig) = LookRig::new(&world, None) else {
        return;
    };
    for (name, light) in [
        ("primary.png", LightSettings::at_eye()),
        ("headlamp.png", LightSettings::default()),
    ] {
        let img = rig.render(&scene_camera(), &light, default);
        let golden = read_png(&golden_path(name)).0;
        let differing = img.iter().zip(&golden).filter(|(a, b)| a != b).count();
        assert_eq!(differing, 0, "{name}: {differing} bytes differ");
    }
    let lod = lod_scene();
    let mut rig = LookRig::on(rig.device, rig.queue, &lod, None);
    rig.frame.set_lod(lod_forced_1());
    let img = rig.render(&scene_camera(), &LightSettings::at_eye(), default);
    let golden = read_png(&golden_path("lod.png")).0;
    let differing = img.iter().zip(&golden).filter(|(a, b)| a != b).count();
    assert_eq!(differing, 0, "lod.png: {differing} bytes differ");
}

/// Mode A: the smoothed normal cuts the cavity's normal error and moves no hit.
#[test]
#[ignore = "soak"]
fn smoothed_normals_cut_the_normal_error_and_move_no_hit() {
    let Some((_, face_silhouette)) = metrics(NormalMode::Face) else {
        return;
    };
    let (g27_error, g27_silhouette) = metrics(NormalMode::Gradient27).unwrap();
    assert!(g27_error <= 12.0, "gradient27 {g27_error:.2} degrees");
    assert_eq!(g27_silhouette, face_silhouette);
}

#[test]
fn smoothing_does_not_bend_a_flat_wall() {
    {
        let mode = NormalMode::Gradient27;
        let Some(n) = occluder_center_normal(mode) else {
            return;
        };
        for (k, want) in [-1.0f32, 0.0, 0.0].into_iter().enumerate() {
            assert!(
                (n[k] - want).abs() <= 2.0 / 255.0 + 1e-6,
                "{}: channel {k}: {} against {want}",
                mode.name(),
                n[k]
            );
        }
    }
}

/// The golden scene under the headlamp in `look`.
fn cave_render(look: LookSettings) -> Option<Vec<u8>> {
    let world = carved_world();
    let mut rig = LookRig::new(&world, None)?;
    Some(rig.render(&scene_camera(), &LightSettings::default(), look))
}

#[test]
fn smoothed_normal_goldens() {
    let name = "look_gradient27.png";
    let Some(img) = cave_render(look(NormalMode::Gradient27, ViewMode::Shaded)) else {
        return;
    };
    assert_golden(name, &img);
    let (face, _, _) = read_png(&golden_path("headlamp.png"));
    let f = fraction_differing(&img, &face, 8);
    println!(
        "{name} differs from headlamp.png at {:.2} % of pixels",
        f * 100.0
    );
    assert!(f >= 0.01, "{name}: {:.2} %", f * 100.0);
}

/// A material row is 64 B on the GPU, and the live mirror bytes are the slots' units, the
/// 2112-byte records, the table and those rows, nothing else.
#[test]
fn material_rows_are_64_bytes() {
    let world = carved_world();
    let Some(rig) = LookRig::new(&world, None) else {
        return;
    };
    let gpu = &rig.gpu;
    let rows = world.materials().len() as u64;
    assert_eq!(
        gpu.materials().size(),
        svet_world::MAX_MATERIALS as u64 * 64
    );
    let window = world
        .extent()
        .size()
        .iter()
        .map(|&v| v as u64)
        .product::<u64>();
    assert_eq!(
        gpu.mirror_bytes(),
        gpu.live_units() * 64 + gpu.mirrored_chunks() as u64 * 2112 + window * 4 + rows * 64
    );
}

/// `LookSettings::far_normal [2, 6]` on the pillar, seen along +x at 320 x 180 with 70 degrees of
/// vertical field of view. A view's tangents span `2 tan(35 deg) 320 / 180 = 2.4896` across
/// its 320 pixels, so a voxel at distance `t` spans `128.53 / t` pixels. The camera `d` voxels
/// from the sphere's centre (radius 20) hits it from `d - 20` at the pole to `sqrt(d^2 - 400)`
/// at the silhouette. `d = 25`: `t` at most 15, at least 8.5 pixels a voxel, so the normals
/// view is `face`'s. `d = 90`: `t` at least 70, at most 1.84 pixels a voxel, so it is
/// `gradient27`'s. `d = 57`: `t` from 37 to 53.4, 3.47 to 2.41 pixels a voxel, inside the
/// band, so it differs from both.
#[test]
fn the_far_normal_is_face_up_close_and_gradient27_far() {
    let world = pillar_world_with(flythrough::cave_materials());
    let Some(mut rig) = LookRig::new(&world, None) else {
        return;
    };
    let camera = |d: f32| svet_render::Camera {
        position: [PILLAR_CENTER[0] - d, PILLAR_CENTER[1], PILLAR_CENTER[2]].into(),
        ..pillar_camera()
    };
    let far = LookSettings {
        far_normal: [2.0, 6.0],
        ..look(NormalMode::Face, ViewMode::Normals)
    };
    let face = look(NormalMode::Face, ViewMode::Normals);
    let gradient = look(NormalMode::Gradient27, ViewMode::Normals);
    let mut views = |d: f32| {
        let cam = camera(d);
        let light = LightSettings::at_eye();
        (
            rig.render(&cam, &light, far),
            rig.render(&cam, &light, face),
            rig.render(&cam, &light, gradient),
        )
    };
    let differing =
        |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(p, q)| p != q).count();
    // A miss is black in the normals view; each distance must show the sphere.
    let hits = |a: &[u8]| a.chunks(4).filter(|p| p[..3] != [0, 0, 0]).count();

    let (blend, f, g) = views(25.0);
    assert!(hits(&blend) > 1000, "{} hit pixels", hits(&blend));
    assert!(
        differing(&f, &g) > 1000,
        "face and gradient27 differ up close"
    );
    assert_eq!(differing(&blend, &f), 0, "up close it is face's");

    let (blend, f, g) = views(90.0);
    assert!(hits(&blend) > 100, "{} hit pixels", hits(&blend));
    assert!(
        differing(&f, &g) > 100,
        "face and gradient27 differ far off"
    );
    assert_eq!(differing(&blend, &g), 0, "far off it is gradient27's");

    let (blend, f, g) = views(57.0);
    assert!(hits(&blend) > 100, "{} hit pixels", hits(&blend));
    let (from_face, from_gradient) = (differing(&blend, &f), differing(&blend, &g));
    println!(
        "in the band, of {} hit pixels: {from_face} differ from face, {from_gradient} from gradient27",
        hits(&blend)
    );
    assert!(from_face > hits(&blend) / 2, "{from_face}");
    assert!(from_gradient > hits(&blend) / 4, "{from_gradient}");
}

/// Plan 0153 Phase 3: cycling all five `Profile::ALL` variants (`Floor`, `Portable`,
/// `Performance`, `High`, `Rich`) at one canyon pose produces finite, non-black, non-flickering
/// frames on lavapipe (< 8 s).
#[test]
fn cycling_all_five_profiles_at_canyon_pose_is_finite_and_stable() {
    use svet_render::settings::{MaterialColor, RenderScale};
    use svet_render::sky::Sky;
    use svet_render::{Camera, Frame, GpuWorld, Profile, RenderSettings};
    use svet_world::{AIR, ChunkExtent, FnSource, World};

    let rock = flythrough::cave::ROCK;
    let world = World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 0 || (v[0] >= 16 && (v[1] <= -18 || v[1] >= 18) && v[2] < 48) {
                rock
            } else {
                AIR
            }
        }),
        &cave_table(),
    );
    let Some((device, queue)) = software_device(64 << 20) else {
        return;
    };
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    svet_render::test_support::sync_now(&mut gpu, &world).expect("sync");
    let out = [128u32, 72];
    let mut frame = Frame::with_sizes(&device, &queue, [64, 36], out);
    frame.set_sky(Some(Sky::uniform(1.0)));
    frame.set_material_colors(&[(
        rock,
        MaterialColor {
            seed: 7,
            speckle: 0.08,
            ramp: [[0.18, 0.17, 0.16], [0.36, 0.34, 0.32], [0.50, 0.48, 0.46]],
            ramp_t: [0.4, 0.85],
            ..MaterialColor::default()
        },
    )]);
    let cam = Camera {
        position: [4.5, 0.5, 16.5].into(),
        yaw: 0.0,
        pitch: -0.25,
        vfov: 70f32.to_radians(),
    };
    support::bake_around(&mut gpu, &mut frame, &world, [16, 0, 16], 2, 16);
    let mut means = Vec::new();
    for profile in Profile::ALL {
        let mut s = RenderSettings::profile(profile);
        s.lighting.lamp = false;
        s.lighting.exposure = svet_render::exposure::Exposure::Manual(0.4);
        s.aerial = false;
        let internal = match s.scale {
            RenderScale::One => out,
            RenderScale::OneHalf => [out[0] * 2 / 3, out[1] * 2 / 3],
            RenderScale::Two => [out[0] / 2, out[1] / 2],
        };
        frame.set_sizes(internal, out);
        frame.apply_settings(&s);
        let mut prev = Vec::new();
        let mut last_chg = 0.0f64;
        for f in 0..10 {
            frame.render_once(&gpu, &cam, &LightSettings::default());
            let img = frame.read_rgba8();
            if f >= 8 {
                let n = (out[0] * out[1]) as usize;
                let chg = (0..n)
                    .filter(|&i| {
                        (0..3)
                            .map(|c| img[4 * i + c].abs_diff(prev[4 * i + c]))
                            .max()
                            .unwrap_or(0)
                            > 4
                    })
                    .count();
                last_chg = 100.0 * chg as f64 / n as f64;
            }
            prev = img;
        }
        let non_black = prev
            .chunks_exact(4)
            .filter(|p| p[0] > 0 || p[1] > 0 || p[2] > 0)
            .count();
        let mean = prev
            .chunks_exact(4)
            .map(|p| (f64::from(p[0]) + f64::from(p[1]) + f64::from(p[2])) / (3.0 * 255.0))
            .sum::<f64>()
            / (out[0] * out[1]) as f64;
        println!(
            "profile {}: mean {mean:.4}, non_black {non_black}, rest_chg {last_chg:.2}%",
            profile.name()
        );
        assert!(
            mean.is_finite() && mean > 0.05 && mean < 0.98,
            "{}: {mean}",
            profile.name()
        );
        assert!(
            non_black > (out[0] * out[1]) as usize / 2,
            "{}",
            profile.name()
        );
        assert!(
            last_chg <= 5.0,
            "{}: rest frame change {last_chg:.2}% > 5%",
            profile.name()
        );
        means.push(mean);
    }
    let lo = means.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = means.iter().copied().fold(0.0f64, f64::max);
    assert!(
        hi - lo <= 0.15,
        "profile mean luminance spread too wide: {means:?}"
    );
}

/// Plan 0159 Phase 2: `SMOOTH_NORMAL` on `ALL_LEAF_ROWS` rounds foliage clump normals via
/// `gradient27_normal` even in `NormalMode::Face`, while adjacent rock and bark voxels keep crisp
/// face normals bit-for-bit.
#[test]
fn foliage_style_rounds_leaf_normals_and_keeps_rock_crisp() {
    use flythrough::cave::ROCK;
    use flythrough::outdoor::{BARK, LEAF};
    use svet_render::Camera;
    use svet_world::{AIR, ChunkExtent, FnSource, World};

    let leaf_c = [48i32, 30, 32];
    let rock_c = [48i32, 66, 32];
    let bark_c = [48i32, 48, 32];
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 1]),
        &FnSource(move |v: [i32; 3]| {
            let d2 = |c: [i32; 3]| (0..3).map(|k| (v[k] - c[k]).pow(2)).sum::<i32>();
            if d2(leaf_c) <= 10 * 10 {
                LEAF
            } else if d2(rock_c) <= 10 * 10 {
                ROCK
            } else if (v[0] - bark_c[0]).abs() <= 3
                && (v[1] - bark_c[1]).abs() <= 3
                && (v[2] - bark_c[2]).abs() <= 10
            {
                BARK
            } else {
                AIR
            }
        }),
        &flythrough::outdoor_materials(),
    );
    let Some(mut rig) = LookRig::new(&world, None) else {
        return;
    };
    let cam = Camera {
        position: [12.0, 48.0, 32.0].into(),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 70f32.to_radians(),
    };
    let light = LightSettings::default();
    let albedo = rig.render(&cam, &light, look(NormalMode::Face, ViewMode::Albedo));
    let face_n = rig.render(&cam, &light, look(NormalMode::Face, ViewMode::Normals));
    let grad_n = rig.render(
        &cam,
        &light,
        look(NormalMode::Gradient27, ViewMode::Normals),
    );
    let face_s = rig.render(&cam, &light, look(NormalMode::Face, ViewMode::Shaded));

    let styles = flythrough::outdoor_styles_for(
        flythrough::LeafShadow::Voxel,
        flythrough::LeafNormal::Smooth,
    );
    rig.frame.set_material_styles(&styles);
    let smooth_n = rig.render(&cam, &light, look(NormalMode::Face, ViewMode::Normals));
    let smooth_s = rig.render(&cam, &light, look(NormalMode::Face, ViewMode::Shaded));

    let cos5 = 5f32.to_radians().cos();
    let (mut leaf_px, mut leaf_match_grad, mut leaf_smooth_axial, mut leaf_face_axial) =
        (0usize, 0usize, 0usize, 0usize);
    let (mut leaf_shaded_diff, mut solid_px, mut solid_n_diff, mut solid_s_diff) =
        (0usize, 0usize, 0usize, 0usize);
    for i in 0..(WIDTH * HEIGHT) as usize {
        let p = &albedo[4 * i..4 * i + 4];
        if p[0] == 0 && p[1] == 0 && p[2] == 0 {
            continue;
        }
        let is_leaf_px = p[1] > p[0] && p[1] > p[2];
        let fn_px = &face_n[4 * i..4 * i + 4];
        let gn_px = &grad_n[4 * i..4 * i + 4];
        let sn_px = &smooth_n[4 * i..4 * i + 4];
        let fs_px = &face_s[4 * i..4 * i + 4];
        let ss_px = &smooth_s[4 * i..4 * i + 4];
        if is_leaf_px {
            leaf_px += 1;
            if sn_px == gn_px {
                leaf_match_grad += 1;
            }
            let nf = decode_normal(fn_px).normalize_or_zero();
            let ns = decode_normal(sn_px).normalize_or_zero();
            if nf.x.abs().max(nf.y.abs()).max(nf.z.abs()) >= cos5 {
                leaf_face_axial += 1;
            }
            if ns.x.abs().max(ns.y.abs()).max(ns.z.abs()) >= cos5 {
                leaf_smooth_axial += 1;
            }
            if ss_px != fs_px {
                leaf_shaded_diff += 1;
            }
        } else {
            solid_px += 1;
            if sn_px != fn_px {
                solid_n_diff += 1;
            }
            if ss_px != fs_px {
                solid_s_diff += 1;
            }
        }
    }
    println!(
        "foliage smooth normal: leaf={leaf_px} (grad match {leaf_match_grad}, axial face {leaf_face_axial} -> smooth {leaf_smooth_axial}, shaded diff {leaf_shaded_diff}), rock/bark={solid_px} (normal diff {solid_n_diff}, shaded diff {solid_s_diff})"
    );
    assert!(leaf_px > 400, "leaf hits {leaf_px}");
    assert!(solid_px > 400, "rock/bark hits {solid_px}");
    assert_eq!(leaf_match_grad, leaf_px, "leaf normals match gradient27");
    assert_eq!(leaf_face_axial, leaf_px, "flat leaf normals are axial");
    assert!(
        leaf_smooth_axial * 2 < leaf_px,
        "smooth leaf normals rounded: {leaf_smooth_axial} / {leaf_px}"
    );
    assert!(
        leaf_shaded_diff * 2 > leaf_px,
        "smooth leaf shading changed: {leaf_shaded_diff} / {leaf_px}"
    );
    assert_eq!(solid_n_diff, 0, "rock and bark keep crisp face normals");
    assert_eq!(solid_s_diff, 0, "rock and bark shading unchanged");
}

/// The comparison table's image metrics, one line per mode, in one run:
/// `cargo nextest run -p flythrough --test gpu_look --run-ignored only --no-capture -E
/// 'test(=every_mode)'`.
#[test]
#[ignore = "soak"]
fn every_mode() {
    println!("| mode | cavity normal error (degrees) | pillar silhouette error (px) |");
    println!("|---|---|---|");
    for mode in NormalMode::ALL {
        let Some((error, silhouette)) = metrics(mode) else {
            return;
        };
        println!("| {} | {error:.2} | {silhouette} |", mode.name());
    }
}
