//! Far-field streaming and raster policy (ADR-0028, ADR-0095, ADR-0107, ADR-0116, ADR-0119):
//! clip-level counts per profile ([`far_levels`], [`clip_residency`]), switch distances over
//! [`CHUNK_EDGE`] ([`switch_t`]), fill-order views ([`stream_view`], [`swept_view`]), mirror
//! reservation sizing ([`far_mirror_config`]) and per-frame state ([`FarStep`]).

use svet_render::{Camera, Frame, GpuWorld, GpuWorldConfig, Profile};
use svet_world::CHUNK_EDGE;
use svet_world::lod::{CLIP_LEVELS, ClipResidency};
use svet_world::stream::{StreamView, Streamer, chunks_in_ball};

/// Inner clip rings' (`L1..L4`) pixel-footprint ball radius (ADR-0142).
pub const R_CLIP_INNER: i32 = svet_world::lod::R_CLIP_INNER;

/// Coarsest clip ring's (`L5`) ball radius (ADR-0142): reaches `40,960` voxels (`4.096 km` at
/// `10 cm`, `2.048 km` at `5 cm`).
pub const R_CLIP_OUTER: i32 = svet_world::lod::R_CLIP_OUTER;

/// Default coarsest clip-ring ball radius (`ClipResidency::default`'s).
pub const R_CLIP: i32 = R_CLIP_OUTER;

/// The turn the frame loop's fill order is widened by past the frame's corner, degrees: over
/// the step a turn keys the order again at (`StreamView`'s 8 degrees).
pub const VIEW_MARGIN_DEG: f32 = 10.0;

/// Mirror bytes the far field adds to a run's reservation for its records and their slots; its
/// quad pool is reserved apart ([`CLIP_QUADS`]).
pub const FAR_BUDGET: u64 = 256 << 20;

/// Quads the mirror's pool reserves per level, shared across all levels (5 levels hold 60 M
/// quads = 480 MB, holding total 5-level far VRAM `<= 680 MB <= 0.72 GB` per ADR-0142;
/// adapters with smaller storage bindings clamp to their limit).
pub const CLIP_QUADS: u32 = 12_000_000;

/// `Cells` clip chunks the mirror's records hold per level.
pub const CLIP_RECORDS: u32 = 4096;

/// The clip levels drawn under `profile`: two at [`Profile::Portable`], else [`CLIP_LEVELS`].
pub fn far_levels(profile: Profile) -> u8 {
    if profile == Profile::Portable {
        2
    } else {
        CLIP_LEVELS
    }
}

/// The streamer's far field under `profile`: [`far_levels`] levels with inner rings at
/// [`R_CLIP_INNER`] (17) and coarsest ring at [`R_CLIP_OUTER`] (22), under `ClipResidency`'s
/// default rule (`MipRule::Half`).
pub fn clip_residency(profile: Profile) -> ClipResidency {
    ClipResidency {
        levels: far_levels(profile),
        r_clip: R_CLIP_OUTER,
        r_clip_inner: Some(R_CLIP_INNER),
        ..ClipResidency::default()
    }
}

/// Where levels 1 to 5 start along a ray and the far limit (index 5), in voxels: `s_k - w_k / 2`
/// with `s_1 = (r_full - 2) * CHUNK_EDGE`, `s_k = (r_inner - 2) * CHUNK_EDGE * 2^(k - 1)` for
/// `k = 2..=levels` and `w_k = CHUNK_EDGE * 2^(k - 1)`, clamped to stay strictly monotonic
/// (`s_k >= s_{k-1} + w_{k-1}`) when `r_full` grows large (Plan 0176); the far limit uses the
/// coarsest ring radius `r_outer` as `(r_outer - 2) * CHUNK_EDGE * 2^levels` (clamped past
/// `s_last + w_last`), past which level `levels` is not guaranteed (ADR-0142).
pub fn switch_t(r_full: i32, r_inner: i32, r_outer: i32, levels: u8) -> [f32; 6] {
    let half = CHUNK_EDGE / 2;
    let s =
        |k: u32, r: i32| ((r - 2) * CHUNK_EDGE * (1 << (k - 1))) as f32 - (half << (k - 1)) as f32;
    let mut out = [f32::MAX; 6];
    let n = u32::from(levels.min(CLIP_LEVELS));
    let inner = r_inner.min(r_outer);
    out[0] = s(1, r_full);
    for k in 2..=n {
        let prev_w = (CHUNK_EDGE << (k - 2)) as f32;
        out[k as usize - 1] = s(k, inner).max(out[k as usize - 2] + prev_w);
    }
    let raw_limit = ((r_outer - 2) * CHUNK_EDGE * (1 << n)) as f32;
    out[5] = if n > 0 {
        let last_w = (CHUNK_EDGE << (n - 1)) as f32;
        raw_limit.max(out[n as usize - 1] + last_w)
    } else {
        raw_limit
    };
    out
}

/// What the far field's and near tier's fill order looks toward under `camera` drawing `size`
/// pixels: a cone along the camera's forward that holds the frame's corners widened by
/// `margin_deg`, paired with the exact four-plane camera frustum inside it so in-frame chunks
/// fill before the turn margin (ADR-0116, Plan 0161 Phase 1). The frame loop passes
/// [`VIEW_MARGIN_DEG`]; loading stages pass `0.0` (the camera does not turn while loading).
pub fn stream_view(camera: &Camera, size: [u32; 2], margin_deg: f32) -> StreamView {
    let (f, right, up) = camera.basis();
    let ty = (camera.vfov / 2.0).tan();
    let tx = ty * size[0] as f32 / size[1].max(1) as f32;
    let half = (tx.hypot(ty).atan() + margin_deg.to_radians()).min(std::f32::consts::PI);
    let q = |v: f32| (v * 16384.0).round() as i32;
    let view = StreamView::new(f.to_array().map(q), q(half.cos()));
    if tx.is_finite() && ty.is_finite() && tx > 0.0 && ty > 0.0 {
        let planes = [
            (f * tx + right).normalize(),
            (f * tx - right).normalize(),
            (f * ty + up).normalize(),
            (f * ty - up).normalize(),
        ]
        .map(|n| n.to_array().map(q));
        view.with_frustum(planes)
    } else {
        view
    }
}

/// [`stream_view`] over `frame`'s output with the key light's sweep (ADR-0119;
/// [`crate::streaming::key_light_sweep`]): the key light of `frame`'s sky, and `reach` as
/// `(top_span, far_limit)` in voxels.
pub fn swept_view(
    camera: &Camera,
    frame: &Frame,
    margin_deg: f32,
    (top_span, far_limit): (f32, f32),
) -> StreamView {
    let view = stream_view(camera, frame.output_size(), margin_deg);
    let key = frame.sky().and_then(|s| s.key_light());
    let toward = key.map(|(_, body)| body.direction);
    crate::streaming::key_light_sweep(view, toward, top_span, far_limit)
}

/// `cfg` with the far field's level windows, records, quads and budget added for `profile`.
pub fn far_mirror_config(cfg: GpuWorldConfig, profile: Profile) -> GpuWorldConfig {
    let c = clip_residency(profile);
    let levels = u32::from(c.levels);
    GpuWorldConfig {
        budget_bytes: cfg.budget_bytes + FAR_BUDGET,
        clip_window: c.r_clip + c.hysteresis,
        clip_records: CLIP_RECORDS * levels,
        clip_quads: CLIP_QUADS * levels,
        ..cfg
    }
}

/// Per-level fill completion timestamps in milliseconds after the first frame (Plan 0161 Phase 3,
/// Plan 0201 Phase 1): indices `0..5` correspond to clip levels `L1..=L5`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FarFillTimes {
    /// Completion timestamp in milliseconds for clip levels 1 to 5, or `None` while still filling.
    pub level_ms: [Option<u64>; CLIP_LEVELS as usize],
}

impl FarFillTimes {
    /// Records `elapsed_ms` for each active clip level (`0..levels`) whose per-level ball is
    /// resident (`resident_clip[l] >= balls[l]`) and has zero mirror-pending uploads or column
    /// flushes (`pending_by_level[l] == 0`). Returns the levels that completed on this call.
    pub fn record(
        &mut self,
        levels: u8,
        balls: [usize; CLIP_LEVELS as usize],
        resident_clip: [usize; CLIP_LEVELS as usize],
        pending_by_level: [u64; CLIP_LEVELS as usize],
        elapsed_ms: u64,
    ) -> [Option<u64>; CLIP_LEVELS as usize] {
        let mut newly = [None; CLIP_LEVELS as usize];
        let count = usize::from(levels.min(CLIP_LEVELS));
        for l in 0..count {
            if self.level_ms[l].is_none()
                && resident_clip[l] >= balls[l]
                && pending_by_level[l] == 0
            {
                self.level_ms[l] = Some(elapsed_ms);
                newly[l] = Some(elapsed_ms);
            }
        }
        newly
    }

    /// Formats the active levels' timestamps for logging (`L1=… ms, …, L5=… ms`).
    pub fn format_levels(&self, levels: u8) -> String {
        let count = usize::from(levels.min(CLIP_LEVELS));
        (0..count)
            .map(|l| match self.level_ms[l] {
                Some(ms) => format!("L{}={ms} ms", l + 1),
                None => format!("L{}=-", l + 1),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// What one [`FarStep::step`] changed this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FarStepDelta {
    /// `Some(on)` when `Frame::set_far_field`'s on/off flag changed this frame.
    pub toggled: Option<bool>,
    /// `Some(switch)` when the switch distances changed and were handed to `Frame`.
    pub switch_changed: Option<[f32; 6]>,
    /// `Some(ball)` on the frame every clip level's ball first became resident and mirrored.
    pub just_filled: Option<usize>,
}

/// Per-frame far-field controller (ADR-0107): tracks the applied on/off flag, switch distances
/// and first full fill without owning the mirror, frame or streamer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FarStep {
    applied: bool,
    switch: [f32; 6],
    filled: bool,
    fill_times: FarFillTimes,
}

impl FarStep {
    /// Records initial placement (`on = true` at `switch`) when the far field turns on.
    pub fn place(&mut self, switch: [f32; 6]) {
        self.applied = true;
        self.switch = switch;
    }

    /// Whether every clip level's ball has been observed resident and mirrored at least once.
    pub fn filled(&self) -> bool {
        self.filled
    }

    /// Per-level fill completion timestamps recorded by [`FarStep::record_fill_times`].
    pub fn fill_times(&self) -> FarFillTimes {
        self.fill_times
    }

    /// The last switch distances handed to the frame.
    pub fn switch(&self) -> [f32; 6] {
        self.switch
    }

    /// Records `elapsed_ms` for any clip level whose ball is resident on `streamer` and has zero
    /// pending uploads/column tiles in `mirror`, returning the newly completed levels.
    pub fn record_fill_times(
        &mut self,
        streamer: &Streamer,
        mirror: &GpuWorld,
        elapsed_ms: u64,
    ) -> [Option<u64>; CLIP_LEVELS as usize] {
        let Some(clip) = streamer.config().residency.clip else {
            return [None; CLIP_LEVELS as usize];
        };
        let Some(pending) = mirror.far_pending_by_level() else {
            return [None; CLIP_LEVELS as usize];
        };
        let st = streamer.stats();
        let balls = std::array::from_fn(|l| chunks_in_ball(clip.radius_for(l as u8 + 1)) as usize);
        self.fill_times
            .record(clip.levels, balls, st.resident_clip, pending, elapsed_ms)
    }

    /// Checks whether `streamer`'s clip levels and `mirror`'s far uploads are all filled for
    /// the first time; returns `Some(total_ball)` once when it transitions to filled.
    pub fn check_filled(&mut self, streamer: &Streamer, mirror: &GpuWorld) -> Option<usize> {
        if self.filled {
            return None;
        }
        let clip = streamer.config().residency.clip?;
        let st = streamer.stats();
        let whole = (0..usize::from(clip.levels)).all(|l| {
            let need = chunks_in_ball(clip.radius_for(l as u8 + 1)) as usize;
            st.resident_clip[l] >= need
        });
        if whole && st.queued_clip == 0 && st.clip_in_flight == 0 && mirror.far_pending() == 0 {
            self.filled = true;
            Some(clip.total_ball_chunks() as usize)
        } else {
            None
        }
    }

    /// Steps the far field for one frame: checks first fill (when `streamer` is provided),
    /// hands `(levels, switch)` to `mirror.set_far`, and calls `frame.set_far_field` whenever
    /// `on` or `switch` changed.
    pub fn step(
        &mut self,
        on: bool,
        levels: u8,
        switch: [f32; 6],
        streamer: Option<&Streamer>,
        mirror: &mut GpuWorld,
        frame: &mut Frame,
    ) -> FarStepDelta {
        let just_filled = streamer.and_then(|s| self.check_filled(s, mirror));
        mirror.set_far(levels, switch);
        let toggled = (on != self.applied).then_some(on);
        let switch_changed = (switch != self.switch).then_some(switch);
        if toggled.is_some() || switch_changed.is_some() {
            frame.set_far_field(on, switch);
            self.applied = on;
            self.switch = switch;
        }
        FarStepDelta {
            toggled,
            switch_changed,
            just_filled,
        }
    }
}

/// Per-frame toroidal heightfield far-skirt controller (`ADR-0142`, `Plan 0202`): tracks camera
/// XY movement and streams entering `1 x 320` toroidal strips into [`GpuWorld`] whenever the
/// camera crosses a ring cell boundary. Allocates `0 B` and performs `0` queries when `on` is
/// `false` or the world's source answers `None` to `WorldSource::macro_surface`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FarSkirtStep {
    last_focus_xy: Option<[i32; 2]>,
    total_queries: u64,
}

impl FarSkirtStep {
    /// Streams entering toroidal skirt strips for `focus_xy` from `world`'s attached
    /// `WorldSource::macro_surface` provider, returning the number of column queries performed
    /// this frame.
    pub fn step(
        &mut self,
        on: bool,
        focus_xy: [i32; 2],
        world: &svet_world::World,
        mirror: &mut GpuWorld,
    ) -> u64 {
        if !on {
            return 0;
        }
        let queries = mirror.sync_far_skirt(world, focus_xy);
        self.last_focus_xy = Some(focus_xy);
        self.total_queries = self.total_queries.saturating_add(queries);
        queries
    }

    /// Cumulative `WorldSource::macro_surface` column queries executed across all steps.
    pub fn total_queries(&self) -> u64 {
        self.total_queries
    }

    /// Last camera XY focus passed to [`FarSkirtStep::step`].
    pub fn last_focus_xy(&self) -> Option<[i32; 2]> {
        self.last_focus_xy
    }

    /// Resets tracked focus and query counters (for example on a world switch).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svet_render::glam::Vec3;

    /// `switch_t` computes exact level start distances and far limit over `CHUNK_EDGE` (64)
    /// with inner `r_clip = 17` and outer `r_clip = 22`, placing 5-level switches monotonically
    /// out to `40,960` voxels (`4,096 m` at 10 cm, `2,048 m` at 5 cm) while keeping total
    /// 5-level ball residency below `130,000` clip chunks (Plan 0201 Phase 2).
    #[test]
    fn switch_t_computes_level_starts_and_far_limit_over_chunk_edge() {
        assert_eq!(CHUNK_EDGE, 64);
        assert_eq!(
            switch_t(16, R_CLIP_INNER, R_CLIP_OUTER, 5),
            [864.0, 1856.0, 3712.0, 7424.0, 14848.0, 40960.0]
        );
        // Total 5-level residency with inner r_clip=17 and outer r_clip=22 stays under 130,000
        // (< 3 * chunks_in_ball(22) = 133,419).
        let default_res = clip_residency(Profile::Floor);
        let total = default_res.total_ball_chunks();
        assert!(
            total < 130_000 && total < 3 * chunks_in_ball(R_CLIP_OUTER),
            "5-level split residency total={total}"
        );
        // 3 levels uniform r_clip=22: slots 3..5 stay f32::MAX, limit = (22 - 2) * 64 * 8 = 10240.
        assert_eq!(
            switch_t(16, 22, 22, 3),
            [864.0, 2496.0, 4992.0, f32::MAX, f32::MAX, 10240.0]
        );
        // 2 levels (Portable): slots 2..5 stay f32::MAX, limit = (22 - 2) * 64 * 4 = 5120.
        assert_eq!(
            switch_t(16, R_CLIP_INNER, R_CLIP_OUTER, 2),
            [864.0, 1856.0, f32::MAX, f32::MAX, f32::MAX, 5120.0]
        );
        // Lowered full radius shifts level 1 inward while leaving coarser levels unchanged.
        assert_eq!(
            switch_t(12, R_CLIP_INNER, R_CLIP_OUTER, 5),
            [608.0, 1856.0, 3712.0, 7424.0, 14848.0, 40960.0]
        );
        // Large full radii (5 cm worlds with wider r_full) stay strictly monotonic with at least
        // one blend width w_{k-1} between consecutive switch distances.
        for r_full in [32, 48, 100, 200] {
            let t = switch_t(r_full, R_CLIP_INNER, R_CLIP_OUTER, 5);
            for k in 1..5 {
                assert!(
                    t[k] >= t[k - 1] + (CHUNK_EDGE << (k - 1)) as f32,
                    "r_full={r_full} k={k}: {t:?}"
                );
            }
            assert!(
                t[5] >= t[4] + (CHUNK_EDGE << 4) as f32,
                "r_full={r_full}: {t:?}"
            );
        }
        assert_eq!(
            switch_t(32, 22, 22, 3),
            [1888.0, 2496.0, 4992.0, f32::MAX, f32::MAX, 10240.0]
        );
        assert_eq!(
            switch_t(48, 22, 22, 3),
            [2912.0, 2976.0, 4992.0, f32::MAX, f32::MAX, 10240.0]
        );
    }

    /// `far_levels`, `clip_residency` and `far_mirror_config` scale records and quads by the
    /// profile's level count and add `FAR_BUDGET` on top of the base mirror budget.
    #[test]
    fn far_levels_and_mirror_config_follow_profile() {
        assert_eq!(far_levels(Profile::Portable), 2);
        assert_eq!(far_levels(Profile::High), CLIP_LEVELS);
        assert_eq!(clip_residency(Profile::Portable).levels, 2);
        assert_eq!(clip_residency(Profile::High).r_clip, R_CLIP);

        let base = GpuWorldConfig {
            budget_bytes: 512 << 20,
            ..GpuWorldConfig::default()
        };
        let high = far_mirror_config(base, Profile::High);
        assert_eq!(high.budget_bytes, base.budget_bytes + FAR_BUDGET);
        assert_eq!(high.clip_window, R_CLIP + 1);
        assert_eq!(high.clip_records, u32::from(CLIP_LEVELS) * CLIP_RECORDS);
        assert_eq!(high.clip_quads, u32::from(CLIP_LEVELS) * CLIP_QUADS);

        let portable = far_mirror_config(base, Profile::Portable);
        assert_eq!(portable.clip_records, 2 * CLIP_RECORDS);
        assert_eq!(portable.clip_quads, 2 * CLIP_QUADS);
    }

    /// `stream_view` widens the turn-margin cone (`holds_clip`) when given `VIEW_MARGIN_DEG`,
    /// while `startup::far_ground` stays invariant because it filters by the exact camera
    /// frustum (`frustum_holds_clip`, ADR-0150).
    #[test]
    fn stream_view_widens_with_margin() {
        let camera = Camera {
            position: Vec3::new(0.0, 0.0, 100.0),
            yaw: 0.5,
            pitch: -0.2,
            vfov: 1.2,
        };
        let focus = svet_world::VoxelCoord([0, 0, 100]);
        let tight = stream_view(&camera, [1920, 1080], 0.0);
        let wide = stream_view(&camera, [1920, 1080], VIEW_MARGIN_DEG);
        let n_tight = crate::startup::far_ground(2, 6, focus, &tight).len();
        let n_wide = crate::startup::far_ground(2, 6, focus, &wide).len();
        assert!(n_tight > 0 && n_tight == n_wide, "{n_tight} vs {n_wide}");
        let focus_chunk = focus.chunk();
        let base = focus_chunk.0.map(|c| c >> 2);
        let count_cone = |v: &StreamView| -> usize {
            (-6..=6)
                .flat_map(|x| (-6..=6).flat_map(move |y| (-6..=6).map(move |z| [x, y, z])))
                .filter(|&[x, y, z]| {
                    x * x + y * y + z * z <= 36
                        && v.holds_clip(
                            focus_chunk,
                            svet_world::lod::ClipCoord::new(
                                2,
                                [base[0] + x, base[1] + y, base[2] + z],
                            ),
                        )
                })
                .count()
        };
        let cone_tight = count_cone(&tight);
        let cone_wide = count_cone(&wide);
        assert!(
            cone_tight >= n_tight && cone_wide > cone_tight,
            "cone {cone_tight} vs {cone_wide} (frustum {n_tight})"
        );
    }

    /// Plan 0161 Phase 1: `stream_view` attaches the exact camera frustum inside the widened
    /// turn-margin cone, so chunks inside the frame pass `frustum_holds_clip`, chunks only in
    /// the turn margin pass `holds_clip` alone, and chunks behind the camera fail both.
    #[test]
    fn stream_view_attaches_exact_frustum_inside_margin_cone() {
        let camera = Camera {
            position: Vec3::new(0.0, 0.0, 100.0),
            yaw: 0.0,
            pitch: 0.0,
            vfov: 60.0_f32.to_radians(),
        };
        let focus = svet_world::VoxelCoord([0, 0, 100]).chunk();
        let view = stream_view(&camera, [1920, 1080], VIEW_MARGIN_DEG);
        let (mut in_frustum, mut in_margin, mut outside) = (0usize, 0usize, 0usize);
        let base = focus.0.map(|c| c >> 3);
        for x in -6..=6 {
            for y in -6..=6 {
                for z in -6..=6 {
                    if x * x + y * y + z * z > 36 {
                        continue;
                    }
                    let at =
                        svet_world::lod::ClipCoord::new(3, [base[0] + x, base[1] + y, base[2] + z]);
                    if view.frustum_holds_clip(focus, at) {
                        assert!(
                            view.holds_clip(focus, at),
                            "frustum chunk {at:?} must also lie inside widened cone"
                        );
                        in_frustum += 1;
                    } else if view.holds_clip(focus, at) {
                        in_margin += 1;
                    } else {
                        outside += 1;
                    }
                }
            }
        }
        assert!(
            in_frustum > 0 && in_margin > 0 && outside > 0,
            "expected all three bands: frustum={in_frustum}, margin={in_margin}, outside={outside}"
        );
    }

    /// Plan 0161 Phase 3, Plan 0201 Phase 1: `FarFillTimes` records each clip level's completion
    /// independently once its ball is resident and mirror-pending reaches zero, preserves the
    /// earliest timestamp, and formats active levels (`L1..=L5`) for `flythrough` logs.
    #[test]
    fn far_fill_times_records_each_level_once_and_formats() {
        let mut t = FarFillTimes::default();
        assert_eq!(t.format_levels(3), "L1=-, L2=-, L3=-");

        // L3 reaches ball=100 but still has 2 mirror-pending tiles -> not recorded yet.
        assert_eq!(
            t.record(3, [100; 5], [10, 40, 100, 0, 0], [5, 3, 2, 0, 0], 800),
            [None; 5]
        );
        assert_eq!(t.level_ms, [None; 5]);

        // L3 drains to 0 pending -> recorded at 1200 ms.
        assert_eq!(
            t.record(3, [100; 5], [30, 80, 100, 0, 0], [5, 1, 0, 0, 0], 1200),
            [None, None, Some(1200), None, None]
        );
        assert_eq!(t.format_levels(3), "L1=-, L2=-, L3=1200 ms");

        // L2 finishes at 4500 ms; L3 timestamp stays pinned at 1200 ms.
        assert_eq!(
            t.record(3, [100; 5], [80, 100, 100, 0, 0], [2, 0, 0, 0, 0], 4500),
            [None, Some(4500), None, None, None]
        );
        // L1 finishes at 11200 ms.
        assert_eq!(
            t.record(3, [100; 5], [100, 100, 100, 0, 0], [0, 0, 0, 0, 0], 11200),
            [Some(11200), None, None, None, None]
        );
        assert_eq!(
            t.level_ms,
            [Some(11200), Some(4500), Some(1200), None, None]
        );
        assert_eq!(t.format_levels(3), "L1=11200 ms, L2=4500 ms, L3=1200 ms");
        assert_eq!(t.format_levels(2), "L1=11200 ms, L2=4500 ms");
    }
}
