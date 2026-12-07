//! The seam reading, `--far-read seam,FROM` (feature `far-read`; ADR-0095): around level 1's
//! start `s` (the near walk's limit, `far_field.wgsl`'s `far_begin`), per frame the pixels whose
//! adopted far record is a back face (the record's face sign against the ray: leaks), their
//! `t` less `s`, and those within 3 pixels of a level-0 hit; over the frames the strip table
//! (hits by `t` in [`BINS`] bins of [`BIN`] voxels each side of `s`: the share at level 1, the
//! mean linear luminance over all, the level-0 and the coarser hits, the high-pass energy, and
//! between consecutive frames the share of pixels changing by more than 2/255 and the mean
//! change of luminance) and the bright-pixel rate either side of `s`.
//! The first and last frames go to [`FILES`] as PNGs, the leaks painted magenta on a copy.

use super::Run;
use super::far::{far_levels, switch_t};
use super::far_read::{linear_luminance, region};
use svet_app::Gpu;

/// Bins of the strip table each side of `s`.
const BINS: usize = 8;

/// A bin's width, voxels.
const BIN: f32 = 16.0;

/// The bright-pixel strips' band, voxels: the near strip `[s - BAND - 16, s + 16)`, the far
/// one `[s + 16, s + BAND + 48)`.
const BAND: f32 = 128.0;

/// Where the stills go.
const FILES: &str = "target/far-11f";

/// The seam reading's sums over its frames.
#[derive(Default)]
pub(crate) struct Seam {
    /// Per bin, nearest first: [`Col`]'s sums.
    bins: [[f64; 9]; 2 * BINS],
    /// The last frame's display.
    last: Vec<u8>,
    /// The near and the far strip: bright pixels and pixels.
    bright: [[u64; 2]; 2],
    /// Leaks over the frames, and the frames read.
    leaks: u64,
    frames: u32,
    done: bool,
    /// The store's coverage over the frames.
    cov: Coverage,
}

/// A strip bin's sums.
#[derive(Clone, Copy)]
enum Col {
    /// Hits, and those at level 1 or coarser.
    Hits,
    Far,
    /// The luminance's sum over all hits, over the level-0 ones and the coarser ones.
    Lum,
    Lum0,
    Lum1,
    /// The high-pass energy's sum.
    HighPass,
    /// Hits with a last frame, those changing by more than 2/255 since it, and the luminance
    /// change's sum.
    Pairs,
    Changed,
    Change,
}

/// The internal pixel under display pixel `(x, y)`.
fn internal_at(x: u32, y: u32, internal: [u32; 2], output: [u32; 2]) -> usize {
    let ix = ((x as f32 + 0.5) * internal[0] as f32 / output[0] as f32) as u32;
    let iy = ((y as f32 + 0.5) * internal[1] as f32 / output[1] as f32) as u32;
    (iy.min(internal[1] - 1) * internal[0] + ix.min(internal[0] - 1)) as usize
}

/// Whether the raster record `r` at a hit `rel` from the eye lies on a back face: the face
/// facing + (bit 16) met by a ray going + along its axis, or facing - by one going -.
fn back_face(r: u32, rel: [f32; 3]) -> bool {
    let face = (r >> 16) & 7;
    let d = rel[(face / 2) as usize];
    if face & 1 == 1 { d > 0.0 } else { d < 0.0 }
}

/// The median of the 5 x 5 box of `lum` around `(x, y)`, clipped at the image's edge.
fn median5(lum: &[f32], [w, h]: [usize; 2], x: usize, y: usize) -> f32 {
    let mut v = Vec::with_capacity(25);
    for yy in y.saturating_sub(2)..(y + 3).min(h) {
        for xx in x.saturating_sub(2)..(x + 3).min(w) {
            v.push(lum[yy * w + xx]);
        }
    }
    v.sort_unstable_by(f32::total_cmp);
    v[v.len() / 2]
}

/// `lum` at `i` less the mean of its 3 x 3 box, clipped at the image's edge, absolute.
fn high_pass(lum: &[f32], [w, h]: [usize; 2], x: usize, y: usize) -> f64 {
    let (mut b, mut k) = (0.0f64, 0.0f64);
    for yy in y.saturating_sub(1)..(y + 2).min(h) {
        for xx in x.saturating_sub(1)..(x + 2).min(w) {
            b += f64::from(lum[yy * w + xx]);
            k += 1.0;
        }
    }
    (f64::from(lum[y * w + x]) - b / k).abs()
}

impl Run {
    /// The seam reading after drawn frame `frame`, its first `from`, the run's last `last`;
    /// `widths`, the dissolve's band and ramp set on every frame.
    pub(crate) fn seam_step(
        &mut self,
        gpu: &Gpu,
        [from, frame, last]: [u32; 3],
        widths: Option<[u16; 2]>,
    ) {
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        if let Some([band, ramp]) = widths {
            svet_render::debug::set_far_seam(&mut gfx.frame, band.into(), ramp.into());
        }
        let seam = &mut self.far_reading.seam;
        if seam.done || frame < from {
            return;
        }
        let (device, queue) = (&gpu.device, &gpu.queue);
        let f = &gfx.frame;
        let Some(far) = svet_render::debug::far_raster_record(f) else {
            println!("far read seam: no raster record (the draw is not raster)");
            seam.done = true;
            return;
        };
        let records =
            svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(f));
        let pos =
            svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(f));
        let far = svet_render::debug::read_r32i(device, queue, far);
        let display = f.read_rgba8();
        let [internal, output] = [f.internal_size(), f.output_size()];
        let s = switch_t(self.args.residency.r_full, far_levels(self.args.profile))[0];
        let eye = self.fly.camera.position.to_array();

        // The leaks, on the internal pixels.
        let [iw, ih] = internal.map(|n| n as usize);
        let mut leak = vec![false; iw * ih];
        let (mut far_px, mut near0) = (0u64, 0u64);
        let mut dt = Vec::new();
        for i in 0..iw * ih {
            if !(1..4).contains(&region(records[i])) {
                continue;
            }
            far_px += 1;
            let r = far[i] as u32;
            let rel = [0, 1, 2].map(|a| pos[i][a] - eye[a]);
            if r & 0x8000_0000 == 0 || !back_face(r, rel) {
                continue;
            }
            leak[i] = true;
            dt.push(pos[i][3] - s);
            let (x, y) = (i % iw, i / iw);
            let by0 = (y.saturating_sub(3)..(y + 4).min(ih)).any(|yy| {
                (x.saturating_sub(3)..(x + 4).min(iw)).any(|xx| region(records[yy * iw + xx]) == 0)
            });
            near0 += u64::from(by0);
        }
        dt.sort_unstable_by(f32::total_cmp);
        let q = |p: usize| dt.get((dt.len() * p / 100).min(dt.len().saturating_sub(1)));
        let at_s = dt.iter().filter(|&&d| d < BIN).count();
        println!(
            "far read seam frame {frame}: leaks {} of {far_px} far px ({at_s} with t - s under {BIN}), t - s min {:?} median {:?} max {:?}, within 3 px of level 0: {near0}",
            dt.len(),
            dt.first(),
            q(50),
            dt.last()
        );
        seam.leaks += dt.len() as u64;

        let store = svet_render::debug::read_store_pool(f);
        add_coverage(&mut seam.cov, &store, &records, &pos, &far, eye, s);
        drop(store);

        // The strip table and the bright strips, on the display pixels.
        let lum = linear_luminance(&display);
        let [w, h] = output.map(|n| n as usize);
        let mut sums = [0u64; 2];
        for y in 0..h {
            for x in 0..w {
                let i = internal_at(x as u32, y as u32, internal, output);
                let reg = region(records[i]);
                if reg > 3 {
                    continue;
                }
                let rel = pos[i][3] - s;
                let edge = BINS as f32 * BIN;
                if (-edge..edge).contains(&rel) {
                    let b = &mut seam.bins[((rel + edge) / BIN) as usize];
                    let l = f64::from(lum[y * w + x]);
                    b[Col::Hits as usize] += 1.0;
                    b[Col::Far as usize] += f64::from(u8::from(reg >= 1));
                    b[Col::Lum as usize] += l;
                    b[if reg >= 1 { Col::Lum1 } else { Col::Lum0 } as usize] += l;
                    b[Col::HighPass as usize] += high_pass(&lum, [w, h], x, y);
                    if let Some(prev) = seam.last.get(4 * (y * w + x)..4 * (y * w + x) + 3) {
                        let now = &display[4 * (y * w + x)..4 * (y * w + x) + 3];
                        let moved = now.iter().zip(prev).any(|(a, b)| a.abs_diff(*b) > 2);
                        b[Col::Pairs as usize] += 1.0;
                        b[Col::Changed as usize] += f64::from(u8::from(moved));
                        let before = linear_luminance(&[prev[0], prev[1], prev[2], 255])[0];
                        b[Col::Change as usize] += (l - f64::from(before)).abs();
                    }
                }
                let strip = if (-BAND - 16.0..16.0).contains(&rel) {
                    0
                } else if (16.0..BAND + 48.0).contains(&rel) {
                    1
                } else {
                    continue;
                };
                let bright = lum[y * w + x] > 3.0 * median5(&lum, [w, h], x, y);
                seam.bright[strip][0] += u64::from(bright);
                seam.bright[strip][1] += 1;
                sums[strip] += u64::from(bright);
            }
        }
        seam.frames += 1;
        seam.last.clone_from(&display);
        if frame == from || frame >= last {
            write_stills(frame, &display, &leak, internal, output);
        }
        if frame < last && frame < from + 15 {
            return;
        }
        seam.done = true;
        println!(
            "far read seam from {from} to {frame} (s {s} voxels, eye {eye:?}): leaks {} over {} frames",
            seam.leaks, seam.frames
        );
        println!(
            "far read seam strip: t - s from (t from), hits, level 1+ share, mean luminance (all, level 0, level 1+), high-pass; frame to frame: share changing over 2/255, mean luminance change"
        );
        for (k, b) in seam.bins.iter().enumerate() {
            let n = b[Col::Hits as usize].max(1.0);
            let far = b[Col::Far as usize];
            let near = b[Col::Hits as usize] - far;
            let at = k as f32 * BIN - BINS as f32 * BIN;
            println!(
                "far read seam strip {at:+5.0} ({:5.0}): {:9.0} {:.4} {:.5} {:.5} {:.5} {:.5}; {:.4} {:.6}",
                s + at,
                b[Col::Hits as usize],
                far / n,
                b[Col::Lum as usize] / n,
                b[Col::Lum0 as usize] / near.max(1.0),
                b[Col::Lum1 as usize] / far.max(1.0),
                b[Col::HighPass as usize] / n,
                b[Col::Changed as usize] / b[Col::Pairs as usize].max(1.0),
                b[Col::Change as usize] / b[Col::Pairs as usize].max(1.0)
            );
        }
        print_coverage(&seam.cov, s);
        let rate = |b: [u64; 2]| 1000.0 * b[0] as f64 / b[1].max(1) as f64;
        println!(
            "far read seam bright (over 3x the 5x5 median) per 1000 px: near strip [s-{BAND}-16, s+16) {:.3} of {} px, far strip [s+16, s+{BAND}+48) {:.3} of {} px, ratio {:.3}",
            rate(seam.bright[0]),
            seam.bright[0][1],
            rate(seam.bright[1]),
            seam.bright[1][1],
            rate(seam.bright[0]) / rate(seam.bright[1]).max(1e-9)
        );
    }
}

/// Writes frame `frame`'s display under [`FILES`], and a copy with the internal pixels in
/// `leak` painted magenta.
fn write_stills(frame: u32, display: &[u8], leak: &[bool], internal: [u32; 2], output: [u32; 2]) {
    let dir = std::path::Path::new(FILES);
    let [w, h] = output;
    let plain = super::still::rgb(display, false);
    let mut marked = plain.clone();
    for y in 0..h {
        for x in 0..w {
            if leak[internal_at(x, y, internal, output)] {
                let o = 3 * (y * w + x) as usize;
                marked[o..o + 3].copy_from_slice(&[255, 0, 255]);
            }
        }
    }
    for (name, rgb) in [("seam", &plain), ("seam-leaks", &marked)] {
        let path = dir.join(format!("{name}-{frame:03}.png"));
        match super::still::write_png(&path, rgb, w, h) {
            Ok(()) => println!("far read seam: wrote {}", path.display()),
            Err(e) => eprintln!("far read seam: cannot write {}: {e}", path.display()),
        }
    }
}

/// The store's coverage over `[s - BAND, s + RAMP)`: per bin of [`BIN`] voxels, nearest first,
/// [`Cover`]'s counts.
pub(crate) type Coverage = [[u64; 10]; 2 * BINS + 4];

/// A coverage bin's counts.
#[derive(Clone, Copy)]
enum Cover {
    /// Hits on a cube face (a face axis, not a field surface), and the others.
    Faces,
    NoFace,
    /// The emissive value: a brick record (`store_brick_value`), the missing-light chain
    /// (`store_fallback`), none.
    ValRecord,
    ValChain,
    ValNone,
    /// The sky visibility: the own cell's fresh record (`sky_baked`), the own chunk's summary
    /// (`sky_chained`'s summary arm), none.
    SkyRecord,
    SkyChain,
    SkyNone,
    /// The key visibility: the own cell's fresh record (`store_key_direction`'s own cell).
    KeyRecord,
    /// Level-0 hits whose pixel holds no far raster record.
    NoFar,
}

/// The store's words as the passes read them (`hitrec.wgsl`, `temporal.wgsl`, `shade.wgsl`).
struct StoreWords<'a> {
    w: &'a [u32],
    origin: [i32; 3],
    size: [i32; 3],
    shift: u32,
    mode: u32,
}

/// `bake::record`'s layout.
const STORE_TABLE: usize = 16;
const TABLE_COARSE: u32 = 1 << 31;
const BRICK_WORDS: usize = 11;
const SUMMARY_AT: usize = 512;
const VIS_WORD: usize = 7;
const KEY_WORD: usize = 9;
const BAKED: u32 = 1 << 16;
const SKY_STALE: u32 = 1 << 17;

impl<'a> StoreWords<'a> {
    fn new(w: &'a [u32]) -> Self {
        let origin = [4, 5, 6].map(|k| w[k] as i32);
        let size = [8, 9, 10].map(|k| w[k] as i32);
        let flags = w[12];
        Self {
            w,
            origin,
            size,
            shift: if flags & 2 != 0 { 2 } else { 3 },
            mode: (flags >> 2) & 3,
        }
    }

    fn word(&self, i: usize) -> u32 {
        self.w.get(i).copied().unwrap_or(0)
    }

    /// Chunk `c`'s block, 0 for none.
    fn block(&self, c: [i32; 3]) -> usize {
        let w = [0, 1, 2].map(|k| c[k] - self.origin[k]);
        if (0..3).any(|k| w[k] < 0 || w[k] >= self.size[k]) {
            return 0;
        }
        let i = w[0] + self.size[0] * (w[1] + self.size[1] * w[2]);
        (self.word(STORE_TABLE + i as usize) & !TABLE_COARSE) as usize
    }

    /// Cell `c`'s record's first word, 0 for none (`store_cell_record`).
    fn cell(&self, c: [i32; 3]) -> usize {
        let per = 3 - self.shift;
        let b = c.map(|x| x >> per);
        let block = self.block(b.map(|x| x >> 3));
        if block == 0 {
            return 0;
        }
        let s = b.map(|x| x & 7);
        let dir = self.word(block + (s[0] + 8 * (s[1] + 8 * s[2])) as usize);
        if dir == 0 {
            return 0;
        }
        let n = 1 << per;
        let l = c.map(|x| x & (n - 1));
        let sub = (l[0] + n * (l[1] + n * l[2])) as usize;
        let cells = (n * n * n) as usize;
        block + (dir >> 11) as usize - BRICK_WORDS * cells + BRICK_WORDS * sub
    }

    /// Whether the record at `rec` holds direction `face`.
    fn has(&self, rec: usize, face: u32) -> bool {
        rec != 0 && (self.word(rec + 6) >> (16 + face)) & 1 == 1
    }

    /// The level-`level` parent record over chunk `c`, 0 outside (`parent_record_at`).
    fn parent(&self, c: [i32; 3], level: u32) -> usize {
        let first = STORE_TABLE + (self.size[0] * self.size[1] * self.size[2]) as usize;
        let s1 = self.size.map(|x| ((x + 1) >> 1) + 1);
        let (base, side) = if level == 2 {
            (
                first + (s1[0] * s1[1] * s1[2]) as usize * BRICK_WORDS,
                self.size.map(|x| ((x + 3) >> 2) + 1),
            )
        } else {
            (first, s1)
        };
        let w = [0, 1, 2].map(|k| (c[k] >> level) - (self.origin[k] >> level));
        if (0..3).any(|k| w[k] < 0 || w[k] >= side[k]) {
            return 0;
        }
        base + (w[0] + side[0] * (w[1] + side[1] * w[2])) as usize * BRICK_WORDS
    }

    /// Face `face` of voxel `v`: whether a brick record answers its value (its own cell or one
    /// of the 2 x 2 taps, `store_brick_value`), else the chain (`store_fallback`).
    fn value(&self, v: [i32; 3], face: u32) -> Cover {
        let own = v.map(|x| x >> self.shift);
        let axis = (face / 2) as usize;
        let size = (1 << self.shift) as f32;
        let lo = v.map(|x| ((x as f32 + 0.5) / size - 0.5).floor() as i32);
        let taps = (0..4).map(|i| {
            let mut c = own;
            for (o, a) in [(i & 1, (axis + 1) % 3), (i >> 1, (axis + 2) % 3)] {
                c[a] = lo[a] + o;
            }
            c
        });
        if std::iter::once(own)
            .chain(taps)
            .any(|c| self.has(self.cell(c), face))
        {
            return Cover::ValRecord;
        }
        if self.mode == 0 {
            return Cover::ValNone;
        }
        let ch = v.map(|x| x >> 6);
        let summary = |c: [i32; 3]| {
            let b = self.block(c);
            b != 0 && self.has(b + SUMMARY_AT, face)
        };
        if summary(ch) {
            return Cover::ValChain;
        }
        if self.mode != 2 {
            let any = (0..6).any(|f: usize| {
                let mut c = ch;
                c[f / 2] += if f & 1 == 0 { -1 } else { 1 };
                summary(c)
            });
            if any {
                return Cover::ValChain;
            }
        }
        if self.mode != 1 && (1..3).any(|l| self.has(self.parent(ch, l), face)) {
            return Cover::ValChain;
        }
        Cover::ValNone
    }

    /// Face `face` of voxel `v`'s sky: its own cell's fresh record (`sky_baked`), else its
    /// chunk's summary under `neighbor` or `chain` (`sky_chained` without the hooks).
    fn sky(&self, v: [i32; 3], face: u32) -> Cover {
        let rec = self.cell(v.map(|x| x >> self.shift));
        let vis = self.word(rec + VIS_WORD + 1);
        if self.has(rec, face) && vis & BAKED != 0 && vis & SKY_STALE == 0 {
            return Cover::SkyRecord;
        }
        if self.mode == 0 || self.mode == 2 || (rec != 0 && vis & SKY_STALE != 0) {
            return Cover::SkyNone;
        }
        let b = self.block(v.map(|x| x >> 6));
        let vis = self.word(b + SUMMARY_AT + VIS_WORD + 1);
        if b != 0 && vis & SKY_STALE == 0 && self.has(b + SUMMARY_AT, face) && vis & BAKED != 0 {
            return Cover::SkyChain;
        }
        Cover::SkyNone
    }

    /// Whether face `face` of voxel `v`'s own cell holds a fresh key visibility.
    fn key(&self, v: [i32; 3], face: u32) -> bool {
        let rec = self.cell(v.map(|x| x >> self.shift));
        self.has(rec, face)
            && self.word(rec + KEY_WORD + 1) & BAKED != 0
            && self.word(rec + VIS_WORD + 1) & SKY_STALE == 0
    }
}

/// Adds one frame's coverage over `[s - BAND, s + BAND)` to `cov`: per hit pixel (internal),
/// the store's answer at its hit's face, and in the band the level-0 hits with no far record.
pub(crate) fn add_coverage(
    cov: &mut Coverage,
    store: &[u32],
    records: &[[u16; 4]],
    pos: &[[f32; 4]],
    far: &[i32],
    eye: [f32; 3],
    s: f32,
) {
    let st = StoreWords::new(store);
    for i in 0..records.len() {
        let reg = region(records[i]);
        if reg > 3 {
            continue;
        }
        let rel = pos[i][3] - s;
        // Four control bins of 128 voxels from the eye, then the band and the ramp.
        let k = if pos[i][3] < 512.0 {
            2 * BINS + (pos[i][3] / 128.0) as usize
        } else if (-BAND..BAND).contains(&rel) {
            ((rel + BAND) / BIN) as usize
        } else {
            continue;
        };
        let b = &mut cov[k];
        if reg == 0 && far[i] as u32 & 0x8000_0000 == 0 {
            b[Cover::NoFar as usize] += 1;
        }
        let flags = u32::from(records[i][3]);
        let axis = ((flags >> 3) & 3) as i32 - 1;
        if axis < 0 || flags & 2 != 0 {
            b[Cover::NoFace as usize] += 1;
            continue;
        }
        let a = axis as usize;
        let d = pos[i][a] - eye[a];
        let nf = if d > 0.0 { -1.0 } else { 1.0 };
        let mut v = [0, 1, 2].map(|k| pos[i][k].floor() as i32);
        v[a] = (pos[i][a] - 0.5 * nf).floor() as i32;
        let face = 2 * a as u32 + u32::from(nf > 0.0);
        b[Cover::Faces as usize] += 1;
        b[st.value(v, face) as usize] += 1;
        b[st.sky(v, face) as usize] += 1;
        b[Cover::KeyRecord as usize] += u64::from(st.key(v, face));
    }
}

/// Prints the coverage table.
pub(crate) fn print_coverage(cov: &Coverage, s: f32) {
    println!(
        "far read seam store: t - s from (t from): face hits, no-face hits; value record, chain, none; sky record, summary, none; key record; level-0 hits with no far record (shares of face hits, the last of all hits)"
    );
    for (k, b) in cov.iter().enumerate() {
        let n = b[Cover::Faces as usize].max(1) as f64;
        let all = (b[Cover::Faces as usize] + b[Cover::NoFace as usize]).max(1) as f64;
        let f = |c: Cover| b[c as usize] as f64 / n;
        let at = if k >= 2 * BINS {
            (k - 2 * BINS) as f32 * 128.0 - s
        } else {
            k as f32 * BIN - BAND
        };
        println!(
            "far read seam store {at:+5.0} ({:5.0}): {:9} {:7}; {:.4} {:.4} {:.4}; {:.4} {:.4} {:.4}; {:.4}; {:.4}",
            s + at,
            b[Cover::Faces as usize],
            b[Cover::NoFace as usize],
            f(Cover::ValRecord),
            f(Cover::ValChain),
            f(Cover::ValNone),
            f(Cover::SkyRecord),
            f(Cover::SkyChain),
            f(Cover::SkyNone),
            f(Cover::KeyRecord),
            b[Cover::NoFar as usize] as f64 / all
        );
    }
}
