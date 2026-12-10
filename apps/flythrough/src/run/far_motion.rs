//! The motion reading, `--far-read motion,FROM` (feature `far-read`; Plan 0033): from run frame
//! FROM to the last, each frame's display against the frame before it reprojected through the two
//! cameras, so a slow move separates what shimmers from what the motion moves; under `--glide` the
//! reading also turns the camera [`TURN`] a frame (the headless frame's wall time drives `--pan`).
//! Per display pixel: its hit (the internal pixel under it) projected into the previous frame's
//! view, the previous display read at the pixel the point lands in. Where the previous frame's hit
//! at that pixel lies more than [`DISOCCLUDED`] footprints from the point, or is sky or an entity,
//! the pixel is disoccluded and not compared. The compared pixels count per distance class of the
//! hit's `t` (near, band, far: before, within and past [`BAND`] voxels of level 1's switch `s`):
//! the share whose luma (Rec. 709 weights on the display's 8-bit values) changes by more than
//! [`STEP`] of 255, the mean absolute change and the mean signed change, and the out-of-range
//! share: the pixels whose luma lies more than [`STEP`] outside the range of the previous
//! display's 3 x 3 about the pixel the point lands in (what the neighbourhood does not explain;
//! Plan 0136). The same share counts
//! per footprint ([`FOOT`]: the internal pixels the hit's cell spans, `2^level f / t`), over every
//! class and over the band and far together. At the first frame compared the reading writes the
//! display and the footprint per pixel ([`foot_rgb`]), and at the last the share of pairs over
//! [`STEP`] per pixel, under `target/far-read/`.

use super::far_read::region;
use svet_app::Gpu;

/// The camera's turn a frame from the reading's first frame on under `--glide`, radians: 0.15
/// degrees, left.
pub(super) const TURN: f32 = 0.15 * std::f32::consts::PI / 180.0;

/// Half the band about level 1's switch, voxels.
const BAND: f32 = 64.0;

/// The luma change that counts, of 255.
const STEP: f32 = 4.0;

/// How far the previous frame's hit may lie from the reprojected point, in footprints of an
/// internal pixel at the point's distance (at least one voxel).
const DISOCCLUDED: f32 = 2.0;

/// The distance classes, as the line names them.
const CLASSES: [&str; 3] = ["near", "band", "far"];

/// The footprint bins' upper bounds, internal pixels a cell (the last bin open).
const FOOT: [f32; 5] = [0.5, 1.0, 2.0, 4.0, 8.0];

/// Where the reading's pictures go.
const FILES: &str = "target/far-read";

/// The footprint bin of a cell spanning `px` internal pixels.
fn foot_bin(px: f32) -> usize {
    FOOT.iter().filter(|&&b| px >= b).count()
}

/// The footprint picture's pixel: hue by the hit's level (0 grey, 1 green, 2 blue, 3 magenta),
/// brightness by its footprint bin (a quarter under half a pixel to full at 8 and over); black
/// for the sky and entities.
fn foot_rgb(level: u8, px: f32) -> [u8; 3] {
    let hue: [f32; 3] = match level {
        0 => [0.85, 0.85, 0.85],
        1 => [0.3, 0.9, 0.3],
        2 => [0.35, 0.5, 1.0],
        3 => [0.95, 0.3, 0.95],
        _ => return [0; 3],
    };
    let k = [0.22, 0.36, 0.52, 0.68, 0.84, 1.0][foot_bin(px)];
    hue.map(|c| (255.0 * c * k) as u8)
}

/// One drawn frame's camera, display and hits.
struct Shot {
    camera: svet_render::Camera,
    display: Vec<u8>,
    pos: Vec<[f32; 4]>,
    records: Vec<[u16; 4]>,
    /// The lighting pixels' key slots and the sun term's tiles, under the arm's `cls`.
    light: Option<super::far_classes::LightShot>,
}

/// The motion reading's running sums.
#[derive(Default)]
pub(crate) struct Motion {
    /// The run's camera at the step before: the one the next frame draws with.
    camera: Option<svet_render::Camera>,
    prev: Option<Shot>,
    /// Per class: pixels compared, those changing by more than [`STEP`], the summed absolute
    /// change and the summed signed change, of 255, and those out of range.
    sums: [[f64; 5]; 3],
    /// Hit pixels disoccluded, and those landing off the previous view.
    lost: [u64; 2],
    /// Hit pixels seen.
    hits: u64,
    frames: u32,
    /// Per footprint bin, over every class and over the band and far: pixels compared and
    /// those changing by more than [`STEP`].
    foot: [[[u64; 2]; 6]; 2],
    /// Per display pixel: the pairs it changed by more than [`STEP`] in.
    heat: Vec<u16>,
    /// The display's size.
    size: [u32; 2],
    /// The classes of the far pixels' changes, under the arm's `cls`.
    classes: Option<super::far_classes::Classes>,
    /// The dot count, under the arm's `dots`.
    dots: super::far_dots::Dots,
    /// The near pixels' variance by term, under the arm's `terms`.
    terms: Option<Terms>,
}

/// A display pixel's luma, of 255.
fn luma(p: &[u8]) -> f32 {
    0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
}

/// The display pixel of `size` that world point `p` lands in under `camera` (the symmetric
/// view of `View::of_camera`); `None` behind the eye or off the view.
fn project(camera: &svet_render::Camera, p: [f32; 3], [w, h]: [u32; 2]) -> Option<usize> {
    let (fwd, right, up) = camera.basis();
    let d = svet_render::glam::Vec3::from(p) - camera.position;
    let z = d.dot(fwd);
    if z <= 1.0e-3 {
        return None;
    }
    let t = (camera.vfov * 0.5).tan();
    let aspect = w as f32 / h as f32;
    let u = (d.dot(right) / (z * t * aspect) + 1.0) * 0.5;
    let v = (1.0 - d.dot(up) / (z * t)) * 0.5;
    let (x, y) = ((u * w as f32).floor(), (v * h as f32).floor());
    if x < 0.0 || y < 0.0 || x >= w as f32 || y >= h as f32 {
        return None;
    }
    Some(y as usize * w as usize + x as usize)
}

/// The internal pixel under display pixel `i`.
fn internal_of(i: usize, output: [u32; 2], internal: [u32; 2]) -> usize {
    let (x, y) = (i as u32 % output[0], i as u32 / output[0]);
    let ix = ((x as f32 + 0.5) * internal[0] as f32 / output[0] as f32) as u32;
    let iy = ((y as f32 + 0.5) * internal[1] as f32 / output[1] as f32) as u32;
    (iy * internal[0] + ix) as usize
}

impl Motion {
    /// After drawn frame `f` (its hit `records` read), the run's camera now `camera`, level 1's
    /// switch `s`, the sun term's pass having written `tiles` this frame: compares it with the
    /// frame before (and classes its far changes under `arm`'s `cls`), and prints the lines when
    /// `last`. The first frame read sets the camera only.
    #[allow(
        clippy::too_many_arguments,
        reason = "one frame's buffers, camera and place"
    )]
    pub(super) fn step(
        &mut self,
        f: &svet_render::Frame,
        gpu: &Gpu,
        records: &[[u16; 4]],
        camera: svet_render::Camera,
        s: f32,
        (arm, tiles): (super::far_read::MotionArm, u32),
        [from, frame_no]: [u32; 2],
        last: bool,
    ) {
        // With no far field (`s` 0, a cave) every hit is near.
        let s = if s > 0.0 { s } else { f32::MAX };
        // The frame was drawn with the camera the step before this one saw: by this step the
        // run's camera has moved on to the next frame's.
        let Some(drawn) = self.camera.replace(camera) else {
            return;
        };
        let (output, internal) = (f.output_size(), f.internal_size());
        let display = f.read_rgba8();
        let pos = svet_render::debug::read_rgba32f(
            &gpu.device,
            &gpu.queue,
            svet_render::debug::hit_positions(f),
        );
        let light = arm.classify.then(|| {
            let tex = svet_render::debug::visibility_pair(f);
            super::far_classes::LightShot {
                pair: svet_render::debug::read_rgba16f(&gpu.device, &gpu.queue, tex),
                size: [tex.width(), tex.height()],
                tiles,
                eye: drawn.position.to_array(),
            }
        });
        if arm.classify && self.classes.is_none() {
            let pixels = (output[0] * output[1]) as usize;
            self.classes = Some(super::far_classes::Classes::new(
                arm.mask_read,
                arm.mask_write,
                pixels,
            ));
        }
        if let Some(step) = arm.dots {
            let samples = svet_render::debug::visibility_samples(f);
            let light = [samples.width(), samples.height()];
            let far = svet_render::debug::far_raster_record(f)
                .map(|t| svet_render::debug::read_r32i(&gpu.device, &gpu.queue, t))
                .unwrap_or_else(|| vec![0; (internal[0] * internal[1]) as usize]);
            let frame = super::far_dots::DotFrame {
                display: &display,
                pos: &pos,
                records,
                far: &far,
                samples: &svet_render::debug::read_rgba8(&gpu.device, &gpu.queue, samples),
                pair: &svet_render::debug::read_rgba16f(
                    &gpu.device,
                    &gpu.queue,
                    svet_render::debug::visibility_pair(f),
                ),
                light,
                output,
                internal,
                vfov: drawn.vfov,
                eye: drawn.position.to_array(),
            };
            self.dots.frame(&frame, step, s, frame_no);
            if last {
                self.dots.line(step);
            }
        }
        if arm.terms {
            let t = self.terms.get_or_insert_with(Terms::default);
            t.frame(f, gpu, (&pos, records), internal, s);
            if last {
                t.line();
            }
        }
        if let Some(prev) = self.prev.take() {
            if self.frames == 0 {
                write_pictures(&display, &pos, records, output, internal, drawn.vfov);
            }
            self.compare(
                &prev,
                &display,
                (&pos, records, light.as_ref()),
                output,
                internal,
                s,
            );
            self.frames += 1;
        }
        self.prev = Some(Shot {
            camera: drawn,
            display,
            pos,
            records: records.to_vec(),
            light,
        });
        if last {
            self.lines(from, frame_no, s);
        }
    }

    /// Adds frame `display` (hits `pos`, `records`) against `prev` to the sums.
    #[allow(clippy::too_many_arguments, reason = "one frame's buffers and sizes")]
    fn compare(
        &mut self,
        prev: &Shot,
        display: &[u8],
        (pos, records, light): (
            &[[f32; 4]],
            &[[u16; 4]],
            Option<&super::far_classes::LightShot>,
        ),
        output: [u32; 2],
        internal: [u32; 2],
        s: f32,
    ) {
        let px_angle = 2.0 * (prev.camera.vfov * 0.5).tan() / internal[1] as f32;
        let pixels = (output[0] * output[1]) as usize;
        self.heat.resize(pixels, 0);
        self.size = output;
        if let Some(c) = &mut self.classes {
            c.next_pair(pixels);
        }
        for i in 0..(output[0] * output[1]) as usize {
            let j = internal_of(i, output, internal);
            if matches!(region(records[j]), 4 | 5) {
                continue;
            }
            self.hits += 1;
            let p = pos[j];
            let Some(k) = project(&prev.camera, [p[0], p[1], p[2]], output) else {
                self.lost[1] += 1;
                continue;
            };
            let pj = internal_of(k, output, internal);
            let q = prev.pos[pj];
            let gap = svet_render::glam::Vec3::new(q[0] - p[0], q[1] - p[1], q[2] - p[2]).length();
            if matches!(region(prev.records[pj]), 4 | 5)
                || gap > DISOCCLUDED * (p[3] * px_angle).max(1.0)
            {
                self.lost[0] += 1;
                continue;
            }
            let change = luma(&display[4 * i..4 * i + 3]) - luma(&prev.display[4 * k..4 * k + 3]);
            let class = usize::from(p[3] >= s - BAND) + usize::from(p[3] >= s + BAND);
            let over = change.abs() > STEP;
            let now = luma(&display[4 * i..4 * i + 3]);
            let [lo, hi] = range_3x3(&prev.display, k, output);
            let out = now < lo - STEP || now > hi + STEP;
            let c = &mut self.sums[class];
            c[0] += 1.0;
            c[1] += f64::from(u8::from(over));
            c[2] += f64::from(change.abs());
            c[3] += f64::from(change);
            c[4] += f64::from(u8::from(out));
            let bin = foot_bin(cell_px(records[j], p[3], px_angle));
            for set in [0, 1].into_iter().filter(|&k| k == 0 || class > 0) {
                let b = &mut self.foot[set][bin];
                b[0] += 1;
                b[1] += u64::from(over);
            }
            self.heat[i] += u16::from(over);
            if let (true, Some(c), Some(now), Some(was)) =
                (over, &mut self.classes, light, prev.light.as_ref())
            {
                let side = |j, records, pos, light| super::far_classes::Side {
                    j,
                    records,
                    pos,
                    light,
                };
                c.over(
                    i,
                    pixels,
                    class == 2,
                    &side(j, records, pos, now),
                    &side(pj, &prev.records, &prev.pos, was),
                    internal,
                );
            }
        }
    }

    /// The reading's line: per class the pixels compared, the share over [`STEP`], the mean
    /// absolute and signed change; the hit pixels disoccluded and off the previous view.
    fn lines(&self, from: u32, frame: u32, s: f32) {
        let mut line = format!(
            "far read motion from {from} to {frame} ({} pairs, s {s}, band {BAND}):",
            self.frames
        );
        for (name, c) in CLASSES.iter().zip(&self.sums) {
            let n = c[0].max(1.0);
            line += &format!(
                " {name} {} px, {:.3} % over {STEP}/255, mean |change| {:.3}, mean change {:+.3}, {:.3} % out of range;",
                c[0],
                100.0 * c[1] / n,
                c[2] / n,
                c[3] / n,
                100.0 * c[4] / n
            );
        }
        let hits = self.hits.max(1) as f64;
        line += &format!(
            " disoccluded {:.3} %, off the view {:.3} % of {} hit px",
            100.0 * self.lost[0] as f64 / hits,
            100.0 * self.lost[1] as f64 / hits,
            self.hits
        );
        println!("{line}");
        for (set, name) in self.foot.iter().zip(["all", "band and far"]) {
            let mut line = format!("far read motion footprint ({name}), px a cell:");
            let n: u64 = set.iter().map(|b| b[0]).sum();
            for (k, b) in set.iter().enumerate() {
                let lo = if k == 0 { 0.0 } else { FOOT[k - 1] };
                let hi = FOOT.get(k).map_or("up".to_owned(), |h| format!("{h}"));
                line += &format!(
                    " [{lo}, {hi}) {:.2} % of px, {:.3} % over;",
                    100.0 * b[0] as f64 / n.max(1) as f64,
                    100.0 * b[1] as f64 / b[0].max(1) as f64
                );
            }
            println!("{line}");
        }
        let pairs = self.frames.max(1) as f32;
        let heat: Vec<u8> = self
            .heat
            .iter()
            .flat_map(|&c| [(255.0 * f32::from(c) / pairs).min(255.0) as u8; 3])
            .collect();
        let [w, h] = self.size;
        write(&format!("{FILES}/motion-change.png"), &heat, [w, h]);
        if let Some(c) = &self.classes {
            c.finish(self.size);
        }
    }
}

/// The least and largest luma of `display`'s (`size`) 3 x 3 about pixel `k`, the image's edge
/// clamping the box.
fn range_3x3(display: &[u8], k: usize, [w, h]: [u32; 2]) -> [f32; 2] {
    let (x, y) = ((k % w as usize) as i64, (k / w as usize) as i64);
    let mut r = [f32::MAX, f32::MIN];
    for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
        let (u, v) = (x + dx, y + dy);
        if u < 0 || v < 0 || u >= i64::from(w) || v >= i64::from(h) {
            continue;
        }
        let j = 4 * (v as usize * w as usize + u as usize);
        let l = luma(&display[j..j + 3]);
        r = [r[0].min(l), r[1].max(l)];
    }
    r
}

/// The relative floor under which a moments texel's variance counts as 0: the second moment's
/// f16 rounding (2^-10) twice over.
const VAR_FLOOR: f32 = 2.0 / 1024.0;

/// The terms a near pixel's light carries, as [`Terms`] counts them.
const TERMS: [&str; 6] = [
    "key ray",
    "key from the store",
    "key cover",
    "sky ray cast",
    "list lights",
    "no ray (no key ray, sky ray or list light)",
];

/// The near pixels' variance by term (`terms`, Plan 0136 Phase 1): per frame, each near hit's
/// lighting pixel (the internal pixel's, scaled to the lighting grid): whether the temporal
/// pass's moments hold a variance over 0 (`m2 - m1^2` over [`VAR_FLOOR`] `m2`), and which
/// terms it carries: the key light's shadow ray (the light pass's visibility samples' b at 1),
/// the key from the store or the near cover with no ray (b at `KEY_FROM_STORE` or
/// `KEY_COVER`), a sky ray cast (their a), the list's lights (the direct part's luminance over
/// 0); and per term the pixels whose sample differs from the frame before's at the same
/// lighting pixel (the key's g, the sky's r, the direct luminance).
#[derive(Default)]
struct Terms {
    /// Near lighting pixels seen, and of them those with a variance over 0.
    near: [u64; 2],
    /// Per term of [`TERMS`]: the pixels carrying it, those of them with a variance over 0,
    /// and those whose sample changed since the frame before.
    by: [[u64; 3]; 6],
    /// The previous frame's samples per lighting pixel: key g, sky r, direct luminance.
    prev: Vec<[f32; 3]>,
    frames: u32,
}

impl Terms {
    /// Adds frame `f`'s near pixels (hits `pos` and `records` at the `internal` size; level
    /// 1's switch `s`).
    fn frame(
        &mut self,
        f: &svet_render::Frame,
        gpu: &Gpu,
        (pos, records): (&[[f32; 4]], &[[u16; 4]]),
        internal: [u32; 2],
        s: f32,
    ) {
        use svet_render::debug::{direct, moments, read_rgba8, read_rgba16f, visibility_samples};
        let (d, q) = (&gpu.device, &gpu.queue);
        let tex = moments(f);
        let [lw, lh] = [tex.width(), tex.height()];
        let mom = read_rgba16f(d, q, tex);
        let vis = read_rgba8(d, q, visibility_samples(f));
        let dir = read_rgba16f(d, q, direct(f));
        let mut now = vec![[f32::NAN; 3]; (lw * lh) as usize];
        let mut seen = vec![false; (lw * lh) as usize];
        for j in 0..(internal[0] * internal[1]) as usize {
            let p = pos[j];
            if region(records[j]) != 0 || p[3] >= s - BAND || p[3] > 1.0e30 {
                continue;
            }
            let (x, y) = (j as u32 % internal[0], j as u32 / internal[0]);
            let l = ((y * lh / internal[1]) * lw + x * lw / internal[0]) as usize;
            if std::mem::replace(&mut seen[l], true) {
                continue;
            }
            let m = mom[l];
            let var = m[1] - m[0] * m[0] > VAR_FLOOR * m[1].abs();
            let v = &vis[4 * l..4 * l + 4];
            let sample = [f32::from(v[1]), f32::from(v[0]), dir[l][3]];
            now[l] = sample;
            // b is 255 under a ray, 64 (`KEY_FROM_STORE`, 0.25) or 96 (`KEY_COVER`, 0.375).
            let carries = [
                v[2] > 200,
                (48..80).contains(&v[2]),
                (80..112).contains(&v[2]),
                v[3] > 127,
                dir[l][3] > 0.0,
            ];
            let slot = [0, 0, 0, 1, 2];
            self.near[0] += 1;
            self.near[1] += u64::from(var);
            let was = self.prev.get(l).copied().unwrap_or([f32::NAN; 3]);
            for (k, c) in carries.iter().enumerate() {
                if *c {
                    let (b, m) = (&mut self.by[k], slot[k]);
                    b[0] += 1;
                    b[1] += u64::from(var);
                    b[2] += u64::from(!was[m].is_nan() && was[m] != sample[m]);
                }
            }
            if !(carries[0] || carries[3] || carries[4]) {
                let b = &mut self.by[5];
                b[0] += 1;
                b[1] += u64::from(var);
            }
        }
        self.prev = now;
        self.frames += 1;
    }

    /// The reading's line: of the near lighting pixels the share with a variance over 0; per
    /// term, the share of near pixels carrying it, the share of those with a variance over 0,
    /// and the share whose sample changed since the frame before.
    fn line(&self) {
        let n = self.near[0].max(1) as f64;
        let mut line = format!(
            "far read terms ({} frames): near {} px, {:.3} % with a variance over 0;",
            self.frames,
            self.near[0],
            100.0 * self.near[1] as f64 / n
        );
        for (name, b) in TERMS.iter().zip(&self.by) {
            let m = b[0].max(1) as f64;
            line += &format!(
                " {name} on {:.3} % of near px, {:.3} % of those with a variance, {:.3} % changed;",
                100.0 * b[0] as f64 / n,
                100.0 * b[1] as f64 / m,
                100.0 * b[2] as f64 / m
            );
        }
        println!("{line}");
    }
}

/// The internal pixels the cell of hit record `r` at distance `t` spans: `2^level` voxels at an
/// internal pixel's angle `px_angle`.
fn cell_px(r: [u16; 4], t: f32, px_angle: f32) -> f32 {
    let level = region(r).min(3);
    f32::from(1u16 << level) / (t.max(1.0e-3) * px_angle)
}

/// Writes `rgb` (`size`) as a PNG at `path`, or says why not.
pub(super) fn write(path: &str, rgb: &[u8], [w, h]: [u32; 2]) {
    let _ = std::fs::create_dir_all(FILES);
    match super::still::write_png(std::path::Path::new(path), rgb, w, h) {
        Ok(()) => println!("far read motion: wrote {path}"),
        Err(e) => eprintln!("far read motion: cannot write {path}: {e}"),
    }
}

/// The first compared frame's display and its footprint picture ([`foot_rgb`]) per display
/// pixel.
fn write_pictures(
    display: &[u8],
    pos: &[[f32; 4]],
    records: &[[u16; 4]],
    output: [u32; 2],
    internal: [u32; 2],
    vfov: f32,
) {
    let px_angle = 2.0 * (vfov * 0.5).tan() / internal[1] as f32;
    let foot: Vec<u8> = (0..(output[0] * output[1]) as usize)
        .flat_map(|i| {
            let j = internal_of(i, output, internal);
            let r = records[j];
            foot_rgb(region(r), cell_px(r, pos[j][3], px_angle))
        })
        .collect();
    write(
        &format!("{FILES}/motion-first.png"),
        &super::still::rgb(display, false),
        output,
    );
    write(&format!("{FILES}/motion-footprint.png"), &foot, output);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 3 x 3's range is clamped at the image's edge: at a corner it spans the four pixels
    /// inside, in the middle all nine.
    #[test]
    fn the_range_is_the_3x3_inside_the_image() {
        // A 3 x 2 grey image, the grey value its pixel's index times 10.
        let display: Vec<u8> = (0..6u8)
            .flat_map(|i| [10 * i, 10 * i, 10 * i, 255])
            .collect();
        let r = |k| range_3x3(&display, k, [3, 2]).map(|l| l.round());
        assert_eq!(r(0), [0.0, 40.0]);
        assert_eq!(r(1), [0.0, 50.0]);
        assert_eq!(r(5), [10.0, 50.0]);
    }
}
