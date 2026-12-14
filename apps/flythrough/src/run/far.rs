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

/// Mirror bytes the far field adds to the run's reservation for its records and their slots
/// (the census reads 0.135 to 0.184 GB for three levels); its quad pool is reserved apart
/// ([`CLIP_QUADS`]).
const FAR_BUDGET: u64 = 256 << 20;

/// Quads the mirror's pool reserves a level, the three levels sharing one pool: the census of
/// the vista's ball of radius 22 under the forest takes 19.95 million in the pool's bins (18.10
/// million live, 9.27 million of the ranges at level 1; the log's brief 4a fix). The ruins at
/// High take about 27 million in the bins (9.97 million live at level 1), so three levels hold
/// 28.5 million: 228 MB, past a 128 MiB storage binding (an adapter that binds no more holds
/// the pool to its binding).
const CLIP_QUADS: u32 = 9_500_000;

/// Quads a level the pool reserves while `--far-canopy porous` is on in the `far-read` build:
/// porous copies at every level take 45.29 million in the pool's bins at the forest's vista,
/// so three levels of 16 million (384 MB) hold them with 6 % to spare (Plan 0137 Phase 4,
/// answer 2's 8 (a)). No other arm or build reserves it.
#[cfg(feature = "far-read")]
const POROUS_CLIP_QUADS: u32 = 16_000_000;

/// Tiles the surface cells' store reserves (ADR-0114, Plan 0142 Phase 1) in the `far-read`
/// build: four layers (1 048 576 tiles, 134 MB) with a far field, whose forest held 93 % of
/// them at High, and six (1 572 864, 201 MB) with none, whose cave held 96 % (Plan 0137's log,
/// done-when 6). 0 in a build without the feature: no store.
pub(crate) fn surface_tiles(far_field: bool) -> u32 {
    if !cfg!(feature = "far-read") {
        return 0;
    }
    svet_render::debug::LAYER_TILES * if far_field { 4 } else { 6 }
}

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
            clip_quads: self.clip_quads() * levels,
            ..cfg
        }
    }

    /// `cfg` with the surface cells' store ([`surface_tiles`]) held inside level 1's switch plus
    /// its 64 voxels compared a chunk at a time (the chunk's and the focus chunk's half
    /// diagonals on top), or over every full chunk with no far field; `cfg` as it is in a build
    /// without `far-read`.
    pub(crate) fn surface_config(
        &self,
        cfg: svet_render::GpuWorldConfig,
    ) -> svet_render::GpuWorldConfig {
        #[cfg(feature = "far-read")]
        if self.args.no_surface_store {
            return cfg;
        }
        let tiles = surface_tiles(self.args.far_draw);
        if tiles == 0 {
            return cfg;
        }
        let edge = svet_world::CHUNK_EDGE as f32;
        let s = self.live_switch()[0];
        svet_render::GpuWorldConfig {
            surface_tiles: tiles,
            surface_radius: (self.args.far_draw && s > 0.0)
                .then(|| ((s + 64.0) / edge + 3f32.sqrt()).ceil() as u32),
            ..cfg
        }
    }

    /// Quads the pool reserves a level: [`CLIP_QUADS`], or [`POROUS_CLIP_QUADS`] under
    /// `--far-canopy porous` in the `far-read` build.
    fn clip_quads(&self) -> u32 {
        #[cfg(feature = "far-read")]
        if self.args.outdoor.far_canopy() == crate::trees::FarCanopy::Porous {
            return POROUS_CLIP_QUADS;
        }
        CLIP_QUADS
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
        assert_eq!(on.clip_quads, 3 * CLIP_QUADS);
    }

    /// The surface cells' store reserves 1 048 576 tiles for a source with a far field and
    /// 1 572 864 for one without in the `far-read` build, and none in a build without it.
    #[test]
    fn the_far_read_build_reserves_the_surface_cells() {
        let mut run = bare_run(carved_rock());
        let base = svet_render::GpuWorldConfig::default();
        for (far, want) in [(true, 1_048_576), (false, 1_572_864)] {
            run.args.far_draw = far;
            let want = if cfg!(feature = "far-read") { want } else { 0 };
            assert_eq!(surface_tiles(far), want);
            assert_eq!(
                run.mirror_config(base).surface_tiles,
                want,
                "far field {far}"
            );
        }
        assert_eq!(
            base.surface_tiles, 0,
            "the library's default holds no store"
        );
        #[cfg(feature = "far-read")]
        {
            let a = crate::cli::parse_args_from(crate::test_support::argv(&[
                "--light-hooks",
                "nostore",
            ]))
            .expect("parses");
            run.args.no_surface_store = a.no_surface_store;
            assert_eq!(
                run.mirror_config(base).surface_tiles,
                0,
                "--light-hooks nostore"
            );
        }
    }

    /// The pool holds 16 million quads a level under `--far-canopy porous` in the `far-read`
    /// build, and the shipped 9.5 million under every other arm and in a build without the
    /// feature.
    #[test]
    fn the_porous_arm_alone_takes_the_wider_pool() {
        use crate::trees::FarCanopy;
        let mut run = bare_run(carved_rock());
        run.args.far_draw = true;
        let base = svet_render::GpuWorldConfig::default();
        assert_eq!(run.mirror_config(base).clip_quads, 3 * 9_500_000);
        for arm in FarCanopy::ALL {
            run.args.outdoor.far_canopy = arm;
            let want = if cfg!(feature = "far-read") && arm == FarCanopy::Porous {
                16_000_000
            } else {
                9_500_000
            };
            assert_eq!(
                run.mirror_config(base).clip_quads,
                3 * want,
                "{}",
                arm.name()
            );
        }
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
