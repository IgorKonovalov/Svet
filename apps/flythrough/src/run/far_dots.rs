//! The motion reading's dot count (`--far-read motion,FROM,...,dots[N]`; feature `far-read`;
//! Plan 0033 brief 7e, R1). A dot is a far display pixel (its hit past level 1's band, `s + 64`
//! voxels) whose luma (Rec. 709 weights on the display's 8-bit values) is at least the
//! threshold ([`DOT_STEP`], or `N`) over every one of the 16 pixels of its 5 x 5 ring. Every
//! frame read counts its dots; the first [`ROWS`] dots of the run print a row each: the display
//! pixel, its luma and the ring's highest, the internal pixel's record and its four
//! neighbours' (level, face, `t`), the read's branch and layer, the shading normal, the
//! lighting pixel's sky sample and its pair's means. A dot stands when the frame read before
//! held a dot at the same display pixel; the run's line gives the standing share of the dots
//! from the second frame read on.

use super::far_classes::octa16;
use super::far_read::region;

/// The luma step over the ring that makes a dot, of 255.
pub(super) const DOT_STEP: u8 = 48;

/// Dots whose rows a run prints.
const ROWS: usize = 40;

/// Half the band about level 1's switch, voxels (`far_motion`'s).
const BAND: f32 = 64.0;

/// The column map's cell edge in level cells (`gpu_world::columns::COLUMN_CELL`).
const COLUMN_CELL: f32 = 2.0;

/// The levels the far field draws.
const LEVELS: u32 = 3;

/// The running counts.
#[derive(Default)]
pub(super) struct Dots {
    /// Per frame read: its dots.
    per_frame: Vec<u32>,
    /// Per frame read: its dots that stand (a dot at the same display pixel the frame before).
    standing: Vec<u32>,
    /// The display pixels of the last frame read's dots, ascending.
    last: Vec<u32>,
    rows: usize,
}

/// One frame's buffers, as the dot count reads them.
pub(super) struct DotFrame<'a> {
    pub(super) display: &'a [u8],
    pub(super) pos: &'a [[f32; 4]],
    pub(super) records: &'a [[u16; 4]],
    /// The far raster pass's record per internal pixel (face in bits 16..19).
    pub(super) far: &'a [i32],
    /// The light pass's visibility samples (rgba8) and the temporal pass's pair, and their size.
    pub(super) samples: &'a [u8],
    pub(super) pair: &'a [[f32; 4]],
    pub(super) light: [u32; 2],
    pub(super) output: [u32; 2],
    pub(super) internal: [u32; 2],
    pub(super) vfov: f32,
    pub(super) eye: [f32; 3],
}

fn luma(p: &[u8]) -> f32 {
    0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
}

/// The internal pixel under display pixel `(x, y)`.
fn internal_at(x: u32, y: u32, output: [u32; 2], internal: [u32; 2]) -> usize {
    let ix = ((x as f32 + 0.5) * internal[0] as f32 / output[0] as f32) as u32;
    let iy = ((y as f32 + 0.5) * internal[1] as f32 / output[1] as f32) as u32;
    (iy * internal[0] + ix) as usize
}

/// A far raster record's face as `[+-]xyz`, `-` where it drew nothing.
fn face_name(far: i32) -> String {
    let r = far as u32;
    if r & 0x8000_0000 == 0 {
        return "-".into();
    }
    let face = (r >> 16) & 7;
    format!(
        "{}{}",
        if face & 1 == 1 { '+' } else { '-' },
        ['x', 'y', 'z'][(face / 2).min(2) as usize]
    )
}

impl Dots {
    /// Counts frame `fr`'s dots at threshold `step` with level 1's switch `s`, printing the
    /// first rows.
    pub(super) fn frame(&mut self, fr: &DotFrame<'_>, step: u8, s: f32, frame: u32) {
        let found = find(
            fr.display,
            (fr.records, fr.pos),
            [fr.output, fr.internal],
            s,
            f32::from(step),
        );
        let mut stand = 0u32;
        let mut here = Vec::with_capacity(found.len());
        for &(xy, j, l) in &found {
            let at = xy[1] * fr.output[0] + xy[0];
            here.push(at);
            if self.last.binary_search(&at).is_ok() {
                stand += 1;
            }
            if self.rows < ROWS {
                self.rows += 1;
                println!("{}", row(fr, xy, j, l, frame));
            }
        }
        self.standing
            .push(if self.per_frame.is_empty() { 0 } else { stand });
        self.per_frame.push(found.len() as u32);
        self.last = here;
    }

    /// The run's line: the dots per frame read, their total and the frames with any, and the
    /// standing share of the dots from the second frame read on.
    pub(super) fn line(&self, step: u8) {
        let total: u64 = self.per_frame.iter().map(|&c| u64::from(c)).sum();
        let with = self.per_frame.iter().filter(|&&c| c > 0).count();
        let later: u64 = self.per_frame.iter().skip(1).map(|&c| u64::from(c)).sum();
        let stood: u64 = self.standing.iter().map(|&c| u64::from(c)).sum();
        println!(
            "far read dots (step {step}): {total} over {} frames, {with} frames with any, most {} a frame; standing {stood} of {later} after the first frame ({:.3}); per frame {:?}; standing per frame {:?}",
            self.per_frame.len(),
            self.per_frame.iter().max().copied().unwrap_or(0),
            stood as f64 / later.max(1) as f64,
            self.per_frame,
            self.standing
        );
    }
}

/// The dots of `display` (rgba8, `output`) at threshold `step`, hits `records` and `pos` at the
/// `internal` size, level 1's switch `s`: per dot its display pixel, the internal pixel under
/// it, and its luma and the ring's highest.
pub(super) fn find(
    display: &[u8],
    (records, pos): (&[[u16; 4]], &[[f32; 4]]),
    [output, internal]: [[u32; 2]; 2],
    s: f32,
    step: f32,
) -> Vec<([u32; 2], usize, [f32; 2])> {
    let [w, h] = output;
    let lum: Vec<f32> = display.chunks_exact(4).map(luma).collect();
    let mut found = Vec::new();
    for y in 2..h.saturating_sub(2) {
        for x in 2..w.saturating_sub(2) {
            let j = internal_at(x, y, output, internal);
            if !(1..4).contains(&region(records[j])) || pos[j][3] < s + BAND {
                continue;
            }
            let l = lum[(y * w + x) as usize];
            let mut ring_max = f32::MIN;
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    if dx.abs() == 2 || dy.abs() == 2 {
                        let k = ((y as i32 + dy) as u32 * w + (x as i32 + dx) as u32) as usize;
                        ring_max = ring_max.max(lum[k]);
                    }
                }
            }
            if l - ring_max >= step {
                found.push(([x, y], j, [l, ring_max]));
            }
        }
    }
    found
}

/// The dot's row (see the module's doc).
fn row(fr: &DotFrame<'_>, [x, y]: [u32; 2], j: usize, [l, ring]: [f32; 2], frame: u32) -> String {
    let iw = fr.internal[0] as usize;
    let rec = |j: usize| {
        let r = fr.records[j];
        match region(r) {
            4 => "none".to_owned(),
            5 => "entity".to_owned(),
            lv => format!(
                "L{lv} {} t {:.1} m{}",
                face_name(fr.far[j]),
                fr.pos[j][3],
                r[2]
            ),
        }
    };
    let around: Vec<String> = [j.wrapping_sub(1), j + 1, j.wrapping_sub(iw), j + iw]
        .into_iter()
        .filter(|&k| k < fr.records.len())
        .map(rec)
        .collect();
    let r = fr.records[j];
    let n = octa16([r[0], r[1]]);
    let far = fr.far[j] as u32;
    let axis = ((far >> 16) & 7) / 2;
    let level = u32::from(region(r));
    // The read's branch as the stored normal shows it: an up or down face reads the cell's
    // normal; a side face the skin (a normal with a vertical part), the face, or the slope's
    // horizontal part.
    let branch = if axis == 2 {
        "top"
    } else if n[2].abs() > 1.0e-3 {
        "skin"
    } else if n[axis as usize].abs() > 0.999 {
        "wall face"
    } else {
        "wall slope"
    };
    // term_filtered's layer at the hit, and its weight toward the next.
    let scale = fr.internal[0].div_ceil(fr.light[0]).max(1);
    let px = 2.0 * (fr.vfov * 0.5).tan() / fr.internal[1] as f32;
    let u = (fr.pos[j][3].max(1.0e-3) * px * scale as f32 / COLUMN_CELL).log2();
    let k = (u.ceil().max(level as f32) as u32).min(LEVELS);
    let kw = if k >= LEVELS {
        0.0
    } else {
        (u - k as f32 + 1.0).clamp(0.0, 1.0)
    };
    let (jx, jy) = (j % iw, j / iw);
    let lp = (jy as u32 / scale).min(fr.light[1] - 1) * fr.light[0]
        + (jx as u32 / scale).min(fr.light[0] - 1);
    let sm = &fr.samples[4 * lp as usize..4 * lp as usize + 4];
    let pair = fr.pair[lp as usize];
    let p = fr.pos[j];
    let d = [p[0] - fr.eye[0], p[1] - fr.eye[1], p[2] - fr.eye[2]];
    format!(
        "far read dot frame {frame} at {x},{y} luma {l:.0} ring {ring:.0}: {} at ({:.1}, {:.1}, {:.1}) dir z {:.3}; neighbours [{}]; branch {branch}, k {k} +{kw:.2}, n ({:.3}, {:.3}, {:.3}); sky sample {} cast {}, pair sky {:.3} key {:.3} short {:.3} age {:.0}",
        rec(j),
        p[0],
        p[1],
        p[2],
        d[2] / p[3].max(1.0e-3),
        around.join("; "),
        n[0],
        n[1],
        n[2],
        sm[0],
        sm[3],
        pair[0],
        pair[1],
        pair[2],
        pair[3]
    )
}
