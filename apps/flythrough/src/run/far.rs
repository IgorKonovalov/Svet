//! The far field in the fly-through (ADR-0028, ADR-0095): the clip levels streamed around the
//! eye with the near chunks (`ClipResidency` on the streamer, meshed on its workers), filling
//! behind the first frame (`run::loading`), waited for under `--settle-far` by the settle
//! (`run::settle`), rasterised under `--far-field on` and then the menu's `far field` cycle (on,
//! the `levels` view, off), and the readings `--far-read` takes from the frames it names
//! (`run::far_read`, feature `far-read`).
//!
//! The mirror's level windows scroll with the eye, so each level holds its ball wherever the
//! eye flies; the switch distances follow the streamer's live `r_full` and `r_clip`.

use super::Run;
use crate::cli::flags::Parsing;
use crate::cli::table::Flag;
use crate::setup::Gfx;
use svet_world::lod::{CLIP_LEVELS, ClipResidency};
use svet_world::stream::StreamView;

/// Each level's ball radius in its clip chunks (`ClipResidency::default`'s): the switch
/// distances' and the far limit's.
pub(crate) const R_CLIP: i32 = 22;

/// `--far-field`, `--settle-far`, and `--far-read` under the feature `far-read`.
pub(crate) fn far_flags() -> Vec<Flag<Parsing>> {
    #[allow(unused_mut, reason = "pushed to under the feature far-read")]
    let mut flags = vec![
        Flag::value(
            &["--far-field"],
            "on|off",
            "the far field, clip levels streamed around the eye and rasterised (outdoor, ruins) \
                 [the profile's (on) where the source has a coarse path, else off]",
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
    ];
    #[cfg(feature = "far-read")]
    flags.push(super::far_read::far_read_flag());
    flags
}

/// The clip levels drawn under `profile`: two at Portable, as `docs/nfr.md` reads that adapter.
pub(crate) fn far_levels(profile: svet_render::Profile) -> u8 {
    if profile == svet_render::Profile::Portable {
        2
    } else {
        CLIP_LEVELS
    }
}

/// The streamer's far field under `profile`: [`far_levels`] levels of radius [`R_CLIP`], under
/// `ClipResidency`'s default rule (`MipRule::Half`).
pub(crate) fn clip_residency(profile: svet_render::Profile) -> ClipResidency {
    ClipResidency {
        levels: far_levels(profile),
        r_clip: R_CLIP,
        ..ClipResidency::default()
    }
}

/// The banner's far row at the start of a run under `args`: on, its levels and far limit at
/// [`R_CLIP`].
pub(crate) fn far_row(args: &crate::cli::Args) -> crate::hud::FarRow {
    let levels = far_levels(args.profile);
    crate::hud::FarRow {
        mode: crate::hud::FarMode::On,
        levels,
        limit_m: (switch_t(args.residency.r_full, R_CLIP, levels)[3] / 10.0) as u32,
    }
}

/// Where levels 1 to 3 start along a ray and the far limit, voxels: `s_k - w_k / 2` with
/// `s_1 = (r_full - 2) 64`, `s_k = (r_clip - 2) 64 2^(k - 1)` and `w_k = 64 2^(k - 1)`; the
/// limit `(r_clip - 2) 64 2^levels`, past which level `levels` is not guaranteed.
pub(crate) fn switch_t(r_full: i32, r_clip: i32, levels: u8) -> [f32; 4] {
    let s = |k: u32, r: i32| ((r - 2) * 64 * (1 << (k - 1))) as f32 - (32 << (k - 1)) as f32;
    let mut out = [f32::MAX; 4];
    out[0] = s(1, r_full);
    for k in 2..=u32::from(levels) {
        out[k as usize - 1] = s(k, r_clip);
    }
    out[3] = ((r_clip - 2) * 64 * (1 << levels)) as f32;
    out
}

/// The turn the frame loop's fill order is widened by past the frame's corner, degrees: over
/// the step a turn keys the order again at (`StreamView::STEP_COS`, 8 degrees).
pub(crate) const VIEW_MARGIN_DEG: f32 = 10.0;

/// What the far field's fill order looks toward under `camera` drawing `size` pixels: a cone
/// along the camera's forward that holds the frame's corners, widened by `margin_deg`: the
/// frame loop and the HUD pass [`VIEW_MARGIN_DEG`], the loading's stages none (the camera does
/// not turn while loading, and a start waits for every chunk its cone holds). The streamer
/// takes it, and the mirror from its events (ADR-0116).
pub(crate) fn stream_view(
    camera: &svet_render::Camera,
    size: [u32; 2],
    margin_deg: f32,
) -> StreamView {
    let (f, _, _) = camera.basis();
    let ty = (camera.vfov / 2.0).tan();
    let tx = ty * size[0] as f32 / size[1].max(1) as f32;
    let half = (tx.hypot(ty).atan() + margin_deg.to_radians()).min(std::f32::consts::PI);
    let q = |v: f32| (v * 16384.0).round() as i32;
    StreamView::new(f.to_array().map(q), q(half.cos()))
}

/// [`stream_view`] over `frame`'s output with the key light's sweep (ADR-0119;
/// `svet_runtime::streaming::key_light_sweep`): the key light of the frame's sky, and `reach`
/// the scene's top span (`Args::top_span`) and the far limit, the switch's last term. What
/// every stage sets as the streamer's view, so the casters' order holds from the first on.
pub(crate) fn swept_view(
    camera: &svet_render::Camera,
    frame: &svet_render::Frame,
    margin_deg: f32,
    (top_span, far_limit): (f32, f32),
) -> StreamView {
    let view = stream_view(camera, frame.output_size(), margin_deg);
    let key = frame.sky().and_then(|s| s.key_light());
    let toward = key.map(|(_, body)| body.direction);
    svet_runtime::streaming::key_light_sweep(view, toward, top_span, far_limit)
}

/// Mirror bytes the far field adds to the run's reservation for its records and their slots
/// (the census reads 0.135 to 0.184 GB for three levels); its quad pool is reserved apart
/// ([`CLIP_QUADS`]).
const FAR_BUDGET: u64 = 256 << 20;

/// Quads the mirror's pool reserves a level, the three levels sharing one pool: the trees'
/// porous copies (`trees::CANOPY_RULE`) take at most 55.22 million in the pool's ranges, under
/// the grown woods' biomes from the vista at High (the forest's spawn 45.39, its vista 45.27,
/// the grown form 25.83, the hills 13.46, the ruins 11.41; Plan 0142 Phase 5's census and its
/// tip), so three levels hold that and a quarter more: 69 million, 552 MB, past a 128 MiB
/// storage binding (an adapter that binds no more holds the pool to its binding).
const CLIP_QUADS: u32 = 23_000_000;

/// `Cells` clip chunks the mirror's records hold a level: brief 0's placement held 3241 to
/// 3921 a level.
const CLIP_RECORDS: u32 = 4096;

impl Run {
    /// `cfg` with the far field's level windows, records and quads under `--far-field`.
    pub(crate) fn far_config(
        &self,
        cfg: svet_render::GpuWorldConfig,
    ) -> svet_render::GpuWorldConfig {
        if !self.args.far_draw {
            return cfg;
        }
        let c = clip_residency(self.args.profile);
        let levels = u32::from(c.levels);
        svet_render::GpuWorldConfig {
            budget_bytes: cfg.budget_bytes + FAR_BUDGET,
            clip_window: c.r_clip + c.hysteresis,
            clip_records: CLIP_RECORDS * levels,
            clip_quads: CLIP_QUADS * levels,
            ..cfg
        }
    }

    /// The streamer's live `r_full` and the far field's `r_clip`: the switch's radii.
    fn live_radii(&self) -> (i32, i32) {
        let r = self
            .stream
            .as_ref()
            .map_or(self.args.residency, |s| s.streamer.config().residency);
        (r.r_full, r.clip.map_or(R_CLIP, |c| c.r_clip))
    }

    /// The switch the frame takes now: [`switch_t`] at the live radii.
    pub(crate) fn live_switch(&self) -> [f32; 4] {
        let (r_full, r_clip) = self.live_radii();
        switch_t(r_full, r_clip, far_levels(self.args.profile))
    }

    /// The switch at the live radii handed to the mirror before each sync (the order of its
    /// clip uploads), and to the frame when the menu's `far field` entry changed it
    /// (`Run::far_applied`) or the switch moved (`Run::far_switch`: the radii): the draw list,
    /// the dissolve and the near march's limit follow.
    pub(crate) fn far_live_step(&mut self) {
        let Some(row) = self.modes.far.as_ref() else {
            return;
        };
        let on = row.on();
        let levels_view = on && row.mode == crate::hud::FarMode::Levels;
        if !self.far_placed {
            return;
        }
        self.far_fill_line();
        let switch = self.live_switch();
        let levels = far_levels(self.args.profile);
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        gfx.mirror.set_far(levels, switch);
        svet_render::debug::set_far_levels_view(&mut gfx.frame, levels_view);
        if on == self.far_applied && switch == self.far_switch {
            return;
        }
        gfx.frame.set_far_field(on, switch);
        if on != self.far_applied {
            println!("far field: {}", if on { "on" } else { "off" });
        }
        if switch != self.far_switch {
            println!("far field: switch {switch:?}");
        }
        self.far_applied = on;
        self.far_switch = switch;
    }

    /// After the first frame, once: `far field: filled N ms after the first frame` when every
    /// level's ball is resident and mirrored (no clip job queued or in flight, nothing
    /// pending in the mirror's far field).
    fn far_fill_line(&mut self) {
        let (Some(stream), Some(gfx)) = (self.stream.as_ref(), self.gfx.as_ref()) else {
            return;
        };
        let (Some(first), Some(clip)) = (
            stream.tally.first_ms,
            stream.streamer.config().residency.clip,
        ) else {
            return;
        };
        if self.far_filled {
            return;
        }
        let st = stream.streamer.stats();
        let ball = svet_world::stream::chunks_in_ball(clip.r_clip) as usize;
        let whole = st.resident_clip[..usize::from(clip.levels)]
            .iter()
            .all(|&n| n >= ball);
        let pending = svet_render::debug::far_stats(&gfx.mirror).map_or(0, |f| f.pending);
        if whole && st.queued_clip == 0 && st.clip_in_flight == 0 && pending == 0 {
            self.far_filled = true;
            println!(
                "far field: filled {:.0} ms after the first frame (every level's ball of {ball} mirrored)",
                crate::app::ms_since(self.start) - first
            );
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
    /// ([`Run::far_fill_line`]) or the wait has lasted `path::FAR_WAIT_MAX_S`, so its frame
    /// times read the flight over a whole far field and not the fill's work. The wait's end
    /// prints a line and goes to the report (`far_fill`); a tour starts at once. Whether the
    /// start is held this frame.
    pub(crate) fn far_wait_step(&mut self) -> bool {
        if !self.far_waits() {
            return false;
        }
        let since = self.far_wait_s();
        let Some(timed_out) = crate::path::far_wait_over(self.far_filled, since) else {
            return true;
        };
        let fill = crate::report::FarFill {
            ms: f64::from(since.unwrap_or(0.0)) * 1e3,
            timed_out,
            bytes: self
                .gfx
                .as_ref()
                .and_then(|g| svet_render::debug::far_stats(&g.mirror))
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
        let levels = far_levels(self.args.profile);
        let switch = self.live_switch();
        gfx.mirror.set_far(levels, switch);
    }

    /// Turns the far field on as loading leaves the near residency, its clip chunks still
    /// arriving, and runs the sun term's refresh over what is mirrored; prints its rows.
    pub(crate) fn place_far(&mut self, gfx: &mut Gfx) {
        self.far_placed = true;
        self.far_applied = true;
        let switch = self.live_switch();
        self.far_switch = switch;
        gfx.frame.set_far_field(true, switch);
        // The sun term (ADR-0112) run to empty under the clock's sun, so the first frame reads
        // every tile: the frame takes its sky here, before the loop's first frame sets it.
        super::tables::set_sky_and_styles(
            &self.modes,
            self.args.mode.is_outdoor(),
            &mut gfx.frame,
            &mut gfx.tables,
        );
        let p = self.fly.camera.position;
        let sun = gfx.frame.drain_sun_terms(&gfx.mirror, [p.x, p.y, p.z]);
        println!(
            "far sun term: drained {} tiles, {} walks",
            sun.tiles, sun.walks
        );
        #[cfg(feature = "far-read")]
        if self.args.far_read.is_some() {
            let causes = svet_render::debug::sun_term_causes(&gfx.mirror);
            let none = svet_render::debug::SunTermCauses::default();
            println!(
                "far read sun drain: {}",
                super::far_read::cause_delta(&none, &causes)
            );
        }
        println!(
            "far field: on, switch {switch:?}, {:?}, frame bytes {}",
            svet_render::debug::far_stats(&gfx.mirror),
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
    use svet_render::settings::FarSunStep;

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
        assert_eq!(on.clip_records, 3 * CLIP_RECORDS);
        assert_eq!(on.clip_quads, 69_000_000, "the porous peak and a quarter");
    }

    /// The menu's `far sun step` entry (Look page) steps its value with no restart, and the
    /// look row names it while the far field is placed and off its default always; no
    /// `far footprint` entry or word is left (Plan 0033 Phase 10, answer 17). The run's switch
    /// is [`switch_t`] at the live radii.
    #[test]
    fn the_far_sun_step_steps_and_shows_its_mode() {
        let look = |run: &Run| run.modes.row(HudRow::Look);

        let mut run = bare_run(carved_rock());
        assert!(entries().all(|e| e.label != "far footprint"));
        assert!(!look(&run).contains("far sun step"), "{}", look(&run));
        enter(&mut run, "far sun step");
        assert_eq!(run.modes.look.far_sun_step, FarSunStep::Disc);
        assert!(look(&run).contains(", far sun step disc"), "{}", look(&run));
        enter(&mut run, "far sun step");
        assert!(!look(&run).contains("far sun step"), "{}", look(&run));

        let a = crate::cli::parse_args_from(argv(&["--far-field", "on"])).expect("parses");
        run.modes.far = a.start_modes(0.0).far;
        let base = switch_t(
            run.args.residency.r_full,
            R_CLIP,
            far_levels(run.args.profile),
        );
        assert!(look(&run).contains("far field on, 3 levels to 1024 m, far sun step key"));
        assert!(!look(&run).contains("far footprint"), "{}", look(&run));
        assert_eq!(run.live_switch(), base);
        for want in ["disc", "key"] {
            enter(&mut run, "far sun step");
            assert!(look(&run).contains(&format!("far sun step {want}")));
        }
    }

    /// Plan 0033 Phase 8 bar 2 (brief 4b): with the far field on, a pressure step forced by the
    /// rule (`PRESSURE_HIGH_FRAMES` frames of a full pool) lowers `r_full` from 7 to 6 and sets
    /// `r_lod` to the new `r_full` ([`crate::run::frame::pressure_radii`]); the streamer holds no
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
        let (r_full, r_lod) = crate::run::frame::pressure_radii(s.config().residency, r_full);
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
        let on = "far field on, 3 levels to 1024 m";
        assert_eq!(far_row(&run), on);
        for want in ["far field levels, 3 levels to 1024 m", "far field off", on] {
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
            assert!(
                bare.len() < wide,
                "{} and {wide} at {yaw} {pitch}",
                bare.len()
            );
            println!(
                "{yaw} {pitch}: {met} meet the frame, {} in the cone, {wide} with the margin",
                bare.len()
            );
        }
    }
}
