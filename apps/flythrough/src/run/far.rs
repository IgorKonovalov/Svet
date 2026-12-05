//! The far field's spike in the fly-through (ADR-0028, ADR-0095; Plan 0033 brief 0): the clip
//! levels generated once around the spawn before streaming starts, placed in the mirror once
//! on the first frame, drawn by `--far-draw`, and the readings `--far-read` takes from the
//! frames it names: the change between frames per region, the two draws' agreement, and the
//! steps and fragments of the far pixels.

use super::Run;
use crate::cli::flags::Parsing;
use crate::cli::table::Flag;
use svet_app::Gpu;
use svet_render::{FarDraw, wgpu};
use svet_world::lod::{CLIP_LEVELS, MipRule};
use svet_world::{ChunkExtent, VoxelCoord, World, WorldSource};

/// Each level's ball radius in its clip chunks (`ClipResidency::default`'s).
pub(crate) const R_CLIP: i32 = 22;

/// The voxel heights the clip levels are generated over: every outdoor surface and its trees
/// lie inside.
const Z_VOXELS: [i64; 2] = [0, 1024];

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
}

impl FarRead {
    /// `KIND,FROM`: `still`, `agree` or `steps`, and the first frame read.
    pub(crate) fn parse(v: &str) -> Option<Self> {
        let (kind, from) = v.split_once(',')?;
        let from = from.trim().parse().ok()?;
        match kind {
            "still" => Some(Self::Still(from)),
            "agree" => Some(Self::Agree(from)),
            "steps" => Some(Self::Steps(from)),
            _ => None,
        }
    }

    fn from(self) -> u32 {
        match self {
            Self::Still(f) | Self::Agree(f) | Self::Steps(f) => f,
        }
    }
}

/// `--far-draw` and `--far-read`.
pub(crate) fn far_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--far-draw"],
            "off|march|raster",
            "the far field's draw, clip levels placed once around the spawn (outdoor) [off]",
            |p: &mut Parsing, v| {
                p.args.far_draw = svet_render::FarDraw::parse(v.text)
                    .ok_or_else(|| v.takes("off|march|raster"))?;
                Ok(())
            },
        ),
        Flag::value(
            &["--far-read"],
            "still|agree|steps,FROM",
            "a far field reading from run frame FROM to the last",
            |p: &mut Parsing, v| {
                p.args.far_read = Some(
                    crate::run::far::FarRead::parse(v.text)
                        .ok_or_else(|| v.takes("still|agree|steps,FROM"))?,
                );
                Ok(())
            },
        ),
    ]
}

/// The clip levels drawn under `profile`: two at Portable, as `docs/nfr.md` reads that adapter.
pub(crate) fn far_levels(profile: svet_render::Profile) -> u8 {
    if profile == svet_render::Profile::Portable {
        2
    } else {
        CLIP_LEVELS
    }
}

/// Where levels 1 to 3 start along a ray and the far limit, voxels: `s_k - w_k / 2` with
/// `s_1 = (r_full - 2) 64`, `s_k = (r_clip - 2) 64 2^(k - 1)` and `w_k = 64 2^(k - 1)`; the
/// limit `(r_clip - 2) 64 2^levels`, past which level `levels` is not guaranteed.
pub(crate) fn switch_t(r_full: i32, levels: u8) -> [f32; 4] {
    let s = |k: u32, r: i32| ((r - 2) * 64 * (1 << (k - 1))) as f32 - (32 << (k - 1)) as f32;
    let mut out = [f32::MAX; 4];
    out[0] = s(1, r_full);
    for k in 2..=u32::from(levels) {
        out[k as usize - 1] = s(k, R_CLIP);
    }
    out[3] = ((R_CLIP - 2) * 64 * (1 << levels)) as f32;
    out
}

/// Generates levels 1 to `levels` of `source` into `world` over the clip chunks within
/// [`R_CLIP`] of `spawn`'s on x and y and over [`Z_VOXELS`], on `threads` threads; prints the
/// counts and the wall time.
pub(crate) fn generate_far<S: WorldSource + Sync + ?Sized>(
    world: &World,
    source: &S,
    spawn: VoxelCoord,
    levels: u8,
    threads: usize,
) {
    let t = crate::now();
    let mut counts = Vec::new();
    for k in 1..=levels {
        let span = 64i64 << k;
        let c = spawn.0.map(|v| i64::from(v).div_euclid(span) as i32);
        let z = Z_VOXELS.map(|v| v.div_euclid(span) as i32);
        let extent = ChunkExtent::new(
            [c[0] - R_CLIP, c[1] - R_CLIP, z[0]],
            [c[0] + R_CLIP + 1, c[1] + R_CLIP + 1, z[1] + 1],
        );
        counts.push(world.generate_clip(k, extent, MipRule::Half, source, threads));
    }
    println!(
        "far field: generated clip chunks per level {counts:?} in {:.0} ms",
        crate::app::ms_since(t)
    );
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

/// Mirror bytes the far field adds to the reservation (the census reads 0.135 to 0.184 GB for
/// three levels).
const FAR_BUDGET: u64 = 256 << 20;

impl Run {
    /// `cfg` with the far field's level windows and records under `--far-draw`.
    pub(crate) fn far_config(
        &self,
        cfg: svet_render::GpuWorldConfig,
    ) -> svet_render::GpuWorldConfig {
        if self.args.far_draw == FarDraw::Off {
            return cfg;
        }
        let cells = self
            .world
            .clip_coords()
            .into_iter()
            .filter(|&at| {
                self.world
                    .clip(at)
                    .is_some_and(|c| matches!(*c, svet_world::lod::ClipChunk::Cells(_)))
            })
            .count();
        svet_render::GpuWorldConfig {
            budget_bytes: cfg.budget_bytes + FAR_BUDGET,
            clip_window: R_CLIP + 1,
            clip_records: cells as u32,
            ..cfg
        }
    }

    /// Places the far field on the first frame with a mirror, and sets its draw.
    pub(crate) fn far_step(&mut self, gpu: &Gpu) {
        let draw = self.args.far_draw;
        if draw == FarDraw::Off || self.far_placed {
            return;
        }
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        self.far_placed = true;
        let levels = far_levels(self.args.profile);
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let up = gfx.mirror.upload_far(
            &self.world,
            self.spawn,
            levels,
            (true, true),
            self.args
                .workers
                .unwrap_or_else(crate::setup::default_workers),
            &mut enc,
        );
        gpu.queue.submit([enc.finish()]);
        let switch = switch_t(self.args.residency.r_full, levels);
        gfx.frame.set_far_field(draw, switch);
        match up {
            Ok(up) => println!(
                "far field: draw {}, switch {switch:?}, {up:?}, frame bytes {}",
                draw.name(),
                gfx.frame.frame_bytes()
            ),
            Err(e) => {
                self.failure.set(format!("far field upload failed: {e}"));
            }
        }
    }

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
            FarRead::Steps(from) => {
                let layers =
                    svet_render::debug::read_rgba16f(device, queue, svet_render::debug::layers(f));
                r.steps_frame(f, &records, &layers, from, frame >= last);
            }
        }
    }
}
