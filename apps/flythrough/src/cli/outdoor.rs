//! The world source's row (`--source`) and the outdoor testbed's: the spawn, the time of day,
//! the day's length, the sky, and the in-process source switch's frames.

use super::RunMode;
use super::flags::Parsing;
use super::table::{Flag, Section};
use crate::daylight::{Clock, parse_moon_phase, parse_sun, parse_time};
use crate::outdoor::Spawn;
use crate::trees::{TreeDensity, Woods};

/// The outdoor testbed's flags.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OutdoorArgs {
    /// `--spawn outside|inside`: where `--source outdoor` stands the camera.
    pub(crate) spawn: Spawn,
    /// `--time` and `--day-length`: the clock the run starts with, its cycle paused.
    pub(crate) clock: Clock,
    /// `--sky on|off`: a sky is set; unset, on for `--source outdoor`, `ruins` and `mountains`.
    pub(crate) sky: Option<bool>,
    /// The auto exposure takes [`OUTDOOR_MIN`]: `--source outdoor` with
    /// neither `--exposure` nor `--adaptation`.
    pub(crate) auto: bool,
    /// `--trees none|sparse|forest`: the trees stood on the hills.
    pub(crate) trees: TreeDensity,
    /// `--vines on|off`: the hills and the forest stream through the vines' decoration pass
    /// (`outdoor::vines::vined`); off by default.
    pub(crate) vines: bool,
    /// `--woods sizes|biomes`: the grown forest's layers.
    pub(crate) woods: Woods,
    /// `--leaf-shadow brick|voxel|absorb`: how the canopy shadows.
    pub(crate) leaf_shadow: crate::LeafShadow,
    /// `--mist`: the mist, none for `off`; unset, the source's ([`super::Args::media`]).
    pub(crate) mist: Option<Option<crate::hud::MistPick>>,
    /// `--aerial N`: the haze's peak, times physical; unset, [`crate::hud::HAZE_PEAK`].
    pub(crate) haze_peak: Option<f32>,
    /// `--exposure-rate EV/s`: the auto exposure's rate cap (`AutoExposure::rate_ev_s`, 0 for
    /// none); unset, the preset's (`svet_render::exposure::AutoExposure::DEFAULT_EXPOSURE_RATE_EV_S` for the eye).
    pub(crate) exposure_rate: Option<f32>,
    /// `--exposure-strength K`: how far the auto exposure compensates, in `(0, 1]`
    /// (`AutoExposure::strength`); unset, the preset's
    /// (`svet_render::exposure::AutoExposure::DEFAULT_EXPOSURE_STRENGTH`).
    pub(crate) exposure_strength: Option<f32>,
    /// `--entity-sun-shadow off|hard`: an entity's key shadow on a world face
    /// (`Lighting::entity_sun_shadow`).
    pub(crate) entity_sun_shadow: svet_render::settings::EntitySunShadow,
}

impl OutdoorArgs {
    pub fn trees(&self) -> TreeDensity {
        self.trees
    }

    pub fn woods(&self) -> Woods {
        self.woods
    }

    /// The banner's source text: the trees' density under their woods mode
    /// ([`TreeDensity::source_words_in`]).
    pub fn source_words(&self) -> &'static str {
        self.trees.source_words_in(self.woods)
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
}

/// The outdoor start exposure's floor: a sunlit ground reads about 200 to 300 frame radiance
/// units and needs about 6e-4 to 9e-4, far under `AutoExposure::eye()`'s floor of 2^-6.
pub const OUTDOOR_MIN: f32 = 1e-4;

/// The `--source` values in the flag's order, which the in-process switch cycles through.
pub const SOURCES: [RunMode; 11] = [
    RunMode::Cave,
    RunMode::Level,
    RunMode::Showcase,
    RunMode::Outdoor,
    RunMode::Ruins,
    RunMode::Beach,
    RunMode::NotreDame,
    RunMode::Mountains,
    RunMode::Specimens,
    RunMode::Nepal,
    RunMode::Crystals,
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
        "cave|level|showcase|outdoor|ruins|beach|notre-dame|mountains|specimens|nepal|crystals",
        "the world: the streamed cave, the level, the showcase, the outdoor hills, the ruins \
         demo's canyon, the tropical atoll beach, 5 cm Notre-Dame de Paris, the kilometre-relief \
         alpine mountains, the flora specimens studio, the 1:1 Upper Khumbu Nepal Himalayas or the \
         endless seven-hue crystal cavern",
        |p: &mut Parsing, v| {
            let names = SOURCES.map(|m| (m.source_name().unwrap_or(""), m));
            let mode = v.word(
                &names,
                "cave, level, showcase, outdoor, ruins, beach, notre-dame, mountains, specimens, nepal or crystals",
            )?;
            p.given.crystals = mode == RunMode::Crystals;
            p.given.level = mode == RunMode::Level;
            p.given.showcase = mode == RunMode::Showcase;
            p.given.outdoor = mode == RunMode::Outdoor;
            p.given.ruins = mode == RunMode::Ruins;
            p.given.beach = mode == RunMode::Beach;
            p.given.notre_dame = mode == RunMode::NotreDame;
            p.given.mountains = mode == RunMode::Mountains;
            p.given.specimens = mode == RunMode::Specimens;
            p.given.nepal = mode == RunMode::Nepal;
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
             50 times physical on the view path, scaled by the sun's height (the peak near \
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
        Flag::value(
            &["--water-reflection"],
            "sky|trace",
            "optical liquid surface reflections (ADR-0029): sky reflects the sky-view LUT plus \
             footprint-spread sun/moon glint; trace traces a world reflection ray using the \
             profile's tier (coarse on floor/performance/high, full on rich) [profile default]",
            |p: &mut Parsing, v| {
                use svet_render::settings::WaterReflection;
                let traced = if p.args.profile == svet_render::Profile::Rich {
                    WaterReflection::FullTrace
                } else {
                    WaterReflection::CoarseTrace
                };
                p.args.look.water_reflection = v.word(
                    &[("sky", WaterReflection::Sky), ("trace", traced)],
                    "sky or trace",
                )?;
                Ok(())
            },
        ),
        Flag::value(
            &["--water-foam"],
            "0..2",
            "coastal surf foam, storm whitecap and gentle-slope beach swash intensity multiplier \
             (ADR-0146): 0 disables foam and swash, 1 open-sea default, up to 2 \
             [1 on --source beach, else 0]",
            |p: &mut Parsing, v| {
                p.args.look.water_foam = v.parse_if::<f32>(
                    |x| x.is_finite() && (0.0..=2.0).contains(x),
                    "a number in 0..=2",
                )?;
                p.given.water_foam = true;
                Ok(())
            },
        ),
        Flag::value(
            &["--water-caustics"],
            "0..2",
            "seabed wave-Jacobian caustics and submerged volumetric sun-shaft intensity \
             multiplier (ADR-0146): 0 disables caustics and shafts, 1 default, up to 2 [1]",
            |p: &mut Parsing, v| {
                p.args.look.water_caustics = v.parse_if::<f32>(
                    |x| x.is_finite() && (0.0..=2.0).contains(x),
                    "a number in 0..=2",
                )?;
                Ok(())
            },
        ),
        Flag::value(
            &["--clouds"],
            "off|low|medium|high",
            "volumetric cloud quality tier (ADR-0030): off (disabled, 0 B), low (32 steps, \
             portable), medium (48 steps, floor/high), high (64 steps, rich); the menu's clouds \
             entry cycles the tiers [the profile's: medium, low at portable, high at rich]",
            |p: &mut Parsing, v| {
                p.args.look.clouds = v.named(
                    svet_render::CloudQuality::from_name,
                    "off, low, medium or high",
                )?;
                p.args.look.clouds_given = true;
                Ok(())
            },
        ),
        Flag::value(
            &["--weather"],
            "off|low|medium|high|clear|rain|storm|snow|fog|cycle|front|drip|spores|arcs",
            "cosmetic weather quality tier or starting preset (ADR-0031, ADR-0134): quality \
             off|low|medium|high [the profile's: medium, low at portable, high at rich], or \
             preset clear|rain|storm|snow|fog|cycle|front|drip|spores|arcs; live sliders and \
             moisture readout sit in the weather menu group",
            |p: &mut Parsing, v| {
                if let Some(q) = svet_render::WeatherQuality::from_name(v.text) {
                    p.args.look.weather = q;
                    p.args.look.weather_given = true;
                    return Ok(());
                }
                if let Some(preset) = crate::hud::weather::WeatherPreset::from_name(v.text) {
                    p.args.look.weather_preset = preset;
                    if preset != crate::hud::weather::WeatherPreset::Clear
                        && p.args.look.weather == svet_render::WeatherQuality::Off
                    {
                        p.args.look.weather = svet_render::WeatherQuality::Medium;
                    }
                    p.args.look.weather_given = true;
                    return Ok(());
                }
                Err(v.takes(
                    "off, low, medium, high, clear, rain, storm, snow, fog, cycle, front, drip, spores or arcs",
                ))
            },
        ),
    ]
}

/// Cosmetic near-camera sub-voxel vegetation flags (`ADR-0129`, `Plan 0127`, `Plan 0174`):
/// `--grass`, `--foliage-detail`, `--wind`.
fn vegetation_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--grass"],
            "off|on",
            "near-camera cosmetic 2.5 cm sub-voxel meadow grass and wildflowers (ADR-0129, \
             Plan 0127): off (disabled, 0 B) or on (2.5 cm, 32^3/brick) [profile default]",
            |p: &mut Parsing, v| {
                p.args.look.grass =
                    v.named(svet_render::settings::Grass::from_name, "off or on")?;
                p.args.look.grass_given = true;
                Ok(())
            },
        ),
        Flag::value(
            &["--foliage-detail"],
            "off|on|vines|rich-vines|fringes|rich-dapple",
            "near-camera cosmetic 2.5 cm sub-voxel hanging vines, weeping willow tendrils, \
             opt-in still canopy leaf fringes and Rich shadow dapple (ADR-0129, Plan 0174): \
             off (portable/performance), vines (or on; floor/high default), rich-vines (rich \
             default), fringes, or rich-dapple [profile default]",
            |p: &mut Parsing, v| {
                p.args.look.foliage_detail = v.named(
                    svet_render::settings::FoliageDetail::from_name,
                    "off, on, vines, rich-vines, fringes or rich-dapple",
                )?;
                p.args.look.foliage_detail_given = true;
                Ok(())
            },
        ),
        Flag::value(
            &["--wind"],
            "off|STRENGTH[,DIR[,SCALE[,SPEED]]]",
            "stateless directional gust wind for sub-voxel grass and hanging vines (ADR-0129, \
             Plan 0127, Plan 0174): off or 0 (bit-still), or strength 0..12 with optional \
             direction_deg, gust_scale_m and gust_speed [3,35,14,3.5]",
            |p: &mut Parsing, v| {
                p.args.look.wind = parse_wind_flag(v)?;
                p.args.look.wind_given = true;
                Ok(())
            },
        ),
    ]
}

fn parse_wind_flag(v: &super::table::Val<'_>) -> Result<svet_render::settings::Wind, String> {
    let raw = v.text.trim();
    let mut w = svet_render::settings::Wind::default();
    if raw.eq_ignore_ascii_case("off") {
        w.strength = 0.0;
        return Ok(w);
    }
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.is_empty() || parts.len() > 4 {
        return Err(v.takes("off or STRENGTH[,DIR[,SCALE[,SPEED]]]"));
    }
    let parse_f = |s: &str| {
        s.trim()
            .parse::<f32>()
            .ok()
            .filter(|x| x.is_finite())
            .ok_or_else(|| v.takes("finite number"))
    };
    w.strength = parse_f(parts[0])?;
    if !(0.0..=12.0).contains(&w.strength) {
        return Err(v.takes("strength in 0..=12"));
    }
    if let Some(&s) = parts.get(1) {
        w.direction_deg = parse_f(s)?.rem_euclid(360.0);
    }
    if let Some(&s) = parts.get(2) {
        let sc = parse_f(s)?;
        if !(4.0..=64.0).contains(&sc) {
            return Err(v.takes("gust_scale_m in 4..=64"));
        }
        w.gust_scale_m = sc;
    }
    if let Some(&s) = parts.get(3) {
        let sp = parse_f(s)?;
        if !(0.0..=20.0).contains(&sp) {
            return Err(v.takes("gust_speed in 0..=20"));
        }
        w.gust_speed = sp;
    }
    Ok(w.clamped())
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
    /// first lake (its top voxel's top), the atoll's sea level (`SEA_LEVEL_Z + 1`), the mountain
    /// glacial lake, the Seine water level, else the outdoor hills' base.
    pub fn mist_level_z(&self) -> f32 {
        if self.mode == RunMode::Beach {
            return (atoll::SEA_LEVEL_Z + 1) as f32;
        }
        if self.mode == RunMode::Mountains {
            return (terrain::MOUNTAIN_LAKE_LEVEL + 1) as f32;
        }
        if self.mode == RunMode::NotreDame {
            return (::notre_dame::SEINE_WATER_Z + 1) as f32;
        }
        if self.mode == RunMode::Nepal {
            return 0.0;
        }
        let lake = (self.mode == RunMode::Ruins)
            .then(|| {
                ruins::RuinsSource::standalone(self.seed)
                    .canyon
                    .first_lake()
            })
            .flatten();
        lake.map_or(crate::outdoor::BASE_Z, |l| l.level + 1) as f32
    }

    /// The scene's top span in voxels, the far fill's sweep toward the key light reaches by
    /// it (ADR-0119; `svet_runtime::streaming::key_light_sweep`): the ruins canyon's raw
    /// heights with its tallest structure, Notre-Dame's tower relief, the mountain relief, the
    /// outdoor hills' relief, and 0 (no sweep) for a scene with no far field or flat `1 km`
    /// ocean horizons (`RunMode::Beach`).
    pub fn top_span(&self) -> f32 {
        match self.mode {
            RunMode::Ruins => {
                let (lo, hi) = ruins::Canyon::new(self.seed).z_range();
                (hi - lo + ruins::MAX_HEIGHT) as f32
            }
            RunMode::Mountains => terrain::MOUNTAIN_MAX_PEAK_Z as f32,
            RunMode::NotreDame => ::notre_dame::TOP_SPAN as f32,
            RunMode::Nepal => nepal::TOP_SPAN as f32,
            m if m.is_outdoor() => crate::outdoor::TOP_SPAN as f32,
            _ => 0.0,
        }
    }
}

/// The outdoor testbed's section.
pub(super) fn sections() -> Vec<Section<Parsing>> {
    let mut flags = vec![
        Flag::value(
            &["--spawn"],
            "outside|inside|forest|grove|edge|meadow|vista|south|far-south",
            "where --source outdoor starts: 30 m before the cave mouth facing it, 2 m up, \
                 3 m inside the tunnel facing out, 64 m north of the mouth facing north, \
                 2 m up, 10 degrees down, the same in the core of the giant grove nearest the \
                 forest spawn on the seed's region map, on the border between a grove and \
                 a glade nearest it, or in the core of the open grassy glade (meadow); or 30 m \
                 over the ground facing north, level, at the forest spawn, 262 m south of the \
                 mouth or 557 m south of it (the far field's forest views) [outside]",
            |p: &mut Parsing, v| {
                let names = Spawn::ALL.map(|s| (s.name(), s));
                p.args.outdoor.spawn = v.word(
                    &names,
                    "outside, inside, forest, grove, edge, meadow, vista, south or far-south",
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
            &["--sky"],
            "on|off",
            "a sky over the world (svet_render::Sky) [on for --source outdoor, --source ruins and \
                 --source mountains, else off]",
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
            "cave|level|showcase|outdoor|ruins|beach|notre-dame|mountains|specimens|nepal|crystals",
            "the source every in-process switch (--switch-at, the menu's source entry) goes \
                 to, instead of the next in --source's order (tests)",
            |p: &mut Parsing, v| {
                let names = SOURCES.map(|m| (m.source_name().unwrap_or(""), m));
                p.args.switch_to = Some(v.word(
                    &names,
                    "cave, level, showcase, outdoor, ruins, beach, notre-dame, mountains, specimens, nepal or crystals",
                )?);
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
    flags.extend(moon_flags());
    flags.extend(tree_flags());
    flags.extend(media_flags());
    flags.extend(vegetation_flags());
    flags.extend(key_face_flags());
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

/// `--moon-radius` and `--moon-phase`.
fn moon_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--moon-radius"],
            "DEG",
            "the moon's angular radius in degrees, 0.05 to 10: its disc in the sky and its \
                 shadows' softness [2]",
            |p: &mut Parsing, v| {
                let deg: f32 = v.parse_if(|d: &f32| (0.05..=10.0).contains(d), "0.05 to 10")?;
                p.args.outdoor.clock.moon_radius = deg.to_radians();
                Ok(())
            },
        ),
        Flag::value(
            &["--moon-phase"],
            "DEG",
            "the moon's phase offset in degrees, 0 to under 360 (0 full, 90 waxing western \
                 quarter, 180 new, 270 waning quarter); the menu's moon phase entry steps it [0]",
            |p: &mut Parsing, v| {
                p.args.outdoor.clock.moon_phase_deg = parse_moon_phase(v.text)?;
                Ok(())
            },
        ),
    ]
}

/// `--trees`, `--vines` and `--woods`: the grown forest on the outdoor hills.
fn tree_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--trees"],
            "none|sparse|forest",
            "grown trees on the outdoor hills and alpine mountains, multi-species scatter over a \
                 307 m box (or the whole hills under --woods biomes, and subalpine conifers under \
                 --source mountains); the menu's trees entry cycles them in process [sparse]",
            |p: &mut Parsing, v| {
                let names = TreeDensity::ALL.map(|d| (d.name(), d));
                p.args.outdoor.trees = v.word(&names, "none, sparse or forest")?;
                Ok(())
            },
        ),
        vines_flag(),
        Flag::value(
            &["--woods"],
            "sizes|biomes",
            "the grown forest's layers: sizes, one layer per size class (giants of 38 to 58 m, \
                 tall spruces/pines/broadleafs of 7 to 23 m, small trees, shrubs, logs), each \
                 kept off the larger ones; biomes, the sizes over the whole hills by region \
                 (mixed wood, conifer stand, giant grove, glade, scrub; 307 m regions), each \
                 with its own densities, species and ground [sizes]",
            |p: &mut Parsing, v| {
                let names = Woods::ALL.map(|w| (w.name(), w));
                p.args.outdoor.woods = v.word(&names, "sizes or biomes")?;
                Ok(())
            },
        ),
    ]
}

/// The section's flags of the key light on a cube face: entity sun shadows.
fn key_face_flags() -> Vec<Flag<Parsing>> {
    vec![Flag::value(
        &["--entity-sun-shadow"],
        "off|hard",
        "an entity's shadow from the sun or moon on a world face: the light pass walks \
                 the entities alone toward the disc's centre and shows the silhouette [hard]",
        |p: &mut Parsing, v| {
            p.args.outdoor.entity_sun_shadow = v.named(
                svet_render::settings::EntitySunShadow::from_name,
                "off or hard",
            )?;
            Ok(())
        },
    )]
}

/// The section's flags of the auto exposure's step: its rate cap, and how far it compensates.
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
            &["--exposure-strength"],
            "K",
            "how far the auto exposure compensates, over 0 to 1: the eye steps toward the \
                 meter pulled toward a pivot, pivot + K (meter - pivot) in EV (the pivot: the \
                 sunlit ground's exposure under a sky, else exposure 1), so at 0.5 a scene 3 EV \
                 off the pivot moves the eye 1.5 EV and dark places read darker, bright ones \
                 brighter; the clamps and the rate act after it; the HUD's exposure row reads it as `strength` [0.5]",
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
     take --level, --vault, --room, --save or --replay";
