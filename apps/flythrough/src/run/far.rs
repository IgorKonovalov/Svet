//! The far field in the fly-through (ADR-0028, ADR-0095): the clip levels streamed around the
//! eye with the near chunks (`ClipResidency` on the streamer under `--far-rule`, meshed on its
//! workers), waited for by loading's far stage (`run::loading`) and under `--settle-far` by
//! the settle (`run::settle`), rasterised under `--far-field on` and then the menu's `far
//! field` cycle (on, the `levels` view, off) and `far field normals` switch, and the readings
//! `--far-read` takes from the frames it names (`run::far_read`, feature `far-read`).
//!
//! The mirror's level windows scroll with the eye, so each level holds its ball wherever the
//! eye flies; the switch distances follow the streamer's live `r_full` and `r_clip`.

use super::Run;
use crate::cli::flags::Parsing;
use crate::cli::table::Flag;
use crate::setup::Gfx;
use svet_world::lod::{CLIP_LEVELS, ClipResidency, MipRule};

/// Each level's ball radius in its clip chunks (`ClipResidency::default`'s): the switch
/// distances' and the far limit's.
pub(crate) const R_CLIP: i32 = 22;

/// `--far-field`, `--far-rule`, `--settle-far`, and `--far-read` under the feature
/// `far-read`.
pub(crate) fn far_flags() -> Vec<Flag<Parsing>> {
    #[allow(unused_mut, reason = "pushed to under the feature far-read")]
    let mut flags = vec![
        Flag::value(
            &["--far-field"],
            "on|off",
            "the far field, clip levels streamed around the eye and rasterised (outdoor, ruins) [off]",
            |p: &mut Parsing, v| {
                p.args.far_draw = match v.text {
                    "on" => true,
                    "off" => false,
                    _ => return Err(v.takes("on|off")),
                };
                Ok(())
            },
        ),
        Flag::value(
            &["--far-rule"],
            "level|volume",
            "the far field's mip rule at start-up: a cell solid with 4 of its 8 children, level \
                 by level, or with half of its voxels; the banner's far row names it [level]",
            |p: &mut Parsing, v| {
                p.args.far_rule = match v.text {
                    "level" => MipRule::Half,
                    "volume" => MipRule::HalfVolume,
                    _ => return Err(v.takes("level|volume")),
                };
                Ok(())
            },
        ),
        Flag::switch(
            &["--settle-far"],
            "with --headless: --settled-start that also waits for every far level's ball \
                 streamed and mirrored; a level short of its ball with the streamer idle \
                 prints `settled far: unsettled ...`",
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

/// The streamer's far field under `profile`: [`far_levels`] levels of radius [`R_CLIP`],
/// under `rule`.
pub(crate) fn clip_residency(profile: svet_render::Profile, rule: MipRule) -> ClipResidency {
    ClipResidency {
        levels: far_levels(profile),
        r_clip: R_CLIP,
        rule,
        ..ClipResidency::default()
    }
}

/// `--far-rule`'s word for `rule`.
pub(crate) fn rule_word(rule: MipRule) -> &'static str {
    match rule {
        MipRule::Half => "level",
        MipRule::HalfVolume => "volume",
        MipRule::AnySolid => "any",
    }
}

/// The banner's far row at the start of a run under `args`: on, its levels and far limit at
/// [`R_CLIP`], the gradient clip normal, `--far-rule`.
pub(crate) fn far_row(args: &crate::cli::Args) -> crate::hud::FarRow {
    let levels = far_levels(args.profile);
    crate::hud::FarRow {
        mode: crate::hud::FarMode::On,
        levels,
        limit_m: (switch_t(args.residency.r_full, R_CLIP, levels)[3] / 10.0) as u32,
        face: false,
        rule: rule_word(args.far_rule),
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

/// The footprint switch (`LookSettings::far_footprint`) over `switch` ([`switch_t`]) for a frame
/// of focal length `focal_px` in internal pixels: level `k` starts at
/// `min(switch[k - 1], floor(2^(k - 1) f / P))` voxels, so every level but the last ends where
/// its cell (`2^k` voxels) still spans `P` pixels or more; the far limit (`switch[3]`) stays.
/// With it, the last level's first voxel distance under `P` pixels, `floor(2^levels f / P)`.
/// Off: `switch` as it is and `None`.
pub(crate) fn footprint_switch(
    switch: [f32; 4],
    levels: u8,
    focal_px: f32,
    footprint: svet_render::settings::FarFootprint,
) -> ([f32; 4], Option<f32>) {
    let Some(p) = footprint.px() else {
        return (switch, None);
    };
    let span = |k: u8| (f64::from(1u32 << k) * f64::from(focal_px) / f64::from(p)).floor() as f32;
    let mut out = switch;
    for k in 1..=levels.min(CLIP_LEVELS) {
        let i = usize::from(k) - 1;
        out[i] = out[i].min(span(k - 1));
    }
    (out, Some(span(levels)))
}

/// Mirror bytes the far field adds to the run's reservation for its records and their slots
/// (the census reads 0.135 to 0.184 GB for three levels); its quad pool is reserved apart
/// ([`CLIP_QUADS`]).
const FAR_BUDGET: u64 = 256 << 20;

/// Quads the mirror's pool reserves a level, the three levels sharing one pool: the census of
/// the vista's ball of radius 22 under the forest takes 19.95 million in the pool's bins (18.10
/// million live, 9.27 million of the ranges at level 1; the log's brief 4a fix), and three
/// levels hold 26 % over that: 201.6 MB, past a 128 MiB storage binding (an adapter that binds
/// no more holds the pool to its binding).
const CLIP_QUADS: u32 = 8_400_000;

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
        let c = clip_residency(self.args.profile, self.args.far_rule);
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

    /// The switch the frame takes now: [`switch_t`] at the live radii under the footprint
    /// switch of the menu's `far footprint` entry, at the camera's field of view over an
    /// internal frame `height` pixels tall.
    pub(crate) fn live_switch(&self, height: u32) -> [f32; 4] {
        let levels = far_levels(self.args.profile);
        let focal = svet_render::bake::Bands::focal_px(height, self.fly.camera.vfov);
        let (r_full, r_clip) = self.live_radii();
        let switch = switch_t(r_full, r_clip, levels);
        footprint_switch(switch, levels, focal, self.modes.look.far_footprint).0
    }

    /// The switch at the live radii handed to the mirror before each sync (the order of its
    /// clip uploads), and to the frame when the menu's `far field` entry changed it
    /// (`Run::far_applied`) or the switch moved (`Run::far_switch`: the radii, the footprint
    /// entry, or the internal frame's height): the draw list, the dissolve and the near
    /// march's limit follow.
    pub(crate) fn far_live_step(&mut self) {
        let Some(row) = self.modes.far.as_ref() else {
            return;
        };
        let on = row.on(self.modes.field_look());
        let levels_view = on && row.mode == crate::hud::FarMode::Levels;
        if !self.far_placed {
            return;
        }
        let Some(height) = self.gfx.as_ref().map(|g| g.frame.internal_size()[1]) else {
            return;
        };
        let switch = self.live_switch(height);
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

    /// Hands the far field's levels to the mirror, whose syncs from now on take the clip
    /// chunks the stream generates around the eye; the frame's switch with them.
    pub(crate) fn set_far(&mut self, gfx: &mut Gfx) {
        let levels = far_levels(self.args.profile);
        let switch = self.live_switch(gfx.frame.internal_size()[1]);
        gfx.mirror.set_far(levels, switch);
    }

    /// Turns the far field on once loading's far stage has its clip chunks mirrored, and runs
    /// the sun term's refresh to empty; prints its rows.
    pub(crate) fn place_far(&mut self, gfx: &mut Gfx) {
        self.far_placed = true;
        self.far_applied = true;
        let switch = self.live_switch(gfx.frame.internal_size()[1]);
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
    use svet_render::bake::Bands;
    use svet_render::settings::{FarFootprint, FarSunStep};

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

    /// Plan 0033 brief 7b, bar 1: at `r_full` 16 over three levels, the levels' starts and the
    /// far limit in voxels under each footprint switch, `f` the focal length of 1080 and 720
    /// internal lines at a vertical field of 1 radian (the bar's figures; the fly-through's
    /// camera is 70 degrees, and the run passes its own). Off is `switch_t` bit for bit at any
    /// frame. Every level but the last ends where its cell (`2^k` voxels) spans `P` pixels or
    /// more, and the last level's first voxel under `P` pixels comes back.
    #[test]
    fn the_footprint_switch_holds_a_cell_over_its_pixels() {
        let base = switch_t(16, R_CLIP, 3);
        assert_eq!(base, [864.0, 2496.0, 4992.0, 10240.0]);
        let [f1080, f720] = [1080, 720].map(|h| Bands::focal_px(h, 1.0));
        for f in [f1080, f720, 1.0, 1e6] {
            let (s, under) = footprint_switch(base, 3, f, FarFootprint::Off);
            assert_eq!(s.map(f32::to_bits), base.map(f32::to_bits));
            assert_eq!(under, None);
        }
        for (p, f, starts, under) in [
            (FarFootprint::Px1, f1080, [864.0, 1976.0, 3953.0], 7907.0),
            (FarFootprint::Px1, f720, [658.0, 1317.0, 2635.0], 5271.0),
            (FarFootprint::Px2, f1080, [494.0, 988.0, 1976.0], 3953.0),
            (FarFootprint::Px2, f720, [329.0, 658.0, 1317.0], 2635.0),
        ] {
            let (s, last) = footprint_switch(base, 3, f, p);
            assert_eq!(s, [starts[0], starts[1], starts[2], 10240.0], "{p:?} {f}");
            assert_eq!(last, Some(under), "{p:?} {f}");
            let px = p.px().unwrap() as f32;
            for (k, end) in s.iter().enumerate().take(3).skip(1) {
                let cell = (1u32 << k) as f32;
                assert!(
                    cell * f / end >= px,
                    "{p:?} {f}: level {k} ends under {px} px"
                );
            }
            assert!(
                8.0 * f / under >= px && 8.0 * f / (under + 1.0) < px,
                "{p:?} {f}"
            );
        }
    }

    /// The menu's `far footprint` and `far sun step` entries (Look page) step their values
    /// with no restart, and the look row names the one in force: the footprint while the far
    /// field is placed (`far footprint off`, `1 px`, `2 px`), the sun step then too and off its
    /// default always. Without a far field the footprint entry is refused. The run's switch
    /// follows the footprint: its starts move, the far limit stays.
    #[test]
    fn the_far_arms_step_and_show_their_modes() {
        let look = |run: &Run| run.modes.row(HudRow::Look);

        let mut run = bare_run(carved_rock());
        assert!(!look(&run).contains("far footprint"), "{}", look(&run));
        assert!(!look(&run).contains("far sun step"), "{}", look(&run));
        let footprint = entries().find(|e| e.label == "far footprint").unwrap();
        let EntryKind::Toggle(t) = footprint.kind else {
            panic!("a toggle")
        };
        assert_eq!(
            t.needs.unwrap().check(&run.modes, &run.run_view()),
            Err("needs --far-field")
        );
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
        assert!(look(&run).contains("far field on, 3 levels to 1024 m, normals gradient, rule level, far footprint off, far sun step key"));
        assert_eq!(run.live_switch(720), base);
        for (want, words) in [
            (FarFootprint::Px1, "far footprint 1 px"),
            (FarFootprint::Px2, "far footprint 2 px"),
            (FarFootprint::Off, "far footprint off"),
        ] {
            enter(&mut run, "far footprint");
            assert_eq!(run.modes.look.far_footprint, want);
            assert!(look(&run).contains(words), "{}", look(&run));
            assert_eq!((t.get)(&run.modes), words);
            let s = run.live_switch(720);
            assert_eq!(s[3], base[3], "the far limit stays");
            assert_eq!(s == base, want == FarFootprint::Off, "{s:?}");
        }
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
    /// field off` and `far field on` in turn, shown from each activation; the `far field normals`
    /// entry flips `normals gradient` to `normals face`; `--far-rule volume` names `rule volume`
    /// and the default `rule level`; under the field look the row reads `far field off (field
    /// look)`. The levels stream with the eye, so an eye far from the spawn changes nothing in it.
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
        let on = "far field on, 3 levels to 1024 m, normals gradient, rule level";
        assert_eq!(far_row(&run), on);
        for want in [
            "far field levels, 3 levels to 1024 m, normals gradient, rule level",
            "far field off",
            on,
        ] {
            run.modes.banner_at = -1.0e9;
            enter(&mut run, "far field");
            assert!(run.modes.banner_at > -1.0e9, "shown from the activation");
            run.far_live_step();
            assert_eq!(far_row(&run), want);
        }
        enter(&mut run, "far field normals");
        assert_eq!(
            far_row(&run),
            "far field on, 3 levels to 1024 m, normals face, rule level"
        );
        enter(&mut run, "far field normals");
        assert_eq!(far_row(&run), on);
        let volume = parse_args_from(argv(&["--far-field", "on", "--far-rule", "volume"]))
            .expect("parses")
            .start_modes(0.0)
            .far
            .expect("placed");
        assert_eq!(volume.rule, "volume");
        run.modes.look.normal_mode = svet_render::settings::NormalMode::Contour;
        assert_eq!(far_row(&run), "far field off (field look)");
        run.modes.look.normal_mode = svet_render::settings::NormalMode::Face;
        run.fly.camera.position =
            svet_render::glam::Vec3::new(run.spawn.0[0] as f32 + 1001.0, 0.0, 0.0);
        run.far_live_step();
        assert_eq!(far_row(&run), on);
    }
}
