//! The aerial perspective over the outdoor hills (ADR-0030): the volume against the per-pixel
//! brute-force march. Lavapipe, 320 x 180, the far field off (the near walk alone).

use flythrough::test_support as support;

use support::media::Outdoor;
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
    let lut = rig.frame(true, EX);
    let a = rendered(&rig, &lut);
    let mut brute = rig.frame(true, EX);
    svet_render::debug::set_aerial_brute_force(&mut brute, true);
    let b = rendered(&rig, &brute);
    let off = rendered(&rig, &rig.frame(false, EX));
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
