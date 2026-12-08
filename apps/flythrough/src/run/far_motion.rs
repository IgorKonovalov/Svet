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
//! [`STEP`] of 255, the mean absolute change and the mean signed change.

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

/// One drawn frame's camera, display and hits.
struct Shot {
    camera: svet_render::Camera,
    display: Vec<u8>,
    pos: Vec<[f32; 4]>,
    records: Vec<[u16; 4]>,
}

/// The motion reading's running sums.
#[derive(Default)]
pub(crate) struct Motion {
    /// The run's camera at the step before: the one the next frame draws with.
    camera: Option<svet_render::Camera>,
    prev: Option<Shot>,
    /// Per class: pixels compared, those changing by more than [`STEP`], the summed absolute
    /// change and the summed signed change, of 255.
    sums: [[f64; 4]; 3],
    /// Hit pixels disoccluded, and those landing off the previous view.
    lost: [u64; 2],
    /// Hit pixels seen.
    hits: u64,
    frames: u32,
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
    /// switch `s`: compares it with the frame before, and prints the lines when `last`. The
    /// first frame read sets the camera only.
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
        [from, frame]: [u32; 2],
        last: bool,
    ) {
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
        if let Some(prev) = self.prev.take() {
            self.compare(&prev, &display, &pos, records, output, internal, s);
            self.frames += 1;
        }
        self.prev = Some(Shot {
            camera: drawn,
            display,
            pos,
            records: records.to_vec(),
        });
        if last {
            self.lines(from, frame, s);
        }
    }

    /// Adds frame `display` (hits `pos`, `records`) against `prev` to the sums.
    #[allow(clippy::too_many_arguments, reason = "one frame's buffers and sizes")]
    fn compare(
        &mut self,
        prev: &Shot,
        display: &[u8],
        pos: &[[f32; 4]],
        records: &[[u16; 4]],
        output: [u32; 2],
        internal: [u32; 2],
        s: f32,
    ) {
        let px_angle = 2.0 * (prev.camera.vfov * 0.5).tan() / internal[1] as f32;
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
            let c = &mut self.sums[class];
            c[0] += 1.0;
            c[1] += f64::from(u8::from(change.abs() > STEP));
            c[2] += f64::from(change.abs());
            c[3] += f64::from(change);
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
                " {name} {} px, {:.3} % over {STEP}/255, mean |change| {:.3}, mean change {:+.3};",
                c[0],
                100.0 * c[1] / n,
                c[2] / n,
                c[3] / n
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
    }
}
