//! The far field's readings in the fly-through (feature `far-read`; ADR-0028, ADR-0095, Plan
//! 0033): `--far-read` takes them from the frames it names: the change between frames per
//! region and the rest's picture, the steps and fragments of the far pixels, mesh counts,
//! census counts and key shadow cells.

use super::Run;
use crate::cli::flags::Parsing;
use crate::cli::table::Flag;
use svet_app::Gpu;

/// What `--far-read` reads, from run frame `from` on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FarRead {
    /// The display's change between consecutive frames by region of the hit under it and by
    /// region of the hit's distance ([`distance_mask`]), the key light's visibility at far
    /// pixels against the frame one jitter cycle on, and the rest's picture at
    /// [`REST_AT`] frames on ([`rest_line`]).
    Still(u32),
    /// The far pixels' steps from the steps view and the raster pass's fragments.
    Steps(u32),
    /// The key light's visibility per world cell and its source ([`super::far_shadow`]), at
    /// the first frame and the last.
    Shadow(u32),
    /// At FROM, the far field's counts and, per level, its `Cells` clip chunks' quads meshed
    /// alone (as the stream workers mesh them) against meshed beside their neighbours.
    Meshes(u32),
    /// The far field's and the mirror's counts (the idle line) at the first frame from FROM on
    /// with the streamer's near jobs done and the mirror holding nothing to upload.
    Census(u32),
}

impl FarRead {
    /// `KIND,FROM`: `still`, `steps`, `shadow`, `meshes` or `census`, and the first frame read.
    pub(crate) fn parse(v: &str) -> Option<Self> {
        let (kind, from) = v.split_once(',')?;
        let from = from.trim().parse().ok()?;
        match kind {
            "still" => Some(Self::Still(from)),
            "steps" => Some(Self::Steps(from)),
            "shadow" => Some(Self::Shadow(from)),
            "meshes" => Some(Self::Meshes(from)),
            "census" => Some(Self::Census(from)),
            _ => None,
        }
    }

    fn from(self) -> u32 {
        match self {
            Self::Still(f)
            | Self::Steps(f)
            | Self::Shadow(f)
            | Self::Meshes(f)
            | Self::Census(f) => f,
        }
    }
}

/// `--far-read`.
pub(crate) fn far_read_flag() -> Flag<Parsing> {
    Flag::value(
        &["--far-read"],
        "still|steps|shadow|meshes|census,FROM",
        "a far field reading from run frame FROM to the last",
        |p: &mut Parsing, v| {
            p.args.far_read = Some(
                FarRead::parse(v.text)
                    .ok_or_else(|| v.takes("still|steps|shadow|meshes|census,FROM"))?,
            );
            Ok(())
        },
    )
}

/// A reading's running sums.
#[derive(Default)]
pub(crate) struct FarReading {
    /// The last display frame, its hit levels per display pixel (4 for a miss, 5 an entity).
    last: Option<(Vec<u8>, Vec<u8>)>,
    /// Per region (levels 0 to 3, sky, entity): pixel pairs and those changing by more than 2.
    pairs: [[u64; 2]; 6],
    /// The key visibility at the still reading's first frame.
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
    /// The sun term's pass over the run (ADR-0112): frames it ran, tiles written, the most
    /// tiles a frame.
    sun: [u64; 3],
    /// The sun term's stale causes at the last frame, for the per-frame line.
    sun_causes: svet_render::debug::SunTermCauses,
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

impl Run {
    /// The meshes reading at `frame`: at `from`, the far field's counts and the cost of
    /// meshing each `Cells` clip chunk alone; true under the meshes reading.
    fn meshes_step(&self, frame: u32) -> bool {
        let Some(FarRead::Meshes(from)) = self.args.far_read else {
            return false;
        };
        let Some(gfx) = self.gfx.as_ref().filter(|_| frame == from) else {
            return true;
        };
        let cost = svet_render::debug::far_mesh_alone_cost(&gfx.mirror, &self.world);
        println!(
            "far read meshes frame {frame}: {:?}; per level [cells chunks, quads alone, quads \
             beside] {cost:?}",
            svet_render::debug::far_stats(&gfx.mirror)
        );
        true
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

/// The change from `a` to `b` of the sun term's stale causes, each as `[near, levels]`.
pub(super) fn cause_delta(
    a: &svet_render::debug::SunTermCauses,
    b: &svet_render::debug::SunTermCauses,
) -> String {
    let d = |x: [u64; 2], y: [u64; 2]| [y[0] - x[0], y[1] - x[1]];
    format!(
        "fresh {:?}, own of a near write {:?}, own of a level write {:?}, strip of a near write {:?}, strip of a level write {:?}, turn {:?}, invalidate {:?}; writes {:?}, of them same texels {:?}",
        d(a.fresh, b.fresh),
        d(a.own[0], b.own[0]),
        d(a.own[1], b.own[1]),
        d(a.strip[0], b.strip[0]),
        d(a.strip[1], b.strip[1]),
        d(a.turn, b.turn),
        d(a.invalidate, b.invalidate),
        d(a.writes, b.writes),
        d(a.writes_same, b.writes_same),
    )
}

/// The frame pairs the still reading compares.
const STILL_PAIRS: u32 = 64;

const REGIONS: [&str; 6] = ["level 0", "level 1", "level 2", "level 3", "sky", "entity"];

impl Run {
    /// After drawn frame `frame`: the `--far-read` reading's step, and its line after the
    /// run's last frame.
    pub(crate) fn far_read_step(&mut self, gpu: &Gpu, frame: u32) {
        let last = self.args.frames.map_or(u32::MAX, |n| n.saturating_sub(1));
        if let Some(FarRead::Census(from)) = self.args.far_read {
            self.census_step(from, frame);
            return;
        }
        if self.meshes_step(frame) {
            return;
        }
        let (Some(read), Some(gfx)) = (self.args.far_read, self.gfx.as_mut()) else {
            return;
        };
        let sun = svet_render::debug::sun_term_run(&gfx.frame);
        let s = &mut self.far_reading.sun;
        s[0] += u64::from(sun.tiles > 0);
        s[1] += u64::from(sun.tiles);
        s[2] = s[2].max(u64::from(sun.tiles));
        let causes = svet_render::debug::sun_term_causes(&gfx.mirror);
        let was = std::mem::replace(&mut self.far_reading.sun_causes, causes);
        if causes != was {
            println!(
                "far read sun frame {frame}: {} tiles, {}",
                sun.tiles,
                cause_delta(&was, &causes)
            );
        }
        if frame == last {
            println!(
                "far read sun: the pass ran {} of {} frames, {} tiles ({} walks), at most {} a frame",
                s[0],
                frame + 1,
                s[1],
                s[1] * 1024,
                s[2]
            );
        }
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
                if frame == from {
                    let switch = self.far_switch;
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
                let cycle = f.settings().fsr2.phases();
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
            FarRead::Steps(from) => {
                let layers =
                    svet_render::debug::read_rgba16f(device, queue, svet_render::debug::layers(f));
                r.steps_frame(f, &records, &layers, from, frame >= last);
            }
            FarRead::Shadow(from) => {
                if frame == from || frame >= last {
                    super::far_shadow::shadow_frame(f, gpu, &records, frame);
                }
                r.done = frame >= last;
            }
            // The meshes and census readings returned above.
            FarRead::Meshes(_) | FarRead::Census(_) => {}
        }
    }

    /// The census reading's step at `frame` ([`FarRead::Census`]): the idle line at the first
    /// frame with the streamer's near jobs done and the mirror holding nothing to upload, and
    /// every 250 frames before it; it ends the run when taken.
    fn census_step(&mut self, from: u32, frame: u32) {
        if frame < from || self.far_reading.done {
            return;
        }
        let (Some(stream), Some(gfx)) = (self.stream.as_ref(), self.gfx.as_ref()) else {
            return;
        };
        let near_done = stream
            .stats
            .is_some_and(|st| st.in_flight == 0 && st.queued == 0);
        if !near_done || gfx.mirror.pending_chunks() != 0 {
            if (frame - from).is_multiple_of(250) {
                self.idle_line(frame);
                println!("far read census: waiting at frame {frame}");
            }
            return;
        }
        self.idle_line(frame);
        self.far_reading.done = true;
        self.args.frames = Some(frame + 1);
    }

    /// The streamer, mirror, far field and light queue counts at `frame`.
    fn idle_line(&self, frame: u32) {
        let (Some(stream), Some(gfx)) = (self.stream.as_ref(), self.gfx.as_ref()) else {
            return;
        };
        let st = stream
            .stats
            .map(|st| [st.in_flight, st.queued, st.queued_clip, st.clip_in_flight]);
        let far = svet_render::debug::far_stats(&gfx.mirror);
        println!(
            "far read reference: at frame {frame}: streamer [in flight, queued, clip queued, clip in flight] {st:?}, mirror pending {}, far [pending, deferred syncs] {:?}, far quads {:?} of {:?}, light queue [jobs, in view waiting, fading, coarse] {:?}; {}",
            gfx.mirror.pending_chunks(),
            far.as_ref().map(|f| [f.pending, f.deferred_syncs]),
            far.as_ref().map(|f| f.quads),
            far.as_ref().map(|f| f.pool_quads),
            self.queue
                .stats
                .map(|st| [st.jobs, st.drain_waiting, st.fading, st.coarse]),
            super::hud_lines::bins_line(&gfx.mirror)
        );
    }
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
fn linear_luminance(rgba: &[u8]) -> Vec<f32> {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The kept arms parse with their frame index and unknown or removed arms are refused.
    #[test]
    fn far_read_parses_kept_arms_and_refuses_removed_ones() {
        assert_eq!(FarRead::parse("still,10"), Some(FarRead::Still(10)));
        assert_eq!(FarRead::parse("steps,30"), Some(FarRead::Steps(30)));
        assert_eq!(FarRead::parse("shadow,8"), Some(FarRead::Shadow(8)));
        assert_eq!(FarRead::parse("meshes,30"), Some(FarRead::Meshes(30)));
        assert_eq!(FarRead::parse("census,0"), Some(FarRead::Census(0)));
        for gone in [
            "band,30",
            "fill,0",
            "fill,0,jump",
            "motion,8,pan",
            "reference,30",
            "seam,30",
        ] {
            assert_eq!(FarRead::parse(gone), None, "{gone}");
        }
    }
}
