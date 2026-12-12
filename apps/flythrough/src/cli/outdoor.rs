//! The world source's row (`--source`) and the outdoor testbed's: the spawn, the time of day,
//! the day's length, the sky, and the in-process source switch's frames.

use super::RunMode;
use super::flags::Parsing;
use super::table::{Flag, Section};
use crate::daylight::{Clock, parse_sun, parse_time};
use crate::outdoor::Spawn;
use crate::trees::{FarCanopy, TreeDensity, TreeForm, Woods};

/// The outdoor testbed's flags.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OutdoorArgs {
    /// `--spawn outside|inside`: where `--source outdoor` stands the camera.
    pub(crate) spawn: Spawn,
    /// `--time` and `--day-length`: the clock the run starts with, its cycle paused.
    pub(crate) clock: Clock,
    /// `--sky on|off`: a sky is set; unset, on for `--source outdoor` alone.
    pub(crate) sky: Option<bool>,
    /// The auto exposure takes [`OUTDOOR_MIN`] and [`OUTDOOR_MAX`]: `--source outdoor` with
    /// neither `--exposure` nor `--adaptation`.
    pub(crate) auto: bool,
    /// `--sky-rays N`: the sky rays a lighting pixel casts; unset, the renderer's default.
    pub(crate) sky_rays: Option<u32>,
    /// `--sky-history N`: the visibility pair's cap in frames; unset, the renderer's default.
    pub(crate) sky_history: Option<u32>,
    /// `--key-history N`: the key light's mean's cap in frames; unset, the renderer's default.
    pub(crate) key_history: Option<u32>,
    /// `--trees none|sparse|forest`: the trees stood on the hills.
    pub(crate) trees: TreeDensity,
    /// `--vines on|off`: the hills and the forest stream through the vines' decoration pass
    /// (`outdoor::vines::vined`); off by default.
    pub(crate) vines: bool,
    /// `--tree-form classic|grown`: the trees' prefabs.
    pub(crate) tree_form: TreeForm,
    /// `--woods first|sizes|biomes`: the grown form's layers.
    pub(crate) woods: Woods,
    /// `--far-canopy envelope|voxels|porous|porous-far` (feature `far-read`): what the trees' far copies
    /// are reduced from (ADR-0114's arm).
    pub(crate) far_canopy: FarCanopy,
    /// `--leaf-shadow brick|voxel|absorb`: how the canopy shadows.
    pub(crate) leaf_shadow: crate::LeafShadow,
    /// `--mist`: the mist, none for `off`; unset, the source's ([`super::Args::media`]).
    pub(crate) mist: Option<Option<crate::hud::MistPick>>,
    /// `--aerial N`: the haze's peak, times physical; unset, [`crate::hud::HAZE_PEAK`].
    pub(crate) haze_peak: Option<f32>,
    /// `--penumbra disc|approach`: how the key light's shadow ray makes its penumbra; unset,
    /// [`crate::DEFAULT_PENUMBRA`].
    pub(crate) penumbra: Option<svet_render::settings::Penumbra>,
    /// `--key-far baked|ray`: where the key light's visibility comes from where a voxel is
    /// small on screen (ADR-0079).
    pub(crate) key_far: svet_render::settings::KeyFar,
    /// `--key-far-mix blend|step`: how the store's key visibility joins the ray inside the far
    /// normal's band.
    pub(crate) key_far_mix: svet_render::settings::KeyFarMix,
    /// `--light-history on|off`: the light passes' screen history
    /// (`Lighting::light_history`); unset, the renderer's default.
    pub(crate) light_history: Option<bool>,
    /// `--light-history-far on|off`: the light passes' screen history at the far normal's
    /// weight 1 alone (`Lighting::light_history_far`); unset, the renderer's default.
    pub(crate) light_history_far: Option<bool>,
    /// `--landing-fade on|off`: a landing block's sky visibilities ride the store's fade
    /// (`Lighting::landing_fade`); unset, the renderer's default.
    pub(crate) landing_fade: Option<bool>,
    /// `--source-fade on|off`: a landing's switch of source fades by the block's landing frame
    /// (`Lighting::source_fade`); unset, the renderer's default.
    pub(crate) source_fade: Option<bool>,
    /// `--dig-hold on|rays|off`: what a dig shows until its re-bake lands
    /// (`Lighting::dig_hold`); unset, the renderer's default.
    pub(crate) dig_hold: Option<svet_render::settings::DigHold>,
    /// `--dig-estimate surface|depth`: the held record's estimate under `--dig-hold on`
    /// (`Lighting::dig_estimate`); unset, the renderer's default.
    pub(crate) dig_estimate: Option<svet_render::settings::DigEstimate>,
    /// `--sky-normal face|smoothed`: the normal the baked sky term reads its visibilities by.
    pub(crate) sky_normal: svet_render::settings::SkyNormal,
    /// `--sky-bounce B`: the baked sky term's bounce floor, 0 to 1.
    pub(crate) sky_bounce: f32,
    /// `--column-wait on|off`: the live queue's column wait (`Lighting::column_wait`).
    pub(crate) column_wait: bool,
    /// `--key-cap V|off`: the key ray's length in voxels past which a face counts lit
    /// (`Lighting::key_cap`), 0 for none.
    pub(crate) key_cap: f32,
    /// `--sky-down-skip on|off`: no sky ray from a face looking down (`Lighting::sky_down_skip`).
    pub(crate) sky_down_skip: bool,
    /// `--dump-black`: once a second while the store's black count is over 0, the lighting
    /// pixels with no record value printed by the chunk they hit (`Run::dump_black`).
    pub(crate) dump_black: bool,
    /// `--sky-anchor N|none`: the auto exposure's ceiling anchored `N` EV over the sunlit
    /// ground's exposure while a sky is set (`AutoExposure::sky_anchor_ev`), `Some(None)` for
    /// none; unset, the preset's (none).
    pub(crate) sky_anchor: Option<Option<f32>>,
    /// `--sky-anchor-share X|off`: the share of the view that is sky at and over which the
    /// anchor holds in full (`AutoExposure::sky_anchor_share`), 0 for off; unset, the
    /// preset's (`svet_render::exposure::AutoExposure::DEFAULT_SKY_ANCHOR_SHARE`).
    pub(crate) sky_anchor_share: Option<f32>,
    /// `--sky-anchor-floor X|off`: the share of the hemisphere over the camera's floor that
    /// is open sky at and over which the anchor holds in full (`AutoExposure::
    /// sky_anchor_floor`, ADR-0081), 0 for off; unset, the preset's
    /// (`svet_render::exposure::AutoExposure::DEFAULT_SKY_ANCHOR_FLOOR`).
    pub(crate) sky_anchor_floor: Option<f32>,
    /// `--sky-anchor-lift L|off`: the most the released anchor opens over the anchored
    /// ceiling, in EV (`AutoExposure::sky_anchor_lift`, ADR-0081), `None` for off; unset, the
    /// preset's (`svet_render::exposure::AutoExposure::DEFAULT_SKY_ANCHOR_LIFT`).
    pub(crate) sky_anchor_lift: Option<Option<f32>>,
    /// `--exposure-max EV`: the auto exposure's constant ceiling in EV; unset, the start's
    /// ([`OUTDOOR_MAX`] outdoors, [`CAVE_EXPOSURE_MAX_EV`] in the cave, the preset's
    /// elsewhere).
    pub(crate) exposure_max_ev: Option<f32>,
    /// `--exposure-rate EV/s`: the auto exposure's rate cap (`AutoExposure::rate_ev_s`, 0 for
    /// none); unset, the preset's (`svet_render::exposure::AutoExposure::DEFAULT_EXPOSURE_RATE_EV_S` for the eye).
    pub(crate) exposure_rate: Option<f32>,
    /// `--exposure-highlight P|off`: highlight protection's percentile
    /// (`AutoExposure::highlight_percentile`, 0 for off); unset, the preset's (off).
    pub(crate) exposure_highlight: Option<f32>,
    /// `--exposure-highlight-pull EV|off`: the most highlight protection pulls the eye under
    /// its own exposure (`AutoExposure::highlight_max_pull_ev`), `None` for off; unset,
    /// [`CAVE_HIGHLIGHT_PULL_EV`] for the cave, else the preset's (no bound).
    pub(crate) exposure_highlight_pull: Option<Option<f32>>,
    /// `--exposure-strength K`: how far the auto exposure compensates, in `(0, 1]`
    /// (`AutoExposure::strength`); unset, the preset's
    /// (`svet_render::exposure::AutoExposure::DEFAULT_EXPOSURE_STRENGTH`).
    pub(crate) exposure_strength: Option<f32>,
    /// `--key-cover off|ray`: the source that adds the key light back where
    /// the horizon reads shadow (`Lighting::key_cover`).
    pub(crate) key_cover: svet_render::settings::KeyCover,
    /// `--no-record-sky binary|chain|parents|horizon|floor`: the sky visibility a face with no
    /// record shows (`Lighting::no_record_sky`).
    pub(crate) no_record_sky: svet_render::settings::NoRecordSky,
    /// `--no-record-hold held|seeded`: held with no sky ray, or the ray seeded from it
    /// (`Lighting::no_record_hold`).
    pub(crate) no_record_hold: svet_render::settings::NoRecordHold,
}

impl OutdoorArgs {
    pub fn trees(&self) -> TreeDensity {
        self.trees
    }

    pub fn tree_form(&self) -> TreeForm {
        self.tree_form
    }

    pub fn far_canopy(&self) -> FarCanopy {
        self.far_canopy
    }

    pub fn woods(&self) -> Woods {
        self.woods
    }

    /// The banner's source text: the trees' density under their form
    /// ([`TreeDensity::source_words_in`]).
    pub fn source_words(&self) -> &'static str {
        self.trees.source_words_in(self.tree_form, self.woods)
    }

    pub fn spawn(&self) -> Spawn {
        self.spawn
    }

    /// `--vines`: whether the outdoor hills stream through the vines' pass.
    pub fn vines(&self) -> bool {
        self.vines
    }

    pub fn leaf_shadow(&self) -> crate::LeafShadow {
        self.leaf_shadow
    }

    /// `--exposure-max`'s ceiling and `--exposure-highlight-pull`'s bound on `a`; unset in a
    /// run of the cave (`cave`), [`CAVE_EXPOSURE_MAX_EV`] and [`CAVE_HIGHLIGHT_PULL_EV`].
    pub(crate) fn set_ceiling_and_pull(
        &self,
        a: &mut svet_render::exposure::AutoExposure,
        cave: bool,
    ) {
        let cave_max = cave.then_some(CAVE_EXPOSURE_MAX_EV);
        if let Some(ev) = self.exposure_max_ev.or(cave_max) {
            a.max = ev.exp2();
        }
        if let Some(k) = self.exposure_highlight_pull {
            a.highlight_max_pull_ev = k;
        } else if cave {
            a.highlight_max_pull_ev = Some(CAVE_HIGHLIGHT_PULL_EV);
        }
    }
}

/// The cave's start ceiling in EV, the eye's constant +4 EV (the owner's window of 2026-12-04:
/// strength 0.5 with the other limits off).
pub const CAVE_EXPOSURE_MAX_EV: f32 = 4.0;
/// The cave's start bound on highlight protection's pull, in EV.
pub const CAVE_HIGHLIGHT_PULL_EV: f32 = 1.5;

/// The outdoor start exposure's floor: a sunlit ground reads about 200 to 300 frame radiance
/// units and needs about 6e-4 to 9e-4, far under `AutoExposure::eye()`'s floor of 2^-6.
pub const OUTDOOR_MIN: f32 = 1e-4;
/// The outdoor start exposure's ceiling, 2^4: the eye's constant +4 EV (the owner's window of
/// 2026-12-04).
pub const OUTDOOR_MAX: f32 = 16.0;

/// The `--source` values in the flag's order, which the in-process switch cycles through.
pub const SOURCES: [RunMode; 5] = [
    RunMode::Cave,
    RunMode::Level,
    RunMode::Showcase,
    RunMode::Outdoor,
    RunMode::Ruins,
];

/// The source after `mode` in [`SOURCES`], back to the first after the last; a world that is
/// no source (a room, a rig) goes to the first.
pub fn next_source(mode: RunMode) -> RunMode {
    let i = SOURCES.iter().position(|&m| m == mode);
    SOURCES[i.map_or(0, |i| (i + 1) % SOURCES.len())]
}

/// The World section's first row: `--source`.
pub(super) fn source_flags() -> Vec<Flag<Parsing>> {
    vec![Flag::value(
        &["--source"],
        "cave|level|showcase|outdoor|ruins",
        "the world: the streamed cave, the level, the showcase, the outdoor hills or the ruins \
         demo's canyon",
        |p: &mut Parsing, v| {
            let names = SOURCES.map(|m| (m.source_name().unwrap_or(""), m));
            let mode = v.word(&names, "cave, level, showcase, outdoor or ruins")?;
            p.given.level = mode == RunMode::Level;
            p.given.showcase = mode == RunMode::Showcase;
            p.given.outdoor = mode == RunMode::Outdoor;
            p.given.ruins = mode == RunMode::Ruins;
            Ok(())
        },
    )]
}

/// The outdoor media's flags (ADR-0030): `--aerial` and `--mist`.
fn media_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--aerial"],
            "on|off|N",
            "the aerial perspective (ADR-0030), the switch of both media: each hit's light \
             through the air between it and the camera, read from a volume of the atmosphere \
             built each frame, and the mist; off, neither; on, the aerosol's haze at its peak \
             300 times physical on the view path, scaled by the sun's height (the peak near \
             the horizon, near physical past about 35 degrees up and down); N (1 or more), on \
             with the peak N times physical; the menu's aerial entry steps on, off [on]",
            |p: &mut Parsing, v| {
                if let Ok(peak) = v.text.parse::<f32>() {
                    if !(peak.is_finite() && peak >= 1.0) {
                        return Err(v.takes("on, off or a peak of 1 or more"));
                    }
                    p.args.look.aerial = true;
                    p.args.outdoor.haze_peak = Some(peak);
                    return Ok(());
                }
                p.args.look.aerial = v.on_off()?;
                p.args.outdoor.haze_peak = None;
                Ok(())
            },
        ),
        Flag::value(
            &["--mist"],
            "off|dawn",
            "a ground mist on the sky (ADR-0030), on while the aerial perspective is: dawn is \
             30 per km at its peak at and under the scene's level (the ruins' first lake, else \
             the hills' base), falling by e every 8 metres over it, the density scaled by the \
             sun's height as the haze is; lit by the sky and the key light, with no shadow; the \
             menu's mist entry steps off, dawn [dawn under --source outdoor, else off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.mist = Some(v.word(
                    &[("off", None), ("dawn", Some(crate::hud::DAWN))],
                    "off or dawn",
                )?);
                Ok(())
            },
        ),
    ]
}

impl super::Args {
    /// The media the run starts with: `--mist`'s mist, else the source's, the dawn mist under
    /// `--source outdoor` (the hills, the forest) and none under any other; its base on
    /// [`Self::mist_level_z`].
    pub(crate) fn media(&self) -> crate::hud::Media {
        let source_mist = self.mode.is_outdoor().then_some(crate::hud::DAWN);
        crate::hud::Media {
            haze_peak: self.outdoor.haze_peak.unwrap_or(crate::hud::HAZE_PEAK),
            mist: self.outdoor.mist.unwrap_or(source_mist),
            source_mist,
            level_z: self.mist_level_z(),
        }
    }

    /// The scene's level a mist's base stands on, in world voxel z: the water of the ruins'
    /// first lake (its top voxel's top), else the outdoor hills' base.
    pub(crate) fn mist_level_z(&self) -> f32 {
        let lake = (self.mode == RunMode::Ruins)
            .then(|| {
                ruins::RuinsSource::standalone(self.seed)
                    .canyon
                    .first_lake()
            })
            .flatten();
        lake.map_or(crate::outdoor::BASE_Z, |l| l.level + 1) as f32
    }
}

/// The outdoor testbed's section.
pub(super) fn sections() -> Vec<Section<Parsing>> {
    let mut flags = vec![
        Flag::value(
            &["--spawn"],
            "outside|inside|forest|grove|edge|vista|south|far-south",
            "where --source outdoor starts: 30 m before the cave mouth facing it, 2 m up, \
                 3 m inside the tunnel facing out, 64 m north of the mouth facing north, \
                 2 m up, 10 degrees down, the same in the core of the giant grove nearest the \
                 forest spawn on the seed's region map, or on the border between a grove and \
                 a glade nearest it; or 30 m over the ground facing north, level, at the \
                 forest spawn, 262 m south of the mouth or 557 m south of it (the far \
                 field's forest views) [outside]",
            |p: &mut Parsing, v| {
                let names = Spawn::ALL.map(|s| (s.name(), s));
                p.args.outdoor.spawn = v.word(
                    &names,
                    "outside, inside, forest, grove, edge, vista, south or far-south",
                )?;
                Ok(())
            },
        ),
        Flag::value(
            &["--leaf-shadow"],
            "brick|voxel|absorb",
            "how a canopy shadows the sun and the sky: as its 8^3 bricks (no fleck through \
                 it), voxel by voxel, or as a transmittance by the path through its leaves \
                 [voxel]",
            |p: &mut Parsing, v| {
                let names = crate::LeafShadow::ALL.map(|d| (d.name(), d));
                p.args.outdoor.leaf_shadow = v.word(&names, "brick, voxel or absorb")?;
                Ok(())
            },
        ),
        Flag::value(
            &["--sun"],
            "EL,AZ",
            "fix the sun at this elevation and azimuth in degrees (clockwise from north, \
                 180 south), the moon opposite; the clock's keys then leave it",
            |p: &mut Parsing, v| {
                p.args.outdoor.clock.fixed_sun = Some(parse_sun(v.text)?);
                Ok(())
            },
        ),
        Flag::value(
            &["--time"],
            "HH:MM",
            "the time of day the sky starts at (latitude 45, an equinox); the menu's \
                 time entry steps it an hour [12:00]",
            |p: &mut Parsing, v| {
                p.args.outdoor.clock.minutes = parse_time(v.text)?;
                Ok(())
            },
        ),
        Flag::switch(
            &["--day-cycle"],
            "start with the day cycle running, as the menu's day cycle entry sets it (a reading lever \
                 for the key light's re-bake under a moving sun)",
            |p: &mut Parsing| p.args.outdoor.clock.running = true,
        ),
        Flag::value(
            &["--day-length"],
            "S",
            "seconds for a whole day while the cycle runs (End runs or pauses it), 1 to \
                 86400 [1200]",
            |p: &mut Parsing, v| {
                p.args.outdoor.clock.day_length_s =
                    v.parse_if(|s: &f32| (1.0..=86_400.0).contains(s), "1 to 86400 s")?;
                Ok(())
            },
        ),
        Flag::value(
            &["--sun-radius"],
            "DEG",
            "the sun's angular radius in degrees, 0.05 to 10: a wider disc softens every \
                 sun shadow (the real sun's is 0.2665) [3]",
            |p: &mut Parsing, v| {
                let deg: f32 = v.parse_if(|d: &f32| (0.05..=10.0).contains(d), "0.05 to 10")?;
                p.args.outdoor.clock.sun_radius = deg.to_radians();
                Ok(())
            },
        ),
        Flag::value(
            &["--moon-radius"],
            "DEG",
            "the moon's angular radius in degrees, 0.05 to 10: its disc in the sky and its \
                 shadows' softness [3]",
            |p: &mut Parsing, v| {
                let deg: f32 = v.parse_if(|d: &f32| (0.05..=10.0).contains(d), "0.05 to 10")?;
                p.args.outdoor.clock.moon_radius = deg.to_radians();
                Ok(())
            },
        ),
        Flag::value(
            &["--sky"],
            "on|off",
            "a sky over the world (svet_render::Sky) [on for --source outdoor and --source ruins, else off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.sky = Some(v.on_off()?);
                Ok(())
            },
        ),
        Flag::value(
            &["--switch-at"],
            "F[,F..]",
            "switch the world source in process at these frames, as the menu's source entry \
                 does, and print the spawn's hash at the end (tests)",
            |p: &mut Parsing, v| {
                p.args.switch_at = super::flags::frames(v)?;
                Ok(())
            },
        ),
        Flag::value(
            &["--switch-to"],
            "cave|level|showcase|outdoor|ruins",
            "the source every in-process switch (--switch-at, the menu's source entry) goes \
                 to, instead of the next in --source's order (tests)",
            |p: &mut Parsing, v| {
                let names = SOURCES.map(|m| (m.source_name().unwrap_or(""), m));
                p.args.switch_to = Some(v.word(&names, "cave, level, showcase, outdoor or ruins")?);
                Ok(())
            },
        ),
        Flag::switch(
            &["--spawn-hash"],
            "print the voxel hash of the chunks within 2 of the spawn's chunk at the end, after \
                 waiting for the stream's chunks in flight to arrive (tests)",
            |p: &mut Parsing| {
                p.args.spawn_hash = true;
                p.args.spawn_hash_wait = true;
            },
        ),
    ];
    flags.extend(tree_flags());
    #[cfg(feature = "far-read")]
    flags.push(far_canopy_flag());
    flags.extend(media_flags());
    flags.extend(sky_light_flags());
    flags.extend(key_face_flags());
    flags.extend(ray_lever_flags());
    flags.push(dig_hold_flag());
    flags.push(dig_estimate_flag());
    flags.extend(ceiling_flags());
    flags.extend(exposure_flags());
    vec![Section {
        title: "Outdoors and the sky",
        flags,
    }]
}

/// `flags` (the light queue's) with the testbed's pre-roll drain (`--pre-roll-drain`, a look at
/// the outdoor scenes with their far light baked) and the pre-roll's end (`--pre-roll`) after
/// them.
pub(super) fn with_drain_flags(mut flags: Vec<Flag<Parsing>>) -> Vec<Flag<Parsing>> {
    flags.push(Flag::value(
        &["--pre-roll-drain"],
        "SECONDS",
        "from the first frame hold the camera and bake at 40 ms a frame until the queue is idle or SECONDS pass, 1 to 600; the banner counts the jobs left",
        |p: &mut Parsing, v| {
            let s = v.parse_if(|s: &f64| (1.0..=600.0).contains(s), "1 to 600 s")?;
            p.args.bake.pre_roll_drain = Some(s);
            Ok(())
        },
    ));
    flags.push(Flag::value(
        &["--pre-roll"],
        "full|near|off",
        "where the start-up's light pre-roll ends: full, the near chunks in full and then the coarse pass for up to 5 s; near, at the near chunks (the coarse pass runs in the live queue behind the first frame); off, at once, no near chunk held (a reading's arm); the live queue after the first frame is the same in all three; near and off refuse --pre-roll-drain [near in a window over the outdoor hills; full over every other source, under --headless and with --pre-roll-drain]",
        |p: &mut Parsing, v| {
            p.args.bake.pre_roll =
                Some(v.named(super::PreRollMode::from_name, "full, near or off")?);
            Ok(())
        },
    ));
    flags
}

/// `--vines on|off`.
fn vines_flag() -> Flag<Parsing> {
    Flag::value(
        &["--vines"],
        "on|off",
        "vines hung under the lips of the outdoor hills and their trees: the hills stream \
             through the vines' decoration pass, a several-fold dearer chunk; the \
             streaming line names vines on or off, the banner vines on [off]",
        |p: &mut Parsing, v| {
            p.args.outdoor.vines = v.on_off()?;
            Ok(())
        },
    )
}

/// `--far-canopy`: the trees' far copies' arm (feature `far-read`, Plan 0137 Phase 4).
#[cfg(feature = "far-read")]
fn far_canopy_flag() -> Flag<Parsing> {
    Flag::value(
        &["--far-canopy"],
        "envelope|voxels|porous|porous-far",
        "what the trees' far copies are reduced from: the classic canopy's solid envelope, its \
             voxels under the half rule, or its voxels under the porous rule (the grown form's \
             too), which keeps the crown's share of leaf at every level, or the envelope at level 1 \
             and the porous rule at levels 2 and 3; the banner names it off envelope [envelope]",
        |p: &mut Parsing, v| {
            let names = FarCanopy::ALL.map(|c| (c.name(), c));
            p.args.outdoor.far_canopy = v.word(&names, "envelope, voxels, porous or porous-far")?;
            Ok(())
        },
    )
}

/// `--trees`, `--vines`, `--tree-form` and `--woods`: the trees on the outdoor hills.
fn tree_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--trees"],
            "none|sparse|forest",
            "trees on the outdoor hills, a scatter of about 360 or 3800 trees at least 3 m \
                 apart over a 307 m box; the menu's trees entry cycles them in process [sparse]",
            |p: &mut Parsing, v| {
                let names = TreeDensity::ALL.map(|d| (d.name(), d));
                p.args.outdoor.trees = v.word(&names, "none, sparse or forest")?;
                Ok(())
            },
        ),
        vines_flag(),
        Flag::value(
            &["--tree-form"],
            "classic|grown",
            "the outdoor trees' prefabs: a trunk and a sphere of leaves, or grown by space \
                 colonisation (broadleaf, conifer and bare trees with roots, shrubs and logs, \
                 built at load); the banner's source reads `grown NAME` for the grown form \
                 [classic]",
            |p: &mut Parsing, v| {
                let names = TreeForm::ALL.map(|f| (f.name(), f));
                p.args.outdoor.tree_form = v.word(&names, "classic or grown")?;
                Ok(())
            },
        ),
        Flag::value(
            &["--woods"],
            "first|sizes|biomes",
            "the grown form's layers: first, its trees, shrubs and logs; sizes, one layer per \
                 size class (giants of 38 to 58 m, tall trees of 13 to 24 m, the grown trees, \
                 shrubs, logs), each kept off the larger ones; biomes, the sizes over the whole \
                 hills by region (mixed wood, conifer stand, giant grove, glade, scrub; 307 m \
                 regions), each with its own densities, species and ground; the banner's \
                 source reads `sizes NAME` or `biomes NAME` [first]",
            |p: &mut Parsing, v| {
                let names = Woods::ALL.map(|w| (w.name(), w));
                p.args.outdoor.woods = v.word(&names, "first, sizes or biomes")?;
                Ok(())
            },
        ),
    ]
}

/// `--dig-hold`: what a dig shows until its re-bake lands (`Lighting::dig_hold`).
fn dig_hold_flag() -> Flag<Parsing> {
    Flag::value(
        &["--dig-hold"],
        "on|rays|off",
        "what a dig shows until its re-bake lands, with no light history: on, the store \
             holds each touched brick a record made against the world at the edit (the \
             surface's sky visibility the dig cut through times a near openness), read as any \
             record, and fades to the bake's at the landing, while the ring keeps its records' \
             term; rays, the ring keeps its records' term and the dug faces show their sky \
             rays' running mean; off, the ring and the hole show the ray's seed until the \
             re-bake [on]",
        |p: &mut Parsing, v| {
            p.args.outdoor.dig_hold =
                Some(v.named(svet_render::settings::DigHold::from_name, "on, rays or off")?);
            Ok(())
        },
    )
}

/// `--dig-estimate`: the held record's estimate under `--dig-hold on`
/// (`Lighting::dig_estimate`).
fn dig_estimate_flag() -> Flag<Parsing> {
    Flag::value(
        &["--dig-estimate"],
        "surface|depth",
        "the record a dig holds under --dig-hold on until its re-bake lands, on the faces \
             the dig made: surface, the removed surface's sky visibility times the root of a \
             near openness, at least 0.02 of the open sky; depth, no floor, a ray counting \
             open only where it climbs to the surface's height, the share slid toward its \
             root, so a dug face no ray of which climbs out holds 0 and rises to its light \
             at the landing; surface flashes at depth [depth]",
        |p: &mut Parsing, v| {
            p.args.outdoor.dig_estimate = Some(v.named(
                svet_render::settings::DigEstimate::from_name,
                "surface or depth",
            )?);
            Ok(())
        },
    )
}

/// The section's flags of the sky's light at a hit: the sky rays, their history, the penumbra,
/// the baked term's normal.
fn sky_light_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--sky-rays"],
            "N",
            "cosine-weighted sky rays a lighting pixel casts where no baked sky visibility \
                 is fresh, 0 (bake only) to 4 [1]",
            |p: &mut Parsing, v| {
                let max = svet_render::settings::MAX_SKY_RAYS;
                p.args.outdoor.sky_rays =
                    Some(v.parse_if(|n: &u32| (0..=max).contains(n), "0 to 4")?);
                Ok(())
            },
        ),
        Flag::value(
            &["--sky-history"],
            "N",
            "frames the sky rays' running mean holds at most, 1 to 1024 [64]",
            |p: &mut Parsing, v| {
                let max = svet_render::settings::MAX_SKY_HISTORY;
                p.args.outdoor.sky_history =
                    Some(v.parse_if(|n: &u32| (1..=max).contains(n), "1 to 1024")?);
                Ok(())
            },
        ),
        Flag::value(
            &["--key-history"],
            "N",
            "frames the key light's visibility mean holds at most, 1 to 1024 [256]",
            |p: &mut Parsing, v| {
                let max = svet_render::settings::MAX_SKY_HISTORY;
                p.args.outdoor.key_history =
                    Some(v.parse_if(|n: &u32| (1..=max).contains(n), "1 to 1024")?);
                Ok(())
            },
        ),
        Flag::value(
            &["--penumbra"],
            "disc|approach",
            "the key light's penumbra: a ray to a random point of its disc a frame and its \
                 running mean, or one ray to its centre scored by how close it passes the rock \
                 beside it, taken as the value with no history [disc]",
            |p: &mut Parsing, v| {
                p.args.outdoor.penumbra = Some(v.named(
                    svet_render::settings::Penumbra::from_name,
                    "disc or approach",
                )?);
                Ok(())
            },
        ),
        Flag::value(
            &["--key-far"],
            "baked|column|ray",
            "the key light's visibility where a voxel is small on screen, with no ray and no \
                 history: the store's baked value where fresh, else the column map's horizon \
                 toward the sun; or the horizon alone; or the per-pixel disc ray everywhere \
                 [column]",
            |p: &mut Parsing, v| {
                p.args.outdoor.key_far = v.named(
                    svet_render::settings::KeyFar::from_name,
                    "baked, column or ray",
                )?;
                Ok(())
            },
        ),
        Flag::value(
            &["--key-far-mix"],
            "blend|step",
            "inside the far normal's band under --key-far baked or column: the ray's mean \
                 blended to the far estimate by the band's weight, or the estimate from its \
                 half [step]",
            |p: &mut Parsing, v| {
                p.args.outdoor.key_far_mix =
                    v.named(svet_render::settings::KeyFarMix::from_name, "blend or step")?;
                Ok(())
            },
        ),
        Flag::value(
            &["--light-history"],
            "on|off",
            "the light passes read last frame's lighting through their history test; off, \
                 every lighting pixel is this frame's alone (the upscaler keeps its own \
                 history) [off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.light_history = Some(v.on_off()?);
                Ok(())
            },
        ),
        Flag::value(
            &["--light-history-far"],
            "on|off",
            "with --light-history off, a lighting pixel whose voxel is small enough on screen \
                 that the far normal's weight is 1 reads last frame's lighting; every nearer \
                 pixel is this frame's alone; there a still face keeps the filter's young \
                 picture [on]",
            |p: &mut Parsing, v| {
                p.args.outdoor.light_history_far = Some(v.on_off()?);
                Ok(())
            },
        ),
        Flag::value(
            &["--landing-fade"],
            "on|off",
            "a landing block's sky visibilities ride the store's fade with its light; off, \
                 they change in the frame it lands and only the light history softens it [off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.landing_fade = Some(v.on_off()?);
                Ok(())
            },
        ),
        Flag::value(
            &["--source-fade"],
            "on|off",
            "a landing's switch of source fades: where a pixel takes no light history, its sky \
                 term mixes from the column's answer to the landed block's over the block's \
                 fade, timed by the frame its chunk's first block landed [off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.source_fade = Some(v.on_off()?);
                Ok(())
            },
        ),
        Flag::value(
            &["--sky-normal"],
            "face|smoothed",
            "the normal a face's baked sky light reads its visibilities by: the face's own, \
                 or the 27-count gradient's at every distance (a one-voxel stair reads one \
                 slope) [smoothed]",
            |p: &mut Parsing, v| {
                p.args.outdoor.sky_normal = v.named(
                    svet_render::settings::SkyNormal::from_name,
                    "face or smoothed",
                )?;
                Ok(())
            },
        ),
    ]
}

/// The section's flags of the key light on a cube face (Plan 0100): the source that adds it back
/// under cover.
fn key_face_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--key-cover"],
            "off|ray",
            "the source that adds the key light back on a cube face where its horizon reads \
                 shadow, the larger of the two shown: one ray from the face's centre toward \
                 the sun's disc centre, near [off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.key_cover =
                    v.named(svet_render::settings::KeyCover::from_name, "off or ray")?;
                Ok(())
            },
        ),
        Flag::value(
            &["--no-record-sky"],
            "binary|parents",
            "the sky visibility a face whose chunk holds no record shows (ADR-0103): the column \
                 test's 0 or 1, or the parents' records then the graded column horizon \
                 [parents]",
            |p: &mut Parsing, v| {
                p.args.outdoor.no_record_sky = v.named(
                    svet_render::settings::NoRecordSky::from_name,
                    "binary or parents",
                )?;
                Ok(())
            },
        ),
        Flag::value(
            &["--no-record-hold"],
            "held|seeded",
            "that value shown with no sky ray until the record lands (the landing faded under \
                 --source-fade on), or the sky ray cast and seeded from it [held]",
            |p: &mut Parsing, v| {
                p.args.outdoor.no_record_hold = v.named(
                    svet_render::settings::NoRecordHold::from_name,
                    "held or seeded",
                )?;
                Ok(())
            },
        ),
    ]
}

/// The section's flags after the sky's light at a hit: the slow adapter's two levers on the
/// rays (the key ray's cap, no sky ray from a face looking down) and the baked term's bounce
/// floor.
fn ray_lever_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--key-cap"],
            "V|off",
            "the key light's shadow ray's length in voxels, past which a face counts lit (a \
                 slow adapter's lever) [off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.key_cap = if v.text == "off" {
                    0.0
                } else {
                    v.parse_if(|c: &f32| *c >= 1.0, "a length of at least 1 voxel, or off")?
                };
                Ok(())
            },
        ),
        Flag::value(
            &["--sky-down-skip"],
            "on|off",
            "no sky ray from a face whose normal points down: its sky visibility reads 0 (a \
                 slow adapter's lever) [off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.sky_down_skip = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--sky-bounce"],
            "B",
            "the baked sky light's bounce floor, 0 to 1: this share of a face's visibility is \
                 its brick's six visibilities' mean about the normal [0]",
            |p: &mut Parsing, v| {
                p.args.outdoor.sky_bounce =
                    v.parse_if(|b: &f32| (0.0..=1.0).contains(b), "0 to 1")?;
                Ok(())
            },
        ),
    ]
}

/// The section's flags of the auto exposure's ceiling: anchored to the sky, or a constant.
fn ceiling_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--sky-anchor"],
            "N|none",
            "while a sky is set, the auto exposure opens at most N EV (-4 to 12) over the \
                 exposure that puts sunlit ground at mid-grey, so a noon tunnel stays dark; the \
                 anchor lowers the constant ceiling and never lifts it (a dark sky, as at night, \
                 leaves it); none keeps the constant ceiling [none]",
            |p: &mut Parsing, v| {
                p.args.outdoor.sky_anchor = Some(match v.text {
                    "none" => None,
                    _ => Some(v.parse_if(|n: &f32| (-4.0..=12.0).contains(n), "-4 to 12 or none")?),
                });
                Ok(())
            },
        ),
        Flag::value(
            &["--sky-anchor-share"],
            "X|off",
            "the share of the metered view that is sky (0 to 1) at and over which the sky \
                 anchor holds in full; under it the ceiling releases toward the constant one, \
                 all the way with no sky in view, as a fade at the exposure's rate (a tunnel \
                 exposes for its walls); off holds the anchor whatever is in view [0.00390625: 1/256]",
            |p: &mut Parsing, v| {
                p.args.outdoor.sky_anchor_share = Some(match v.text {
                    "off" => 0.0,
                    _ => v.parse_if(|n: &f32| *n > 0.0 && *n <= 1.0, "over 0 to 1, or off")?,
                });
                Ok(())
            },
        ),
        Flag::value(
            &["--sky-anchor-floor"],
            "X|off",
            "the share of the sky over the camera's floor (the baked sky visibility of the \
                 floor under the eye, 0 to 1) at and over which the sky anchor holds in full, \
                 whatever is in view; the anchor holds by the larger of this and the view's \
                 share, so it releases only where both are low (a tunnel, a cave); off \
                 anchors by the view alone [0.0625]",
            |p: &mut Parsing, v| {
                p.args.outdoor.sky_anchor_floor = Some(match v.text {
                    "off" => 0.0,
                    _ => v.parse_if(|n: &f32| *n > 0.0 && *n <= 1.0, "over 0 to 1, or off")?,
                });
                Ok(())
            },
        ),
        Flag::value(
            &["--sky-anchor-lift"],
            "L|off",
            "by day, where the sky anchor releases (no sky in view, little over the floor), \
                 the auto exposure opens at most L EV (0 to 12) over the anchored ceiling, so \
                 a tunnel or cave stays dark against the daylight it is cut from; 0 holds the \
                 anchor everywhere; a dark sky, as at night, is untouched; off releases to the \
                 constant ceiling [4]",
            |p: &mut Parsing, v| {
                p.args.outdoor.sky_anchor_lift = Some(match v.text {
                    "off" => None,
                    _ => Some(v.parse_if(|n: &f32| (0.0..=12.0).contains(n), "0 to 12 or off")?),
                });
                Ok(())
            },
        ),
        Flag::value(
            &["--column-wait"],
            "on|off",
            "on, the live queue bakes a chunk once every column over its reach holds all the \
                 chunks the streamer will hold; off, once none of those chunks waits to \
                 upload, and a chunk baked under a column not yet final bakes again once \
                 when it is (faster first light, a provisional sky meanwhile) [off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.column_wait = v.on_off()?;
                Ok(())
            },
        ),
        Flag::switch(
            &["--dump-black"],
            "once a second while the store's black count is over 0, print the lighting pixels \
                 with no record value grouped by the chunk they hit: its distance in chunks, \
                 whether it holds a block, its queue tracks, the chunks that hold its columns \
                 from final and whether its reach crosses the full radius (a reading lever; \
                 counts the store's reads)",
            |p: &mut Parsing| {
                p.args.outdoor.dump_black = true;
            },
        ),
        Flag::value(
            &["--exposure-max"],
            "EV",
            "the auto exposure's constant ceiling in EV, -16 to 8 [+4]",
            |p: &mut Parsing, v| {
                p.args.outdoor.exposure_max_ev =
                    Some(v.parse_if(|n: &f32| (-16.0..=8.0).contains(n), "-16 to 8")?);
                Ok(())
            },
        ),
    ]
}

/// The section's flags of the auto exposure's step and caps: its rate, highlight protection
/// and its pull, and how far it compensates.
fn exposure_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--exposure-rate"],
            "EV/s",
            "the most the auto exposure moves toward its target a second, 0 to 64, 0 for no \
                 cap (a step is capped at a 15 fps frame's) [3.75: 1/16 EV a frame at 60 Hz]",
            |p: &mut Parsing, v| {
                p.args.outdoor.exposure_rate =
                    Some(v.parse_if(|n: &f32| (0.0..=64.0).contains(n), "0 to 64")?);
                Ok(())
            },
        ),
        Flag::value(
            &["--exposure-highlight"],
            "P|off",
            "highlight protection: the auto exposure is also capped so the brightest 100 - P \
                 percent of the view (the hits' brightest channel, per 8 x 8 tile; never the \
                 sky) stays at or under the tone curve's 0.95, 50 to 100; the HUD's exposure \
                 row reads the cap as `hi`; off lets the bright tail clip [off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.exposure_highlight = Some(match v.text {
                    "off" => 0.0,
                    _ => v.parse_if(|n: &f32| (50.0..=100.0).contains(n), "50 to 100, or off")?,
                });
                Ok(())
            },
        ),
        Flag::value(
            &["--exposure-highlight-pull"],
            "EV|off",
            "the most highlight protection pulls the auto exposure under the one it holds with \
                 the protection off, 0 to 16 EV, so a view full of bright tiles darkens by at \
                 most that; off bounds nothing [1.5 for the cave, else off]",
            |p: &mut Parsing, v| {
                p.args.outdoor.exposure_highlight_pull = Some(match v.text {
                    "off" => None,
                    _ => Some(v.parse_if(|n: &f32| (0.0..=16.0).contains(n), "0 to 16, or off")?),
                });
                Ok(())
            },
        ),
        Flag::value(
            &["--exposure-strength"],
            "K",
            "how far the auto exposure compensates, over 0 to 1: the eye steps toward the \
                 meter pulled toward a pivot, pivot + K (meter - pivot) in EV (the pivot: the \
                 sunlit ground's exposure under a sky, anchored or not, else exposure 1), so at 0.5 a \
                 scene 3 EV off the pivot moves the eye 1.5 EV and dark places read darker, \
                 bright ones brighter; the clamps, the ceiling and the rate act after it; the \
                 HUD's exposure row reads it as `strength` [0.5]",
            |p: &mut Parsing, v| {
                p.args.outdoor.exposure_strength =
                    Some(v.parse_if(|n: &f32| *n > 0.0 && *n <= 1.0, "over 0 to 1")?);
                Ok(())
            },
        ),
    ]
}

/// The refusal of a world flag beside `--source outdoor`.
pub(super) const OUTDOOR_REFUSES: &str = "--source outdoor builds its own hills; it does not \
     take --level, --vault, --room, --thin-rig, --seam-rig, --save or --replay";
