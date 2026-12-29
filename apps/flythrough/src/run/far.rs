//! The far field in the fly-through (ADR-0028, ADR-0095): the clip levels streamed around the
//! eye with the near chunks (`ClipResidency` on the streamer, meshed on its workers), filling
//! behind the first frame (`run::loading`), waited for under `--settle-far` by the settle
//! (`run::settle`), and rasterised under `--far-field on` and then the menu's `far field`
//! cycle (on, the `levels` view, off).
//!
//! The mirror's level windows scroll with the eye, so each level holds its ball wherever the
//! eye flies; the switch distances follow the streamer's live `r_full` and `r_clip`.

use super::Run;
use crate::cli::flags::Parsing;
use crate::cli::table::Flag;
use crate::setup::Gfx;
#[cfg(test)]
use svet_runtime::far::{CLIP_RECORDS, FAR_BUDGET};
pub(crate) use svet_runtime::far::{
    R_CLIP, R_CLIP_INNER, R_CLIP_OUTER, VIEW_MARGIN_DEG, clip_residency, far_levels, stream_view,
    swept_view, switch_t,
};
#[cfg(test)]
use svet_world::lod::CLIP_LEVELS;

/// `--far-field` and `--settle-far`.
pub(crate) fn far_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--far-field"],
            "on|off",
            "the far field, clip levels streamed around the eye and rasterised (outdoor, ruins, \
                 mountains) [the profile's (on) where the source has a coarse path, else off]",
            |p: &mut Parsing, v| {
                p.given.far_field = Some(match v.text {
                    "on" => true,
                    "off" => false,
                    _ => return Err(v.takes("on|off")),
                });
                Ok(())
            },
        ),
        Flag::switch(
            &["--settle-far"],
            "with --headless: --settled-start that also waits for every far level's ball \
                 streamed and mirrored; a level short of its ball with the streamer idle \
                 prints `settled far: unsettled ...`, and a far field whose uploads are \
                 deferred on 64 syncs in a row with nothing uploaded (its pool full) is no \
                 longer waited for and prints `settled far: unsettled, N deferred (pool full)`",
            |p: &mut Parsing| {
                p.args.settle_far = true;
                p.args.still.settled = true;
            },
        ),
    ]
}

/// The banner's far row at the start of a run under `args`: on, its levels and far limit at
/// [`R_CLIP`].
pub(crate) fn far_row(args: &crate::cli::Args) -> crate::hud::FarRow {
    let levels = far_levels(args.profile);
    crate::hud::FarRow {
        mode: crate::hud::FarMode::On,
        levels,
        limit_m: crate::settings_file::far_limit_m(
            args.residency.r_full,
            args.profile,
            args.voxel_size(),
        ),
    }
}

impl Run {
    /// `cfg` with the far field's level windows, records and quads under `--far-field`.
    pub(crate) fn far_config(
        &self,
        cfg: svet_render::GpuWorldConfig,
    ) -> svet_render::GpuWorldConfig {
        if !self.args.far_draw {
            return cfg;
        }
        svet_runtime::far::far_mirror_config(cfg, self.args.profile)
    }

    /// The streamer's live `r_full`, `(r_clip_inner, r_clip_outer)` and clip `levels`: the
    /// `Rebuild` residency set at start-up (ADR-0055). Live `F4` profile cycling never changes
    /// them while running.
    fn live_far_residency(&self) -> (i32, i32, i32, u8) {
        let r = self
            .stream
            .as_ref()
            .map_or(self.args.residency, |s| s.streamer.config().residency);
        let levels = r
            .clip
            .map(|c| c.levels)
            .or_else(|| self.modes.far.as_ref().map(|f| f.levels))
            .unwrap_or_else(|| far_levels(self.args.profile));
        let (r_inner, r_outer) = r.clip.map_or((R_CLIP_INNER, R_CLIP_OUTER), |c| {
            (c.inner_r_clip(), c.r_clip)
        });
        (r.r_full, r_inner, r_outer, levels)
    }

    /// The live clip levels held by the streamer (or start-up far mode), untouched by `F4`.
    pub(crate) fn live_levels(&self) -> u8 {
        self.live_far_residency().3
    }

    /// The switch the frame takes now: [`switch_t`] at the live radii and live clip levels.
    pub(crate) fn live_switch(&self) -> [f32; 6] {
        let (r_full, r_inner, r_outer, levels) = self.live_far_residency();
        switch_t(r_full, r_inner, r_outer, levels)
    }

    /// The switch at the live radii handed to the mirror before each sync (the order of its
    /// clip uploads), and to the frame when the menu's `far field` entry changed it
    /// (`Run::far_step`) or the switch moved (the radii): the draw list, the dissolve and the
    /// near march's limit follow.
    pub(crate) fn far_live_step(&mut self) {
        let Some(row) = self.modes.far.as_ref() else {
            return;
        };
        let on = row.on();
        let levels_view = on && row.mode == crate::hud::FarMode::Levels;
        if !self.far_placed {
            return;
        }
        let levels = self.live_levels();
        let switch = self.live_switch();
        let first_ms = self.stream.as_ref().and_then(|s| s.tally.first_ms);
        let streamer = self
            .stream
            .as_ref()
            .filter(|_| first_ms.is_some())
            .map(|s| &s.streamer);
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        let elapsed_ms =
            first_ms.map(|f| (crate::app::ms_since(self.start) - f).max(0.0).round() as u64);
        if let (Some(s), Some(ms)) = (streamer, elapsed_ms) {
            let newly = self.far_step.record_fill_times(s, &gfx.mirror, ms);
            for (idx, hit) in newly.into_iter().enumerate() {
                if let Some(level_ms) = hit {
                    println!(
                        "far field: L{} filled {level_ms} ms after the first frame",
                        idx + 1
                    );
                }
            }
        }
        let delta = self.far_step.step(
            on,
            levels,
            switch,
            streamer,
            &mut gfx.mirror,
            &mut gfx.frame,
        );
        let cam_xy = [
            self.fly.camera.position.x.floor() as i32,
            self.fly.camera.position.y.floor() as i32,
        ];
        self.far_skirt_step
            .step(on, cam_xy, &self.world, &mut gfx.mirror);
        svet_render::debug::set_far_levels_view(&mut gfx.frame, levels_view);
        if let (Some(ball), Some(first)) = (delta.just_filled, first_ms) {
            println!(
                "far field: filled {:.0} ms after the first frame (every level's ball of {ball} mirrored; {})",
                crate::app::ms_since(self.start) - first,
                self.far_step.fill_times().format_levels(levels),
            );
        }
        if let Some(now_on) = delta.toggled {
            println!("far field: {}", if now_on { "on" } else { "off" });
        }
        if let Some(next_switch) = delta.switch_changed {
            println!("far field: switch {next_switch:?}");
        }
    }

    /// Whether a tester benchmark holds its start for the far field: `--tester` flying a
    /// benchmark over a placed far field whose wait has not ended.
    pub(crate) fn far_waits(&self) -> bool {
        self.args.tester
            && self.far_placed
            && self
                .player
                .is_some_and(|p| p.mode == crate::path::PathMode::Bench && !p.ended())
            && self.recorder.as_ref().is_some_and(|r| r.far_fill.is_none())
    }

    /// The seconds a tester benchmark has waited for the far field, from the first world
    /// frame; `None` when it does not wait or before that frame.
    pub(crate) fn far_wait_s(&self) -> Option<f32> {
        let first = self.stream.as_ref()?.tally.first_ms?;
        self.far_waits()
            .then(|| ((crate::app::ms_since(self.start) - first) / 1e3) as f32)
    }

    /// A tester benchmark's wait for the far field, a frame: the benchmark's flight, clock and
    /// recorded frames start once every level's ball is generated and mirrored
    /// (`FarStep::filled`) or the wait has lasted `path::FAR_WAIT_MAX_S`, so its frame
    /// times read the flight over a whole far field and not the fill's work. The wait's end
    /// prints a line and goes to the report (`far_fill`); a tour starts at once. Whether the
    /// start is held this frame.
    pub(crate) fn far_wait_step(&mut self) -> bool {
        if !self.far_waits() {
            return false;
        }
        let since = self.far_wait_s();
        let Some(timed_out) = crate::path::far_wait_over(self.far_step.filled(), since) else {
            return true;
        };
        let fill = crate::report::FarFill {
            ms: f64::from(since.unwrap_or(0.0)) * 1e3,
            timed_out,
            bytes: self
                .gfx
                .as_ref()
                .and_then(|g| g.mirror.far_stats())
                .map_or(0, |f| super::hud_feed::far_live_bytes(&f)),
        };
        println!(
            "benchmark: waited {:.1} s for the far field ({}), {} far bytes; the flight starts",
            fill.ms / 1e3,
            if timed_out {
                "timed out, not whole"
            } else {
                "whole"
            },
            fill.bytes
        );
        if let Some(rec) = self.recorder.as_mut() {
            rec.far_fill = Some(fill);
        }
        false
    }

    /// Hands the far field's levels to the mirror, whose syncs from now on take the clip
    /// chunks the stream generates around the eye; the frame's switch with them.
    pub(crate) fn set_far(&mut self, gfx: &mut Gfx) {
        let levels = self.live_levels();
        let switch = self.live_switch();
        gfx.mirror.set_far(levels, switch);
    }

    /// Turns the far field on as loading leaves the near residency, its clip chunks still
    /// arriving, and runs the sun term's refresh over what is mirrored; prints its rows.
    pub(crate) fn place_far(&mut self, gfx: &mut Gfx) {
        self.far_placed = true;
        let switch = self.live_switch();
        self.far_step.place(switch);
        let cam_xy = [
            self.fly.camera.position.x.floor() as i32,
            self.fly.camera.position.y.floor() as i32,
        ];
        self.far_skirt_step
            .step(true, cam_xy, &self.world, &mut gfx.mirror);
        gfx.frame.set_far_field(true, switch);
        // The sun term (ADR-0112) run to empty under the clock's sun, so the first frame reads
        // every tile: the frame takes its sky here, before the loop's first frame sets it.
        let castle_stone = self
            .args
            .castle
            .then(|| crate::castle::stone_row(&self.world.materials()))
            .flatten();
        super::tables::set_sky_and_styles(
            &self.modes,
            self.args.mode,
            castle_stone,
            self.args.profile,
            self.fly.camera.position.to_array(),
            &mut gfx.frame,
            &mut gfx.tables,
        );
        let p = self.fly.camera.position;
        let sun = gfx.frame.drain_sun_terms(&gfx.mirror, [p.x, p.y, p.z]);
        println!(
            "far sun term: drained {} tiles, {} walks",
            sun.tiles, sun.walks
        );
        println!(
            "far field: on, switch {switch:?}, {:?}, frame bytes {}",
            gfx.mirror.far_stats(),
            gfx.frame.frame_bytes()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse_args_from;
    use crate::hud::HudRow;
    use crate::hud::menu::{Activated, EntryKind, entries};
    use crate::test_support::{argv, bare_run, carved_rock};

    /// Activates the menu's toggle `label` on `run`, its needs met.
    fn enter(run: &mut Run, label: &str) {
        let e = entries()
            .find(|e| e.label == label)
            .unwrap_or_else(|| panic!("{label} is an entry"));
        let EntryKind::Toggle(t) = e.kind else {
            panic!("{label} is a toggle")
        };
        if let Some(n) = t.needs {
            assert!(n.check(&run.modes, &run.run_view()).is_ok(), "{label}");
        }
        run.menu_act(Activated::Toggle(t));
    }

    /// Under `--far-field on` the mirror reserves the far field's records, quads and window
    /// past the run's own budget: [`FAR_BUDGET`] on top of [`Run::mirror_budget`], not inside
    /// it. Off, the budget and the far terms are the run's alone.
    #[test]
    fn the_far_field_reserves_its_share_past_the_run_budget() {
        let mut run = bare_run(carved_rock());
        let base = svet_render::GpuWorldConfig::default();
        let budget = run.mirror_budget();
        let off = run.mirror_config(base);
        assert_eq!(off.budget_bytes, budget);
        assert_eq!(
            (off.clip_window, off.clip_records, off.clip_quads),
            (0, 0, 0)
        );
        run.args.far_draw = true;
        let on = run.mirror_config(base);
        assert_eq!(on.budget_bytes, budget + FAR_BUDGET);
        assert_eq!(on.clip_window, R_CLIP + 1);
        assert_eq!(on.clip_records, u32::from(CLIP_LEVELS) * CLIP_RECORDS);
        assert_eq!(
            on.clip_quads,
            u32::from(CLIP_LEVELS) * svet_runtime::far::CLIP_QUADS,
            "the porous peak and a quarter"
        );
    }

    /// The look row names the placed far field's levels and reach; no `far footprint` or
    /// `far sun step` entry or word is left (Plan 0033 Phase 10, answer 17; the step's arm
    /// expired at Plan 0139's close). The run's switch is [`switch_t`] at the live radii.
    #[test]
    fn the_look_row_names_the_placed_far_field() {
        let look = |run: &Run| run.modes.row(HudRow::Look);

        let mut run = bare_run(carved_rock());
        assert!(entries().all(|e| e.label != "far footprint" && e.label != "far sun step"));
        assert!(!look(&run).contains("far sun step"), "{}", look(&run));

        let a = crate::cli::parse_args_from(argv(&["--far-field", "on"])).expect("parses");
        run.modes.far = a.start_modes(0.0).far;
        let base = switch_t(
            run.args.residency.r_full,
            R_CLIP_INNER,
            R_CLIP_OUTER,
            far_levels(run.args.profile),
        );
        assert!(
            look(&run).contains("far field on, 5 levels to 4096 m, view "),
            "{}",
            look(&run)
        );
        assert!(!look(&run).contains("far footprint"), "{}", look(&run));
        assert!(!look(&run).contains("far sun step"), "{}", look(&run));
        assert_eq!(run.live_switch(), base);
    }

    /// Plan 0033 Phase 8 bar 2 (brief 4b): with the far field on, a pressure step forced by the
    /// rule (`PRESSURE_HIGH_FRAMES` frames of a full pool) lowers `r_full` from 7 to 6 and sets
    /// `r_lod` to the new `r_full` (`svet_runtime::streaming::pressure_radii`); the streamer holds no
    /// LOD-only chunk before the step or after it settles, the full tier smaller after.
    #[test]
    fn the_pressure_rule_keeps_the_ring_empty() {
        use svet_runtime::streaming::{PressureTerms, RadiusRule};
        use svet_world::persist::PersistConfig;
        use svet_world::stream::{Residency, StreamConfig, Streamer};
        let residency = Residency {
            r_full: 7,
            r_lod: 7,
            // No hysteresis: the ring between 6 and 7 leaves the full tier at the step, so a
            // streamer kept at `r_lod` 7 would demote it to LOD-only.
            hysteresis: 0,
            clip: Some(svet_world::lod::ClipResidency {
                levels: 1,
                r_clip: 3,
                ..Default::default()
            }),
        };
        let (_, mut res) = svet_world::World::new(&crate::scene::cave_materials()).into_writer();
        let source = svet_world::lod::PlaneBoxSource::new(crate::cave::ROCK);
        let mut s = Streamer::new(
            std::sync::Arc::new(source),
            StreamConfig {
                residency,
                workers: 2,
                persist: PersistConfig::default(),
            },
        );
        let focus = [svet_world::VoxelCoord([0, 0, 0])];
        s.update(&focus);
        s.wait_idle(&mut res);
        let before = s.stats();
        println!("before the step: {before:?}");
        assert!(
            before.resident_full > 0 && before.resident_clip[0] > 0,
            "{before:?}"
        );
        assert_eq!(before.resident_lod, 0, "before the step");
        let mut rule = RadiusRule::new(residency);
        let full = PressureTerms {
            pool: 1.0,
            ..PressureTerms::default()
        };
        let r_full = (0..1000)
            .find_map(|_| rule.step(full))
            .expect("the rule steps down");
        let (r_full, r_lod) = svet_runtime::streaming::pressure_radii(s.config().residency, r_full);
        assert_eq!((r_full, r_lod), (6, 6));
        s.set_radii(r_full, r_lod);
        s.update(&focus);
        s.wait_idle(&mut res);
        assert_eq!(s.config().residency.r_lod, 6);
        let after = s.stats();
        println!("after the step: {after:?}");
        assert!(
            after.resident_full > 0 && after.resident_full < before.resident_full,
            "{after:?}"
        );
        assert_eq!(after.resident_lod, 0, "after the step");
    }

    /// Plan 0033 Phase 8 bar 1 (brief 4b): under `--far-field on` three activations of the menu's
    /// `far field` entry (Look page) find the banner's far row naming `far field levels`, `far
    /// field off` and `far field on` in turn, shown from each activation. The levels stream with the eye, so an eye far from the spawn changes nothing in it.
    #[test]
    fn the_far_field_banner_names_each_mode() {
        let a = parse_args_from(argv(&["--far-field", "on"])).expect("parses");
        let mut run = bare_run(carved_rock());
        run.modes.far = a.start_modes(0.0).far;
        let far_row = |run: &Run| {
            let banner = run.banner().expect("the far row shows");
            banner
                .lines()
                .find(|l| l.starts_with("far field"))
                .map(str::to_owned)
                .unwrap_or_else(|| panic!("{banner}"))
        };
        run.far_live_step();
        let on = "far field on, 5 levels to 4096 m";
        assert_eq!(far_row(&run), on);
        for want in ["far field levels, 5 levels to 4096 m", "far field off", on] {
            run.modes.banner_at = -1.0e9;
            enter(&mut run, "far field");
            assert!(run.modes.banner_at > -1.0e9, "shown from the activation");
            run.far_live_step();
            assert_eq!(far_row(&run), want);
        }
        run.fly.camera.position =
            svet_render::glam::Vec3::new(run.spawn.0[0] as f32 + 1001.0, 0.0, 0.0);
        run.far_live_step();
        assert_eq!(far_row(&run), on);
    }

    /// The distance from `d` to the pyramid from the origin along the corner rays `e`
    /// (unit, in order around the frame, the pyramid's inside on `inward`'s positive side):
    /// 0 inside, else the nearest of its four faces and four edges.
    fn to_pyramid(d: svet_render::glam::Vec3, e: [svet_render::glam::Vec3; 4]) -> f32 {
        let face = |a: svet_render::glam::Vec3, b: svet_render::glam::Vec3| {
            let n = a.cross(b).normalize();
            let p = d - n * d.dot(n);
            // `p` in the wedge of `a` and `b`: both of its coordinates along them positive.
            let (ab, pa, pb) = (a.dot(b), p.dot(a), p.dot(b));
            let inside = pa - ab * pb >= 0.0 && pb - ab * pa >= 0.0;
            (d.dot(n), inside)
        };
        let faces: [(f32, bool); 4] = std::array::from_fn(|i| face(e[i], e[(i + 1) % 4]));
        if faces.iter().all(|(h, _)| *h >= 0.0) {
            return 0.0;
        }
        let edges = e.map(|a| (d - a * d.dot(a).max(0.0)).length());
        let on_face = faces.iter().filter(|(h, inside)| *h < 0.0 && *inside);
        on_face
            .map(|(h, _)| -h)
            .chain(edges)
            .fold(f32::MAX, f32::min)
    }

    /// Plan 0139 Phase 4: the cone a start waits on takes no turn margin, and still holds
    /// the frame. At the ruins' reading pose and three other facings, every clip chunk of
    /// the coarsest level's ball whose bounding sphere meets the frame's pyramid is in the
    /// far ground under that cone; the cone with the frame loop's margin holds more.
    #[test]
    fn the_cone_with_no_margin_holds_every_clip_chunk_the_frame_meets() {
        use svet_render::glam::Vec3;
        let size = [1920, 1080];
        let aspect = size[0] as f32 / size[1] as f32;
        let (level, r) = (CLIP_LEVELS, R_CLIP);
        for [yaw, pitch] in [[327.0, -15.0], [180.0, -12.0], [45.0, 30.0], [90.0, -60.0]] {
            let camera = crate::setup::eye_camera([-3449.9, 2930.7, 842.0, yaw, pitch]);
            let focus = crate::edits::voxel_of(camera.position);
            let ground = |margin| {
                let view = stream_view(&camera, size, margin);
                svet_runtime::startup::far_ground(level, r, focus, &view)
            };
            let bare: std::collections::HashSet<_> = ground(0.0).into_iter().collect();
            let (f, right, up) = camera.basis();
            let ty = (camera.vfov / 2.0).tan();
            let tx = ty * aspect;
            // In the order that turns each face's normal (`a x b`) inward.
            let corners = [[1.0, 1.0], [1.0, -1.0], [-1.0, -1.0], [-1.0, 1.0]]
                .map(|[x, y]: [f32; 2]| (f + right * tx * x + up * ty * y).normalize());
            assert_eq!(to_pyramid(f * 100.0, corners), 0.0, "the forward is inside");
            assert!(
                (to_pyramid(-f * 100.0, corners) - 100.0).abs() < 0.01,
                "the apex behind"
            );
            let c = focus.chunk().0.map(|v| v >> level);
            let mut met = 0;
            let ball = (-r..=r).flat_map(|x| (-r..=r).map(move |y| [x, y]));
            for [x, y, z] in ball.flat_map(|[x, y]| (-r..=r).map(move |z| [x, y, z])) {
                if x * x + y * y + z * z > r * r {
                    continue;
                }
                let at = svet_world::lod::ClipCoord::new(level, [c[0] + x, c[1] + y, c[2] + z]);
                let span = at.span() as f32;
                let mid = Vec3::from(at.min_voxel().map(|v| v as f32 + span / 2.0));
                if to_pyramid(mid - camera.position, corners) <= span * 0.866_025_4 {
                    met += 1;
                    assert!(
                        bare.contains(&at),
                        "{at:?} meets the frame at {yaw} {pitch}"
                    );
                }
            }
            assert!(
                met > 1000,
                "{met} clip chunks meet the frame at {yaw} {pitch}"
            );
            let wide = ground(VIEW_MARGIN_DEG).len();
            assert_eq!(
                bare.len(),
                wide,
                "frustum-filtered far_ground is invariant to turn margin ({} vs {wide}) at {yaw} {pitch}",
                bare.len()
            );
            let wide_view = stream_view(&camera, size, VIEW_MARGIN_DEG);
            let focus_chunk = focus.chunk();
            let cone_wide = (-r..=r)
                .flat_map(|x| (-r..=r).flat_map(move |y| (-r..=r).map(move |z| [x, y, z])))
                .filter(|&[x, y, z]| {
                    x * x + y * y + z * z <= r * r
                        && wide_view.holds_clip(
                            focus_chunk,
                            svet_world::lod::ClipCoord::new(level, [c[0] + x, c[1] + y, c[2] + z]),
                        )
                })
                .count();
            assert!(
                wide < cone_wide,
                "exact frustum ({wide}) must stay strictly smaller than widened turn-margin cone ({cone_wide}) at {yaw} {pitch}"
            );
            println!(
                "{yaw} {pitch}: {met} meet the frame, {wide} in the frustum, {cone_wide} in the widened cone"
            );
        }
    }

    /// Plan 0153 Phase 4b: cycling `F4` across all five `Profile::ALL` variants (`Floor`,
    /// `Portable`, `Performance`, `High`, `Rich`) keeps live `clip.levels` and `live_switch()`
    /// pinned to the streamer's `Rebuild` residency (ADR-0055), triggering zero `set_far`
    /// rebuilds whether the session started on `Floor` (3 levels) or `Portable` (2 levels).
    #[test]
    fn cycling_f4_keeps_live_clip_levels_and_switch_unchanged() {
        use svet_render::Profile;
        use svet_world::persist::PersistConfig;
        use svet_world::stream::{Residency, StreamConfig, Streamer};

        for (start_profile, want_levels, r_full) in [
            (Profile::Floor, CLIP_LEVELS, 16i32),
            (Profile::Portable, 2u8, 12i32),
        ] {
            let mut run = bare_run(carved_rock());
            run.args.profile = start_profile;
            let clip = clip_residency(start_profile);
            assert_eq!(clip.levels, want_levels);
            let residency = Residency {
                r_full,
                r_lod: r_full,
                hysteresis: 1,
                clip: Some(clip),
            };
            run.args.residency = residency;
            run.modes.far = Some(far_row(&run.args));
            let table = crate::scene::cave_materials();
            let (_, res) = svet_world::World::new(&table).into_writer();
            let source = svet_world::lod::PlaneBoxSource::new(crate::cave::ROCK);
            let streamer = Streamer::new(
                std::sync::Arc::new(source),
                StreamConfig {
                    residency,
                    workers: 1,
                    persist: PersistConfig::default(),
                },
            );
            run.stream = Some(crate::streaming::Stream::new(
                streamer,
                res,
                1,
                svet_render::ImageHook::new(&table, svet_render::Packing::Inline, 0),
            ));

            let want_switch = switch_t(r_full, clip.inner_r_clip(), clip.r_clip, want_levels);
            assert_eq!(run.live_levels(), want_levels);
            assert_eq!(run.live_switch(), want_switch);

            let mut seen_profiles = vec![run.args.profile];
            for _ in 0..Profile::ALL.len() {
                run.cycle_profile();
                seen_profiles.push(run.args.profile);
                assert_eq!(
                    run.live_levels(),
                    want_levels,
                    "F4 to {:?} changed live_levels from {start_profile:?}",
                    run.args.profile
                );
                assert_eq!(
                    run.live_switch(),
                    want_switch,
                    "F4 to {:?} changed live_switch from {start_profile:?}",
                    run.args.profile
                );
            }
            for p in Profile::ALL {
                assert!(
                    seen_profiles.contains(&p),
                    "F4 cycle missed {p:?}: {seen_profiles:?}"
                );
            }
        }
    }
}
