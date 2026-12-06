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
    /// The display's change between consecutive frames by region of the hit under it and by
    /// region of the hit's distance ([`distance_mask`]), the key light's visibility at far
    /// pixels against the frame one jitter cycle on, and the rest's picture at
    /// [`REST_AT`] frames on ([`rest_line`]).
    Still(u32),
    /// The far pixels' `t` under the draw, then under the other at the next frame.
    Agree(u32),
    /// The far pixels' steps from the steps view and the raster pass's fragments.
    Steps(u32),
    /// The still reading per region by distance under each draw with one source of change
    /// held still at a time ([`Source`]), and FSR 2's history at the far pixels.
    Split(u32),
    /// The split reading over [`RESIDUAL`]: the clip hit's shading held, then one more
    /// source held at a time on top of it.
    Residual(u32),
    /// The split reading over [`NORMALS`]: the shading normals' levers and their controls.
    Normals(u32),
    /// `LookSettings::far_filter` at `plane` from the frame on, nothing read: a timed run's arm.
    Plane(u32),
    /// The seam at level 1's start ([`super::far_seam`]), and the dissolve's band and ramp in
    /// voxels when given (`seam,FROM,BAND,RAMP`; the frame's from frame 1 on).
    Seam(u32, Option<[u16; 2]>),
}

impl FarRead {
    /// `KIND,FROM`: `still`, `agree`, `steps` or `split`, and the first frame read;
    /// `seam,FROM,BAND,RAMP` also sets the dissolve's widths.
    pub(crate) fn parse(v: &str) -> Option<Self> {
        let (kind, from) = v.split_once(',')?;
        if kind == "seam"
            && let Some((from, widths)) = from.split_once(',')
        {
            let (band, ramp) = widths.split_once(',')?;
            let w = [band.trim().parse().ok()?, ramp.trim().parse().ok()?];
            return Some(Self::Seam(from.trim().parse().ok()?, Some(w)));
        }
        let from = from.trim().parse().ok()?;
        match kind {
            "still" => Some(Self::Still(from)),
            "agree" => Some(Self::Agree(from)),
            "steps" => Some(Self::Steps(from)),
            "split" => Some(Self::Split(from)),
            "residual" => Some(Self::Residual(from)),
            "normals" => Some(Self::Normals(from)),
            "plane" => Some(Self::Plane(from)),
            "seam" => Some(Self::Seam(from, None)),
            _ => None,
        }
    }

    fn from(self) -> u32 {
        match self {
            Self::Still(f)
            | Self::Agree(f)
            | Self::Steps(f)
            | Self::Split(f)
            | Self::Residual(f)
            | Self::Normals(f)
            | Self::Plane(f)
            | Self::Seam(f, _) => f,
        }
    }
}

/// `--far-read`.
pub(crate) fn far_read_flag() -> Flag<Parsing> {
    Flag::value(
        &["--far-read"],
        "still|agree|steps|split|residual|normals|plane|seam,FROM[,BAND,RAMP]",
        "a far field reading from run frame FROM to the last",
        |p: &mut Parsing, v| {
            p.args.far_read = Some(FarRead::parse(v.text).ok_or_else(|| {
                v.takes("still|agree|steps|split|residual|normals|plane|seam,FROM[,BAND,RAMP]")
            })?);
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
    /// The still reading's region per display pixel by distance, from its first frame.
    mask: Vec<u8>,
    /// Per region of [`FarReading::mask`]: pixel pairs and those changing by more than 2.
    dist_pairs: [[u64; 2]; 6],
    /// The display's linear luminance summed over the [`REST_MEAN`] frames up to the rest's.
    lum_sum: Vec<f64>,
    /// The split reading's state from its first frame on.
    split: Option<Split>,
    /// The seam reading's sums.
    pub(super) seam: super::far_seam::Seam,
    done: bool,
}

/// The region of hit record `r`'s pixel: its level, 4 for a miss, 5 for an entity.
pub(super) fn region(r: [u16; 4]) -> u8 {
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
        if let FarRead::Seam(from, widths) = read {
            self.seam_step(gpu, [from, frame, last], widths);
            return;
        }
        if frame < read.from() || self.far_reading.done {
            return;
        }
        let sources: Option<&[Source]> = match read {
            FarRead::Split(_) => Some(&SOURCES),
            FarRead::Residual(_) => Some(&RESIDUAL),
            FarRead::Normals(_) => Some(&NORMALS),
            _ => None,
        };
        if let Some(sources) = sources {
            self.split_step(gpu, frame - read.from(), sources);
            return;
        }
        if let FarRead::Plane(from) = read {
            if frame == from {
                self.modes.look.far_filter = svet_render::settings::FarFilter::Plane;
            }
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
                if frame == from {
                    let switch =
                        switch_t(self.args.residency.r_full, far_levels(self.args.profile));
                    r.mask = frame_mask(f, gpu, &records, &switch);
                }
                if let Some((prev, _)) = &r.last {
                    for (i, l) in levels.iter().enumerate() {
                        let d = (0..3)
                            .map(|c| display[4 * i + c].abs_diff(prev[4 * i + c]))
                            .max()
                            .unwrap_or(0);
                        let p = &mut r.pairs[usize::from(*l)];
                        p[0] += 1;
                        p[1] += u64::from(d > 2);
                        let p = &mut r.dist_pairs[usize::from(r.mask[i])];
                        p[0] += 1;
                        p[1] += u64::from(d > 2);
                    }
                }
                r.rest_step(f, gpu, &display, [from, frame]);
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
                if frame >= from + STILL_PAIRS || frame >= last {
                    r.still_lines(from, frame);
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
            FarRead::Steps(from) => {
                let layers =
                    svet_render::debug::read_rgba16f(device, queue, svet_render::debug::layers(f));
                r.steps_frame(f, &records, &layers, from, frame >= last);
            }
            // The split, plane and seam readings returned above.
            _ => {}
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
    /// A clip hit's cell face normal, not the clip normal (`LightHooks::far_face`): the
    /// clip normal's control.
    Face,
    /// A streamed window's hit takes its face normal: the far normal's band off
    /// (`look.far_normal` 0, 0).
    NearFace,
    /// [`Source::Shading`] at Floor's render scale, 1.5.
    Scale,
    /// [`Source::Shading`] with no aerial perspective.
    Aerial,
    /// [`Source::Shading`] with no bloom.
    Bloom,
    /// [`Source::Shading`] with FSR 2's sharpening off.
    Sharp,
    /// [`Source::Shading`] with no sky rays: the sky term is the baked or held visibility's.
    Sky,
    /// [`Source::Shading`] at a manual exposure, the auto exposure's at the reading's start.
    Exposure,
    /// [`Source::Shading`] and every residual source above at once.
    Rest,
    /// [`Source::Shading`] with FSR 2's jitter at Floor's phase count (18, scale 1.5's) at
    /// the frame's own scale.
    Phases,
    /// `LookSettings::far_filter` at `plane` (Plan 0033 brief 11d).
    Plane,
}

const SOURCES: [Source; 11] = [
    Source::Base,
    Source::Face,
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
            Self::Face => "face",
            Self::NearFace => "near-face",
            Self::Scale => "scale",
            Self::Aerial => "aerial",
            Self::Bloom => "bloom",
            Self::Sharp => "sharp",
            Self::Sky => "sky",
            Self::Exposure => "exposure",
            Self::Rest => "rest",
            Self::Phases => "phases",
            Self::Plane => "plane",
        }
    }

    /// `base` and `hooks` with this source held; `exposure` is the manual exposure
    /// [`Source::Exposure`] holds.
    fn hold(
        self,
        base: &svet_render::RenderSettings,
        hooks: svet_render::settings::LightHooks,
        exposure: f32,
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
        let rest = self == Self::Rest;
        if rest || self == Self::Scale {
            s.scale = svet_render::settings::RenderScale::OneHalf;
        }
        if rest || self == Self::Aerial {
            s.aerial = false;
        }
        if rest || self == Self::Bloom {
            s.bloom_levels = 0;
        }
        if rest || self == Self::Sharp {
            s.fsr2.sharpness = 0.0;
        }
        if rest || self == Self::Sky {
            s.lighting.sky_rays = 0;
        }
        if self == Self::Phases {
            s.fsr2.jitter_phases = Some(18);
        }
        if rest || self == Self::Exposure {
            s.lighting.exposure = svet_render::exposure::Exposure::Manual(exposure);
        }
        let shading = all
            || rest
            || matches!(
                self,
                Self::Shading
                    | Self::Scale
                    | Self::Aerial
                    | Self::Bloom
                    | Self::Sharp
                    | Self::Sky
                    | Self::Exposure
                    | Self::Phases
            );
        if shading || self == Self::Color {
            let c = &mut s.color;
            (c.speckle, c.drift, c.drift_octave, c.ao_ramp, c.grain) =
                (false, false, false, false, false);
        }
        h.far_normal_up |= shading || self == Self::Normal;
        h.far_lit |= shading || self == Self::Lit;
        h.far_material |= shading || self == Self::Material;
        h.far_face |= self == Self::Face;
        if self == Self::NearFace {
            s.look.far_normal = [0.0, 0.0];
        }
        if self == Self::Plane {
            s.look.far_filter = svet_render::settings::FarFilter::Plane;
        }
        (s, h)
    }
}

/// The residual reading's sources: what still moves a far pixel under the jitter with the
/// clip hit's shading held.
const RESIDUAL: [Source; 9] = [
    Source::Shading,
    Source::Scale,
    Source::Aerial,
    Source::Bloom,
    Source::Sharp,
    Source::Sky,
    Source::Exposure,
    Source::Rest,
    Source::Phases,
];

/// The normals reading's sources: the control, the far filter's plane arm, the window's face
/// normal (its 27-count gradient's control), the clip normal off, and the jitter and the
/// upscaler for scale.
const NORMALS: [Source; 6] = [
    Source::Base,
    Source::Plane,
    Source::NearFace,
    Source::Face,
    Source::Jitter,
    Source::Upscaler,
];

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
    /// The auto exposure's value at the first frame (1 in manual or before a readout).
    exposure: f32,
    /// The last display frame read in this block.
    last: Option<Vec<u8>>,
    /// The display's size.
    output: [u32; 2],
    /// Per display pixel: the block's read pairs changing by more than 2/255.
    changes: Vec<u8>,
    /// Per region: pixel pairs and those changing by more than 2/255.
    pairs: [[u64; 2]; 6],
    /// FSR 2's stage codes at far pixels over the block's read frames: pixels, a new sample, a
    /// depth clip over 0.1, a lock released, the history clamped.
    stages: [u64; 5],
}

impl Run {
    /// The split reading after drawn frame `from + rel`: the mask and the first block's source
    /// at `rel` 0; each block's read frames; its line and the next block's source at its end.
    fn split_step(&mut self, gpu: &Gpu, rel: u32, sources: &[Source]) {
        let blocks = (SPLIT_DRAWS.len() * sources.len()) as u32;
        if rel == 0 {
            self.split_start(gpu, blocks);
            self.split_source(gpu, 0, sources);
            return;
        }
        let b = (rel - 1) / SPLIT_BLOCK;
        let at = (rel - 1) % SPLIT_BLOCK;
        if b >= blocks || at < SPLIT_WARM {
            return;
        }
        self.split_read(gpu);
        if at + 1 == SPLIT_BLOCK {
            let draw = SPLIT_DRAWS[b as usize / sources.len()];
            let source = sources[b as usize % sources.len()];
            let split = self.far_reading.split.as_mut().expect("split started");
            println!("{}", split_line(split, draw, source));
            if matches!(
                source,
                Source::Base | Source::Face | Source::NearFace | Source::Plane
            ) {
                split_images(split, draw, source);
            }
            split.changes.clear();
            split.last = None;
            split.pairs = [[0; 2]; 6];
            split.stages = [0; 5];
            if b + 1 < blocks {
                self.split_source(gpu, b as usize + 1, sources);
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
        let mask = distance_mask(&records, &pos, &switch, internal, output);
        let mut px = [0u64; 6];
        for &m in &mask {
            px[usize::from(m)] += 1;
        }
        println!(
            "far read split: mask by distance (switch {switch:?}) pixels per region {px:?}; {blocks} blocks of {SPLIT_BLOCK} frames, the last at frame {}; exposure {:?}",
            blocks * SPLIT_BLOCK,
            f.exposure_readout().map(|r| r.exposure)
        );
        self.far_reading.split = Some(Split {
            mask,
            base: f.settings(),
            hooks: self.modes.diag.hooks,
            exposure: f.exposure_readout().map_or(1.0, |r| r.exposure),
            output,
            changes: Vec::new(),
            last: None,
            pairs: [[0; 2]; 6],
            stages: [0; 5],
        });
    }

    /// Sets block `b`'s draw and source; FSR 2 (when on) writes its stage codes.
    fn split_source(&mut self, gpu: &Gpu, b: usize, sources: &[Source]) {
        let (Some(split), Some(gfx)) = (self.far_reading.split.as_ref(), self.gfx.as_mut()) else {
            return;
        };
        let draw = SPLIT_DRAWS[b / sources.len()];
        let (settings, hooks) =
            sources[b % sources.len()].hold(&split.base, split.hooks, split.exposure);
        self.modes.diag.hooks = hooks;
        hold_modes(&mut self.modes, &settings);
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
            split.changes.resize(split.mask.len(), 0);
            for (i, &m) in split.mask.iter().enumerate() {
                let d = (0..3)
                    .map(|c| display[4 * i + c].abs_diff(prev[4 * i + c]))
                    .max()
                    .unwrap_or(0);
                let p = &mut split.pairs[usize::from(m)];
                p[0] += 1;
                p[1] += u64::from(d > 2);
                split.changes[i] += u8::from(d > 2);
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
        hold_modes(&mut self.modes, &base);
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

/// Writes `s`'s fields the frame loop pushes from the modes every frame (the lighting, its
/// resolution, the look, the colour layers, the bloom's level count and the aerial) into
/// `m`, so a block's source holds past the next frame.
fn hold_modes(m: &mut crate::hud::Modes, s: &svet_render::RenderSettings) {
    m.lighting = s.lighting;
    m.resolution = s.lighting_resolution;
    m.look = s.look;
    m.color = s.color;
    m.bloom.levels = s.bloom_levels;
    m.aerial = s.aerial;
}

/// Where the split's images go: a block's last display frame and its difference image.
const SPLIT_IMAGES: &str = "target/far-split";

/// Writes the block's last display frame and its difference image (each pixel's changing
/// pairs of the block's [`STILL_PAIRS`], 0 black to all white) under [`SPLIT_IMAGES`].
fn split_images(split: &Split, draw: FarDraw, source: Source) {
    let Some(last) = &split.last else {
        return;
    };
    let [w, h] = split.output;
    let stem = format!("{SPLIT_IMAGES}/{}-{}", draw.name(), source.name());
    let diff: Vec<u8> = split
        .changes
        .iter()
        .flat_map(|&n| [(u32::from(n) * 255 / STILL_PAIRS) as u8; 3])
        .collect();
    for (name, rgb) in [("still", super::still::rgb(last, false)), ("diff", diff)] {
        let path = std::path::PathBuf::from(format!("{stem}-{name}.png"));
        match super::still::write_png(&path, &rgb, w, h) {
            Ok(()) => println!("far read split: wrote {}", path.display()),
            Err(e) => eprintln!("far read split: cannot write {}: {e}", path.display()),
        }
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

impl FarReading {
    /// The still reading's step at `frame`, its first `from`: the display's luminance summed
    /// over the [`REST_MEAN`] frames to `from + REST_AT`, then the rest's line and files there.
    fn rest_step(
        &mut self,
        f: &svet_render::Frame,
        gpu: &Gpu,
        display: &[u8],
        [from, frame]: [u32; 2],
    ) {
        let rel = frame - from;
        if rel + REST_MEAN <= REST_AT || rel > REST_AT {
            return;
        }
        let lum = linear_luminance(display);
        self.lum_sum.resize(lum.len(), 0.0);
        for (s, l) in self.lum_sum.iter_mut().zip(&lum) {
            *s += f64::from(*l);
        }
        if rel < REST_AT {
            return;
        }
        let tex = svet_render::debug::moments(f);
        let moments = svet_render::debug::read_rgba16f(&gpu.device, &gpu.queue, tex);
        let mean: Vec<f32> = self
            .lum_sum
            .iter()
            .map(|s| (s / f64::from(REST_MEAN)) as f32)
            .collect();
        let output = f.output_size();
        println!("{}", rest_line(frame, &self.mask, output, &lum, &mean));
        let light = [tex.width(), tex.height()];
        rest_dump(
            &self.mask,
            output,
            display,
            &moments,
            f.internal_size(),
            light,
        );
    }

    /// The still reading's lines from frame `from` to `frame`: the change per region by the
    /// hit's level and by its distance, with the far regions together.
    fn still_lines(&mut self, from: u32, frame: u32) {
        for (kind, pairs) in [("", self.pairs), (" by distance", self.dist_pairs)] {
            let mut line = format!("far read still{kind} from {from} to {frame}:");
            for (name, p) in REGIONS.iter().zip(pairs) {
                if p[0] > 0 {
                    line += &format!(
                        " {name} {:.4} % of {}",
                        100.0 * p[1] as f64 / p[0] as f64,
                        p[0]
                    );
                }
            }
            let far = pairs[1..4]
                .iter()
                .fold([0, 0], |a, p| [a[0] + p[0], a[1] + p[1]]);
            if far[0] > 0 {
                line += &format!(
                    "; far {:.4} % of {}",
                    100.0 * far[1] as f64 / far[0] as f64,
                    far[0]
                );
            }
            println!("{line}");
        }
        self.done = true;
    }
}

/// [`distance_mask`] of frame `f`'s hits, whose `records` are read.
fn frame_mask(f: &svet_render::Frame, gpu: &Gpu, records: &[[u16; 4]], switch: &[f32]) -> Vec<u8> {
    let pos = svet_render::debug::read_rgba32f(
        &gpu.device,
        &gpu.queue,
        svet_render::debug::hit_positions(f),
    );
    distance_mask(records, &pos, switch, f.internal_size(), f.output_size())
}

/// The region per display pixel by the distance of the hit under it: the level whose switch
/// distance `t` has passed (0 to 3), 4 a miss, 5 an entity.
fn distance_mask(
    records: &[[u16; 4]],
    pos: &[[f32; 4]],
    switch: &[f32],
    internal: [u32; 2],
    output: [u32; 2],
) -> Vec<u8> {
    (0..output[1])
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
        .collect()
}

/// Frames from the still reading's first to the rest's picture ([`rest_line`]).
const REST_AT: u32 = 30;

/// Frames whose display the rest's mean picture averages, the rest's frame the last.
const REST_MEAN: u32 = 16;

/// The display's linear luminance per pixel (sRGB decoded, Rec. 709 weights).
pub(super) fn linear_luminance(rgba: &[u8]) -> Vec<f32> {
    let lin = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    rgba.chunks_exact(4)
        .map(|p| 0.2126 * lin(p[0]) + 0.7152 * lin(p[1]) + 0.0722 * lin(p[2]))
        .collect()
}

/// Over the pixels of `mask`'s far regions (1 to 3): the mean of `lum` and its high-pass
/// energy, the mean absolute difference from its 3 x 3 box blur (the box clipped at the
/// image's edge); and the pixels.
fn rest_stats(mask: &[u8], [w, h]: [u32; 2], lum: &[f32]) -> (f64, f64, u64) {
    let (w, h) = (w as usize, h as usize);
    let (mut sum, mut hp, mut n) = (0.0f64, 0.0f64, 0u64);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !(1..4).contains(&mask[i]) {
                continue;
            }
            let (mut b, mut k) = (0.0f64, 0.0f64);
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    b += f64::from(lum[yy * w + xx]);
                    k += 1.0;
                }
            }
            sum += f64::from(lum[i]);
            hp += (f64::from(lum[i]) - b / k).abs();
            n += 1;
        }
    }
    let d = n.max(1) as f64;
    (sum / d, hp / d, n)
}

/// The rest's line at `frame`: over the far regions of `mask`, the frame's mean linear
/// luminance and high-pass energy ([`rest_stats`]), and the same of `mean`, the display's
/// luminance averaged over the [`REST_MEAN`] frames to it.
fn rest_line(frame: u32, mask: &[u8], output: [u32; 2], lum: &[f32], mean: &[f32]) -> String {
    let (m, hp, n) = rest_stats(mask, output, lum);
    let (mm, mhp, _) = rest_stats(mask, output, mean);
    format!(
        "far read rest at {frame}: far {n} px, mean luminance {m:.5}, high-pass {hp:.5}; \
         mean of {REST_MEAN} frames: mean luminance {mm:.5}, high-pass {mhp:.5}"
    )
}

/// Where the rest's files go: its frame as a PNG and raw bytes (`display.rgba`), the distance
/// mask (`mask.u8`), and per display pixel the age and the own variance of the lighting pixel
/// under it (`light.f32`, two little-endian `f32`s a pixel: the moments' z, and `m2 - m1^2`
/// less the moments' rounding as atrous.wgsl `variance` takes it).
const REST_FILES: &str = "target/far-read";

/// Writes the rest's files under [`REST_FILES`].
fn rest_dump(
    mask: &[u8],
    output: [u32; 2],
    display: &[u8],
    moments: &[[f32; 4]],
    internal: [u32; 2],
    light: [u32; 2],
) {
    let dir = std::path::Path::new(REST_FILES);
    let [w, h] = output;
    let mut light_px = Vec::with_capacity(mask.len() * 8);
    for y in 0..h {
        for x in 0..w {
            let ix = (x as f32 + 0.5) * internal[0] as f32 / w as f32;
            let iy = (y as f32 + 0.5) * internal[1] as f32 / h as f32;
            let lx = ((ix * light[0] as f32 / internal[0] as f32) as u32).min(light[0] - 1);
            let ly = ((iy * light[1] as f32 / internal[1] as f32) as u32).min(light[1] - 1);
            let m = moments[(ly * light[0] + lx) as usize];
            let v = (m[1] - m[0] * m[0] - 0.0015 * m[1]).max(0.0);
            light_px.extend_from_slice(&m[2].to_le_bytes());
            light_px.extend_from_slice(&v.to_le_bytes());
        }
    }
    let png = dir.join("rest.png");
    let written =
        super::still::write_png(&png, &super::still::rgb(display, false), w, h).and_then(|()| {
            [
                ("display.rgba", display),
                ("mask.u8", mask),
                ("light.f32", &light_px[..]),
            ]
            .into_iter()
            .try_for_each(|(name, bytes)| {
                std::fs::write(dir.join(name), bytes).map_err(|e| e.to_string())
            })
        });
    match written {
        Ok(()) => println!("far read rest: wrote {} ({w} x {h})", dir.display()),
        Err(e) => eprintln!("far read rest: cannot write {}: {e}", dir.display()),
    }
}
