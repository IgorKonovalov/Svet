//! The far field's readings in the fly-through (feature `far-read`; ADR-0028, ADR-0095, Plan
//! 0033): `--far-read` takes them from the frames it names: the change between frames per
//! region, the two draws' agreement, the steps and fragments of the far pixels, and the split
//! of the still change into its sources.

use super::Run;
use super::far::{far_levels, switch_t};
use crate::cli::flags::Parsing;
use crate::cli::table::Flag;
use svet_app::Gpu;
use svet_render::FarDraw;

/// What `--far-read` reads, from run frame `from` on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FarRead {
    /// The display's change between consecutive frames by region of the hit under it, and the
    /// key light's visibility at far pixels against the frame one jitter cycle on.
    Still(u32),
    /// The far pixels' `t` under the draw, then under the other at the next frame.
    Agree(u32),
    /// The far pixels' steps from the steps view and the raster pass's fragments.
    Steps(u32),
    /// The still reading per region by distance under each draw with one source of change
    /// held still at a time ([`Source`]), and FSR 2's history at the far pixels.
    Split(u32),
}

impl FarRead {
    /// `KIND,FROM`: `still`, `agree`, `steps` or `split`, and the first frame read.
    pub(crate) fn parse(v: &str) -> Option<Self> {
        let (kind, from) = v.split_once(',')?;
        let from = from.trim().parse().ok()?;
        match kind {
            "still" => Some(Self::Still(from)),
            "agree" => Some(Self::Agree(from)),
            "steps" => Some(Self::Steps(from)),
            "split" => Some(Self::Split(from)),
            _ => None,
        }
    }

    fn from(self) -> u32 {
        match self {
            Self::Still(f) | Self::Agree(f) | Self::Steps(f) | Self::Split(f) => f,
        }
    }
}

/// `--far-read`.
pub(crate) fn far_read_flag() -> Flag<Parsing> {
    Flag::value(
        &["--far-read"],
        "still|agree|steps|split,FROM",
        "a far field reading from run frame FROM to the last",
        |p: &mut Parsing, v| {
            p.args.far_read = Some(
                FarRead::parse(v.text).ok_or_else(|| v.takes("still|agree|steps|split,FROM"))?,
            );
            Ok(())
        },
    )
}

/// The agreement reading's second draw.
fn other_draw(draw: FarDraw) -> FarDraw {
    if draw == FarDraw::March {
        FarDraw::Raster
    } else {
        FarDraw::March
    }
}

/// A reading's running sums.
#[derive(Default)]
pub(crate) struct FarReading {
    /// The last display frame, its hit levels per display pixel (4 for a miss, 5 an entity).
    last: Option<(Vec<u8>, Vec<u8>)>,
    /// Per region (levels 0 to 3, sky, entity): pixel pairs and those changing by more than 2.
    pairs: [[u64; 2]; 6],
    /// The far pixels' `t` and level at the agreement's first frame, or the key visibility at
    /// the still reading's first frame.
    first: Option<Vec<(f32, u8)>>,
    /// The far pixels' steps.
    steps: Vec<u8>,
    fragments: Vec<u64>,
    /// The split reading's state from its first frame on.
    split: Option<Split>,
    done: bool,
}

/// The region of hit record `r`'s pixel: its level, 4 for a miss, 5 for an entity.
fn region(r: [u16; 4]) -> u8 {
    let flags = u32::from(r[3]);
    if flags & 1 == 0 {
        4
    } else if flags & 32 != 0 {
        5
    } else {
        ((flags >> 7) & 3) as u8
    }
}

impl FarReading {
    /// The steps reading's frame: the far pixels' steps from the steps view's `layers`, the
    /// raster pass's fragments, and the line at the `last` frame.
    fn steps_frame(
        &mut self,
        f: &svet_render::Frame,
        records: &[[u16; 4]],
        layers: &[[f32; 4]],
        from: u32,
        last: bool,
    ) {
        for (l, rec) in layers.iter().zip(records) {
            if (1..4).contains(&region(*rec)) {
                self.steps.push(l[0] as u8);
            }
        }
        self.fragments.push(f.far_raster_reading().fragments);
        if !last {
            return;
        }
        self.steps.sort_unstable();
        let n = self.steps.len().max(1);
        let mean = self.steps.iter().map(|&s| f64::from(s)).sum::<f64>() / n as f64;
        let p99 = self.steps.get(n * 99 / 100).copied().unwrap_or(0);
        self.fragments.sort_unstable();
        let frag = self
            .fragments
            .get(self.fragments.len() / 2)
            .copied()
            .unwrap_or(0);
        println!(
            "far read steps from {from}: far pixel samples {}, steps mean {mean:.1} p99 {p99} (255 clamps); raster {:?}, fragments median {frag}",
            self.steps.len(),
            f.far_raster_reading()
        );
        self.done = true;
    }
}

/// The frame pairs the still reading compares.
const STILL_PAIRS: u32 = 64;

const REGIONS: [&str; 6] = ["level 0", "level 1", "level 2", "level 3", "sky", "entity"];

impl Run {
    /// After drawn frame `frame`: the `--far-read` reading's step, and its line after the
    /// run's last frame.
    pub(crate) fn far_read_step(&mut self, gpu: &Gpu, frame: u32) {
        let (Some(read), Some(gfx)) = (self.args.far_read, self.gfx.as_mut()) else {
            return;
        };
        let last = self.args.frames.map_or(u32::MAX, |n| n.saturating_sub(1));
        if frame < read.from() || self.far_reading.done {
            return;
        }
        if let FarRead::Split(from) = read {
            self.split_step(gpu, frame - from);
            return;
        }
        let (device, queue) = (&gpu.device, &gpu.queue);
        let f = &mut gfx.frame;
        let records =
            svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(f));
        let internal = f.internal_size();
        let r = &mut self.far_reading;
        match read {
            FarRead::Still(from) => {
                let output = f.output_size();
                let display = f.read_rgba8();
                let levels: Vec<u8> = (0..output[1])
                    .flat_map(|y| (0..output[0]).map(move |x| (x, y)))
                    .map(|(x, y)| {
                        let ix = ((x as f32 + 0.5) * internal[0] as f32 / output[0] as f32) as u32;
                        let iy = ((y as f32 + 0.5) * internal[1] as f32 / output[1] as f32) as u32;
                        region(records[(iy * internal[0] + ix) as usize])
                    })
                    .collect();
                if let Some((prev, _)) = &r.last {
                    for (i, l) in levels.iter().enumerate() {
                        let d = (0..3)
                            .map(|c| display[4 * i + c].abs_diff(prev[4 * i + c]))
                            .max()
                            .unwrap_or(0);
                        let p = &mut r.pairs[usize::from(*l)];
                        p[0] += 1;
                        p[1] += u64::from(d > 2);
                    }
                }
                r.last = Some((display, levels));
                // The key light's visibility (the light pass's samples, g) at far pixels,
                // against the frame one jitter cycle on.
                let cycle = f.settings().fsr2.phases(internal[0], output[0]);
                if frame == from || frame == from + cycle {
                    // The samples are at the light passes' resolution; each takes the region
                    // of the hit under its top-left internal pixel.
                    let tex = svet_render::debug::visibility_samples(f);
                    let [vw, vh] = [tex.width(), tex.height()];
                    let vis = svet_render::debug::read_rgba8(device, queue, tex);
                    let now: Vec<(f32, u8)> = (0..vw * vh)
                        .map(|i| {
                            let (x, y) = (i % vw * internal[0] / vw, i / vw * internal[1] / vh);
                            let rec = records[(y * internal[0] + x) as usize];
                            (f32::from(vis[4 * i as usize + 1]), region(rec))
                        })
                        .collect();
                    if let Some(first) = r.first.take() {
                        let (mut far, mut differ) = (0u64, 0u64);
                        for (a, b) in first.iter().zip(&now) {
                            if (1..4).contains(&a.1) || (1..4).contains(&b.1) {
                                far += 1;
                                differ += u64::from(a != b);
                            }
                        }
                        println!(
                            "far read key: {differ} of {far} far pixels' key visibility differ between frames {from} and {}",
                            from + cycle
                        );
                    } else {
                        r.first = Some(now);
                    }
                }
                if frame >= from + STILL_PAIRS {
                    let mut line = format!("far read still from {from}:");
                    for (name, p) in REGIONS.iter().zip(r.pairs) {
                        if p[0] > 0 {
                            line += &format!(
                                " {name} {:.4} % of {}",
                                100.0 * p[1] as f64 / p[0] as f64,
                                p[0]
                            );
                        }
                    }
                    println!("{line}");
                    r.done = true;
                }
            }
            FarRead::Agree(from) => {
                let layers =
                    svet_render::debug::read_rgba16f(device, queue, svet_render::debug::layers(f));
                let pos = svet_render::debug::read_rgba32f(
                    device,
                    queue,
                    svet_render::debug::hit_positions(f),
                );
                let now: Vec<(f32, u8)> = pos
                    .iter()
                    .zip(&records)
                    .map(|(p, rec)| (p[3], region(*rec)))
                    .collect();
                if let Some(first) = r.first.take() {
                    let (mut far, mut agree, mut hit_one) = (0u64, 0u64, 0u64);
                    for (a, b) in first.iter().zip(&now) {
                        let fa = (1..4).contains(&a.1);
                        let fb = (1..4).contains(&b.1);
                        if !fa && !fb {
                            continue;
                        }
                        far += 1;
                        if a.1 == 4 || b.1 == 4 {
                            hit_one += 1;
                            continue;
                        }
                        let cell = f32::from(1u16 << a.1.max(b.1).min(3));
                        agree += u64::from((a.0 - b.0).abs() <= cell);
                    }
                    r.steps_frame(f, &[], &[], from, true);
                    println!(
                        "far read agree at {from}: {:.3} % of {far} far pixels within a cell ({hit_one} hit under one draw only), {} then {}",
                        100.0 * agree as f64 / far.max(1) as f64,
                        self.args.far_draw.name(),
                        other_draw(self.args.far_draw).name()
                    );
                    r.done = true;
                } else {
                    r.first = Some(now);
                    r.steps_frame(f, &records, &layers, from, false);
                    let other = other_draw(self.args.far_draw);
                    let levels = far_levels(self.args.profile);
                    f.set_far_field(other, switch_t(self.args.residency.r_full, levels));
                }
            }
            FarRead::Split(_) => {}
            FarRead::Steps(from) => {
                let layers =
                    svet_render::debug::read_rgba16f(device, queue, svet_render::debug::layers(f));
                r.steps_frame(f, &records, &layers, from, frame >= last);
            }
        }
    }
}

/// A source of the far pixels' change the split reading holds still, one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// Nothing held: the control.
    Base,
    /// FSR 2's jitter at one phase.
    Jitter,
    /// No upscaler: the frame renders at its output size, with no FSR 2 history.
    Upscaler,
    /// The lighting passes at the internal resolution.
    LightFull,
    /// A clip hit's normal +z (`LightHooks::far_normal_up`).
    Normal,
    /// A clip hit's key light visibility 1 (`LightHooks::far_lit`).
    Lit,
    /// A clip hit's material 1 (`LightHooks::far_material`).
    Material,
    /// The colour layers over the albedo off (`RenderSettings::color`): speckle, drift, the AO
    /// ramp and the grain.
    Color,
    /// The clip hit's shading inputs held, the jitter left on: [`Source::Normal`],
    /// [`Source::Lit`], [`Source::Material`] and [`Source::Color`] at once.
    Shading,
    /// Every source above held at once.
    All,
}

const SOURCES: [Source; 10] = [
    Source::Base,
    Source::Jitter,
    Source::Upscaler,
    Source::LightFull,
    Source::Normal,
    Source::Lit,
    Source::Material,
    Source::Color,
    Source::Shading,
    Source::All,
];

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Jitter => "jitter",
            Self::Upscaler => "upscaler",
            Self::LightFull => "light-full",
            Self::Normal => "normal",
            Self::Lit => "lit",
            Self::Material => "material",
            Self::Color => "color",
            Self::Shading => "shading",
            Self::All => "all",
        }
    }

    /// `base` and `hooks` with this source held.
    fn hold(
        self,
        base: &svet_render::RenderSettings,
        hooks: svet_render::settings::LightHooks,
    ) -> (
        svet_render::RenderSettings,
        svet_render::settings::LightHooks,
    ) {
        let (mut s, mut h) = (base.clone(), hooks);
        let all = self == Self::All;
        if all || self == Self::Jitter {
            s.fsr2.jitter_phases = Some(1);
        }
        if all || self == Self::Upscaler {
            s.upscaler = svet_render::settings::UpscalerChoice::Off;
        }
        if all || self == Self::LightFull {
            s.lighting_resolution = svet_render::settings::LightingResolution::Full;
        }
        let shading = all || self == Self::Shading;
        if shading || self == Self::Color {
            let c = &mut s.color;
            (c.speckle, c.drift, c.drift_octave, c.ao_ramp, c.grain) =
                (false, false, false, false, false);
        }
        h.far_normal_up |= shading || self == Self::Normal;
        h.far_lit |= shading || self == Self::Lit;
        h.far_material |= shading || self == Self::Material;
        (s, h)
    }
}

/// The draws the split reading runs, each through every source.
const SPLIT_DRAWS: [FarDraw; 2] = [FarDraw::March, FarDraw::Raster];

/// Frames a split block draws before it reads: FSR 2's and the light passes' histories refill
/// after the change of source.
const SPLIT_WARM: u32 = 60;

/// Frames of a split block: the warm-up, then [`STILL_PAIRS`] pairs.
const SPLIT_BLOCK: u32 = SPLIT_WARM + STILL_PAIRS + 1;

/// The split reading's state.
pub(crate) struct Split {
    /// The region per display pixel by the hit's distance at the first frame: the level whose
    /// switch distance `t` has passed (0 to 3), 4 a miss, 5 an entity; one mask for every block.
    mask: Vec<u8>,
    /// The frame's settings and hooks at the first frame, restored after the last block.
    base: svet_render::RenderSettings,
    hooks: svet_render::settings::LightHooks,
    /// The last display frame read in this block.
    last: Option<Vec<u8>>,
    /// Per region: pixel pairs and those changing by more than 2/255.
    pairs: [[u64; 2]; 6],
    /// FSR 2's stage codes at far pixels over the block's read frames: pixels, a new sample, a
    /// depth clip over 0.1, a lock released, the history clamped.
    stages: [u64; 5],
}

impl Run {
    /// The split reading after drawn frame `from + rel`: the mask and the first block's source
    /// at `rel` 0; each block's read frames; its line and the next block's source at its end.
    fn split_step(&mut self, gpu: &Gpu, rel: u32) {
        let blocks = (SPLIT_DRAWS.len() * SOURCES.len()) as u32;
        if rel == 0 {
            self.split_start(gpu, blocks);
            self.split_source(gpu, 0);
            return;
        }
        let b = (rel - 1) / SPLIT_BLOCK;
        let at = (rel - 1) % SPLIT_BLOCK;
        if b >= blocks || at < SPLIT_WARM {
            return;
        }
        self.split_read(gpu);
        if at + 1 == SPLIT_BLOCK {
            let draw = SPLIT_DRAWS[b as usize / SOURCES.len()];
            let source = SOURCES[b as usize % SOURCES.len()];
            let split = self.far_reading.split.as_mut().expect("split started");
            println!("{}", split_line(split, draw, source));
            split.last = None;
            split.pairs = [[0; 2]; 6];
            split.stages = [0; 5];
            if b + 1 < blocks {
                self.split_source(gpu, b as usize + 1);
            } else {
                self.split_end(gpu);
            }
        }
    }

    /// The mask from the drawn frame, and the frame's settings and hooks kept.
    fn split_start(&mut self, gpu: &Gpu, blocks: u32) {
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let f = &gfx.frame;
        let records =
            svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(f));
        let pos =
            svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(f));
        let switch = switch_t(self.args.residency.r_full, far_levels(self.args.profile));
        let [internal, output] = [f.internal_size(), f.output_size()];
        let mask = (0..output[1])
            .flat_map(|y| (0..output[0]).map(move |x| (x, y)))
            .map(|(x, y)| {
                let ix = ((x as f32 + 0.5) * internal[0] as f32 / output[0] as f32) as u32;
                let iy = ((y as f32 + 0.5) * internal[1] as f32 / output[1] as f32) as u32;
                let i = (iy * internal[0] + ix) as usize;
                match region(records[i]) {
                    r @ (4 | 5) => r,
                    _ => switch[..3].iter().filter(|&&s| pos[i][3] >= s).count() as u8,
                }
            })
            .collect::<Vec<u8>>();
        let mut px = [0u64; 6];
        for &m in &mask {
            px[usize::from(m)] += 1;
        }
        println!(
            "far read split: mask by distance (switch {switch:?}) pixels per region {px:?}; {blocks} blocks of {SPLIT_BLOCK} frames, the last at frame {}",
            blocks * SPLIT_BLOCK
        );
        self.far_reading.split = Some(Split {
            mask,
            base: f.settings(),
            hooks: self.modes.diag.hooks,
            last: None,
            pairs: [[0; 2]; 6],
            stages: [0; 5],
        });
    }

    /// Sets block `b`'s draw and source; FSR 2 (when on) writes its stage codes.
    fn split_source(&mut self, gpu: &Gpu, b: usize) {
        let (Some(split), Some(gfx)) = (self.far_reading.split.as_ref(), self.gfx.as_mut()) else {
            return;
        };
        let draw = SPLIT_DRAWS[b / SOURCES.len()];
        let (settings, hooks) = SOURCES[b % SOURCES.len()].hold(&split.base, split.hooks);
        self.modes.diag.hooks = hooks;
        gfx.apply(|s| *s = settings);
        let switch = switch_t(self.args.residency.r_full, far_levels(self.args.profile));
        gfx.frame.set_far_field(draw, switch);
        if let Some(x) = gfx.frame.fsr2_mut() {
            x.set_debug(&gpu.device, true);
            x.set_debug_stages(true);
        }
    }

    /// One read frame: the display's change against the last read frame per region of the
    /// mask, and FSR 2's stage codes at the far pixels.
    fn split_read(&mut self, gpu: &Gpu) {
        let (Some(split), Some(gfx)) = (self.far_reading.split.as_mut(), self.gfx.as_mut()) else {
            return;
        };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let display = gfx.frame.read_rgba8();
        if let Some(prev) = &split.last {
            for (i, &m) in split.mask.iter().enumerate() {
                let d = (0..3)
                    .map(|c| display[4 * i + c].abs_diff(prev[4 * i + c]))
                    .max()
                    .unwrap_or(0);
                let p = &mut split.pairs[usize::from(m)];
                p[0] += 1;
                p[1] += u64::from(d > 2);
            }
        }
        split.last = Some(display);
        if let Some(x) = gfx.frame.fsr2() {
            let codes = svet_render::debug::read_r32i(device, queue, x.history_weight());
            for (c, &m) in codes.iter().zip(&split.mask) {
                if !(1..4).contains(&m) {
                    continue;
                }
                let Some(st) = svet_render::debug::Fsr2Stage::decode(f32::from_bits(*c as u32))
                else {
                    continue;
                };
                let s = &mut split.stages;
                s[0] += 1;
                s[1] += u64::from(st.new_sample);
                s[2] += u64::from(st.depth_clip > 0.1);
                s[3] += u64::from(st.released);
                s[4] += u64::from(st.clamped);
            }
        }
    }

    /// Restores the frame's settings, hooks and draw.
    fn split_end(&mut self, gpu: &Gpu) {
        let (Some(split), Some(gfx)) = (self.far_reading.split.as_ref(), self.gfx.as_mut()) else {
            return;
        };
        self.modes.diag.hooks = split.hooks;
        let base = split.base.clone();
        gfx.apply(|s| *s = base);
        let switch = switch_t(self.args.residency.r_full, far_levels(self.args.profile));
        gfx.frame.set_far_field(self.args.far_draw, switch);
        if let Some(x) = gfx.frame.fsr2_mut() {
            x.set_debug_stages(false);
            x.set_debug(&gpu.device, false);
        }
        self.far_reading.done = true;
        println!("far read split: done");
    }
}

/// A block's line: per region the share of pixel pairs changing by more than 2/255 and the
/// region's pixels a frame; FSR 2's stages as shares of the far pixels' read frames.
fn split_line(split: &Split, draw: FarDraw, source: Source) -> String {
    let mut line = format!("far read split {} {}:", draw.name(), source.name());
    for (name, p) in REGIONS.iter().zip(split.pairs) {
        if p[0] > 0 {
            line += &format!(
                " {name} {:.3} % ({} px)",
                100.0 * p[1] as f64 / p[0] as f64,
                p[0] / u64::from(STILL_PAIRS)
            );
        }
    }
    let s = split.stages;
    if s[0] > 0 {
        let pc = |k: usize| 100.0 * s[k] as f64 / s[0] as f64;
        line += &format!(
            "; fsr at far pixels: new {:.2} % clip {:.2} % released {:.2} % clamped {:.2} %",
            pc(1),
            pc(2),
            pc(3),
            pc(4)
        );
    }
    line
}
