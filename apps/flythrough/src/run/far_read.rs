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
    /// Per-term attribution over 16 rest + 16 pan frames from FROM (Plan 0153 Phase 1).
    Attrib(u32),
    /// Per-term attribution cycling Floor, Performance, High and Rich in one settled run
    /// (Plan 0153 Phase 1).
    AttribCycle(u32),
}

impl FarRead {
    /// `KIND,FROM`: `still`, `steps`, `shadow`, `meshes`, `census`, `attrib` or `attrib-f4`,
    /// and the first frame read.
    pub(crate) fn parse(v: &str) -> Option<Self> {
        let (kind, from) = v.split_once(',')?;
        let from = from.trim().parse().ok()?;
        match kind {
            "still" => Some(Self::Still(from)),
            "steps" => Some(Self::Steps(from)),
            "shadow" => Some(Self::Shadow(from)),
            "meshes" => Some(Self::Meshes(from)),
            "census" => Some(Self::Census(from)),
            "attrib" => Some(Self::Attrib(from)),
            "attrib-f4" => Some(Self::AttribCycle(from)),
            _ => None,
        }
    }

    fn from(self) -> u32 {
        match self {
            Self::Still(f)
            | Self::Steps(f)
            | Self::Shadow(f)
            | Self::Meshes(f)
            | Self::Census(f)
            | Self::Attrib(f)
            | Self::AttribCycle(f) => f,
        }
    }
}

/// `--far-read`.
pub(crate) fn far_read_flag() -> Flag<Parsing> {
    Flag::value(
        &["--far-read"],
        "still|steps|shadow|meshes|census|attrib|attrib-f4,FROM",
        "a far field reading from run frame FROM to the last",
        |p: &mut Parsing, v| {
            p.args.far_read = Some(FarRead::parse(v.text).ok_or_else(|| {
                v.takes("still|steps|shadow|meshes|census|attrib|attrib-f4,FROM")
            })?);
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
    /// Running state for [`FarRead::Attrib`] (Plan 0153 Phase 1).
    attrib: Option<AttribState>,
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
            gfx.mirror.far_stats()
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
        if let Some(FarRead::Attrib(from)) = self.args.far_read {
            self.attrib_driver(gpu, frame, from, false);
            return;
        }
        if let Some(FarRead::AttribCycle(from)) = self.args.far_read {
            self.attrib_driver(gpu, frame, from, true);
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
                    let switch = self.far_step.switch();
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
            // The meshes, census and attrib readings returned above.
            FarRead::Meshes(_)
            | FarRead::Census(_)
            | FarRead::Attrib(_)
            | FarRead::AttribCycle(_) => {}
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
        let far = gfx.mirror.far_stats();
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

/// Consecutive frame pairs [`FarRead::Attrib`] collects per stage.
const ATTRIB_PAIRS: u32 = 16;
/// Warm-up frames after a profile switch before rest measurement.
const ATTRIB_REST_WARMUP: u32 = 24;
/// Warm-up frames after enabling pan before pan measurement.
const ATTRIB_PAN_WARMUP: u32 = 8;
/// Slow yaw pan speed in degrees per second for [`FarRead::Attrib`].
const ATTRIB_PAN_DEG_S: f32 = 4.0;

/// One frame's internal- and output-resolution snapshots for [`FarRead::Attrib`].
struct AttribPrev {
    display: Vec<u8>,
    records: Vec<[u16; 4]>,
    direct_lum: Vec<f32>,
    accum_lum: Vec<f32>,
    filtered_lum: Vec<f32>,
    pair_sky: Vec<f32>,
    pair_key: Vec<(f32, u8)>,
    vis_sky: Vec<(f32, bool)>,
}

/// Running sums for [`FarRead::Attrib`]: `[near (level 0), far (levels 1..3)]`.
#[derive(Default)]
struct AttribState {
    prev: Option<AttribPrev>,
    disp_pairs: [[u64; 2]; 6],
    /// `[pairs, changed]` per region (`0` near, `1` far) for:
    /// 0 direct, 1 accum, 2 filtered, 3 sky_pair, 4 sky_raw, 5 sun_term,
    /// 6 hit_mat, 7 hit_norm, 8 region_flip, 9 age_reset.
    term: [[[u64; 2]; 2]; 10],
    /// `[count, lum_sum, sky_sum, key_sum, key_hi, key_lo, sky_cast]` for:
    /// 0 near, 1 far, 2 L1, 3 L2, 4 L3, 5 pre_seam, 6 dissolve, 7 post_seam.
    bands: [[f64; 7]; 8],
    /// Display linear luminance `[count, lum_sum]` for the same 8 bands.
    disp_bands: [[f64; 2]; 8],
    /// Per-pass GPU time sums in ms (aligned with `FRAME_PASSES`) and sample count.
    pass_sum: Vec<f64>,
    pass_n: u64,
    frames: u32,
    /// Multi-stage driver state: saved starting yaw, profile step, pan flag, stage start frame.
    base_yaw: Option<f32>,
    step: u32,
    pan: bool,
    stage_from: u32,
}

impl Run {
    /// Drives rest + slow-yaw-pan attribution (and optional F4 profile cycling over Floor,
    /// Performance, High, Rich) inside one settled run (Plan 0153 Phase 1).
    fn attrib_driver(&mut self, gpu: &Gpu, frame: u32, from: u32, cycle: bool) {
        if self.far_reading.done {
            return;
        }
        let base_yaw = self.fly.camera.yaw;
        let st = self.far_reading.attrib.get_or_insert_with(|| AttribState {
            base_yaw: Some(base_yaw),
            stage_from: from,
            ..AttribState::default()
        });
        let stage_from = st.stage_from;
        if frame < stage_from {
            return;
        }
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        let records = svet_render::debug::read_rgba16u(
            &gpu.device,
            &gpu.queue,
            svet_render::debug::hit_records(&gfx.frame),
        );
        let switch = self.far_step.switch();
        let pass_ms = self.hud.pass_ms.as_deref();
        let profile = self.args.profile.name();
        let mode = if st.pan { "pan4" } else { "rest" };
        let finished = st.sample_frame(
            &gfx.frame, gpu, &records, switch, pass_ms, profile, mode, stage_from, frame,
        );
        if !finished {
            return;
        }
        let saved_yaw = st.base_yaw.unwrap_or(base_yaw);
        if !st.pan {
            st.reset_accum(true, frame + 1 + ATTRIB_PAN_WARMUP);
            self.fly.camera.yaw = saved_yaw;
            self.modes.pan = Some(crate::hud::Pan::new(
                ATTRIB_PAN_DEG_S,
                crate::app::ms_since(self.start),
            ));
            return;
        }
        self.modes.pan = None;
        self.fly.camera.yaw = saved_yaw;
        let max_steps = if cycle { 4 } else { 1 };
        if st.step + 1 >= max_steps {
            self.far_reading.done = true;
            self.args.frames = Some(frame + 1);
            return;
        }
        st.step += 1;
        let next_step = st.step;
        st.reset_accum(false, frame + 1 + ATTRIB_REST_WARMUP);
        // Floor -> (skip Portable) -> Performance -> High -> Rich.
        self.cycle_profile();
        if next_step == 1 && self.args.profile == svet_render::Profile::Portable {
            self.cycle_profile();
        }
    }
}

impl AttribState {
    fn reset_accum(&mut self, pan: bool, stage_from: u32) {
        self.prev = None;
        self.disp_pairs = [[0; 2]; 6];
        self.term = [[[0; 2]; 2]; 10];
        self.bands = [[0.0; 7]; 8];
        self.disp_bands = [[0.0; 2]; 8];
        self.pass_sum.clear();
        self.pass_n = 0;
        self.frames = 0;
        self.pan = pan;
        self.stage_from = stage_from;
    }

    #[allow(clippy::too_many_arguments, reason = "diagnostic reading step")]
    fn sample_frame(
        &mut self,
        f: &svet_render::Frame,
        gpu: &Gpu,
        records: &[[u16; 4]],
        switch: [f32; 4],
        pass_ms: Option<&[f64]>,
        profile: &str,
        mode: &str,
        from: u32,
        frame: u32,
    ) -> bool {
        let (device, queue) = (&gpu.device, &gpu.queue);
        let output = f.output_size();
        let internal = f.internal_size();
        let display = f.read_rgba8();
        let disp_lum = linear_luminance(&display);
        let pos =
            svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(f));
        let direct = svet_render::debug::read_rgba16f(
            device,
            queue,
            svet_render::debug::direct_accumulated(f),
        );
        let accum =
            svet_render::debug::read_rgba16f(device, queue, svet_render::debug::accumulated(f));
        let filtered =
            svet_render::debug::read_rgba16f(device, queue, svet_render::debug::filtered(f));
        let pair =
            svet_render::debug::read_rgba16f(device, queue, svet_render::debug::visibility_pair(f));
        let vis = svet_render::debug::read_rgba8(
            device,
            queue,
            svet_render::debug::visibility_samples(f),
        );
        let moments =
            svet_render::debug::read_rgba16f(device, queue, svet_render::debug::moments(f));
        let direct_lum: Vec<f32> = direct.iter().map(|&c| rgb_lum(c)).collect();
        let accum_lum: Vec<f32> = accum.iter().map(|&c| rgb_lum(c)).collect();
        let filtered_lum: Vec<f32> = filtered.iter().map(|&c| rgb_lum(c)).collect();
        let pair_sky: Vec<f32> = pair.iter().map(|c| c[0]).collect();
        let pair_key: Vec<(f32, u8)> = pair.iter().map(|c| decode_key_slot(c[1])).collect();
        let vis_sky: Vec<(f32, bool)> = vis
            .chunks_exact(4)
            .map(|p| (f32::from(p[0]) / 255.0, p[3] > 127))
            .collect();
        self.frames += 1;
        if let Some(ms) = pass_ms {
            if self.pass_sum.len() < ms.len() {
                self.pass_sum.resize(ms.len(), 0.0);
            }
            for (s, &v) in self.pass_sum.iter_mut().zip(ms) {
                *s += v;
            }
            self.pass_n += 1;
        }
        let s0 = switch[0];
        let mut add_disp = |idx: usize, l: f32| {
            self.disp_bands[idx][0] += 1.0;
            self.disp_bands[idx][1] += f64::from(l);
        };
        for y in 0..output[1] {
            for x in 0..output[0] {
                let oi = (y * output[0] + x) as usize;
                let ix = ((x as f32 + 0.5) * internal[0] as f32 / output[0] as f32) as u32;
                let iy = ((y as f32 + 0.5) * internal[1] as f32 / output[1] as f32) as u32;
                let ii = (iy * internal[0] + ix) as usize;
                let reg = region(records[ii]);
                if reg == 0 {
                    add_disp(0, disp_lum[oi]);
                } else if (1..4).contains(&reg) {
                    add_disp(1, disp_lum[oi]);
                    add_disp(usize::from(reg) + 1, disp_lum[oi]);
                }
                if reg < 4
                    && let Some(b) = seam_band(pos[ii][3], s0)
                {
                    add_disp(b, disp_lum[oi]);
                }
                if let Some(prev) = &self.prev {
                    let d = (0..3)
                        .map(|c| display[4 * oi + c].abs_diff(prev.display[4 * oi + c]))
                        .max()
                        .unwrap_or(0);
                    let p = &mut self.disp_pairs[usize::from(reg)];
                    p[0] += 1;
                    p[1] += u64::from(d > 2);
                }
            }
        }
        for i in 0..records.len() {
            let reg = region(records[i]);
            if reg >= 4 {
                continue;
            }
            let nf = usize::from(reg > 0);
            let mut add_band = |idx: usize| {
                let b = &mut self.bands[idx];
                b[0] += 1.0;
                b[1] += f64::from(direct_lum[i]);
                b[2] += f64::from(pair_sky[i]);
                b[3] += f64::from(pair_key[i].0);
                b[4] += f64::from(u8::from(pair_key[i].0 > 0.90));
                b[5] += f64::from(u8::from(pair_key[i].0 < 0.10));
                b[6] += f64::from(u8::from(vis_sky[i].1));
            };
            add_band(nf);
            if reg > 0 {
                add_band(usize::from(reg) + 1);
            }
            if let Some(b) = seam_band(pos[i][3], s0) {
                add_band(b);
            }
            if let Some(prev) = &self.prev {
                let preg = region(prev.records[i]);
                let mut bump = |k: usize, ch: bool| {
                    self.term[k][nf][0] += 1;
                    self.term[k][nf][1] += u64::from(ch);
                };
                bump(0, lum_changed(direct_lum[i], prev.direct_lum[i]));
                bump(1, lum_changed(accum_lum[i], prev.accum_lum[i]));
                bump(2, lum_changed(filtered_lum[i], prev.filtered_lum[i]));
                bump(3, (pair_sky[i] - prev.pair_sky[i]).abs() > 0.01);
                if vis_sky[i].1 && prev.vis_sky[i].1 {
                    bump(4, (vis_sky[i].0 - prev.vis_sky[i].0).abs() > 0.01);
                }
                bump(
                    5,
                    (pair_key[i].0 - prev.pair_key[i].0).abs() > 0.01
                        || pair_key[i].1 != prev.pair_key[i].1,
                );
                bump(6, records[i][2] != prev.records[i][2]);
                let n0 = decode_octa(records[i][0], records[i][1]);
                let n1 = decode_octa(prev.records[i][0], prev.records[i][1]);
                bump(7, n0[0] * n1[0] + n0[1] * n1[1] + n0[2] * n1[2] < 0.98);
                bump(8, reg != preg);
                bump(9, moments[i][2] < 1.5);
            }
        }
        self.prev = Some(AttribPrev {
            display,
            records: records.to_vec(),
            direct_lum,
            accum_lum,
            filtered_lum,
            pair_sky,
            pair_key,
            vis_sky,
        });
        if frame >= from + ATTRIB_PAIRS {
            attrib_print(self, profile, mode, internal, output, s0, from, frame);
            return true;
        }
        false
    }
}

fn rgb_lum(c: [f32; 4]) -> f32 {
    0.2126 * c[0].max(0.0) + 0.7152 * c[1].max(0.0) + 0.0722 * c[2].max(0.0)
}

fn lum_changed(a: f32, b: f32) -> bool {
    (a - b).abs() > 0.01f32.max(0.02 * a.max(b))
}

fn decode_key_slot(y: f32) -> (f32, u8) {
    let e = 1.0 / 512.0;
    if (-e..=1.0 + e).contains(&y) {
        return (y.clamp(0.0, 1.0), 0);
    }
    if (-2.0 - e..=-1.0 + e).contains(&y) {
        return ((-1.0 - y).clamp(0.0, 1.0), 1);
    }
    if (2.0 - e..=3.0 + e).contains(&y) {
        return ((y - 2.0).clamp(0.0, 1.0), 2);
    }
    if (4.0 - e..=5.0 + e).contains(&y) {
        return ((y - 4.0).clamp(0.0, 1.0), 3);
    }
    (0.0, 4)
}

fn decode_octa(u: u16, v: u16) -> [f32; 3] {
    let f = |x: u16| (f32::from(x as i16) / 32767.0).clamp(-1.0, 1.0);
    let (mut ox, mut oy) = (f(u), f(v));
    let oz = 1.0 - ox.abs() - oy.abs();
    if oz < 0.0 {
        let (nx, ny) = (
            (1.0 - oy.abs()) * if ox >= 0.0 { 1.0 } else { -1.0 },
            (1.0 - ox.abs()) * if oy >= 0.0 { 1.0 } else { -1.0 },
        );
        (ox, oy) = (nx, ny);
    }
    let len = (ox * ox + oy * oy + oz * oz).sqrt().max(1e-6);
    [ox / len, oy / len, oz / len]
}

fn seam_band(t: f32, s0: f32) -> Option<usize> {
    if s0 <= 0.0 {
        return None;
    }
    if t >= s0 - 256.0 && t < s0 - 128.0 {
        Some(5)
    } else if t >= s0 - 128.0 && t < s0 {
        Some(6)
    } else if t >= s0 && t < s0 + 256.0 {
        Some(7)
    } else {
        None
    }
}

fn pct(p: [u64; 2]) -> f64 {
    if p[0] == 0 {
        0.0
    } else {
        100.0 * p[1] as f64 / p[0] as f64
    }
}

#[allow(clippy::too_many_arguments, reason = "diagnostic summary formatter")]
fn attrib_print(
    st: &AttribState,
    profile: &str,
    mode: &str,
    internal: [u32; 2],
    output: [u32; 2],
    s0: f32,
    from: u32,
    frame: u32,
) {
    let far_disp = st.disp_pairs[1..4]
        .iter()
        .fold([0u64; 2], |a, p| [a[0] + p[0], a[1] + p[1]]);
    println!(
        "far read attrib profile={profile} mode={mode} internal={}x{} output={}x{} switch0={s0:.0} frames={from}..={frame}:",
        internal[0], internal[1], output[0], output[1]
    );
    println!(
        "  disp_chg%: near={:.3} far={:.3} (L1={:.3} L2={:.3} L3={:.3} sky={:.3})",
        pct(st.disp_pairs[0]),
        pct(far_disp),
        pct(st.disp_pairs[1]),
        pct(st.disp_pairs[2]),
        pct(st.disp_pairs[3]),
        pct(st.disp_pairs[4]),
    );
    let names = [
        "direct", "accum", "filtered", "sky_pair", "sky_raw", "sun_term", "hit_mat", "hit_norm",
        "reg_flip", "age_rst",
    ];
    for (k, tag) in [(0, "near"), (1, "far")] {
        let mut s = format!("  term_chg%({tag}):");
        for (i, name) in names.iter().enumerate() {
            s += &format!(" {name}={:.3}", pct(st.term[i][k]));
        }
        println!("{s}");
    }
    let bnames = [
        "near",
        "far",
        "L1",
        "L2",
        "L3",
        "pre_seam",
        "dissolve",
        "post_seam",
    ];
    for (i, name) in bnames.iter().enumerate() {
        let db = st.disp_bands[i];
        let b = st.bands[i];
        let dn = db[0].max(1.0);
        let n = b[0].max(1.0);
        println!(
            "  band({name}): disp_lum={:.5} (px={:.0}) dir_lum={:.4} sky={:.3} key={:.3} key>0.9={:.1}% key<0.1={:.1}% sky_cast={:.1}%",
            db[1] / dn,
            db[0] / f64::from(st.frames.max(1)),
            b[1] / n,
            b[2] / n,
            b[3] / n,
            100.0 * b[4] / n,
            100.0 * b[5] / n,
            100.0 * b[6] / n,
        );
    }
    if st.pass_n > 0 {
        let d = st.pass_n as f64;
        let ms = |name: &str| {
            svet_render::FRAME_PASSES
                .iter()
                .position(|&p| p == name)
                .and_then(|i| st.pass_sum.get(i))
                .map_or(0.0, |&v| v / d)
        };
        let sum_prefix = |pre: &str| -> f64 {
            svet_render::FRAME_PASSES
                .iter()
                .enumerate()
                .filter(|(_, p)| p.starts_with(pre))
                .filter_map(|(i, _)| st.pass_sum.get(i))
                .sum::<f64>()
                / d
        };
        let total: f64 = st.pass_sum.iter().sum::<f64>() / d;
        println!(
            "  gpu_ms: total={total:.3} far_raster={:.3} hit={:.3} light={:.3} temporal={:.3} atrous={:.3} composite={:.3} fsr2={:.3} bloom={:.3}",
            ms("far raster"),
            ms("hit"),
            ms("light"),
            ms("temporal"),
            ms("atrous"),
            ms("composite"),
            sum_prefix("fsr2"),
            sum_prefix("bloom"),
        );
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
        assert_eq!(FarRead::parse("attrib,16"), Some(FarRead::Attrib(16)));
        assert_eq!(
            FarRead::parse("attrib-f4,16"),
            Some(FarRead::AttribCycle(16))
        );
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
