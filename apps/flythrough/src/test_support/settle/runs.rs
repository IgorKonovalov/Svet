//! The rig's scripted runs over the level and poses: a settle run around one event, the long
//! runs over many seeds, and the wander, each reading the parts of the rig's frames.

use super::*;
use svet_render::test_support::FrameSetters;

pub fn camera_at(position: [f32; 3], yaw_deg: f32, pitch_deg: f32) -> Camera {
    Camera {
        position: position.into(),
        yaw: yaw_deg.to_radians(),
        pitch: pitch_deg.to_radians(),
        vfov: 70f32.to_radians(),
    }
}

/// A settle run: settle `SETTLE` frames, the event, then frames 1 ..= `REF.1` still, its
/// random numbers from frame index `seed` (seed k is `k * SEED_STRIDE`). Only seed 0 reads the
/// dots and writes the filmstrips.
#[expect(
    clippy::too_many_lines,
    reason = "one run's frame loop: the settle, the event and the still frames read every part in one pass"
)]
pub fn settle_run(
    level: &mut VeinLevel,
    pose: &Pose,
    setting: Setting,
    event: Event,
    seed: u32,
    strip_tag: Option<&str>,
) -> SettleReading {
    let strip_tag = strip_tag.filter(|_| seed == 0);
    let mut frame = make_frame(level, pose, setting);
    frame.set_frame_index(seed);
    let light = LightSettings::default();
    let end = dig_camera(pose, event);
    if let Event::FlyIn { pinned: true } = event {
        let o = frame.probes().origin_for(pose.position);
        frame.probes_mut().set_origin(Some(o));
    }
    // Before the event: settle, then the motion that ends on frame 0.
    let want_none = Want {
        hits: false,
        composite: false,
        moments: false,
    };
    let mut prev: Option<Pixels> = None;
    let dots_on = event.dots() && seed == 0;
    let want_dots = Want {
        hits: true,
        composite: true,
        moments: true,
    };
    match event {
        Event::FlyIn { .. } => {
            let start = Vec3::from(fly_in_start(pose));
            let to = Vec3::from(pose.position);
            let start_cam = Camera {
                position: start,
                ..end
            };
            render(level, &mut frame, &start_cam, SETTLE);
            let steps = ((to - start).length() / (FLY_IN_SPEED / 60.0)).round() as usize;
            for i in 1..=steps {
                let c = Camera {
                    position: start.lerp(to, i as f32 / steps as f32),
                    ..end
                };
                frame.render_once(&level.gpu, &c, &light);
            }
        }
        Event::Toggle | Event::Dig | Event::DigFar => render(level, &mut frame, &end, SETTLE),
        Event::Yaw { frames, degrees } => {
            let degrees = degrees as f32;
            let start = camera_at(pose.position, pose.yaw_deg - degrees, pose.pitch_deg);
            render(level, &mut frame, &start, SETTLE);
            for i in 1..=frames {
                let c = camera_at(
                    pose.position,
                    pose.yaw_deg - degrees + degrees * i as f32 / frames as f32,
                    pose.pitch_deg,
                );
                let last = i == frames;
                frame.render_once(&level.gpu, &c, &light);
                if last && dots_on {
                    prev = Some(read(level, &frame, c, want_dots));
                }
            }
        }
    }
    let want0 = if dots_on || event.is_dig() {
        want_dots
    } else {
        Want {
            moments: true,
            ..want_none
        }
    };
    let f0 = read(level, &frame, end, want0);
    if prev.is_none() && dots_on {
        prev = Some(read(level, &frame, end, want_dots));
    }
    // The event.
    match event {
        Event::Toggle => frame.set_lighting(Lighting {
            lamp: !setting.lamp,
            ..lighting(pose, setting)
        }),
        Event::Dig | Event::DigFar => {
            dig(level, &mut frame, &f0, event == Event::DigFar);
        }
        _ => {}
    }
    let mut series: Vec<Vec<Vec<f32>>> = vec![Vec::new(); PARTS.len()];
    for (k, &p) in PARTS.iter().enumerate() {
        series[k].push(f0.tiles(p));
    }
    let mut exposure = vec![f0.exposure.log2()];
    let mut window = Vec::new();
    let mut dots = Dots::default();
    let (mut rej, mut age0) = (0u64, 0u64);
    let mut floor_n = 0usize;
    let mut floor_part = [0usize; 7];
    let mut floor_age = [0usize; 5];
    let mut floor_count = 0usize;
    let mut floor_counts: Vec<f64> = Vec::new();
    let mut strip = Vec::new();
    let mut strip_exposure = Vec::new();
    let mut strip_gather = Vec::new();
    let mut strip_age = Vec::new();
    let mut strip_dots: Vec<Vec<usize>> = Vec::new();
    let mut last_full = Vec::new();
    let keep_strip = |f: usize| STRIP_FRAMES.contains(&f);
    if keep_strip(0) {
        strip.push(f0.display.clone());
        strip_exposure.push(f0.exposure);
        strip_gather.push(f0.tiles(Part::Gather));
        strip_age.push(f0.moments.iter().map(|m| m[2]).collect::<Vec<f32>>());
        strip_dots.push(Vec::new());
    }
    for f in 1..=REF.1 {
        frame.render_once(&level.gpu, &end, &light);
        if f <= 64 {
            window.push(svet_render::debug::probe_light_window(&frame));
        }
        let dot_frame = dots_on && (f <= DOT_FRAMES || f >= REF.0);
        let sampled = settle_sampled(f);
        if !(sampled || dot_frame || keep_strip(f)) {
            for s in series.iter_mut() {
                let last = s.last().expect("frame 0 read").clone();
                s.push(last);
            }
            let last = *exposure.last().expect("frame 0 read");
            exposure.push(last);
            continue;
        }
        let want = if dot_frame {
            want_dots
        } else {
            Want {
                moments: keep_strip(f),
                ..want_none
            }
        };
        let px = read(level, &frame, end, want);
        for (k, &p) in PARTS.iter().enumerate() {
            let v = if sampled {
                px.tiles(p)
            } else {
                series[k].last().expect("frame 0 read").clone()
            };
            series[k].push(v);
        }
        let e = if sampled {
            px.exposure.log2()
        } else {
            *exposure.last().expect("frame 0 read")
        };
        exposure.push(e);
        let mut fd = Vec::new();
        if dot_frame {
            let (d, bp, ba) = frame_dots(&px);
            if f <= DOT_FRAMES {
                dots.counts.push(d.len());
                for (a, b) in dots.by_part.iter_mut().zip(bp) {
                    *a += b;
                }
                for (a, b) in dots.by_age.iter_mut().zip(ba) {
                    *a += b;
                }
                let s = warp_shares(&px, prev.as_ref().expect("previous frame read"));
                rej += s[2];
                age0 += s[3];
            } else {
                floor_n += 1;
                floor_count += d.len();
                floor_counts.push(d.len() as f64);
                for (a, b) in floor_part.iter_mut().zip(bp) {
                    *a += b;
                }
                for (a, b) in floor_age.iter_mut().zip(ba) {
                    *a += b;
                }
            }
            fd = d;
        }
        if keep_strip(f) {
            strip.push(px.display.clone());
            strip_exposure.push(px.exposure);
            strip_gather.push(px.tiles(Part::Gather));
            strip_age.push(px.moments.iter().map(|m| m[2]).collect());
            strip_dots.push(fd);
        }
        if f == REF.1 {
            last_full = px.meter.iter().map(|m| m.1).collect();
        }
        if dot_frame {
            prev = Some(px);
        }
    }
    let settle = PARTS
        .iter()
        .enumerate()
        .map(|(k, &p)| (p, settle_of(&series[k], &last_full)))
        .collect();
    let exposure_series: Vec<Vec<f32>> = exposure.iter().map(|&e| vec![e]).collect();
    let exposure_settle = settle_of(&exposure_series, &[true]);
    let dots = dots_on.then(|| {
        let n = floor_n.max(1) as f64;
        dots.floor = floor_count as f64 / n;
        dots.floor_sd = sd(&floor_counts);
        dots.by_part_floor = floor_part.map(|c| c as f64 / n);
        dots.by_age_floor = floor_age.map(|c| c as f64 / n);
        dots.reject_share = rej as f64 / age0.max(1) as f64;
        dots.age0 = age0 as usize;
        dots
    });
    if let Some(tag) = strip_tag {
        let name = format!("{}-{}-{}", pose.name, event.tag(), setting.tag());
        let size = f0.display_size;
        settle_sheet(
            tag,
            &format!("{name}-display"),
            size,
            &strip,
            Some(&strip_dots),
        );
        gray_sheet(tag, &format!("{name}-gather"), &strip_gather, &last_full);
        age_sheet(tag, &format!("{name}-age"), f0.grid, &strip_age);
    }
    SettleReading {
        settle,
        exposure: exposure_settle,
        window,
        dots,
        strip,
        strip_exposure,
        series,
        last_full,
        exposure_log2: exposure,
    }
}

/// The settle's series reads every frame to `SETTLE_DENSE` after the event, then every
/// `SETTLE_SPARSE`-th frame and `REF.1`, holding the last read value between: past
/// `SETTLE_DENSE` a settle frame is late by at most `SETTLE_SPARSE - 1`.
pub const SETTLE_DENSE: usize = 256;
pub const SETTLE_SPARSE: usize = 4;

pub(super) fn settle_sampled(f: usize) -> bool {
    f <= SETTLE_DENSE || f.is_multiple_of(SETTLE_SPARSE) || f == REF.1
}

/// Seed k's frame index: a multiple of the jitter's 16 phases, so every seed's frames take
/// the same jitter offsets.
pub const SEED_STRIDE: u32 = 1 << 20;

/// The step settle's seeds: the smallest power of two from 4 to 32 with
/// `3 sigma_view / sqrt(N) <= |D| / 10`, i.e. `N >= (30 sigma_view / |D|)^2`; `None` (under the
/// wander) when even 32 is short.
pub fn n_step(sigma_view: f32, d: f32) -> Option<u32> {
    let need = (30.0 * sigma_view / d.abs().max(1e-9)).powi(2);
    [4u32, 8, 16, 32].into_iter().find(|&n| n as f32 >= need)
}

/// A part's step settle on the seed-averaged view-mean `M(f)`, frames 0 ..= `REF.1`, log2.
#[derive(Clone, Debug)]
pub struct Step {
    pub m_pre: f32,
    pub m_post: f32,
    /// `M_post - M_pre`.
    pub d: f32,
    /// The first frame after which `M` stays within `0.1 |D|` of `M_post` up to `UNTIL`;
    /// `None` when frame `UNTIL` is outside.
    pub s90: Option<usize>,
    /// `M` every 8 frames from 0 to `UNTIL`.
    pub curve: Vec<f32>,
}

impl Step {
    pub fn of(m: &[f32]) -> Step {
        let m_pre = m[0];
        let m_post = m[REF.0..=REF.1].iter().sum::<f32>() / (REF.1 - REF.0 + 1) as f32;
        let d = m_post - m_pre;
        let tol = 0.1 * d.abs();
        let s90 = match (0..=UNTIL).rev().find(|&f| (m[f] - m_post).abs() > tol) {
            Some(UNTIL) => None,
            Some(f) => Some(f + 1),
            None => Some(0),
        };
        Step {
            m_pre,
            m_post,
            d,
            s90,
            curve: (0..=UNTIL).step_by(8).map(|f| m[f]).collect(),
        }
    }

    pub fn cell(&self) -> String {
        format!(
            "S90 {} D {:+.4} (pre {:.4} post {:.4})",
            self.s90.map_or("none".into(), |s| s.to_string()),
            self.d,
            self.m_pre,
            self.m_post
        )
    }

    pub fn curve_line(&self) -> String {
        let c: Vec<String> = self.curve.iter().map(|v| format!("{v:.3}")).collect();
        c.join(" ")
    }
}

/// The seeds' runs of one event and setting, summed: each part's tile series, and the
/// exposure's log2.
pub struct SeedSum {
    pub n: u32,
    sums: Vec<Vec<Vec<f64>>>,
    exposure: Vec<f64>,
    /// The counted tiles: full in the meter at frame `REF.1` of every seed.
    counted: Vec<bool>,
}

impl SeedSum {
    pub fn new() -> SeedSum {
        SeedSum {
            n: 0,
            sums: Vec::new(),
            exposure: Vec::new(),
            counted: Vec::new(),
        }
    }

    pub fn add(&mut self, r: &SettleReading) {
        if self.n == 0 {
            self.sums = r
                .series
                .iter()
                .map(|s| s.iter().map(|t| vec![0.0; t.len()]).collect())
                .collect();
            self.exposure = vec![0.0; r.exposure_log2.len()];
            self.counted = r.last_full.clone();
        }
        for (a, s) in self.sums.iter_mut().zip(&r.series) {
            for (a, t) in a.iter_mut().zip(s) {
                for (a, &v) in a.iter_mut().zip(t) {
                    *a += f64::from(v);
                }
            }
        }
        for (a, &e) in self.exposure.iter_mut().zip(&r.exposure_log2) {
            *a += f64::from(e);
        }
        for (c, &f) in self.counted.iter_mut().zip(&r.last_full) {
            *c &= f;
        }
        self.n += 1;
    }

    fn mean_series(&self, k: usize) -> Vec<Vec<f32>> {
        let n = f64::from(self.n.max(1));
        self.sums[k]
            .iter()
            .map(|t| t.iter().map(|&v| (v / n) as f32).collect())
            .collect()
    }

    /// Each part's step settle on the seeds' mean view-mean (the mean of the counted tiles
    /// whose seed-mean reference is above `FULL_LOG2`), and its per-tile settle on the seeds'
    /// mean tile series; then the exposure's step settle (log2).
    pub fn settles(&self) -> (Vec<(Part, Step, Settle)>, Step) {
        let parts = PARTS
            .iter()
            .enumerate()
            .map(|(k, &p)| {
                let series = self.mean_series(k);
                let tiles = self.counted.len();
                let reference: Vec<f32> = (0..tiles)
                    .map(|t| {
                        (REF.0..=REF.1).map(|f| series[f][t]).sum::<f32>()
                            / (REF.1 - REF.0 + 1) as f32
                    })
                    .collect();
                let idx: Vec<usize> = (0..tiles)
                    .filter(|&t| self.counted[t] && reference[t] > FULL_LOG2)
                    .collect();
                let m: Vec<f32> = series
                    .iter()
                    .map(|f| idx.iter().map(|&t| f[t]).sum::<f32>() / idx.len().max(1) as f32)
                    .collect();
                (p, Step::of(&m), settle_of(&series, &self.counted))
            })
            .collect();
        let n = f64::from(self.n.max(1));
        let e: Vec<f32> = self.exposure.iter().map(|&v| (v / n) as f32).collect();
        (parts, Step::of(&e))
    }
}

impl Default for SeedSum {
    fn default() -> Self {
        Self::new()
    }
}

/// A long series: settle `SETTLE` frames, the event (toggle or dig), then `frames` still
/// frames; every 128 the gather's, the composite's and the emissive part's mean tile log2
/// over the composite's full tiles.
pub fn long_run(
    level: &mut VeinLevel,
    pose: &Pose,
    setting: Setting,
    event: Event,
    frames: usize,
) -> Vec<(usize, f32, f32, f32)> {
    let mut frame = make_frame(level, pose, setting);
    let cam = pose.camera();
    render(level, &mut frame, &cam, SETTLE);
    match event {
        Event::Toggle => frame.set_lighting(Lighting {
            lamp: !setting.lamp,
            ..lighting(pose, setting)
        }),
        other => panic!("the long series takes the toggle, not {other:?}"),
    }
    let want = Want {
        hits: false,
        composite: false,
        moments: false,
    };
    let mut rows = Vec::new();
    for f in 1..=frames {
        render(level, &mut frame, &cam, 1);
        if f % 128 == 0 {
            let px = read(level, &frame, cam, want);
            let mean = |p: Part| {
                let t = px.tiles(p);
                let full: Vec<f32> = t
                    .iter()
                    .zip(&px.meter)
                    .filter(|(v, m)| m.1 && **v > FULL_LOG2)
                    .map(|(v, _)| *v)
                    .collect();
                full.iter().sum::<f32>() / full.len().max(1) as f32
            };
            rows.push((
                f,
                mean(Part::Gather),
                mean(Part::Composite),
                mean(Part::Emissive),
            ));
        }
    }
    rows
}

/// The wander's series after the toggle: `WANDER_FRAMES` still frames, read from
/// `WANDER_FROM + 1` in blocks of `WANDER_BLOCK` frames.
pub const WANDER_FRAMES: usize = 8192;
pub const WANDER_FROM: usize = 1024;
pub const WANDER_BLOCK: usize = 16;

/// One part's still-camera wander (run (vi)), log2: over the blocks, the standard deviation
/// and range of the view-mean (the mean of the counted tiles' block values), each tile's
/// standard deviation and range (their mean, and the standard deviation's 90th percentile),
/// and the tiles' standard deviation over single frames.
#[derive(Clone, Copy, Debug)]
pub struct Wander {
    pub tiles: usize,
    pub sigma_view: f32,
    pub range_view: f32,
    pub sigma_tile: f32,
    pub sigma_tile_p90: f32,
    pub range_tile: f32,
    pub sigma_tile_frames: f32,
}

impl Wander {
    pub fn line(&self) -> String {
        format!(
            "sigma_view {:.4} R_view {:.4} sigma_tile {:.4} p90 {:.4} R_tile {:.4} sigma_tile(frames) {:.4} ({} tiles)",
            self.sigma_view,
            self.range_view,
            self.sigma_tile,
            self.sigma_tile_p90,
            self.range_tile,
            self.sigma_tile_frames,
            self.tiles
        )
    }
}

/// Each part's wander, `None` where it has no counted tile.
pub type Wanders = Vec<(Part, Option<Wander>)>;

pub(super) fn sd(v: &[f64]) -> f64 {
    let n = v.len().max(1) as f64;
    let m = v.iter().sum::<f64>() / n;
    (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n).sqrt()
}

pub(super) fn range(v: &[f64]) -> f64 {
    let (lo, hi) = v
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)));
    hi - lo
}

/// Run (vi): settle `SETTLE` frames with the lamp in the other state, switch it into the
/// setting's state (the window opens), then `WANDER_FRAMES` still frames; each part's
/// [`Wander`] over frames `WANDER_FROM + 1 ..= WANDER_FRAMES`, and the frames a second of the
/// read frames (rendering and reading back). A tile counts where the meter's tile is full at
/// the first and the last read frame and the part's mean over the read frames is above
/// `FULL_LOG2`; a part with no counted tile is `None`.
pub fn wander_run(level: &VeinLevel, pose: &Pose, setting: Setting, seed: u32) -> (Wanders, f64) {
    let off = Setting {
        lamp: !setting.lamp,
        ..setting
    };
    let mut frame = make_frame(level, pose, off);
    frame.set_frame_index(seed);
    let cam = pose.camera();
    render(level, &mut frame, &cam, SETTLE);
    frame.set_lighting(lighting(pose, setting));
    render(level, &mut frame, &cam, WANDER_FROM);
    let want = Want {
        hits: false,
        composite: false,
        moments: false,
    };
    let [tw, th] = SIZE.map(|n| n.div_ceil(TILE));
    let nt = (tw * th) as usize;
    let blocks = (WANDER_FRAMES - WANDER_FROM) / WANDER_BLOCK;
    // Per part: block sums per tile, and per-tile sum and sum of squares over single frames.
    let mut block = vec![vec![vec![0.0f64; nt]; blocks]; PARTS.len()];
    let mut s1 = vec![vec![0.0f64; nt]; PARTS.len()];
    let mut s2 = vec![vec![0.0f64; nt]; PARTS.len()];
    let mut full_first = Vec::new();
    let mut full_last = Vec::new();
    #[allow(
        clippy::disallowed_methods,
        reason = "a reading test's frames a second, not simulation"
    )]
    let t0 = std::time::Instant::now();
    for i in 0..blocks * WANDER_BLOCK {
        render(level, &mut frame, &cam, 1);
        let px = read(level, &frame, cam, want);
        let full: Vec<bool> = px.meter.iter().map(|m| m.1).collect();
        if i == 0 {
            full_first = full.clone();
        }
        full_last = full;
        for (k, &p) in PARTS.iter().enumerate() {
            for (t, v) in px.tiles(p).into_iter().enumerate() {
                let v = f64::from(v);
                block[k][i / WANDER_BLOCK][t] += v / WANDER_BLOCK as f64;
                s1[k][t] += v;
                s2[k][t] += v * v;
            }
        }
    }
    #[allow(
        clippy::disallowed_methods,
        reason = "a reading test's frames a second, not simulation"
    )]
    let fps = (blocks * WANDER_BLOCK) as f64 / t0.elapsed().as_secs_f64();
    let n = (blocks * WANDER_BLOCK) as f64;
    let out = PARTS
        .iter()
        .enumerate()
        .map(|(k, &p)| {
            let idx: Vec<usize> = (0..nt)
                .filter(|&t| full_first[t] && full_last[t] && s1[k][t] / n > f64::from(FULL_LOG2))
                .collect();
            if idx.is_empty() {
                return (p, None);
            }
            let view: Vec<f64> = (0..blocks)
                .map(|b| idx.iter().map(|&t| block[k][b][t]).sum::<f64>() / idx.len() as f64)
                .collect();
            let per: Vec<(f64, f64)> = idx
                .iter()
                .map(|&t| {
                    let x: Vec<f64> = (0..blocks).map(|b| block[k][b][t]).collect();
                    (sd(&x), range(&x))
                })
                .collect();
            let mut sds: Vec<f32> = per.iter().map(|&(s, _)| s as f32).collect();
            let k_t = idx.len() as f64;
            let frames_sd = idx
                .iter()
                .map(|&t| {
                    let m = s1[k][t] / n;
                    (s2[k][t] / n - m * m).max(0.0).sqrt()
                })
                .sum::<f64>()
                / k_t;
            let w = Wander {
                tiles: idx.len(),
                sigma_view: sd(&view) as f32,
                range_view: range(&view) as f32,
                sigma_tile: (per.iter().map(|p| p.0).sum::<f64>() / k_t) as f32,
                sigma_tile_p90: {
                    sds.sort_by(f32::total_cmp);
                    sds[((sds.len() - 1) as f32 * 0.9).round() as usize]
                },
                range_tile: (per.iter().map(|p| p.1).sum::<f64>() / k_t) as f32,
                sigma_tile_frames: frames_sd as f32,
            };
            (p, Some(w))
        })
        .collect();
    (out, fps)
}

/// The worktree's `live/filmstrip/<tag>/` directory.
pub fn strip_dir(tag: &str) -> std::path::PathBuf {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = root.canonicalize().unwrap_or(root);
    let dir = root.join("live/filmstrip").join(tag);
    std::fs::create_dir_all(&dir).expect("create the filmstrip directory");
    dir
}

pub(super) const GAP: u32 = 2;
pub(super) const DOT_MARK: [u8; 4] = [255, 0, 255, 255];

/// A sheet of `rows` of images, each row a list of (`w`, `h`, rgba) panels, laid out left to
/// right with `GAP` between.
pub(super) fn sheet(rows: &[Vec<(u32, u32, Vec<u8>)>]) -> (Vec<u8>, u32, u32) {
    let sw = rows
        .iter()
        .map(|r| r.iter().map(|p| p.0 + GAP).sum::<u32>())
        .max()
        .unwrap_or(1);
    let sh = rows
        .iter()
        .map(|r| r.iter().map(|p| p.1).max().unwrap_or(0) + GAP)
        .sum::<u32>()
        .max(1);
    let mut out = vec![0u8; (sw * sh * 4) as usize];
    let mut oy = 0;
    for r in rows {
        let mut ox = 0;
        for (w, h, px) in r {
            for y in 0..*h {
                let s = ((y * w) * 4) as usize;
                let d = (((oy + y) * sw + ox) * 4) as usize;
                out[d..d + (*w * 4) as usize].copy_from_slice(&px[s..s + (*w * 4) as usize]);
            }
            ox += w + GAP;
        }
        oy += r.iter().map(|p| p.1).max().unwrap_or(0) + GAP;
    }
    (out, sw, sh)
}

pub(super) fn write_sheet(tag: &str, name: &str, rows: &[Vec<(u32, u32, Vec<u8>)>], what: &str) {
    let (px, w, h) = sheet(rows);
    let path = strip_dir(tag).join(format!("{name}.png"));
    write_png(&path, &px, w, h);
    println!("filmstrip: {} ({what})", path.display());
}

/// The display images at `STRIP_FRAMES`, 7 to a row, dots marked.
pub(super) fn settle_sheet(
    tag: &str,
    name: &str,
    size: [u32; 2],
    images: &[Vec<u8>],
    dots: Option<&[Vec<usize>]>,
) {
    let panels: Vec<(u32, u32, Vec<u8>)> = images
        .iter()
        .enumerate()
        .map(|(k, im)| {
            let mut im = im.clone();
            if let Some(d) = dots {
                for &i in &d[k] {
                    im[i * 4..i * 4 + 4].copy_from_slice(&DOT_MARK);
                }
            }
            (size[0], size[1], im)
        })
        .collect();
    let rows: Vec<_> = panels.chunks(7).map(<[_]>::to_vec).collect();
    write_sheet(
        tag,
        name,
        &rows,
        &format!("display after the event at frames {STRIP_FRAMES:?}, row by row, dots magenta"),
    );
}

/// Tiles as grey from the sheet's lowest counted mean to its highest.
pub(super) fn gray_sheet(tag: &str, name: &str, tiles: &[Vec<f32>], counted: &[bool]) {
    let [tw, _] = SIZE.map(|n| n.div_ceil(TILE));
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for t in tiles {
        for (i, &m) in t.iter().enumerate() {
            if counted[i] && m > FULL_LOG2 {
                lo = lo.min(m);
                hi = hi.max(m);
            }
        }
    }
    let panels: Vec<(u32, u32, Vec<u8>)> = tiles
        .iter()
        .map(|t| {
            let mut im = vec![0u8; (SIZE[0] * SIZE[1] * 4) as usize];
            for y in 0..SIZE[1] {
                for x in 0..SIZE[0] {
                    let k = ((y / TILE) * tw + x / TILE) as usize;
                    let g = if counted[k] {
                        ((t[k] - lo) / (hi - lo).max(1e-6) * 255.0).clamp(0.0, 255.0) as u8
                    } else {
                        0
                    };
                    let i = ((y * SIZE[0] + x) * 4) as usize;
                    im[i..i + 4].copy_from_slice(&[g, g, g, 255]);
                }
            }
            (SIZE[0], SIZE[1], im)
        })
        .collect();
    let rows: Vec<_> = panels.chunks(7).map(<[_]>::to_vec).collect();
    write_sheet(
        tag,
        name,
        &rows,
        &format!("gather tile means grey from {lo:.3} to {hi:.3} log2, frames {STRIP_FRAMES:?}"),
    );
}

/// Pixel ages as grey, black at 0 to white at 64 and over.
pub(super) fn age_sheet(tag: &str, name: &str, grid: [u32; 2], ages: &[Vec<f32>]) {
    let panels: Vec<(u32, u32, Vec<u8>)> = ages
        .iter()
        .map(|a| {
            let im = a
                .iter()
                .flat_map(|&v| {
                    let g = (v.min(64.0) / 64.0 * 255.0) as u8;
                    [g, g, g, 255]
                })
                .collect();
            (grid[0], grid[1], im)
        })
        .collect();
    let rows: Vec<_> = panels.chunks(7).map(<[_]>::to_vec).collect();
    write_sheet(
        tag,
        name,
        &rows,
        &format!("lighting-grid age, black 0 to white 64+, frames {STRIP_FRAMES:?}"),
    );
}

/// The Auto run's display row beneath the pinned run's.
pub fn auto_sheet(tag: &str, name: &str, size: [u32; 2], pinned: &[Vec<u8>], auto: &[Vec<u8>]) {
    let row = |im: &[Vec<u8>]| -> Vec<(u32, u32, Vec<u8>)> {
        im.iter().map(|i| (size[0], size[1], i.clone())).collect()
    };
    write_sheet(
        tag,
        name,
        &[row(pinned), row(auto)],
        &format!("pinned exposure row over the Auto row, frames {STRIP_FRAMES:?}"),
    );
}

/// The pose list.
pub const POSES: [Pose; 2] = [PATCH_POSE, VEIN_POSE];
