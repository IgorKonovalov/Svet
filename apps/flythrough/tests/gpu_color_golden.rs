//! Golden images of the voxels' colour (ADR-0090) on the software adapter (lavapipe): the
//! showcase's hall with the fly-through's colour rows, at the floor and the rich profile.
//! `SVET_BLESS=1` rewrites them.

mod support;

use flythrough::cli::RunMode;
use support::showcase::*;
use support::*;
use svet_render::Profile;

/// The hall in `p` with the fly-through's showcase colour rows (`flythrough::color_preset`:
/// the speckle at 0.1 on every row, the drift's brightness at 0.5 with its hue turn, the AO
/// ramp's dark, mid and bright colours from each row's albedo).
fn color_hall(p: Profile) -> Option<Vec<u8>> {
    let table = flythrough::showcase_materials();
    let rows = flythrough::color_preset(RunMode::Showcase, &table);
    assert!(!rows.is_empty(), "the showcase has colour rows");
    showcase_hall(&table, SHOWCASE_FRAMES, Some(p), &rows).map(|(img, _)| img)
}

/// `color_floor_hall.png`: the hall at the floor profile with its colour rows (the speckle
/// and the drift), held to the goldens' floor (0.1 % of pixels over 2/255), and differing from
/// the same view with no colour rows in more than that share, so the layers reached the frame.
#[test]
#[ignore = "soak"]
fn color_floor_hall_golden() {
    let Some(img) = color_hall(Profile::Floor) else {
        return;
    };
    assert_golden("color_floor_hall.png", &img);
    let table = flythrough::showcase_materials();
    let (plain, _) = showcase_hall(&table, SHOWCASE_FRAMES, Some(Profile::Floor), &[])
        .expect("the adapter rendered once");
    let f = fraction_differing(&img, &plain, 2);
    println!(
        "color_floor_hall.png: {:.4} % of pixels differ from the hall with no colour rows by more than 2/255",
        f * 100.0
    );
    assert!(f > 0.001, "{:.4} % differ from no colour", f * 100.0);
}

/// `color_rich_hall.png`: the hall at the rich profile with its colour rows, held to the
/// goldens' floor, and differing from the floor profile's image in more than 0.1 % of pixels
/// by more than 2/255: Rich differs from Floor by the AO ramp alone
/// (`RenderSettings::RICH_FIELDS`), so the ramp is visible.
#[test]
#[ignore = "soak"]
fn color_rich_hall_golden() {
    let Some(img) = color_hall(Profile::Rich) else {
        return;
    };
    assert_golden("color_rich_hall.png", &img);
    let floor = color_hall(Profile::Floor).expect("the adapter rendered once");
    let f = fraction_differing(&img, &floor, 2);
    println!(
        "color_rich_hall.png: {:.4} % of pixels differ from the floor's by more than 2/255",
        f * 100.0
    );
    assert!(f > 0.001, "{:.4} % differ from the floor", f * 100.0);
}

/// The frame's size in `a_voxel_under_a_pixel_takes_the_speckles_mean`: the goldens'.
const FADE_SIZE: [u32; 2] = [320, 180];

/// The output pixels a voxel spans across the view's width at distance `t` voxels under a
/// `vfov` camera on `FADE_SIZE` (composite.wgsl's `voxel_output_px` with no upscaler).
fn voxel_px(vfov: f32, t: f32) -> f32 {
    let [w, h] = FADE_SIZE.map(|v| v as f32);
    w / (2.0 * (vfov * 0.5).tan() * (w / h) * t)
}

/// Plan 0033 Phase 11 bar 3: on a flat rock floor (its top at z = 4, 512 x 256 voxels) with
/// the speckle alone on at `a = 0.2`, in the albedo view at 320 x 180 with no jitter, every
/// floor pixel whose voxel spans at most 0.9 output pixels reads the rock's albedo within
/// 1/255 (the speckle's factor faded to exactly 1), and every row whose voxels all span at
/// least 3.1 pixels is bit-equal to the same frame under `LightHooks::speckle_full`. The
/// margins keep each pixel's class off the band's ends at its pixel centre. The hook's frame
/// differs from the faded one by more than 1/255 at some pixel under 0.9, so the speckle is
/// on there.
#[test]
fn a_voxel_under_a_pixel_takes_the_speckles_mean() {
    use flythrough::cave::ROCK;
    use support::bake::rig_on;
    use svet_render::settings::{ColorLayers, LightHooks, MaterialColor, ViewMode};
    use svet_render::test_support::FrameSetters;
    use svet_render::{Camera, glam::Vec3};
    use svet_world::{AIR, ChunkExtent, FnSource, World};

    const TOP: f32 = 4.0;
    let table = flythrough::cave_materials();
    let floor = FnSource(|v: [i32; 3]| if (v[2] as f32) < TOP { ROCK } else { AIR });
    let world = World::generate(ChunkExtent::new([0, 0, 0], [8, 4, 1]), &floor, &table);
    let (writer, _) = world.into_writer();
    let Some(mut rig) = rig_on(writer, FADE_SIZE, None) else {
        return;
    };
    let albedo = table.get(ROCK).expect("the rock row").albedo;
    rig.frame.set_material_colors(&[(
        ROCK,
        MaterialColor {
            seed: 0x5EED,
            speckle: 0.2,
            ..MaterialColor::default()
        },
    )]);
    rig.frame.set_color(ColorLayers {
        speckle: true,
        ..ColorLayers::default()
    });
    let mut look = rig.frame.look();
    look.view = ViewMode::Albedo;
    rig.frame.set_look(look);
    let camera = Camera {
        position: [4.0, 128.0, TOP + 8.0].into(),
        yaw: 0.0,
        pitch: -0.15,
        vfov: 1.2,
    };
    let mut shot = |full: bool| {
        rig.frame.light_mut().set_light_hooks(LightHooks {
            speckle_full: full,
            ..LightHooks::default()
        });
        rig.frame.set_frame_index(0);
        rig.step(&camera);
        rig.display()
    };
    let faded = shot(false);
    let full = shot(true);

    let [w, h] = FADE_SIZE;
    let (f, r, u) = camera.basis();
    let t = (camera.vfov * 0.5).tan();
    let a = w as f32 / h as f32;
    // The floor's distance at pixel (x, y)'s centre in voxels; None off the floor.
    let floor_t = |x: u32, y: u32| {
        let sx = ((x as f32 + 0.5) / w as f32 * 2.0 - 1.0) * t * a;
        let sy = (1.0 - (y as f32 + 0.5) / h as f32 * 2.0) * t;
        let d = (f + r * sx + u * sy).normalize();
        if d.z >= 0.0 {
            return None;
        }
        let s = (camera.position.z - TOP) / -d.z;
        let p: Vec3 = camera.position + d * s;
        (p.x > 2.0 && p.x < 510.0 && p.y > 2.0 && p.y < 254.0).then_some(s)
    };
    let want = albedo.map(|c| (c * 255.0).round() as u8);
    let (mut under, mut speckled, mut over_rows) = (0, 0, 0);
    for y in 0..h {
        let ts: Vec<Option<f32>> = (0..w).map(|x| floor_t(x, y)).collect();
        if ts
            .iter()
            .all(|s| s.is_some_and(|s| voxel_px(camera.vfov, s) >= 3.1))
        {
            over_rows += 1;
            let row = (y * w * 4) as usize..((y + 1) * w * 4) as usize;
            assert_eq!(
                faded[row.clone()],
                full[row],
                "row {y}: a voxel over 3 pixels"
            );
        }
        for (x, s) in ts.iter().enumerate() {
            let Some(s) = *s else { continue };
            if voxel_px(camera.vfov, s) > 0.9 {
                continue;
            }
            let i = 4 * (y * w + x as u32) as usize;
            let got = [faded[i], faded[i + 1], faded[i + 2]];
            let ok = (0..3).all(|k| got[k].abs_diff(want[k]) <= 1);
            assert!(ok, "pixel ({x}, {y}): {got:?} against the albedo {want:?}");
            under += 1;
            speckled += usize::from((0..3).any(|k| full[i + k].abs_diff(want[k]) > 1));
        }
    }
    println!(
        "{under} pixels under 0.9 voxel px ({speckled} speckled under the hook), {over_rows} rows over 3.1"
    );
    assert!(under >= 1000, "{under} pixels under 0.9");
    assert!(over_rows >= 10, "{over_rows} rows over 3.1");
    assert!(
        speckled * 4 >= under,
        "{speckled} of {under} speckled under the hook"
    );
}
