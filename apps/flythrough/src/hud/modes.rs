//! The banner's rows and the modes it names: the pose banner, the mode keys, the adaptation,
//! [`Modes`], and the path and help rows.

use super::*;
use std::fmt::Write as _;

/// `--pose`'s banner row, shown until the camera first moves: `pose vein`.
pub fn pose_banner(name: &str) -> String {
    format!("pose {name}")
}

/// How long the mode banner shows after the start or a change, in milliseconds.
pub const BANNER_MS: f64 = 3000.0;
/// The banner's widest row in characters: it fits a 1280-pixel window at the HUD's scale 2
/// (80 cells) and the golden's 320 pixels at scale 1 (40 cells).
pub const BANNER_COLS: usize = 40;
/// Rows the banner wraps into at most: the look's words in three (the look and the view) and the modes' line in six.
pub const BANNER_ROWS: usize = 9;

/// A press that changes the lighting mode: the lamp's `F7`, the rest entries of the menu's
/// lighting page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeKey {
    /// The a-trous iterations, 4, 2, 1 in turn.
    Atrous,
    /// `F7`: the headlamp.
    Lamp,
    /// The lamp's bounce from the probe volume.
    LampBounce,
    /// The ore's emission pulse.
    Pulse,
    /// The exposure: auto with the start's preset, auto symmetric, manual.
    Exposure,
}

/// The auto exposure's preset, as `--adaptation` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adaptation {
    /// `AutoExposure::eye()`.
    Eye,
    /// `AutoExposure::symmetric(1.5)`: one rate both ways, 0.67 s.
    Symmetric,
    /// `AutoExposure::instant()`.
    Instant,
}

impl Adaptation {
    pub const ALL: [Self; 3] = [Self::Eye, Self::Symmetric, Self::Instant];

    pub fn name(self) -> &'static str {
        match self {
            Self::Eye => "eye",
            Self::Symmetric => "symmetric",
            Self::Instant => "instant",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == name)
    }

    pub fn preset(self) -> svet_render::exposure::AutoExposure {
        match self {
            Self::Eye => svet_render::exposure::AutoExposure::eye(),
            Self::Symmetric => svet_render::exposure::AutoExposure::symmetric(1.5),
            Self::Instant => svet_render::exposure::AutoExposure::instant(),
        }
    }
}

impl ModeKey {
    pub const ALL: [Self; 2] = [Self::Lamp, Self::Pulse];
}

/// How a structure or imported `.vox` is placed on Left-Click (Plan 0170 Phase 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaceAs {
    /// Stamp voxels into the world (`Op::Stamp`, with optional clear-box and scale).
    #[default]
    WorldStamp,
    /// Spawn a ray-pickable rigid `svet-entity` prop.
    EntityProp,
}

impl PlaceAs {
    /// Short name shown in menus and inspector toggles.
    pub const fn name(self) -> &'static str {
        match self {
            Self::WorldStamp => "stamp",
            Self::EntityProp => "prop",
        }
    }

    /// Toggles between `WorldStamp` and `EntityProp`.
    pub const fn other(self) -> Self {
        match self {
            Self::WorldStamp => Self::EntityProp,
            Self::EntityProp => Self::WorldStamp,
        }
    }
}

/// The lighting modes the window's keys switch, and the banner that names them: shown for
/// [`BANNER_MS`] after the start and after every change, by the frame loop's clock (`now_ms`),
/// so a test drives it without a window.
#[derive(Clone, Debug, PartialEq)]
pub struct Modes {
    /// The render profile's row (`profile: portable +2`, then `restart for: ...` while a
    /// rebuild is pending), written by the run when it changes; empty writes no row.
    pub profile: String,
    /// The `--watch-shaders` mode (`crate::shaders::ShaderWatch::mode`), written by the run;
    /// empty without the flag. A row `shaders: <mode>` while set.
    pub shaders: String,
    pub lighting: svet_render::settings::Lighting,
    /// The ore's emission scale pulses.
    pub pulse: bool,
    /// The world source the line names first (`source showcase`), when it names one.
    pub source: Option<&'static str>,
    /// A sky is set: the line names the clock's time and cycle after the source.
    pub sky: bool,
    /// The cave's ore kinds (`--ore-kinds`): the line names them after the source
    /// (`ore three`), on the cave and the level.
    pub ore: Option<crate::cave::OreChoice>,
    /// `--beacon-lights N` on the cave and the level: the line names it after the ore.
    pub beacon_lights: Option<u8>,
    /// `--beacon-share P` under three kinds: the line names it after the ore (`5 % beacons`).
    pub beacon_share: Option<f32>,
    /// `--beacon-light-intensity F`: the line names it after a non-zero `beacon_lights`
    /// (`beacon lights 1 at 18`).
    pub beacon_intensity: f32,
    pub(crate) clock: crate::daylight::Clock,
    pub night: crate::night::NightModes,
    pub(crate) leaf_shadow: crate::LeafShadow,
    /// The colour layers drawn (`RenderSettings::color`; the menu's `voxel color` row).
    pub color: svet_render::settings::ColorLayers,
    /// The scene's colour rows at their picks (`crate::color_preset`); the frame draws them
    /// with [`Modes::speckle`] and [`Modes::drift_amount`] applied (`crate::hud::drawn_rows`)
    /// while a layer is on.
    pub color_rows: Vec<(svet_world::MaterialId, svet_render::settings::MaterialColor)>,
    /// The speckle's amplitude on every one of [`Modes::color_rows`], or none for each row's
    /// own pick (`--color-speckle A`; the menu's `speckle amount` row).
    pub speckle: Option<f32>,
    /// The drift's brightness amount on every one of [`Modes::color_rows`], the hue's turn
    /// scaled with it (the menu's `drift amount` row).
    pub drift_amount: f32,
    /// The bloom's settings (`--bloom` and its knobs; the menu's `bloom` entry), on the look row.
    pub bloom: crate::cli::settings::BloomArgs,
    /// The aerial perspective (`--aerial` and its entry), a render setting, on the lighting row.
    pub aerial: bool,
    /// Optical liquid surface reflections (`--water-reflection` and its menu entry), on the
    /// look row.
    pub water_reflection: svet_render::settings::WaterReflection,
    /// Coastal surf foam, storm whitecap and beach swash intensity multiplier (`--water-foam`,
    /// `0.0..=2.0`, default `1.0` on `--source beach`, `0.0` elsewhere, ADR-0146).
    pub water_foam: f32,
    /// Active source's untouched default for [`Modes::water_foam`], so the HUD look row only
    /// appends `, water foam X.XX` when overridden from the active source's default.
    pub water_foam_default: f32,
    /// Seabed wave-Jacobian caustics and submerged sun-shaft intensity multiplier
    /// (`--water-caustics`, `0.0..=2.0`, default `1.0`, ADR-0146).
    pub water_caustics: f32,
    /// 3D froxel participating-media quality tier (`--volumetrics` and its menu entry), on the
    /// look row.
    pub volumetrics: svet_render::VolumetricQuality,
    /// Volumetric cloud quality tier (`--clouds` and its menu entry), on the look row.
    pub clouds: svet_render::CloudQuality,
    /// Live cloud sliders (`hud/modes/clouds.rs`, ADR-0030).
    pub cloud_modes: CloudModes,
    /// Cosmetic weather quality tier (`--weather` and its menu entry), on the look row.
    pub weather: svet_render::WeatherQuality,
    /// Live weather sliders, presets, cycle and derived moisture readout (`hud/modes/weather.rs`, ADR-0031).
    pub weather_modes: WeatherModes,
    /// Cosmetic near-camera sub-voxel meadow grass (`--grass` and its menu entry, ADR-0129).
    pub grass: svet_render::settings::Grass,
    /// Cosmetic near-camera sub-voxel canopy fringes, hanging vines and `Rich` shadow dapple
    /// (`--foliage-detail` and its menu entry, ADR-0129, Plan 0174).
    pub foliage_detail: svet_render::settings::FoliageDetail,
    /// Stateless directional gust wind (`--wind` and `grass wind` menu entry, ADR-0129).
    pub wind: svet_render::settings::Wind,
    /// The sky's haze (on with `--aerial`) and mist (`--mist` and its entry), on the lighting row.
    pub media: super::media::Media,
    /// `--vines on` on the outdoor hills: the line names `vines on` after the sky's words.
    pub(crate) vines: bool,
    pub(crate) banner_at: f64,
    /// The auto exposure `Q` returns to, under its preset's name.
    auto: (Adaptation, svet_render::exposure::AutoExposure),
    /// The exposure state as last read back.
    readout: Option<svet_render::exposure::ExposureReadout>,
    /// The look's words, from the first [`Modes::show_look`]: the banner's first row on.
    look_words: Option<String>,
    /// The view's name after the look's words, from [`Modes::show_view`] with any view but
    /// `shaded`.
    view: Option<&'static str>,
    /// The far field's arm and reach under `--far-field` (the menu's `far field` entry), a
    /// banner row of its own; `None` with no far field placed.
    pub far: Option<super::FarRow>,
    /// Voxels between the probe volume's probes: the line names it (`probes 16`) while the
    /// lamp's bounce is on.
    probe_spacing: u32,
    /// The headlamp's colour (`--lamp-kelvin`): the line names it after `lamp on`.
    pub(crate) lamp_color: crate::cli::LampColor,
    /// The look the frame takes: `N` steps its preset's normal mode, `V` its far
    /// normal, `F9` its view.
    pub(crate) look: svet_render::settings::LookSettings,
    /// The preset `N` last chose, or `--look`'s with its part flags.
    pub(crate) preset: crate::LookPreset,
    /// Where the streamed mirror's new records are packed (`--mirror-pack`, `U`).
    pub(crate) mirror_pack: svet_render::Packing,
    /// The upscaler `F10` cycles and the sharpening the menu's `sharpen` entry steps, with
    /// their banner.
    pub(crate) upscaler: UpscalerBanner,
    /// The internal scale's name the upscaler runs at when it is not off.
    pub(crate) scale: &'static str,
    /// `--pan`'s yaw, which the menu's `pan` entry stops and starts.
    pub(crate) pan: Option<Pan>,
    /// The cutaway's mode, `X` (or the pad's `West`) cycles it.
    pub(crate) cutaway: crate::fly::CutawayMode,
    /// The lamp's shadow ray, `L` toggles it.
    pub(crate) shadow_ray: bool,
    /// The dig's radius in fixed point; the scroll wheel and the D-pad step it.
    pub(crate) dig_radius: i64,
    /// Edge of one voxel in metres (`World::voxel_size`); scales `dig_radius` for metre
    /// display and passes metric altitude to `Media::on_at` (Plan 0176).
    pub voxel_size: f32,
    /// The live queue's modes: the order `F`, the angle `Tab` and `Slash`, the withdrawal
    /// `Quote`, the budget `Backspace`, full-first `Backslash`, missing light `7`, reach `8`.
    pub(crate) queue: QueueModes,
    /// The testbed's list of lights: `1` drops, `2` carries, `4` removes, `6` fires.
    pub lights: crate::lights::TestLights,
    /// Active 3D wall/surface light placement preview mode (`None` when not placing a light;
    /// Plan 0170 Phase 2).
    pub light_place: Option<crate::lights::LightPlaceKind>,
    /// Selected light placement kind when toggling light placement on.
    pub light_kind: crate::lights::LightPlaceKind,
    /// The frame's light cap (`RenderSettings::light_cap`), which the lights row counts against.
    pub light_cap: u32,
    /// The banner's lights row after the last light key (`lights 3/16`, `carry on`).
    lights_words: Option<String>,
    /// The testbed's walkers: `` ` `` places one, `4` removes the newest thing placed.
    pub walkers: crate::entities::Walkers,
    /// The structures library the belt places from (`crate::structures::library`).
    pub structures: crate::structures::Library,
    /// Structures stamped into the world during this session (`(name, corner)`), surfaced in
    /// `svet-inspect` `scene` hierarchy (Plan 0169 Phase 4).
    pub stamped_structures: Vec<(String, [i32; 3])>,
    /// A structure's box cleared to air before it is stamped (the `structures` group).
    pub clear_box: bool,
    /// Whether clicking a structure starts at stage 0 (`next stage` / `reveal` advance it).
    pub build_in_stages: bool,
    /// Whether placing a structure fills air beneath overhangs down to terrain via `IntoAir`.
    pub foundation: bool,
    /// Status string of the active staged structure for menu display (`chapel 1/3`).
    pub staged_status: Option<String>,
    /// Whether structures / imported `.vox` models place as world stamps or entity props.
    pub place_as: PlaceAs,
    /// A structure's voxels repeated this many times per axis, 1 to 4.
    pub structure_scale: u32,
    /// How a structure's box finds its base (`entities::belt::stand_box`).
    pub snap: crate::entities::belt::Snap,
    /// The most voxels an edit spans on one axis in the run's world
    /// (`svet_world::WorldLimits::edit_axis_max`): a structure's box over it is refused, and
    /// the belt says so (`crate::structures::Entry::refusal`).
    pub edit_axis_max: u32,
    /// Whether the 9-slot creative belt (and its sculpt hint strip) is shown; defaults to
    /// `false` on `--source specimens` and `true` on standard creative worlds (Plan 0199 Phase 5).
    pub show_belt: bool,
    /// The debug page's diagnosis switches: the light passes' hooks and the queue's freeze.
    pub(crate) diag: Diag,
}

/// The debug page's diagnosis switches, each free when off: the light passes' reading hooks
/// (`svet_render::settings::LightHooks`; the run sets them every frame) and the live queue held still.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Diag {
    pub hooks: svet_render::settings::LightHooks,
    /// The live queue takes no step: no record lands or starts while it is on.
    pub queue_frozen: bool,
    /// The frame profiler's ring is frozen at this frame (`profiler freeze`).
    pub profiler_frozen: Option<u64>,
    /// The profiler freezes on the next frame over the frame's line (`profiler freeze`, armed).
    pub profiler_armed: bool,
    /// The stats overlay shows the profiler's page (`profiler page`).
    pub profiler_page: bool,
}

/// The live queue's modes the keys step: `F` the order, `Tab` and `Slash` the score's angle
/// weight, `Quote` the withdrawal, `Backspace` the budget, `Backslash` the full-first radius,
/// `7` the missing light, `8` the reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueueModes {
    /// The class and the distance first, rather than the score.
    pub distance: bool,
    /// The class as the score's leading key, rather than a weight.
    pub tier: bool,
    pub angle: f32,
    pub refine: f32,
    pub withdraw: bool,
    pub full_first: Option<i32>,
    pub missing_light: svet_render::settings::MissingLight,
    pub reach: svet_render::bake::ReachMode,
}

impl Default for QueueModes {
    fn default() -> Self {
        QueueModes {
            distance: false,
            tier: true,
            angle: svet_render::bake::QUEUE_ANGLE_WEIGHT,
            refine: svet_render::bake::QUEUE_REFINE_WEIGHT,
            withdraw: true,
            full_first: Some(svet_render::settings::QueueSettings::DEFAULT_NEAR),
            missing_light: svet_render::settings::MissingLight::Chain,
            reach: svet_render::bake::ReachMode::Full,
        }
    }
}

impl QueueModes {
    /// The live queue's order.
    pub fn order(&self) -> svet_render::bake::QueueOrder {
        use svet_render::bake::{QueueOrder, Refine};
        if self.distance {
            QueueOrder::Distance
        } else {
            QueueOrder::Score {
                angle: self.angle,
                refine: if self.tier {
                    Refine::Tier
                } else {
                    Refine::Weight(self.refine)
                },
            }
        }
    }
}

/// A row of the HUD's mode block ([`Modes::write_rows`]); each toggle names the row that
/// shows its mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudRow {
    /// `look face, far normal [2, 6], view shaded`.
    Look,
    /// The lighting modes' line ([`Modes::line`]).
    Lighting,
    /// `upscaler fsr2 at 1.5, sharpen 0.50, pan off`.
    Upscaler,
    /// `queue order score, ...; withdraw on; full first 2; missing light chain;
    /// reach full`.
    Queue,
    /// `cutaway auto, shadow ray on, dig radius 0.5 m`.
    Controls,
    /// `lights 3/16 carry fly 1 over 0` ([`crate::lights::TestLights::write_row`]).
    Lights,
    /// `clear box on, structure scale 1`.
    Structures,
    /// `mirror pack inline` ([`mirror_pack_row`]).
    Mirror,
}

impl HudRow {
    pub const ALL: [Self; 8] = [
        Self::Look,
        Self::Lighting,
        Self::Upscaler,
        Self::Queue,
        Self::Controls,
        Self::Lights,
        Self::Structures,
        Self::Mirror,
    ];

    /// The first word of the row, which no other HUD row starts with.
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Look => "look ",
            Self::Lighting => "lamp ",
            Self::Upscaler => "upscaler ",
            Self::Queue => "queue ",
            Self::Controls => "cutaway ",
            Self::Lights => "lights ",
            Self::Structures => "clear box ",
            Self::Mirror => "mirror pack ",
        }
    }
}

impl Modes {
    /// The modes at the start, the banner shown from `now_ms`.
    pub fn new(lighting: svet_render::settings::Lighting, now_ms: f64) -> Self {
        Self {
            profile: String::new(),
            shaders: String::new(),
            lighting,
            pulse: false,
            source: None,
            sky: false,
            ore: None,
            beacon_lights: None,
            beacon_share: None,
            beacon_intensity: crate::beacons::INTENSITY,
            clock: crate::daylight::Clock::default(),
            night: crate::night::NightModes::default(),
            leaf_shadow: crate::LeafShadow::default(),
            color: svet_render::settings::ColorLayers::default(),
            bloom: crate::cli::settings::BloomArgs::of(&svet_render::RenderSettings::default()),
            aerial: svet_render::RenderSettings::default().aerial,
            water_reflection: svet_render::RenderSettings::default().water_reflection,
            water_foam: svet_render::RenderSettings::default().water_foam,
            water_foam_default: svet_render::RenderSettings::default().water_foam,
            water_caustics: svet_render::RenderSettings::default().water_caustics,
            volumetrics: svet_render::RenderSettings::default().volumetrics,
            clouds: svet_render::RenderSettings::default().clouds,
            cloud_modes: CloudModes::default(),
            weather: svet_render::RenderSettings::default().weather,
            weather_modes: WeatherModes::default(),
            grass: svet_render::RenderSettings::default().grass,
            foliage_detail: svet_render::RenderSettings::default().foliage_detail,
            wind: svet_render::RenderSettings::default().wind,
            media: super::media::Media::default(),
            color_rows: Vec::new(),
            speckle: None,
            drift_amount: crate::PRESET_DRIFT_AMOUNT,
            vines: false,
            banner_at: now_ms,
            auto: match lighting.exposure {
                svet_render::exposure::Exposure::Auto(a) => (Adaptation::Eye, a),
                svet_render::exposure::Exposure::Manual(_) => {
                    (Adaptation::Eye, Adaptation::Eye.preset())
                }
            },
            readout: None,
            look_words: None,
            view: None,
            far: None,
            probe_spacing: svet_render::RenderSettings::DEFAULT_PROBE_SPACING,
            lamp_color: crate::cli::LampColor::default(),
            look: svet_render::settings::LookSettings::default(),
            preset: crate::LookPreset::DEFAULT,
            mirror_pack: svet_render::Packing::default(),
            upscaler: UpscalerBanner::new(UpscalerMode::Off, "1"),
            scale: "1.5",
            pan: None,
            cutaway: crate::fly::CutawayMode::Auto,
            shadow_ray: true,
            dig_radius: crate::edits::DIG_RADIUS,
            voxel_size: svet_world::World::DEFAULT_VOXEL_SIZE,
            queue: QueueModes::default(),
            lights: crate::lights::TestLights::default(),
            light_place: None,
            light_kind: crate::lights::LightPlaceKind::Analytic,
            light_cap: svet_render::MAX_LIGHTS as u32,
            lights_words: None,
            walkers: crate::entities::Walkers::default(),
            structures: crate::structures::Library::default(),
            stamped_structures: Vec::new(),
            clear_box: true,
            build_in_stages: false,
            foundation: false,
            staged_status: None,
            place_as: PlaceAs::WorldStamp,
            structure_scale: 1,
            snap: crate::entities::belt::Snap::Ground,
            edit_axis_max: svet_world::WorldLimits::DEFAULT.edit_axis_max,
            show_belt: true,
            diag: Diag::default(),
        }
    }

    /// These modes scaled for a world whose voxels are `voxel_size` metres on an edge: keeps the
    /// default `dig_radius` at `0.5 m` and scales `lights` to match.
    pub fn with_voxel_size(mut self, voxel_size: f32) -> Self {
        if voxel_size.is_finite() && voxel_size > 0.0 && voxel_size != self.voxel_size {
            let ratio = f64::from(self.voxel_size) / f64::from(voxel_size);
            self.dig_radius = ((self.dig_radius as f64 * ratio).round() as i64).max(1);
            self.voxel_size = voxel_size;
            self.lights = self.lights.with_voxel_size(voxel_size);
        }
        self
    }

    /// `dig_radius` in physical metres at `self.voxel_size`.
    pub fn dig_radius_m(&self) -> f64 {
        self.dig_radius as f64 * f64::from(self.voxel_size) / svet_world::FIXED_ONE as f64
    }

    /// One dig-radius scroll step in fixed units (`0.1 m` at `self.voxel_size`).
    pub fn dig_step(&self) -> i64 {
        let scale = f64::from(svet_world::World::DEFAULT_VOXEL_SIZE) / f64::from(self.voxel_size);
        ((crate::edits::DIG_STEP as f64 * scale).round() as i64).max(1)
    }

    /// Allowed `(min, max)` dig radius in fixed units (`0.1..3.0 m` at `self.voxel_size`).
    pub fn dig_range(&self) -> (i64, i64) {
        let scale = f64::from(svet_world::World::DEFAULT_VOXEL_SIZE) / f64::from(self.voxel_size);
        (
            ((crate::edits::DIG_RANGE.0 as f64 * scale).round() as i64).max(1),
            ((crate::edits::DIG_RANGE.1 as f64 * scale).round() as i64).max(1),
        )
    }

    /// These modes with the testbed's lights `lights` (`--lights N`'s ring).
    pub fn with_lights(self, lights: crate::lights::TestLights) -> Self {
        Self { lights, ..self }
    }

    /// These modes with the testbed's walkers `walkers` (`--entities N`'s ring).
    pub fn with_walkers(self, walkers: crate::entities::Walkers) -> Self {
        Self { walkers, ..self }
    }

    /// These modes with the structures library `structures`.
    pub fn with_structures(self, structures: crate::structures::Library) -> Self {
        Self { structures, ..self }
    }

    /// Shows the banner from `now_ms` with `words` as its lights row (`lights 3/16`,
    /// `carry on`, `fire, lights 2/16`).
    pub fn show_lights(&mut self, words: String, now_ms: f64) {
        self.lights_words = Some(words);
        self.banner_at = now_ms;
    }

    /// These modes with `--pan`'s yaw at `deg_per_s`, started at `now_ms`.
    pub fn with_pan(self, deg_per_s: f32, now_ms: f64) -> Self {
        Self {
            pan: Some(Pan::new(deg_per_s, now_ms)),
            ..self
        }
    }

    /// Writes the mode block: the profile row when set, then one row per [`HudRow`] in order,
    /// each ending in a line break, then the entities' row while one is placed, the aimed (or
    /// newest) rig's clip row, and the viewer's under `--model`.
    pub fn write_rows(&self, out: &mut String) {
        if !self.profile.is_empty() {
            out.push_str(&self.profile);
            out.push('\n');
        }
        if !self.shaders.is_empty() {
            let _ = writeln!(out, "shaders: {}", self.shaders);
        }
        for row in HudRow::ALL {
            self.write_row(row, out);
            out.push('\n');
        }
        if !self.walkers.placed.is_empty() {
            self.walkers.write_row(out);
            out.push('\n');
        }
        if self.walkers.write_target(out) {
            out.push('\n');
        }
        if let Some(v) = self.walkers.viewer() {
            v.write_row(out);
            out.push('\n');
        }
    }

    /// The row `row` of the mode block, as the HUD shows it and a key press prints it.
    pub fn row(&self, row: HudRow) -> String {
        let mut out = String::new();
        self.write_row(row, &mut out);
        out
    }

    /// Appends the row `row` of the mode block to `out`.
    pub fn write_row(&self, row: HudRow, out: &mut String) {
        let on = |b: bool| if b { "on" } else { "off" };
        match row {
            HudRow::Look => {
                // Written in place, as `LookPreset::far_normal_words` words it: the HUD
                // allocates nothing after its first frame.
                let _ = write!(out, "look {}, far normal ", self.preset.name);
                let [lo, hi] = self.look.far_normal;
                if self.look.normal_mode == svet_render::settings::NormalMode::Face && hi > lo {
                    let _ = write!(out, "{lo}..{hi}");
                } else {
                    out.push_str("off");
                }
                if let Some(far) = &self.far {
                    out.push_str(", ");
                    far.write(out);
                }
                let _ = write!(out, ", view {}, ", self.look.view.name());
                self.bloom.write_words(out);
                if self.water_reflection != svet_render::settings::WaterReflection::default() {
                    let _ = write!(out, ", water reflection {}", self.water_reflection.name());
                }
                if (self.water_foam - self.water_foam_default).abs() > 1e-3 {
                    let _ = write!(out, ", water foam {:.2}", self.water_foam);
                }
                if (self.water_caustics - 1.0).abs() > 1e-3 {
                    let _ = write!(out, ", water caustics {:.2}", self.water_caustics);
                }
                if self.volumetrics != svet_render::VolumetricQuality::default() {
                    let _ = write!(out, ", volumetrics {}", self.volumetrics.name());
                }
                clouds::write_look_words(out, self.clouds);
                weather::write_look_words(out, self.weather);
                grass::write_look_words(out, self.grass, self.foliage_detail, self.wind);
                if !self.show_belt {
                    out.push_str(", show belt off");
                }
                // The colour layers while one is on (`color_words`); none at the default.
                if self.color.any() {
                    out.push_str(", ");
                    write_color_words(out, self, true);
                }
            }
            HudRow::Lighting => self.write_line(out),
            HudRow::Mirror => {
                let _ = write!(out, "mirror pack {}", self.mirror_pack.name());
            }
            HudRow::Upscaler => {
                let _ = write!(
                    out,
                    "upscaler {}, sharpen {:.2}, pan ",
                    self.upscaler.mode.name(),
                    self.upscaler.sharpen
                );
                match &self.pan {
                    Some(p) => out.push_str(on(p.on)),
                    None => out.push_str("none"),
                }
            }
            HudRow::Queue => {
                let q = &self.queue;
                // `QueueOrder::words`, written in place.
                match q.order() {
                    svet_render::bake::QueueOrder::Score { angle, refine } => {
                        let _ = write!(out, "queue order score, angle {angle}, refine ");
                        match refine {
                            svet_render::bake::Refine::Weight(r) => {
                                let _ = write!(out, "{r}");
                            }
                            svet_render::bake::Refine::Tier => out.push_str("tier"),
                        }
                    }
                    svet_render::bake::QueueOrder::Distance => out.push_str("queue order distance"),
                }
                let _ = write!(out, "; withdraw {}; full first ", on(q.withdraw));
                match q.full_first {
                    Some(r) => {
                        let _ = write!(out, "{r}");
                    }
                    None => out.push_str("off"),
                }
                let _ = write!(
                    out,
                    "; missing light {}; reach {}",
                    q.missing_light.name(),
                    q.reach.name()
                );
            }
            HudRow::Controls => {
                let _ = write!(
                    out,
                    "cutaway {}, shadow ray {}, dig radius {:.1} m",
                    self.cutaway.name(),
                    on(self.shadow_ray),
                    self.dig_radius_m()
                );
            }
            HudRow::Lights => self
                .lights
                .write_row(self.lighting.lamp, self.light_cap, out),
            HudRow::Structures => {
                let _ = write!(
                    out,
                    "clear box {}, structure scale {}, snap {}, place as {}, build in stages {}, foundation {}",
                    on(self.clear_box),
                    self.structure_scale,
                    self.snap.name(),
                    self.place_as.name(),
                    on(self.build_in_stages),
                    on(self.foundation)
                );
            }
        }
    }

    /// These modes with the line starting `source NAME` when `source` is given.
    pub fn with_source(self, source: Option<&'static str>) -> Self {
        Self { source, ..self }
    }
    /// These modes with the probe volume's spacing `spacing` voxels (`probes N` in the line).
    pub fn with_probe_spacing(self, spacing: u32) -> Self {
        Self {
            probe_spacing: spacing,
            ..self
        }
    }

    /// Updates the probe volume's spacing displayed on the lighting row (`settings reset`).
    pub fn set_probe_spacing(&mut self, spacing: u32) {
        self.probe_spacing = spacing;
    }

    /// The auto exposure `Q` returns to and its preset's name; the current exposure too while
    /// it is auto.
    pub fn set_auto(&mut self, adaptation: Adaptation, auto: svet_render::exposure::AutoExposure) {
        self.auto = (adaptation, auto);
        if let svet_render::exposure::Exposure::Auto(_) = self.lighting.exposure {
            self.lighting.exposure = svet_render::exposure::Exposure::Auto(auto);
        }
    }

    /// Keeps the latest exposure read-back for the banner, the row and `Q`'s manual hold.
    pub fn set_readout(&mut self, readout: Option<svet_render::exposure::ExposureReadout>) {
        if readout.is_some() {
            self.readout = readout;
        }
    }

    /// The auto symmetric preset `Q` passes through: its key, floor and time constants over
    /// the start's auto (metering, limits, rate and strength kept).
    fn symmetric(&self) -> svet_render::exposure::AutoExposure {
        let s = Adaptation::Symmetric.preset();
        let (key, min, cone_floor) = (s.key, s.min, s.cone_floor);
        let (tau_light, tau_cone, tau_rod) = (s.tau_light, s.tau_cone, s.tau_rod);
        svet_render::exposure::AutoExposure {
            key,
            min,
            cone_floor,
            tau_light,
            tau_cone,
            tau_rod,
            ..self.auto.1
        }
    }

    /// Shows the banner from `now_ms` with the look in words, `look field, far normal off`:
    /// the first row of every banner from then on. `far_normal` is the run's
    /// (`LookSettings::far_normal`), which `N` leaves alone; it is named in face mode only.
    pub fn show_look(&mut self, preset: &crate::LookPreset, far_normal: [f32; 2], now_ms: f64) {
        self.look_words = Some(format!(
            "look {}, {}",
            preset.name,
            crate::LookPreset::far_normal_words(preset.normal_mode, far_normal)
        ));
        self.banner_at = now_ms;
    }

    /// Shows the banner from `now_ms` with `view NAME` after the look's words, or without it
    /// for the shaded view.
    pub fn show_view(&mut self, view: svet_render::settings::ViewMode, now_ms: f64) {
        self.view = (view != svet_render::settings::ViewMode::Shaded).then(|| view.name());
        self.banner_at = now_ms;
    }

    /// Switches the mode `key` changes and shows the banner from `now_ms`.
    pub fn press(&mut self, key: ModeKey, now_ms: f64) {
        let symmetric = self.symmetric();
        let l = &mut self.lighting;
        match key {
            ModeKey::Atrous => {
                l.atrous_iterations = match l.atrous_iterations {
                    4 => 2,
                    2 => 1,
                    _ => 4,
                }
            }
            ModeKey::Lamp => l.lamp = !l.lamp,
            ModeKey::LampBounce => l.lamp_bounce = !l.lamp_bounce,
            ModeKey::Pulse => self.pulse = !self.pulse,
            ModeKey::Exposure => {
                use svet_render::exposure::Exposure;
                l.exposure = match l.exposure {
                    Exposure::Auto(a)
                        if a == self.auto.1 && self.auto.0 != Adaptation::Symmetric =>
                    {
                        Exposure::Auto(symmetric)
                    }
                    Exposure::Auto(_) => Exposure::Manual(self.readout.map_or(1.0, |r| r.exposure)),
                    Exposure::Manual(_) => Exposure::Auto(self.auto.1),
                };
            }
        }
        self.banner_at = now_ms;
    }

    /// The modes in words (`lamp off, lamp bounce on at 64 rays 1/8, probes 16, ...,
    /// exposure auto eye +1.53 EV`), after `source NAME, ` when the modes name a source and
    /// `ore KINDS, ` when they name the ore's kinds.
    pub fn line(&self) -> String {
        let mut out = String::new();
        self.write_line(&mut out);
        out
    }

    /// Appends [`Modes::line`] to `out`.
    pub fn write_line(&self, out: &mut String) {
        let l = &self.lighting;
        let on = |b: bool| if b { "on" } else { "off" };
        if let Some(s) = self.source {
            let _ = write!(out, "source {s}, ");
        }
        if let Some(o) = self.ore {
            let _ = write!(out, "ore {}, ", o.name());
        }
        if let Some(p) = self.beacon_share {
            let _ = write!(out, "{p} % beacons, ");
        }
        if let Some(n) = self.beacon_lights {
            let _ = write!(out, "beacon lights {n}");
            if n > 0 {
                let _ = write!(out, " at {}", self.beacon_intensity);
            }
            out.push_str(", ");
        }
        if self.sky {
            self.clock.write_words(out);
            if self.clock.moon_phase_deg != 0.0 {
                let _ = write!(out, ", moon phase {:.0} deg", self.clock.moon_phase_deg);
            }
            if self.night.bodies != crate::night::SkyBodiesPreset::Off {
                let _ = write!(out, ", sky bodies {}", self.night.bodies.name());
            }
            out.push_str(", ");
            super::media::write_media_words(out, self.aerial, &self.media, self.sun_z());
            clouds::write_lighting_words(out, &self.cloud_modes);
            out.push_str(self.leaf_shadow.words());
            if l.entity_sun_shadow != svet_render::settings::EntitySunShadow::default() {
                let _ = write!(out, "entity sun shadow {}, ", l.entity_sun_shadow.name());
            }
            if self.vines {
                out.push_str("vines on, ");
            }
        }
        weather::write_lighting_words(out, &self.weather_modes);
        if let svet_render::exposure::Exposure::Auto(a) = l.exposure {
            if a.rate_ev_s != svet_render::exposure::AutoExposure::DEFAULT_EXPOSURE_RATE_EV_S {
                let _ = write!(out, "exposure rate {} EV/s, ", a.rate_ev_s);
            }
            if a.strength != svet_render::exposure::AutoExposure::DEFAULT_EXPOSURE_STRENGTH {
                let _ = write!(out, "exposure strength {}, ", a.strength);
            }
        }
        self.write_diag(out);
        let _ = write!(
            out,
            "lamp {}, lamp bounce {} at {} rays 1/{}",
            LampWords(l.lamp, self.lamp_color),
            on(l.lamp_bounce),
            svet_render::settings::Lighting::PROBE_RAYS,
            svet_render::settings::Lighting::PROBE_SLICES,
        );
        if l.lamp_bounce {
            let _ = write!(out, ", probes {}", self.probe_spacing);
        }
        out.push_str(", ");
        self.write_filter_count(out);
        let _ = write!(out, ", ore pulse {}, exposure ", on(self.pulse));
        self.write_exposure_mode(out);
        let _ = write!(out, " {:+.2} EV", self.exposure_ev());
        if let svet_render::exposure::Exposure::Auto(a) = self.lighting.exposure
            && a.compensation_ev != 0.0
        {
            let _ = write!(out, ", exposure comp {:+.1} EV", a.compensation_ev);
        }
    }

    /// The diagnosis switches that are on, in words, as the line names them before the
    /// lighting's (`key jitter off, stair rules off, queue freeze on, `); empty with all off.
    pub fn write_diag(&self, out: &mut String) {
        let h = &self.diag.hooks;
        if h.key_no_jitter {
            out.push_str("key jitter off, ");
        }
        if h.no_stair {
            out.push_str("stair rules off, ");
        }
        // `--light-hooks`' words, joined by `+`: `light hooks keyoff+skyalways, `.
        let named = [(h.key_off, "keyoff"), (h.sky_ray_always, "skyalways")];
        let mut first = true;
        for (_, name) in named.iter().filter(|(on, _)| *on) {
            out.push_str(if first { "light hooks " } else { "+" });
            out.push_str(name);
            first = false;
        }
        if !first {
            out.push_str(", ");
        }
        if self.diag.queue_frozen {
            out.push_str("queue freeze on, ");
        }
    }

    /// The filter in words: `filter <n>` (its a-trous iterations) while it runs, `filter off`.
    pub fn write_filter_count(&self, out: &mut String) {
        if self.lighting.filter {
            let _ = write!(out, "filter {}", self.lighting.atrous_count());
        } else {
            out.push_str("filter off");
        }
    }

    /// The exposure in EV the banner names: `log2` of the manual exposure, or in auto of the
    /// last read-back's (1.0 before the first).
    pub fn exposure_ev(&self) -> f32 {
        match self.lighting.exposure {
            svet_render::exposure::Exposure::Manual(e) => e.log2(),
            svet_render::exposure::Exposure::Auto(_) => {
                self.readout.map_or(0.0, |r| r.exposure.log2())
            }
        }
    }

    /// The banner at `now_ms`: the look's words once [`Modes::show_look`] gave them,
    /// `view NAME` once [`Modes::show_view`] gave a view other than shaded, then the modes'
    /// line, within [`BANNER_MS`] of the start or the last change; each wrapped at its commas
    /// into rows of at most [`BANNER_COLS`] characters, one per text line; else `None`.
    pub fn banner(&self, now_ms: f64) -> Option<String> {
        let mut out = String::new();
        self.write_banner(now_ms, &mut out).then_some(out)
    }

    /// Appends [`Modes::banner`]'s rows to `out` as banner rows ([`start_row`]), after the
    /// profiler's frozen row, which shows while frozen; `false`, and nothing written, when
    /// neither shows at `now_ms`.
    pub fn write_banner(&self, now_ms: f64, out: &mut String) -> bool {
        if let Some(at) = self.diag.profiler_frozen {
            start_row(out);
            crate::profiler::freeze::write_banner(out, at);
        }
        if now_ms - self.banner_at >= BANNER_MS {
            return self.diag.profiler_frozen.is_some();
        }
        if self.look_words.is_some() || self.view.is_some() {
            start_row(out);
            let from = out.len();
            if let Some(look) = &self.look_words {
                out.push_str(look);
            }
            if let Some(v) = self.view {
                if out.len() > from {
                    out.push_str(", ");
                }
                out.push_str("view ");
                out.push_str(v);
            }
            wrap_from(out, from);
        }
        if let Some(w) = &self.lights_words {
            start_row(out);
            out.push_str(w);
        }
        if self.grass != svet_render::settings::Grass::default() {
            start_row(out);
            out.push_str("grass ");
            out.push_str(self.grass.name());
        }
        if self.foliage_detail != svet_render::settings::FoliageDetail::default() {
            start_row(out);
            out.push_str("foliage detail ");
            out.push_str(self.foliage_detail.name());
        }
        if self.wind != svet_render::settings::Wind::default() {
            start_row(out);
            out.push_str(&grass::format_wind_label(self.wind));
        }
        start_row(out);
        let from = out.len();
        self.write_line(out);
        wrap_from(out, from);
        true
    }
}

/// Starts a banner row in `out`: a line break unless `out` is empty.
pub fn start_row(out: &mut String) {
    if !out.is_empty() {
        out.push('\n');
    }
}

/// Appends a path run's mode row to `out` as a banner row: `benchmark 23 s / 37 s`, `tour -
/// move or look to fly`, `free flight - T resumes the tour`; nothing once the run ended. A
/// tester benchmark that has waited `far_wait_s` seconds for the far field reads `far field
/// filling 12 s, benchmark next`. Under `--tester` a second row names the help key.
pub fn write_path_row(
    out: &mut String,
    player: &crate::path::PathPlayer,
    tester: bool,
    far_wait_s: Option<f32>,
) {
    use crate::path::{Drive, PathMode};
    start_row(out);
    match (player.mode, player.drive) {
        (PathMode::Bench, Drive::Path { .. }) if far_wait_s.is_some() => {
            let _ = write!(
                out,
                "far field filling {:.0} s, benchmark next",
                far_wait_s.unwrap_or(0.0).floor()
            );
        }
        (PathMode::Bench, Drive::Path { t_s }) => {
            let _ = write!(
                out,
                "benchmark {:.0} s / {:.0} s",
                t_s.floor(),
                player.path.duration_s().ceil()
            );
        }
        (PathMode::Tour, Drive::Path { .. }) => out.push_str("tour - move or look to fly"),
        (_, Drive::Free) => out.push_str("free flight - T resumes the tour"),
        (_, Drive::Aborted | Drive::Done) => return,
    }
    if tester {
        start_row(out);
        out.push_str("F1 help, Esc ends the run");
    }
}

/// Appends the tester mode's help panel to `out` as banner rows: the scene, the mode and the
/// headlamp (`scene cave, benchmark, lamp off`), then the keys the mode takes.
pub fn write_help_panel(out: &mut String, player: &crate::path::PathPlayer, lamp: bool) {
    use crate::path::PathMode;
    start_row(out);
    let _ = write!(
        out,
        "scene {}, {}, lamp {}",
        player.path.scene.name(),
        match player.mode {
            PathMode::Bench => "benchmark",
            PathMode::Tour => "tour",
        },
        if lamp { "on" } else { "off" }
    );
    let rows: &[&str] = match player.mode {
        PathMode::Bench => &[
            "the camera flies the path by itself",
            "Esc aborts the benchmark",
        ],
        PathMode::Tour => &[
            "W A S D move, Space C up and down",
            "Shift faster, the mouse looks",
            "left click digs in free flight",
            "T resumes the tour",
            "F1 hides this, Esc ends the run",
        ],
    };
    for r in rows {
        start_row(out);
        out.push_str(r);
    }
}

/// Wraps `out` from byte `from` on, parts joined by `, `, into rows of at most [`BANNER_COLS`]
/// characters where they fit: each `, ` before a part that would overrun its row becomes a line
/// break. In place; the text only shrinks, so nothing is allocated.
fn wrap_from(out: &mut String, from: usize) {
    let mut row_start = from;
    let mut search = from;
    while let Some(i) = out[search..].find(", ").map(|i| search + i) {
        let part_end = out[i + 2..].find(", ").map_or(out.len(), |j| i + 2 + j);
        if part_end - row_start > BANNER_COLS {
            out.replace_range(i..i + 2, "\n");
            row_start = i + 1;
            search = i + 1;
        } else {
            search = i + 2;
        }
    }
}

/// The lamp's words in the mode line, written without an allocation: `on 3500 K` (its
/// colour) or `off`.
struct LampWords(bool, crate::cli::LampColor);

impl std::fmt::Display for LampWords {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0 {
            write!(f, "on {}", self.1)
        } else {
            f.write_str("off")
        }
    }
}

pub mod clouds;
pub use clouds::CloudModes;
pub mod grass;
pub mod water;
pub mod weather;
pub use weather::WeatherModes;
mod exposure;
#[cfg(test)]
mod tests;
