//! World-keyed flicker, strip dots, probe/freeze census and flight cost (`settle`).

use super::*;
use svet_render::test_support::FrameSetters;

/// A hit's cube face: its voxel `floor(p - 0.5 nf)` and entry face (2 axis + 1 toward +axis).
pub type FaceKey = ([i32; 3], u8);

/// The face key of a hit (position with t, record) seen from `eye`; `None` for a miss, a ray
/// that started in rock (no entry face), a field hit or a hit behind translucent layers. The entry face's axis is the record's
/// (flag bits 3..5, less 1), its outward side the one holding the eye: the shading normal can
/// lean away from the face under the far normal.
pub fn face_key(eye: Vec3, pos: [f32; 4], info: [u16; 4]) -> Option<FaceKey> {
    let flags = info[3];
    // A miss, a field-surface hit or a hit behind translucent layers has no cell.
    if flags & 1 == 0 || flags & 6 != 0 {
        return None;
    }
    let axis = i32::from((flags >> 3) & 3) - 1;
    if axis < 0 {
        return None;
    }
    let axis = axis as usize;
    let positive = eye.to_array()[axis] > pos[axis];
    let mut p = [pos[0], pos[1], pos[2]];
    p[axis] -= if positive { 0.5 } else { -0.5 };
    Some((
        p.map(|v| v.floor() as i32),
        (2 * axis + usize::from(positive)) as u8,
    ))
}

/// The world-keyed flicker over a run: frames go in as (key, mean luma), each key's mean luma
/// that frame. Reads of a key absent from the frame before count nothing.
#[derive(Default)]
pub struct KeyFlicker {
    prev: HashMap<FaceKey, f32>,
    samples: Vec<f32>,
    frame_keys: Vec<usize>,
}

impl KeyFlicker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a frame; `counted` false only updates the previous frame's means (a frame before
    /// the run's reading window).
    pub fn add(&mut self, keys: HashMap<FaceKey, f32>, counted: bool) {
        if counted {
            let mut n = 0;
            for (k, v) in &keys {
                if let Some(q) = self.prev.get(k) {
                    self.samples.push((meter_log2(*v) - meter_log2(*q)).abs());
                    n += 1;
                }
            }
            self.frame_keys.push(n);
        }
        self.prev = keys;
    }

    /// `K`: the mean over frames and keys.
    pub fn k(&self) -> f32 {
        (self.samples.iter().map(|&s| f64::from(s)).sum::<f64>() / self.samples.len().max(1) as f64)
            as f32
    }

    pub fn p95(&self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        let mut v = self.samples.clone();
        let k = ((v.len() as f64 * 0.95) as usize).min(v.len() - 1);
        *v.select_nth_unstable_by(k, f32::total_cmp).1
    }

    pub fn cell(&self) -> String {
        format!(
            "K {:.4} p95 {:.4} ({} key-frames, {:.0} keys a frame)",
            self.k(),
            self.p95(),
            self.samples.len(),
            self.samples.len() as f64 / self.frame_keys.len().max(1) as f64,
        )
    }
}

/// The frame's face keys with their pixels' mean luma as seen.
pub(super) fn frame_keys(px: &Pixels) -> HashMap<FaceKey, f32> {
    let mut sums: HashMap<FaceKey, (f64, u32)> = HashMap::new();
    for (i, c) in px.composite.iter().enumerate() {
        if let Some(k) = face_key(px.camera.position, px.hit_pos[i], px.hit_info[i]) {
            let e = sums.entry(k).or_default();
            e.0 += f64::from(seen_lum(c));
            e.1 += 1;
        }
    }
    sums.into_iter()
        .map(|(k, (s, n))| (k, (s / f64::from(n)) as f32))
        .collect()
}

/// A run the flicker reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KRun {
    /// The rig's fast yaw: 90 degrees onto the pose over 10 frames, then still.
    Yaw,
    /// `Flight::Path`: the steady flight, facing the travel.
    Path,
}

impl KRun {
    pub fn name(self) -> &'static str {
        match self {
            KRun::Yaw => "yaw 10f",
            KRun::Path => "flight",
        }
    }

    /// The camera at run frame `f` (0 the start, settled).
    pub fn camera(self, pose: &Pose, f: usize) -> Camera {
        match self {
            KRun::Yaw => camera_at(
                pose.position,
                pose.yaw_deg - 90.0 + 90.0 * (f.min(10) as f32) / 10.0,
                pose.pitch_deg,
            ),
            KRun::Path => {
                let (start, end) = flight_path(pose);
                let (start, end) = (Vec3::from(start), Vec3::from(end));
                let dir = (end - start).normalize();
                let len = (end - start).length();
                let s = (FLY_SPEED / 60.0 * f as f32).min(len);
                Camera {
                    position: start + dir * s,
                    yaw: dir.y.atan2(dir.x),
                    pitch: dir.z.asin(),
                    vfov: 70f32.to_radians(),
                }
            }
        }
    }
}

/// The flicker of a run: settle `SETTLE` frames at its start, then frames 1 .. `FLIGHT_FRAMES`;
/// `K` over frames `SHIMMER_FROM ..`, and over the frames before them (the yaw's own motion).
pub fn flicker_run(
    level: &VeinLevel,
    pose: &Pose,
    setting: Setting,
    run: KRun,
) -> (KeyFlicker, KeyFlicker) {
    let mut frame = make_frame(level, pose, setting);
    let light = LightSettings::default();
    render(level, &mut frame, &run.camera(pose, 0), SETTLE);
    let want = Want {
        hits: true,
        composite: true,
        moments: false,
    };
    let (mut late, mut early) = (KeyFlicker::new(), KeyFlicker::new());
    for f in 1..FLIGHT_FRAMES {
        let cam = run.camera(pose, f);
        frame.render_once(&level.gpu, &cam, &light);
        let keys = frame_keys(&read(level, &frame, cam, want));
        early.add(keys.clone(), f < SHIMMER_FROM);
        late.add(keys, f >= SHIMMER_FROM);
    }
    (late, early)
}

/// The strip flight's dots: the display's count per flown frame, the floor's mean and spread
/// over `STRIP_FLOOR_FRAMES` still frames at the start, and the counts by part over the flight
/// and per floor frame.
pub struct StripDots {
    pub counts: Vec<usize>,
    pub floor: f64,
    pub floor_sd: f64,
    pub by_part: [usize; 7],
    pub by_part_floor: [f64; 7],
}

impl StripDots {
    pub fn line(&self) -> String {
        let n = self.counts.len() as f64;
        let part: Vec<String> = BY_PART
            .iter()
            .enumerate()
            .map(|(i, name)| {
                format!(
                    "{name} {:.0}",
                    self.by_part[i] as f64 - n * self.by_part_floor[i]
                )
            })
            .collect();
        let every: Vec<String> = self
            .counts
            .iter()
            .step_by(12)
            .map(|c| c.to_string())
            .collect();
        format!(
            "excess sum {:.0} (floor {:.1}/frame, sd {:.1}); by part [{}]; dots every 12 frames [{}]",
            self.counts
                .iter()
                .map(|&c| c as f64 - self.floor)
                .sum::<f64>(),
            self.floor,
            self.floor_sd,
            part.join(", "),
            every.join(" ")
        )
    }
}

/// The strip tool's flight (`tests/gpu_strip.rs`): along the view at `STRIP_SPEED` with the yaw at
/// `STRIP_YAW`, from a start settled `SETTLE` frames. The camera may enter rock, as the tool's
/// does.
pub fn strip_dots(level: &VeinLevel, pose: &Pose, setting: Setting) -> StripDots {
    let mut camera = pose.camera();
    const DT: f32 = 1.0 / 60.0;
    flown_dots(level, pose, setting, camera, STRIP_FRAMES_FLOWN, |_| {
        let (fwd, _, _) = camera.basis();
        camera.position += fwd * STRIP_SPEED * DT;
        camera.yaw += STRIP_YAW.to_radians() * DT;
        camera
    })
}

/// The same read along the rig's steady flight, whose path has air around every step.
pub fn path_dots(level: &VeinLevel, pose: &Pose, setting: Setting) -> StripDots {
    let start = KRun::Path.camera(pose, 0);
    flown_dots(level, pose, setting, start, FLIGHT_FRAMES - 1, |f| {
        KRun::Path.camera(pose, f + 1)
    })
}

pub(super) fn flown_dots(
    level: &VeinLevel,
    pose: &Pose,
    setting: Setting,
    start: Camera,
    frames: usize,
    mut at: impl FnMut(usize) -> Camera,
) -> StripDots {
    let mut frame = make_frame(level, pose, setting);
    let camera = start;
    render(level, &mut frame, &camera, SETTLE);
    let want = Want {
        hits: false,
        composite: true,
        moments: true,
    };
    let mut floor = Vec::new();
    let mut part_floor = [0usize; 7];
    for _ in 0..STRIP_FLOOR_FRAMES {
        render(level, &mut frame, &camera, 1);
        let (d, bp, _) = frame_dots(&read(level, &frame, camera, want));
        floor.push(d.len() as f64);
        for (a, b) in part_floor.iter_mut().zip(bp) {
            *a += b;
        }
    }
    let mut out = StripDots {
        counts: Vec::new(),
        floor: floor.iter().sum::<f64>() / floor.len() as f64,
        floor_sd: sd(&floor),
        by_part: [0; 7],
        by_part_floor: part_floor.map(|c| c as f64 / STRIP_FLOOR_FRAMES as f64),
    };
    for f in 0..frames {
        let camera = at(f);
        render(level, &mut frame, &camera, 1);
        let (d, bp, _) = frame_dots(&read(level, &frame, camera, want));
        out.counts.push(d.len());
        for (a, b) in out.by_part.iter_mut().zip(bp) {
            *a += b;
        }
    }
    out
}

/// The level's spawn as a pose facing +x, as the strip tool has it, at `exposure`.
pub fn spawn_pose(exposure: f32) -> Pose {
    let source =
        crate::cave::CaveSource::new(1, ChunkExtent::new([0, 0, 0], crate::cave::LEVEL_CHUNKS));
    Pose {
        name: "spawn",
        position: source.spawn().0.map(|v| v as f32 + 0.5),
        yaw_deg: 0.0,
        pitch_deg: 0.0,
        exposure,
    }
}

/// The eye's exposure at `pose` after `frames` still frames at `setting`, `Auto` whatever the
/// setting says.
pub fn eye_exposure(level: &VeinLevel, pose: &Pose, setting: Setting, frames: usize) -> f32 {
    let auto = Setting {
        auto: true,
        ..setting
    };
    let mut frame = make_frame(level, pose, auto);
    render(level, &mut frame, &pose.camera(), frames);
    let st = svet_render::debug::read_buffer(
        &level.device,
        &level.queue,
        svet_render::debug::exposure_state(&frame),
        0,
        28,
    );
    ExposureState::from_bytes(&st).previous
}

/// The eye's exposure at `pose` after 600 frames lamp on and 900 off, under `Auto`, at the
/// default look with the lamp channel's moving-lamp blend `probe_move` (`None`: the default).
pub fn eye_after_lamp_off(level: &VeinLevel, pose: &Pose, probe_move: Option<f32>) -> f32 {
    let on = Setting {
        lamp: true,
        indirect: true,
        auto: true,
        upscaler: true,
        probe_freeze: None,
        probe_move,
    };
    let mut frame = make_frame(level, pose, on);
    render(level, &mut frame, &pose.camera(), 600);
    frame.set_lighting(lighting(pose, Setting { lamp: false, ..on }));
    render(level, &mut frame, &pose.camera(), 900);
    let st = svet_render::debug::read_buffer(
        &level.device,
        &level.queue,
        svet_render::debug::exposure_state(&frame),
        0,
        28,
    );
    ExposureState::from_bytes(&st).previous
}

/// The probe volume's state at rest: of the slots holding their probe (traced), how many are
/// inside rock.
pub fn probe_census(level: &VeinLevel, frame: &Frame) -> (u32, u32) {
    use svet_render::internals::MAX_AGE;
    let v = frame.probes();
    let b = svet_render::debug::read_buffer(
        &level.device,
        &level.queue,
        v.data(),
        u64::from(v.state_base()) * 4,
        u64::from(v.count()) * 4,
    );
    let (mut traced, mut inside) = (0, 0);
    for c in b.chunks_exact(4) {
        let s = u32::from_le_bytes(c.try_into().expect("a word"));
        if (s >> 1) & MAX_AGE > 0 {
            traced += 1;
            inside += s & 1;
        }
    }
    (traced, inside)
}

/// The volume's state against a freeze count: traced, inside rock, frozen (at the count or
/// over, not inside), and of the probes in `pose`'s view within `VIEW_REACH` voxels the same
/// three.
pub struct FreezeCensus {
    pub all: [u32; 3],
    pub in_view: [u32; 3],
}

/// How far a probe counts as in view: the gather's reach at the volume's spacing.
pub const VIEW_REACH: f32 = 128.0;

pub fn freeze_census(
    level: &VeinLevel,
    frame: &Frame,
    camera: &Camera,
    freeze: u32,
) -> FreezeCensus {
    use svet_render::internals::MAX_AGE;
    let v = frame.probes();
    let b = svet_render::debug::read_buffer(
        &level.device,
        &level.queue,
        v.data(),
        u64::from(v.state_base()) * 4,
        u64::from(v.count()) * 4,
    );
    let word = |s: u32| {
        u32::from_le_bytes(
            b[s as usize * 4..s as usize * 4 + 4]
                .try_into()
                .expect("a word"),
        )
    };
    let origin = frame.probes().origin_for(camera.position.to_array());
    let n = v.axis() as i32;
    let mut c = FreezeCensus {
        all: [0; 3],
        in_view: [0; 3],
    };
    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                let w = [origin[0] + x, origin[1] + y, origin[2] + z];
                let s = word(v.slot(w));
                let age = (s >> 1) & MAX_AGE;
                if age == 0 {
                    continue;
                }
                let inside = s & 1 != 0;
                let flags = [true, inside, !inside && age >= freeze];
                let p = Vec3::from(frame.probes().probe_position(w));
                let seen = (p - camera.position).length() < VIEW_REACH
                    && project(camera, SIZE, p).is_some();
                for (i, &f) in flags.iter().enumerate() {
                    c.all[i] += u32::from(f);
                    c.in_view[i] += u32::from(f && seen);
                }
            }
        }
    }
    c
}

/// One frame at `camera` under `timer`; the milliseconds of each of `FRAME_PASSES`.
pub fn timed_step(
    level: &VeinLevel,
    frame: &mut Frame,
    timer: &svet_render::PassTimer,
    camera: &Camera,
) -> Vec<f64> {
    let light = LightSettings::default();
    frame.advance();
    let params = frame.params(&level.gpu, camera, &light);
    let mut enc = level
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    frame.encode(&mut enc, &level.gpu, &params, Some(timer));
    timer.resolve(&mut enc);
    level.queue.submit([enc.finish()]);
    timer.read_all_ms()
}

/// The per-pass cost of `run` at 1080p from 720p (the frame `docs/nfr/02-frame-budget.md`
/// ledgers): each pass's median over the run's frames, from a start settled `settle` frames.
pub fn flight_cost(
    level: &VeinLevel,
    pose: &Pose,
    lighting: Lighting,
    run: KRun,
    settle: usize,
) -> Option<Vec<(&'static str, f64)>> {
    use svet_render::FRAME_PASSES;
    let (device, queue) = (&level.device, &level.queue);
    let timer = svet_render::PassTimer::with_passes(device, queue, FRAME_PASSES.len() as u32)?;
    let output = [1920, 1080];
    let mut frame = Frame::with_sizes(
        device,
        queue,
        svet_render::settings::RenderScale::OneHalf.internal(output),
        output,
    );
    frame.set_upscaler_kind(start_upscaler());
    frame.set_look(look_of(LookPreset::DEFAULT));
    frame.set_lighting(lighting);
    frame.set_dt(1.0 / 60.0);
    render(level, &mut frame, &run.camera(pose, 0), settle);
    let mut ms = vec![Vec::new(); FRAME_PASSES.len()];
    for f in 1..FLIGHT_FRAMES {
        let t = timed_step(level, &mut frame, &timer, &run.camera(pose, f));
        for (a, v) in ms.iter_mut().zip(t) {
            a.push(v);
        }
    }
    Some(
        FRAME_PASSES
            .iter()
            .zip(ms)
            .map(|(&n, mut v)| {
                v.sort_by(f64::total_cmp);
                (n, v[v.len() / 2])
            })
            .collect(),
    )
}

/// The camera `degrees` of yaw from `pose`.
pub fn yawed(pose: &Pose, degrees: f32) -> Camera {
    camera_at(pose.position, pose.yaw_deg + degrees, pose.pitch_deg)
}

// ---- The creases ----

/// A yellow display pixel (Plan 0056's rule): red and green both over twice blue, and green
/// over half of red.
pub fn yellow(p: &[u8]) -> bool {
    let (r, g, b) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
    r > 2 * b && g > 2 * b && 2 * g > r
}

/// The yaw in radians that moves the image centre one display pixel, for a view `height`
/// pixels high (Plan 0056's pan: `atan(1 / focal) / cos(pitch)`).
pub fn yaw_per_pixel(height: u32, vfov: f32, pitch: f32) -> f32 {
    let focal = height as f32 * 0.5 / (vfov * 0.5).tan();
    (1.0 / focal).atan() / pitch.cos()
}
