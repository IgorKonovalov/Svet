//! The reference reading, `--far-read reference,FROM[,N[,M]]` (feature `far-read`; ADR-0114,
//! Plan 0137 Phase 1): what a pixel should show is the mean of its jittered samples at rest, so
//! every frame's distance to that mean is the error a store can remove. From the first frame
//! at or after run frame FROM with the streamer and the mirror idle (far field included; the
//! reading then ends the run) it takes three stages, one a view ([`STAGES`]: shaded, albedo, normals), each
//! [`SETTLE`] frames for the view to take, then N frames (64) summed into the reference, then M
//! frames (16) each compared with it. The image is the one before the upscaler: FSR 2's linear
//! input, else the composite's capture. Per hit pixel the error is the summed absolute
//! difference over r, g and b; per distance class of the hit's `t` (near, band, far: before,
//! within and past [`BAND`] voxels of level 1's switch `s`) the line gives the mean error and
//! the error over the reference's mean. Under the shaded view the lighting grid's terms are read
//! the same way: the key light's visibility (the temporal pass's key slot, decoded), the sky's
//! (the pair's running mean) and the emissive part (the temporal pass's accumulated
//! irradiance); and the band's sources: the shading normal's kind, the light pass's key sample
//! and the key slot's source. The shaded stage also counts the dots ([`super::far_dots`]) of
//! each compared frame's display against those of the display's mean over the N frames.

use super::far_read::region;
use svet_app::Gpu;
use svet_render::settings::ViewMode;

/// Half the band about level 1's switch, voxels (`far_motion`'s).
const BAND: f32 = 64.0;

/// Frames a stage skips after its view changes.
pub(super) const SETTLE: u32 = 4;

/// The stages' views, in order.
const STAGES: [ViewMode; 3] = [ViewMode::Shaded, ViewMode::Albedo, ViewMode::Normals];

/// The classes, as the lines name them: `near` split by the voxel's footprint (internal pixels
/// a voxel spans: over [`FOOT`]'s upper bound, between its bounds, under its lower), then the band
/// about level 1's switch and the far field past it.
const CLASSES: [&str; 5] = ["near >8px", "near 2-8px", "near <2px", "band", "far"];

/// The footprint bounds of the near classes, internal pixels a voxel.
const FOOT: [f32; 2] = [2.0, 8.0];

/// The reading's frame counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Counts {
    /// Frames summed into the reference.
    pub(crate) n: u32,
    /// Frames compared with it.
    pub(crate) m: u32,
}

impl Default for Counts {
    fn default() -> Self {
        Self { n: 64, m: 16 }
    }
}

impl Counts {
    /// `N[,M]` after FROM.
    pub(crate) fn parse(words: &str) -> Option<Self> {
        let mut c = Self::default();
        let mut it = words.split(',').map(str::trim);
        c.n = it.next()?.parse().ok().filter(|&n| n > 0)?;
        if let Some(m) = it.next() {
            c.m = m.parse().ok().filter(|&m| m > 0)?;
        }
        it.next().is_none().then_some(c)
    }

    /// One stage's frames.
    pub(crate) fn stage(self) -> u32 {
        SETTLE + self.n + self.m
    }

    /// The frames the reading takes from its start.
    #[cfg(test)]
    fn frames(self) -> u32 {
        STAGES.len() as u32 * self.stage()
    }
}

/// Where in the reading run frame `i` frames after FROM falls: the stage and the frame within it.
pub(super) fn place(c: Counts, i: u32) -> Option<(usize, u32)> {
    let stage = (i / c.stage()) as usize;
    (stage < STAGES.len()).then_some((stage, i % c.stage()))
}

/// One image's sums: per pixel the reference's sum over r, g and b, and per class the error's.
#[derive(Default)]
struct Image {
    /// Per pixel, the summed channels over the reference's frames.
    sum: Vec<[f64; 3]>,
    /// Per class: pixels compared, summed absolute error, summed reference.
    err: [[f64; 3]; 5],
}

impl Image {
    /// Adds a reference frame `px`.
    fn add(&mut self, px: &[[f32; 4]]) {
        self.sum.resize(px.len(), [0.0; 3]);
        for (s, p) in self.sum.iter_mut().zip(px) {
            for c in 0..3 {
                s[c] += f64::from(p[c]);
            }
        }
    }

    /// Compares frame `px` with the mean of `n` reference frames, each pixel in the class
    /// `class` gives (`None` for the sky and entities).
    fn compare(&mut self, px: &[[f32; 4]], n: u32, class: impl Fn(usize) -> Option<usize>) {
        let n = f64::from(n.max(1));
        for (i, (s, p)) in self.sum.iter().zip(px).enumerate() {
            let Some(k) = class(i) else { continue };
            let e = &mut self.err[k];
            e[0] += 1.0;
            for c in 0..3 {
                let r = s[c] / n;
                e[1] += (f64::from(p[c]) - r).abs();
                e[2] += r.abs();
            }
        }
    }

    /// The line's words: per class the pixels, the mean error and its share of the mean.
    fn words(&self) -> String {
        let mut w = String::new();
        for (name, e) in CLASSES.iter().zip(&self.err) {
            w += &format!(
                " {name} {} px, error {:.5} ({:.3} % of the mean {:.5});",
                e[0],
                e[1] / e[0].max(1.0),
                100.0 * e[1] / e[2].max(1.0e-12),
                e[2] / e[0].max(1.0)
            );
        }
        w
    }
}

/// The light pass's key sample kinds (its b), as the sources line names them.
const KEY_KINDS: [&str; 4] = ["ray", "from the store", "cover", "none"];

/// The key slot's sources (`pair.wgsl`'s `KEY_SRC_*`), as the sources line names them.
const SLOT_SOURCES: [&str; 5] = ["mean", "record", "horizon", "fade", "none"];

/// The key slot's value and source (`pair.wgsl`'s `key_slot_decode`).
pub(super) fn key_slot_decode(y: f32) -> (f32, usize) {
    let e = 1.0 / 512.0;
    let within = |lo: f32| y >= lo - e && y <= lo + 1.0 + e;
    if within(0.0) {
        (y.clamp(0.0, 1.0), 0)
    } else if within(-2.0) {
        ((-1.0 - y).clamp(0.0, 1.0), 1)
    } else if within(2.0) {
        ((y - 2.0).clamp(0.0, 1.0), 2)
    } else if within(4.0) {
        ((y - 4.0).clamp(0.0, 1.0), 3)
    } else {
        (0.0, 4)
    }
}

/// The light pass's key sample kind of its b byte (`KEY_FROM_STORE` 64, `KEY_COVER` 96, a ray
/// 255, none 0), an index of [`KEY_KINDS`].
fn key_kind(b: u8) -> usize {
    match b {
        200.. => 0,
        48..80 => 1,
        80..112 => 2,
        _ => 3,
    }
}

/// One class's sources over the compared frames.
#[derive(Default)]
struct Sources {
    /// Hit pixels: level 0 with an axis normal, level 0 with another, a clip level's.
    normal: [u64; 3],
    /// Lighting pixels by [`KEY_KINDS`], each at level 0 and at a clip level.
    kind: [[u64; 2]; 4],
    /// Lighting pixels by [`SLOT_SOURCES`], each at level 0 and at a clip level.
    slot: [[u64; 2]; 5],
}

impl Sources {
    fn words(&self) -> String {
        let n: u64 = self.normal.iter().sum();
        let pct = |v: u64, of: u64| 100.0 * v as f64 / of.max(1) as f64;
        let mut w = format!(
            "normal (of {n} hit px): face {:.2} %, gradient, cells or mixed {:.2} %, clip {:.2} %;",
            pct(self.normal[0], n),
            pct(self.normal[1], n),
            pct(self.normal[2], n)
        );
        let l: u64 = self.kind.iter().flatten().sum();
        w += &format!(" key sample (of {l} light px, level 0 + clip):");
        for (name, k) in KEY_KINDS.iter().zip(&self.kind) {
            w += &format!(" {name} {:.2} + {:.2} %,", pct(k[0], l), pct(k[1], l));
        }
        w += " key slot:";
        for (name, k) in SLOT_SOURCES.iter().zip(&self.slot) {
            w += &format!(" {name} {:.2} + {:.2} %,", pct(k[0], l), pct(k[1], l));
        }
        w
    }
}

/// The reading's running sums.
#[derive(Default)]
pub(crate) struct Reference {
    /// The image before the upscaler, this stage.
    image: Image,
    /// The lighting grid's terms: key, sky, emissive.
    terms: [Image; 3],
    /// Per class.
    sources: [Sources; 5],
    /// The display's summed channels over the reference's frames, and the dots per compared
    /// frame.
    display: Vec<[f32; 3]>,
    dots: Vec<u32>,
    /// The mean luma of every reference frame's hit pixels: the least and the largest.
    luma: [f64; 2],
}

/// The internal pixel's class ([`CLASSES`]) of a hit at `t` voxels, `px_angle` the radians an
/// internal pixel spans and `s` level 1's switch; `None` on a miss or past the far field.
fn class_of(t: f32, px_angle: f32, s: f32) -> Option<usize> {
    if t >= 1.0e30 {
        return None;
    }
    if t >= s - BAND {
        return Some(3 + usize::from(t >= s + BAND));
    }
    let foot = 1.0 / (t.max(1.0e-3) * px_angle);
    Some(usize::from(foot <= FOOT[1]) + usize::from(foot < FOOT[0]))
}

/// The lighting grid's buffers of one frame.
struct Light {
    size: [u32; 2],
    pos: Vec<[f32; 4]>,
    pair: Vec<[f32; 4]>,
    samples: Vec<u8>,
    accum: Vec<[f32; 4]>,
}

impl Light {
    fn read(f: &svet_render::Frame, gpu: &Gpu) -> Self {
        use svet_render::debug as d;
        let (dev, q) = (&gpu.device, &gpu.queue);
        let tex = d::visibility_pair(f);
        Self {
            size: [tex.width(), tex.height()],
            pos: d::read_float(dev, q, d::light_hit_positions(f)),
            pair: d::read_float(dev, q, tex),
            samples: d::read_rgba8(dev, q, d::visibility_samples(f)),
            accum: d::read_float(dev, q, d::accumulated(f)),
        }
    }

    /// The three terms per lighting pixel as `[v, v, v, 0]` (key, sky) or rgb (emissive).
    fn terms(&self) -> [Vec<[f32; 4]>; 3] {
        let key = self
            .pair
            .iter()
            .map(|p| [key_slot_decode(p[1]).0; 4])
            .collect();
        let sky = self.pair.iter().map(|p| [p[0]; 4]).collect();
        [key, sky, self.accum.clone()]
    }

    /// The internal pixel at lighting pixel `l`'s top-left.
    fn internal(&self, l: usize, internal: [u32; 2]) -> usize {
        let (x, y) = (l as u32 % self.size[0], l as u32 / self.size[0]);
        (y * internal[1] / self.size[1] * internal[0] + x * internal[0] / self.size[0]) as usize
    }
}

/// The image before the upscaler (FSR 2's linear input, else the composite's capture, turned
/// on at the reading's first frame).
fn pre_upscale(f: &svet_render::Frame, gpu: &Gpu) -> Vec<[f32; 4]> {
    let (d, q) = (&gpu.device, &gpu.queue);
    if let Some(fsr) = f.fsr2() {
        return svet_render::debug::read_float(d, q, fsr.color_in());
    }
    svet_render::debug::composite_capture(f).map_or_else(Vec::new, |t| {
        svet_render::debug::read_rgba8(d, q, t)
            .chunks_exact(4)
            .map(|p| [0, 1, 2, 3].map(|c| f32::from(p[c]) / 255.0))
            .collect()
    })
}

/// One drawn frame, as the reading takes it.
pub(super) struct Shot<'a> {
    pub(super) records: &'a [[u16; 4]],
    pub(super) pos: &'a [[f32; 4]],
    /// Level 1's switch, voxels (0: no far field).
    pub(super) s: f32,
    /// The radians an internal pixel spans vertically.
    pub(super) px_angle: f32,
}

impl Reference {
    /// After drawn frame `frame`: the reading's step. Gives the view the next frame takes when
    /// it changes, and whether the reading is done.
    pub(super) fn step(
        &mut self,
        f: &mut svet_render::Frame,
        gpu: &Gpu,
        shot: &Shot<'_>,
        (c, from, frame): (Counts, u32, u32),
    ) -> (Option<ViewMode>, bool) {
        if frame == from && f.fsr2().is_none() {
            f.set_composite_capture(true);
        }
        let Some((stage, at)) = place(c, frame - from) else {
            return (None, true);
        };
        // With no far field (`s` 0, a cave) every hit is near.
        let s = if shot.s > 0.0 { shot.s } else { f32::MAX };
        let internal = f.internal_size();
        let refs = SETTLE..SETTLE + c.n;
        if refs.contains(&at) || at >= SETTLE + c.n {
            let px = pre_upscale(f, gpu);
            let class = |i: usize| match region(shot.records[i]) {
                4 | 5 => None,
                _ => class_of(shot.pos[i][3], shot.px_angle, s),
            };
            let shaded = stage == 0;
            let light = shaded.then(|| Light::read(f, gpu));
            if refs.contains(&at) {
                self.image.add(&px);
                let m = self.mean_luma(&px, class);
                if shaded {
                    println!("far read reference series: frame {frame}, mean luma {m:.5}");
                }
                if let Some(l) = &light {
                    for (t, v) in self.terms.iter_mut().zip(l.terms()) {
                        t.add(&v);
                    }
                    self.add_display(&f.read_rgba8());
                }
            } else {
                self.image.compare(&px, c.n, class);
                if let Some(l) = &light {
                    let lclass = |i: usize| class_of(l.pos[i][3], shot.px_angle, s);
                    for (t, v) in self.terms.iter_mut().zip(l.terms()) {
                        t.compare(&v, c.n, lclass);
                    }
                    self.count_sources(l, shot, internal, s);
                    let dots = super::far_dots::find(
                        &f.read_rgba8(),
                        (shot.records, shot.pos),
                        [f.output_size(), internal],
                        shot.s,
                        f32::from(super::far_dots::DOT_STEP),
                    );
                    self.dots.push(dots.len() as u32);
                }
            }
        }
        if at + 1 < c.stage() {
            return (None, false);
        }
        self.lines(f, shot, (stage, c, from, frame));
        let next = STAGES.get(stage + 1).copied();
        *self = Self::default();
        (Some(next.unwrap_or(ViewMode::Shaded)), next.is_none())
    }

    /// Adds a reference frame's mean luma over its hit pixels to the least and largest, and
    /// gives it.
    fn mean_luma(&mut self, px: &[[f32; 4]], class: impl Fn(usize) -> Option<usize>) -> f64 {
        let (mut sum, mut n) = (0.0f64, 0u64);
        for (i, p) in px.iter().enumerate() {
            if class(i).is_some() {
                sum += f64::from(0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]);
                n += 1;
            }
        }
        let m = sum / n.max(1) as f64;
        if self.luma == [0.0; 2] {
            self.luma = [m, m];
        }
        self.luma = [self.luma[0].min(m), self.luma[1].max(m)];
        m
    }

    fn add_display(&mut self, rgba: &[u8]) {
        self.display.resize(rgba.len() / 4, [0.0; 3]);
        for (d, p) in self.display.iter_mut().zip(rgba.chunks_exact(4)) {
            for c in 0..3 {
                d[c] += f32::from(p[c]);
            }
        }
    }

    /// Adds a compared frame's pixels to their class's sources.
    fn count_sources(&mut self, l: &Light, shot: &Shot<'_>, internal: [u32; 2], s: f32) {
        for (i, r) in shot.records.iter().enumerate() {
            let lv = region(*r);
            let Some(c) = class_of(shot.pos[i][3], shot.px_angle, s).filter(|_| lv <= 3) else {
                continue;
            };
            let k = if lv > 0 {
                2
            } else {
                let n = super::far_classes::octa16([r[0], r[1]]);
                usize::from(n.iter().all(|v| v.abs() < 0.999))
            };
            self.sources[c].normal[k] += 1;
        }
        for (li, p) in l.pos.iter().enumerate() {
            let j = l.internal(li, internal);
            let lv = region(shot.records[j]);
            let Some(c) = class_of(p[3], shot.px_angle, s).filter(|_| lv <= 3) else {
                continue;
            };
            let clip = usize::from(lv > 0);
            self.sources[c].kind[key_kind(l.samples[4 * li + 2])][clip] += 1;
            self.sources[c].slot[key_slot_decode(l.pair[li][1]).1][clip] += 1;
        }
    }

    /// The stage's lines.
    fn lines(
        &self,
        f: &svet_render::Frame,
        shot: &Shot<'_>,
        (stage, c, from, frame): (usize, Counts, u32, u32),
    ) {
        let (internal, output) = (f.internal_size(), f.output_size());
        let phases = f.settings().fsr2.phases(internal[0], output[0]);
        let view = STAGES[stage].name();
        let source = if f.fsr2().is_some() {
            "fsr2 input"
        } else {
            "composite"
        };
        println!(
            "far read reference {view} to frame {frame} (from {from}; {} + {} frames, {source} {}x{}, jitter phases {phases}, s {}, band {BAND}; reference frames' mean luma {:.5} to {:.5}):{}",
            c.n,
            c.m,
            internal[0],
            internal[1],
            shot.s,
            self.luma[0],
            self.luma[1],
            self.image.words()
        );
        if stage != 0 {
            return;
        }
        for (name, t) in ["key", "sky", "emissive"].iter().zip(&self.terms) {
            println!(
                "far read reference term {name} (lighting grid):{}",
                t.words()
            );
        }
        for (name, src) in CLASSES.iter().zip(&self.sources) {
            println!("far read reference sources ({name}): {}", src.words());
        }
        let n = c.n as f32;
        let mean: Vec<u8> = self
            .display
            .iter()
            .flat_map(|d| {
                let [r, g, b] = d.map(|v| (v / n).round() as u8);
                [r, g, b, 255]
            })
            .collect();
        let at_mean = super::far_dots::find(
            &mean,
            (shot.records, shot.pos),
            [output, internal],
            shot.s,
            f32::from(super::far_dots::DOT_STEP),
        );
        let total: u32 = self.dots.iter().sum();
        println!(
            "far read reference dots (step {}): the display's mean over {} frames {}; single frames {total} over {} ({:.1} a frame), per frame {:?}",
            super::far_dots::DOT_STEP,
            c.n,
            at_mean.len(),
            self.dots.len(),
            total as f32 / self.dots.len().max(1) as f32,
            self.dots
        );
    }
}

impl super::Run {
    /// The unwritten reading's step after drawn frame `frame` (`--far-read unwritten,FROM`,
    /// Plan 0142 Phase 1): from `from` on, the hit pixels whose band normal waits on its
    /// surface cells (the hook's mark, `-(1, 1, 1) / sqrt 3`) among the frame's level-0 hits,
    /// and the store's counts, one line a frame.
    pub(super) fn unwritten_step(&mut self, gpu: &Gpu, from: u32, frame: u32) {
        if frame < from {
            return;
        }
        let Some(gfx) = self.gfx.as_ref() else { return };
        let records = svet_render::debug::read_rgba16u(
            &gpu.device,
            &gpu.queue,
            svet_render::debug::hit_records(&gfx.frame),
        );
        let near: Vec<&[u16; 4]> = records.iter().filter(|r| region(**r) == 0).collect();
        let marked = near
            .iter()
            .filter(|r| {
                let n = super::far_classes::octa16([r[0], r[1]]);
                n.iter().all(|v| (v + 3f32.sqrt().recip()).abs() < 1e-3)
            })
            .count();
        let st = svet_render::debug::surface_stats(&gfx.mirror);
        println!(
            "far read unwritten: frame {frame}: {marked} of {} level-0 hit px wait on their cells; \
             store {st:?}",
            near.len()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The counts parse as N and M after FROM, and the stages tile the frames after FROM.
    #[test]
    fn the_counts_parse_and_the_stages_tile() {
        assert_eq!(Counts::parse("8"), Some(Counts { n: 8, m: 16 }));
        assert_eq!(Counts::parse("8,2"), Some(Counts { n: 8, m: 2 }));
        assert_eq!(Counts::parse("0"), None);
        assert_eq!(Counts::parse("8,2,1"), None);
        let c = Counts { n: 8, m: 2 };
        assert_eq!(c.frames(), 3 * (SETTLE + 10));
        assert_eq!(place(c, 0), Some((0, 0)));
        assert_eq!(place(c, c.stage()), Some((1, 0)));
        assert_eq!(place(c, c.frames() - 1), Some((2, c.stage() - 1)));
        assert_eq!(place(c, c.frames()), None);
    }

    /// The key slot decodes as `pair.wgsl` encodes it: a mean in 0 to 1, a record's value
    /// at `-1 - v`, the horizon's at `2 + v`, a fade's at `4 + v`, between ranges none.
    #[test]
    fn the_key_slot_decodes_each_source() {
        assert_eq!(key_slot_decode(0.25), (0.25, 0));
        assert_eq!(key_slot_decode(-1.75), (0.75, 1));
        assert_eq!(key_slot_decode(2.5), (0.5, 2));
        assert_eq!(key_slot_decode(4.125), (0.125, 3));
        assert_eq!(key_slot_decode(1.5).1, 4);
    }

    /// The error is the summed absolute difference over r, g and b against the reference's
    /// mean, per class; pixels with no class are left out.
    #[test]
    fn the_error_is_against_the_mean_per_class() {
        let mut im = Image::default();
        im.add(&[[1.0, 0.0, 0.0, 0.0], [0.5; 4]]);
        im.add(&[[3.0, 0.0, 0.0, 0.0], [0.5; 4]]);
        im.compare(&[[1.0, 1.0, 0.0, 0.0], [0.0; 4]], 2, |i| {
            (i == 0).then_some(1)
        });
        assert_eq!(im.err[1], [1.0, 2.0, 2.0]);
        assert_eq!(im.err[0], [0.0; 3]);
    }

    /// Near hits split by the voxel's footprint at the class bounds; the band and the far field
    /// by `t` about the switch; a miss has no class.
    #[test]
    fn the_classes_split_near_by_footprint() {
        // A pixel spans 1/100 radian: a voxel spans 8 px at t 12.5 and 2 px at t 50.
        let a = 0.01;
        assert_eq!(class_of(10.0, a, 864.0), Some(0));
        assert_eq!(class_of(12.5, a, 864.0), Some(1));
        assert_eq!(class_of(49.0, a, 864.0), Some(1));
        assert_eq!(class_of(51.0, a, 864.0), Some(2));
        assert_eq!(class_of(800.0, a, 864.0), Some(3));
        assert_eq!(class_of(928.0, a, 864.0), Some(4));
        assert_eq!(class_of(f32::MAX, a, 864.0), None);
    }
}
