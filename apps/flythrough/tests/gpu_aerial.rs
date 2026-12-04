//! The aerial perspective over the outdoor hills (ADR-0030): the volume against the per-pixel
//! brute-force march, and (a reading) the far fit where the view's end meets the sky.
//! Lavapipe, 320 x 180, the far field off (the near walk alone).

mod support;

use support::media::{Outdoor, media};
use support::{HEIGHT, WIDTH, fraction_differing};
use svet_render::test_support::FrameOnce;
use svet_render::{Frame, LightSettings};

/// A noon exposure that keeps the sunlit ground and the sky under the tone map's shoulder.
const EX: f32 = 5e-5;

fn rendered(rig: &Outdoor, f: &Frame) -> Vec<u8> {
    f.render(&rig.gpu, &rig.camera, &LightSettings::default());
    svet_render::debug::read_rgba8(&rig.device, &rig.queue, f.target())
}

/// `aerial_at`'s transmittance (sky.wgsl) of the volume `vol` (an atlas `w` texels wide of
/// 32 x 32 froxels a slice) at `uv` and `t_m` metres, over `slices` slices of 32 km.
fn volume_t(vol: &[[f32; 4]], w: usize, slices: usize, uv: [f32; 2], t_m: f32) -> f32 {
    let tap = |k: usize| {
        let p = uv.map(|u| u * 32.0 - 0.5);
        let f = p.map(|v| v - v.floor());
        let mut out = 0.0;
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let q = [p[0].floor() as i32 + dx, p[1].floor() as i32 + dy]
                .map(|v| v.clamp(0, 31) as usize);
            let wx = if dx == 1 { f[0] } else { 1.0 - f[0] };
            let wy = if dy == 1 { f[1] } else { 1.0 - f[1] };
            out += wx * wy * vol[q[1] * w + 32 * k + q[0]][3];
        }
        out
    };
    let s = (t_m / 32_000.0).max(0.0).sqrt() * slices as f32;
    if s >= slices as f32 {
        return tap(slices - 1);
    }
    let k = s.floor() as usize;
    let lo = if k > 0 { tap(k - 1) } else { 1.0 };
    lo + (tap(k) - lo) * (s - k as f32)
}

/// Soak (about 30 s on lavapipe alone): on the outdoor hills, whose hits reach about 15 m,
/// the haze moves no pixel by 2/255, so the gate keeps svet-render's comparison over
/// kilometres in float. On the outdoor hills at noon with the far field off, the image the volume's aerial
/// perspective gives agrees with the brute-force image (each pixel's term integrated along its
/// own ray to its hit with the volume's step) within the harness floor, at most 0.1 % of the
/// pixels off by more than 2/255 in a channel; and along the centre row the volume's
/// transmittance at each hit does not rise with the hit's distance (within the rgba16float
/// step near 1, 2^-11).
#[test]
#[ignore = "soak"]
fn the_volume_agrees_with_the_brute_force_march() {
    let Some(rig) = Outdoor::new(2) else {
        return;
    };
    let lut = rig.frame(media(true, false), EX);
    let a = rendered(&rig, &lut);
    let mut brute = rig.frame(media(true, false), EX);
    svet_render::debug::set_aerial_brute_force(&mut brute, true);
    let b = rendered(&rig, &brute);
    let off = rendered(&rig, &rig.frame(media(false, false), EX));
    let frac = fraction_differing(&a, &b, 2);
    println!(
        "the volume against the brute force: {:.4} % of pixels off by more than 2/255; the aerial \
         perspective against none: {:.4} %",
        frac * 100.0,
        fraction_differing(&a, &off, 2) * 100.0
    );
    assert!(frac <= 0.001, "{frac}");
    let vol = svet_render::debug::aerial_volume(&lut).expect("a sky is set");
    let w = vol.width() as usize;
    let texels = svet_render::debug::read_float(&rig.device, &rig.queue, vol);
    let hits = svet_render::debug::read_float(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_positions(&lut),
    );
    let y = HEIGHT as usize / 2;
    let mut row: Vec<(f32, f32)> = (0..WIDTH as usize)
        .filter_map(|x| {
            let t = hits[y * WIDTH as usize + x][3];
            (t < 1e30).then(|| {
                let uv = [
                    (x as f32 + 0.5) / WIDTH as f32,
                    (y as f32 + 0.5) / HEIGHT as f32,
                ];
                let t_m = t * rig.gpu.voxel_size();
                (t_m, volume_t(&texels, w, w / 32, uv, t_m))
            })
        })
        .collect();
    row.sort_by(|p, q| p.0.total_cmp(&q.0));
    println!(
        "centre row: {} hits from {:.1} to {:.1} m, transmittance {:.5} to {:.5}",
        row.len(),
        row.first().map_or(0.0, |r| r.0),
        row.last().map_or(0.0, |r| r.0),
        row.first().map_or(1.0, |r| r.1),
        row.last().map_or(1.0, |r| r.1)
    );
    assert!(!row.is_empty(), "the centre row hits the hills");
    for p in row.windows(2) {
        assert!(p[1].1 <= p[0].1 + 2f32.powi(-11), "{p:?}");
    }
}

mod reading {
    use super::*;

    /// Plan 0035 brief 5a bar 8, a reading until the owner's picks: at noon, for each row
    /// where a hit lies within 1 % of the primary walk's reach along its ray (where it leaves
    /// the window's footprint), the largest difference over rgb between that hit pixel and the
    /// nearest miss pixel on its row, with the far fit on and off, over four headings.
    #[test]
    #[ignore = "reading: the far limit's edge, far fit on and off"]
    fn the_far_limit_leaves_no_edge() {
        let Some(mut rig) = Outdoor::new(2) else {
            return;
        };
        let window = rig.gpu.window();
        let lo = [window.min.0[0], window.min.0[1]].map(|c| (c * 64) as f32);
        let hi = [window.max.0[0], window.max.0[1]].map(|c| (c * 64) as f32);
        let base = rig.camera;
        for turn in 0..4 {
            rig.camera = svet_render::Camera {
                yaw: base.yaw + turn as f32 * std::f32::consts::FRAC_PI_2,
                pitch: -2f32.to_radians(),
                ..base
            };
            let o = rig.camera.position.to_array();
            let mut worst = [0u8; 2];
            let mut edges = 0;
            for (i, far_fit) in [true, false].into_iter().enumerate() {
                let f = rig.frame(media(true, far_fit), EX);
                let img = rendered(&rig, &f);
                let hits = svet_render::debug::read_float(
                    &rig.device,
                    &rig.queue,
                    svet_render::debug::hit_positions(&f),
                );
                let wd = WIDTH as usize;
                for y in 0..HEIGHT as usize {
                    for x in 0..wd {
                        let h = hits[y * wd + x];
                        if h[3] >= 1e30 {
                            continue;
                        }
                        let d = [0, 1].map(|k| (h[k] - o[k]) / h[3]);
                        let reach = [0, 1]
                            .map(|k| {
                                if d[k].abs() < 1e-9 {
                                    f32::MAX
                                } else {
                                    ((lo[k] - o[k]) / d[k]).max((hi[k] - o[k]) / d[k])
                                }
                            })
                            .into_iter()
                            .fold(f32::MAX, f32::min);
                        if (h[3] - reach).abs() > 0.01 * reach {
                            continue;
                        }
                        let miss = (0..wd)
                            .filter(|&m| hits[y * wd + m][3] >= 1e30)
                            .min_by_key(|&m| m.abs_diff(x));
                        let Some(m) = miss else { continue };
                        let (p, q) = ((y * wd + x) * 4, (y * wd + m) * 4);
                        let diff = (0..3)
                            .map(|k| img[p + k].abs_diff(img[q + k]))
                            .max()
                            .unwrap_or(0);
                        worst[i] = worst[i].max(diff);
                        edges += usize::from(i == 0);
                    }
                }
            }
            println!(
                "reading: heading {} deg: {edges} hit pixels at the reach; largest step to the \
                 nearest miss on the row {}/255 with the far fit on, {}/255 off",
                turn * 90,
                worst[0],
                worst[1]
            );
        }
    }
}
