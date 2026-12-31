//! Command-line configuration and layered settings for the `flythrough` engine testbed.
//!
//! `flythrough --help` prints every flag from [`flags::table`], `flythrough --keys` prints the live
//! key and menu tree (`hud::menu::keys_text`), and `flythrough --settings` prints the resolved
//! `RenderSettings` layers (`profile < settings.toml < flags < window`, ADR-0058). Full user and
//! agent usage lives in `docs/flythrough.md`.

use crate::audio::Mix;
use crate::castle;
use crate::fly::CutawayMode;
use crate::hud::{self};
use crate::path::{CameraPath, PathMode};
use crate::showcase::Shot;
use crate::{LogicChoice, LookPreset};
use svet_app::Pacing;
use svet_render::settings::UpscalerKind;
use svet_render::{
    exposure::{AutoExposure, Exposure},
    settings::{Lighting, LookSettings, RenderScale, ViewMode},
};
use svet_world::stream::Residency;

mod color;
pub mod flags;
#[cfg(feature = "flight-trace")]
mod flight;
mod light;
mod loading;
mod model;
mod outdoor;
mod parse;
mod queue_flags;
mod run_mode;
pub(crate) mod settings;
mod still;
pub mod table;

pub use flags::{help, lighting_flags};
#[cfg(feature = "flight-trace")]
pub(crate) use flight::FlightArgs;
pub(crate) use light::beacon_share_draw;
pub use light::{DEFAULT_LAMP_KELVIN, LampColor};
pub(crate) use loading::LoadingArgs;
pub use outdoor::{OUTDOOR_MIN, OutdoorArgs, SOURCES, next_source};
pub use parse::*;
pub use run_mode::RunMode;
pub use settings::{settings_lines, settings_lines_with, settings_text};
pub(crate) use still::StillArgs;

/// The audio's flags.
#[derive(Clone)]
pub struct AudioArgs {
    /// `--audio`: open the default output device.
    pub(crate) on: bool,
    /// `--audio-debug`: print the callback's readings and record its output.
    pub(crate) debug: bool,
    /// `--room-line`: print the room line whenever a fan completes (implied by `--room`).
    pub(crate) room_line: bool,
    /// `--absorption`: the cave row's absorption per metre.
    pub(crate) absorption: f32,
    /// `--mic`: play the default input device at the listener, heard off the walls.
    pub(crate) mic: bool,
    /// `--echo-db`, `--tail-db`, `--predelay-ms`, `--tail-glide`, `--direct-delay`.
    pub(crate) mix: Mix,
}

/// The lighting's flags. The fly-through and its examples read the shared rows
/// ([`lighting_flags`]) into it; the rest are the fly-through's.
#[derive(Clone, Debug, PartialEq)]
pub struct LightingArgs {
    /// `--lamp on|off`: the headlamp lights the frame; unset, the program's default (the
    /// fly-through's: off).
    pub lamp: Option<bool>,
    /// `--lamp-bounce on|off` (alias `--indirect`): the lamp's bounce from the probe volume.
    pub lamp_bounce: bool,
    /// `--filter on|off`: the a-trous filter runs.
    pub filter: bool,
    /// `--light-floor F`: the list lights' reach floor (ADR-0044).
    pub light_floor: f32,
    /// `--light-radius N`: chunks around the camera whose emitters light the frame; unset,
    /// the source's.
    pub radius: Option<i32>,
    /// `--probe-spacing N`: voxels between the probe volume's probes.
    pub probe_spacing: u32,
    /// `--emissive-ore on|off`: the ore row emits `flythrough::ORE_EMISSION` (on by default).
    pub(crate) emissive_ore: bool,
    /// `--ore-kinds one|three`: the cave's and the level's ore as one row or as dim, ore and
    /// beacon veins (`crate::cave::OreKinds`); three by default.
    pub(crate) ore_kinds: crate::cave::OreChoice,
    /// `--beacon-lights 0|1|2`: the nearest beacon veins that also light as list lights
    /// (`crate::beacons`); 0 by default.
    pub(crate) beacon_lights: u8,
    /// `--beacon-light-intensity F`: each beacon list light's intensity; `beacons::INTENSITY`
    /// (18) by default.
    pub(crate) beacon_intensity: f32,
    /// `--beacon-share P`: the percent of veins drawing the beacon kind under three kinds; 5 by
    /// default (`crate::cave::OreKinds::THREE_SHARES`).
    pub(crate) beacon_share: f32,
    /// `--lights N`: start with `N` white list lights on a ring around the spawn's eye
    /// (`lights::TestLights::ring`); 0 by default.
    pub(crate) lights: u32,
    /// `--exposure auto|E`: a manual exposure, or `None` for auto (the default).
    pub(crate) exposure: Option<f32>,
    /// `--adaptation eye|symmetric|instant`: the auto exposure's preset (eye by default).
    pub(crate) adaptation: hud::Adaptation,
    /// `--adapt LIGHT,CONE,ROD,FLOOR`: the preset's time constants in seconds and its cone
    /// floor, replaced.
    pub(crate) adapt: Option<[f32; 4]>,
    /// `--metering center|average`: how the meter weights the frame (centre by default).
    pub(crate) metering: svet_render::exposure::Metering,
    /// `--exposure-comp EV`: the auto exposure's compensation, or `None` for 0.
    pub(crate) exposure_comp: Option<f32>,
    /// `--lamp-kelvin K|white`: the headlamp's colour ([`LampColor`]).
    pub(crate) lamp_color: LampColor,
}

/// The look's and the upscaler's flags.
#[derive(Clone)]
pub struct LookArgs {
    /// `--look`: the starting preset with any part flag applied. `face` by default.
    pub(crate) preset: LookPreset,
    pub(crate) view: ViewMode,
    /// `--translucent-layers`: translucent voxels composited in front of the opaque hit.
    pub(crate) translucent_layers: u32,
    /// `--cutaway`: the cutaway view's start state.
    pub(crate) cutaway: CutawayMode,
    /// `--internal-scale 1|1.5|2`: the output size over the internal size, on each edge.
    pub(crate) internal_scale: RenderScale,
    /// `--sharpen S`: FSR 2's sharpening strength, 0 to 1.
    pub(crate) sharpen: f32,
    /// `--pan DEG_PER_S`: a constant yaw rate, degrees a second, positive to the left.
    pub(crate) pan: Option<f32>,
    /// `--jitter-phases N`: FSR 2's jitter phase count (`Fsr2Settings::jitter_phases`).
    pub(crate) jitter_phases: Option<u32>,
    /// `--dither on|off`: FSR 2's tone pass adds its static one-level dither
    /// (`Fsr2Settings::dither`).
    pub(crate) dither: bool,
    /// `--upscaler off|fsr2`, when given.
    pub(crate) upscaler: Option<hud::UpscalerMode>,
    /// The voxels' colour flags (`color::ColorArgs`).
    pub(crate) color: color::ColorArgs,
    /// The bloom's flags (`settings::BloomArgs`), the profile's by default.
    pub(crate) bloom: settings::BloomArgs,
    /// `--aerial`: the aerial perspective, the profile's by default.
    pub(crate) aerial: bool,
    /// `--water-reflection`: optical liquid reflection tier (`RenderSettings::water_reflection`,
    /// ADR-0029), the profile's by default.
    pub(crate) water_reflection: svet_render::settings::WaterReflection,
    /// `--water-foam <0..2>`: coastal surf foam, storm whitecaps and gentle-slope wet-sand swash
    /// intensity multiplier (`RenderSettings::water_foam`, ADR-0146).
    pub(crate) water_foam: f32,
    /// `--water-caustics <0..2>`: seabed wave-Jacobian caustics and submerged sun-shaft intensity
    /// multiplier (`RenderSettings::water_caustics`, ADR-0146).
    pub(crate) water_caustics: f32,
    /// `--volumetrics`: 3D froxel participating-media quality tier
    /// (`RenderSettings::volumetrics`, ADR-0133), the profile's by default.
    pub(crate) volumetrics: svet_render::VolumetricQuality,
    /// Whether `--volumetrics` was explicitly given on the command line (shown in start notice).
    pub(crate) volumetrics_given: bool,
    /// `--clouds`: volumetric cloud quality tier (`RenderSettings::clouds`, ADR-0030), the
    /// profile's by default.
    pub(crate) clouds: svet_render::CloudQuality,
    /// Whether `--clouds` was explicitly given on the command line (shown in start notice).
    pub(crate) clouds_given: bool,
    /// `--weather`: cosmetic weather quality tier (`RenderSettings::weather`, ADR-0031), the
    /// profile's by default.
    pub(crate) weather: svet_render::WeatherQuality,
    /// `--weather clear|rain|storm|snow|fog|cycle`: starting weather preset.
    pub(crate) weather_preset: crate::hud::weather::WeatherPreset,
    /// Whether `--weather` was explicitly given on the command line (shown in start notice).
    pub(crate) weather_given: bool,
    /// `--grass off|on`: near-camera cosmetic `2.5 cm` sub-voxel meadow grass and wildflowers
    /// (`RenderSettings::grass`, ADR-0129, Plan 0127).
    pub(crate) grass: svet_render::settings::Grass,
    /// Whether `--grass` was explicitly given on the command line (shown in start notice).
    pub(crate) grass_given: bool,
    /// `--foliage-detail off|on|vines|rich-vines|fringes|rich-dapple`: near-camera cosmetic
    /// `2.5 cm` canopy leaf fringes, hanging vines and `Rich` shadow dapple
    /// (`RenderSettings::foliage_detail`, ADR-0129, Plan 0174).
    pub(crate) foliage_detail: svet_render::settings::FoliageDetail,
    /// Whether `--foliage-detail` was explicitly given on the command line (shown in start notice).
    pub(crate) foliage_detail_given: bool,
    /// `--wind off|STRENGTH[,DIR[,SCALE[,SPEED]]]`: stateless directional gust wind
    /// (`RenderSettings::wind`, ADR-0129, Plan 0127).
    pub(crate) wind: svet_render::settings::Wind,
    /// Whether `--wind` was explicitly given on the command line (shown in start notice).
    pub(crate) wind_given: bool,
}

/// The light store's and the live queue's flags.
#[derive(Clone)]
pub struct BakeArgs {
    /// `--bake-tiers NEAR,MID,FAR`: the live queue's sample tiers a brick direction by band
    /// (`svet_render::LightStoreMut::set_bake_tiers`); the profile's by default.
    pub(crate) tiers: [u32; 3],
    /// `--bake-slice WAITING,LANDED,DIG`: the live queue's slice in ms a frame while in-view
    /// work waits, after it lands, and its extra while a dig's bricks wait
    /// (`svet_render::LightStoreMut::set_bake_slice`); the profile's by default.
    pub(crate) slice: svet_render::bake::Slice,
    /// `--coarse N`: the live queue's coarse pass, `N` samples a brick direction (0 none;
    /// default `svet_render::settings::QueueSettings::DEFAULT_COARSE_SAMPLES`).
    pub(crate) coarse: u32,
    /// `--near R`: the chunks within `R` (Chebyshev) of the camera's baked at the full count
    /// before the first frame (default `svet_render::settings::QueueSettings::DEFAULT_NEAR`).
    pub(crate) near: i32,
    /// `--full-first off|N`: the live queue's full-first radius after the pre-roll
    /// (`svet_render::bake::BakeQueue::full_first`); `None` follows `--near`. The menu's `full-first`
    /// toggles it between `off` and `--near`'s default.
    pub(crate) full_first: Option<Option<i32>>,
    /// `--missing-light black|neighbor|parent|chain`: what a cube face with no baked value
    /// reads (ADR-0053); the menu's `missing light` cycles it.
    pub(crate) missing_light: svet_render::settings::MissingLight,
    /// `--reach full|partial`: whether a chunk whose reach crosses the streamer's full radius
    /// bakes from the chunks resident full (`svet_render::bake::ReachMode`); the menu's `reach` toggles it.
    pub(crate) reach: svet_render::bake::ReachMode,
    /// `--queue-order score|distance`: the live queue's order (ADR-0048's score by default, or
    /// the class and the distance first); the menu's `queue order` cycles score, score with the class as a tier,
    /// distance.
    pub(crate) queue_distance: bool,
    /// `--queue-weights A,R` or `A,tier`: the score's angle weight (the menu's `queue angle
    /// halved` and `doubled`) and its refine weight, or the class as the leading key (defaults
    /// `svet_render::bake::QUEUE_ANGLE_WEIGHT` and the class as the tier, ADR-0046's
    /// coarse-first rule; `QUEUE_REFINE_WEIGHT` is the refine weight `queue order` cycles to).
    pub(crate) queue_angle: f32,
    pub(crate) queue_refine: f32,
    pub(crate) queue_tier: bool,
    /// `--queue-withdraw on|off`: whether the live queue withdraws the jobs of chunks the camera
    /// has passed (default on); the menu's `queue withdraw` toggles it.
    pub(crate) queue_withdraw: bool,
    /// `--queue-census`: the live queue reads its view census, the in-view ages and the angle
    /// weights at every opening (a reading; by default once a second, for the stdout line and
    /// the HUD's queue row, and no angle weights), and at its first live step the census of
    /// its listing (`svet_render::bake::BakeQueue::listing_census`, the `bake queue census:` line).
    pub(crate) queue_census: bool,
    /// `--dig-reach on|off`: whether a dig that touched lit bricks re-bakes the chunks within the
    /// light radius (ring 3; on by default).
    pub(crate) dig_reach: bool,
    /// `--bake-thread on|off`: whether the live queue's sliced steps run on the bake thread
    /// (`svet_render::LightStoreMut::set_bake_thread`, ADR-0083); `None` unset, which is on in a window
    /// and off, lockstep, under `--headless` ([`Args::bake_thread`]). A profile does not set
    /// it: every profile's is off, the mode a headless consumer and the tests start from.
    pub(crate) thread: Option<bool>,
    /// `--apply-mib N`: the MiB a frame applies of the bake thread's write lists at most, 1 to
    /// 16 (`svet_render::LightStoreMut::set_apply_cap`; default `svet_render::bake::DEFAULT_APPLY_CAP`).
    pub(crate) apply_mib: usize,
    /// `--pre-roll-drain SECONDS`: from the first drawn frame the camera is held still and the
    /// live queue bakes at `PRE_ROLL_DRAIN_MS` a frame until it is idle (no job, no coarse chunk) or
    /// `SECONDS` have passed, then the budget returns to `budget` (a testbed lever for a look at
    /// a view whose far light is baked).
    pub(crate) pre_roll_drain: Option<f64>,
    /// `--pre-roll full|near|off` as given ([`PreRollMode`]); `None` unset, which
    /// [`Args::pre_roll`] resolves by the run's mode and source.
    pub(crate) pre_roll: Option<PreRollMode>,
}

/// `--pre-roll`: where the start-up's light pre-roll ends. `Full` bakes the near chunks and
/// then runs the coarse pass in its 5 s box; `Near` ends at the near chunks (the box at 0 ms:
/// the coarse pass runs in the live queue behind the first frame); `Off` also passes no near
/// chunk, so the pre-roll ends at its second step. The live queue after the first frame is the
/// same in all three: `--near` and `--coarse` set it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PreRollMode {
    #[default]
    Full,
    Near,
    Off,
}

impl PreRollMode {
    pub(crate) fn from_name(s: &str) -> Option<Self> {
        match s {
            "full" => Some(Self::Full),
            "near" => Some(Self::Near),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Near => "near",
            Self::Off => "off",
        }
    }
}

/// `--pre-roll`'s default: `Near` in a window over the outdoor hills, where the coarse pass
/// then runs behind the first frame; `Full` in a window over every other source, the streamed
/// cave as well as the bounded ones (the level, the showcase, a room or a rig), where an
/// unbaked surface shows black; `Full` under `--headless`, so the goldens and the headless
/// readings start as they did; and `Full` with `--pre-roll-drain`, which holds the camera to
/// bake longer and refuses a shorter pre-roll.
pub(crate) fn default_pre_roll(headless: bool, mode: RunMode, drain: bool) -> PreRollMode {
    if !headless && !drain && mode.is_outdoor() {
        PreRollMode::Near
    } else {
        PreRollMode::Full
    }
}

/// What `--render` names: a fixed output size the window scales, or the window's own size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenderSize {
    Fixed([u32; 2]),
    Window,
}

impl RenderSize {
    /// `WxH` or `window`.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        if text == "window" {
            return Ok(Self::Window);
        }
        let (w, h) = text.split_once('x').ok_or("--render takes WxH or window")?;
        let parse = |s: &str| s.parse::<u32>().map_err(|e| format!("--render: {e}"));
        Ok(Self::Fixed([parse(w)?, parse(h)?]))
    }
}

/// Render-setting leaves without dedicated CLI flags (plus custom `AutoExposure` base curves from
/// `settings.toml`) so all 62 `RenderSettings::FIELDS` flow through `Args` into `Modes`,
/// `GfxPlan`, and `Frame` (ADR-0058, Plan 0073).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ExtraSettings {
    /// Custom `AutoExposure` curve loaded from `settings.toml` (`lighting.exposure = "auto:..."`).
    pub(crate) auto_base: Option<AutoExposure>,
    pub(crate) tone_map: svet_render::settings::ToneMap,
    pub(crate) atrous_iterations: u32,
    pub(crate) probe_freeze: u32,
    pub(crate) lamp_reach: f32,
    pub(crate) probe_move_blend: f32,
    pub(crate) bake_pool_bytes: u64,
    /// Explicit `lod.r_full` override (`None` follows `Args::residency.r_full`).
    pub(crate) lod_r_full: Option<i32>,
    pub(crate) reactive_translucent: f32,
    /// Explicit `build.record_chunks` override (`None` follows `stream_record_chunks(residency)`).
    pub(crate) record_chunks: Option<Option<u64>>,
    pub(crate) light_samples: u32,
    pub(crate) light_chunk_cap: u32,
    pub(crate) light_sync_samples: u32,
    pub(crate) sync_budget_bytes: u64,
    pub(crate) mark_colors: [[f32; 3]; 2],
}

impl Default for ExtraSettings {
    fn default() -> Self {
        let lighting = Lighting::default();
        let fsr2 = svet_render::settings::Fsr2Settings::default();
        let build = svet_render::settings::BuildSettings::default();
        Self {
            auto_base: None,
            tone_map: lighting.tone_map,
            atrous_iterations: lighting.atrous_iterations,
            probe_freeze: lighting.probe_freeze,
            lamp_reach: lighting.lamp_reach,
            probe_move_blend: lighting.probe_move_blend,
            bake_pool_bytes: lighting.bake_pool_bytes,
            lod_r_full: None,
            reactive_translucent: fsr2.reactive_translucent,
            record_chunks: None,
            light_samples: build.light_samples,
            light_chunk_cap: build.light_chunk_cap,
            light_sync_samples: build.light_sync_samples,
            sync_budget_bytes: crate::streaming::SYNC_BUDGET_MIB << 20,
            mark_colors: svet_render::entities::MARK_COLORS,
        }
    }
}

/// The fly-through's arguments: the run's own, the world ([`RunMode`]) and the four groups.
#[derive(Clone)]
pub struct Args {
    pub(crate) seed: u64,
    /// `--render`: the output size, or the window's; none without the flag
    /// ([`Args::fixed_output`] resolves it with the profile).
    pub(crate) render: Option<RenderSize>,
    pub(crate) frames: Option<u32>,
    /// `--pace`: whether the window waits for the compositor's frame callback.
    pub(crate) pace: Pacing,
    /// Whether `--pace` was passed explicitly on the command line.
    pub(crate) pace_set: bool,
    pub(crate) bench: u32,
    /// The world the run builds.
    pub(crate) mode: RunMode,
    /// `--shot NAME`: the showcase shot the camera starts at, and its exposure.
    pub(crate) shot: Shot,
    /// `--shot NAME` under `--source ruins`: the ruins shot the camera starts at
    /// (`ruins::SHOT_NAMES`).
    pub(crate) ruins_shot: &'static str,
    /// `--shot NAME` under `--source beach`: the atoll beach shot the camera starts at
    /// (`atoll::SHOT_NAMES`).
    pub(crate) beach_shot: &'static str,
    /// `--shot NAME` under `--source mountains`: the mountain shot (`terrain::MOUNTAIN_SHOT_NAMES`).
    pub(crate) mountain_shot: &'static str,
    /// `--shot NAME` under `--source notre-dame`: the Notre-Dame shot (`notre_dame::SHOT_NAMES`).
    pub(crate) notre_dame_shot: &'static str,
    /// `--shot NAME` under `--source specimens`: the specimens studio shot (`flora::SHOT_NAMES`).
    pub(crate) specimens_shot: &'static str,
    /// `--shot NAME` under `--source nepal`: the Nepal Himalayas shot (`nepal::SHOT_NAMES`).
    pub(crate) nepal_shot: &'static str,
    /// `--pose NAME`: the settle rig's still camera the bounded level starts at (its exposure
    /// is not applied).
    pub(crate) pose: Option<crate::Pose>,
    /// `--eye X,Y,Z,YAW,PITCH`: the camera's start in voxels and its view in degrees on any
    /// source, in place of the source's own start; a streamed world centres on its voxel.
    pub(crate) eye: Option<[f32; 5]>,
    pub(crate) autopilot: bool,
    pub(crate) headless: bool,
    /// `--adapter NAME`: the run takes the first adapter whose name contains it, ignoring case,
    /// or the one a short name stands for (`svet_app::pick_adapter`; in a window, of those that
    /// present to it); a name none matches ends the run with the adapters listed.
    pub(crate) adapter: Option<String>,
    pub(crate) walk: bool,
    /// `--vault`: the cave generates with the vault room ahead of the spawn.
    pub(crate) vault: bool,
    /// `--castle`: the streamed cave generates with the castle in its hall.
    pub(crate) castle: bool,
    /// `--castle-out PATH`: where to write the generated `.vox`.
    pub(crate) castle_out: Option<std::path::PathBuf>,
    /// `--castle-shot NAME`: the castle pose the camera starts at.
    pub(crate) castle_shot: castle::CastleShot,
    /// `--entities N`: `N` walkers on a 3 m ring around the spawn (`crate::walker`).
    pub(crate) entities: u32,
    /// `--entities-walk on|off`: the wander starts (the menu's `wander`; off).
    pub(crate) entities_walk: bool,
    /// `--model PATH`: the `.rig` the viewer loads (`crate::viewer`); `--clip NAME` its first
    /// clip.
    pub model: Option<std::path::PathBuf>,
    pub clip: Option<String>,
    /// `--materials PATH`: the material file (`crate::materials`); `None` for
    /// `assets/materials.txt`.
    pub materials: Option<std::path::PathBuf>,
    /// `--watch-shaders [DIR]`: the WGSL directory polled for changes (`crate::shaders`).
    pub watch_shaders: Option<std::path::PathBuf>,
    /// `--inspect [ADDR]` (`crate::inspect`).
    pub(crate) inspect: crate::inspect::InspectArgs,
    /// `--vox PATH[@x,y,z][*k]`: a `.vox` scene placed in the streamed cave at the start
    /// (`crate::structures`).
    pub vox: Option<crate::structures::VoxArg>,
    /// `--vox-clear on|off`: carve the structure's box to air first (on).
    pub vox_clear: bool,
    /// `--vox-op`: place `--vox` as ops on the first tick, not through the source.
    pub vox_op: bool,
    /// `--library-dir DIR`: the entities library (`crate::entities::library`); `None` for its
    /// default directory.
    pub library_dir: Option<std::path::PathBuf>,
    /// `--structures-dir`: the structures library's directory (`crate::structures::LIBRARY`).
    pub structures_dir: Option<std::path::PathBuf>,
    /// `--library`: print the library's entries (`crate::entities::library::library_text`)
    /// and exit 0.
    pub library: bool,
    /// `--sync-ms`: the streamed mirror's sync time per frame, 6 ms by default
    /// (`crate::streaming::SYNC_MS`); `None` (`--sync-ms 0`) for no limit.
    pub(crate) sync_time: Option<std::time::Duration>,
    /// `--workers`: the streamer's generation workers; `None` for `setup::default_workers`.
    pub(crate) workers: Option<usize>,
    /// `--mirror-pack`: where a streamed world's new mirror records are packed, on the render
    /// thread or from the stream workers' slot images (ADR-0056); `workers` by default.
    pub(crate) mirror_pack: svet_render::Packing,
    /// `--mirror-budget`: the mirror's VRAM reservation in bytes.
    pub(crate) mirror_budget: Option<u64>,
    /// `--residency`: the streamed full and LOD radii in chunks, hysteresis as
    /// `RESIDENCY`'s.
    pub(crate) residency: Residency,
    /// `--far-field`: whether the far field is drawn, off by default.
    pub(crate) far_draw: bool,
    /// `--settle-far`: `--settled-start` that also waits for every clip level's ball.
    pub(crate) settle_far: bool,
    /// `--hud`: start with the stats HUD shown.
    pub(crate) hud: bool,
    /// `--census`: print the brick census on exit.
    pub(crate) census: bool,
    /// `--save`: where the session's log file is written on exit.
    pub(crate) save: Option<std::path::PathBuf>,
    /// `--profiler-dump`: where the frame profiler's dump is written at exit.
    pub(crate) profiler_dump: Option<std::path::PathBuf>,
    /// `--profiler-dump-wgpu`: the dump's trace keeps wgpu's own scopes.
    pub(crate) profiler_dump_wgpu: bool,
    /// `--profiler-dump-all`: the dump's trace writes every call, no run folded.
    pub(crate) profiler_dump_all: bool,
    /// `--profiler-freeze-at`: the drawn frame at which the profiler freezes, as its entry does.
    pub(crate) profiler_freeze_at: Option<u32>,
    /// `--profiler-tracy-sampling`: Tracy's sampling and system tracing on.
    pub profiler_tracy_sampling: bool,
    /// `--replay`: the log file whose session is re-simulated before the first frame.
    pub(crate) replay: Option<std::path::PathBuf>,
    /// `--logic`: the server's logic, native or the hosted component.
    pub(crate) logic: LogicChoice,
    /// `--pad on|off`: read a gamepad in a window (on by default); never headless or under
    /// the autopilot.
    pub(crate) pad: bool,
    /// `--dig-at F,..`: a dig (the left click) at each of these frames, for a headless
    /// reading.
    pub(crate) dig_at: Vec<u32>,
    /// `--glide V`: the camera moves along its heading at `V` voxels a second (1/60 s a headless
    /// frame), for a flight reading.
    pub(crate) glide: Option<f32>,
    /// `--path NAME`: the camera path the run flies (`flythrough::path`), and `--path-mode`.
    pub(crate) path: Option<&'static CameraPath>,
    pub(crate) path_mode: PathMode,
    /// `--report DIR`: where the path run writes `run.json`.
    pub(crate) report: Option<std::path::PathBuf>,
    /// `--still PATH` and `--mode-text PATH`: what a headless run writes at its last frame.
    pub(crate) still: StillArgs,
    /// `--check-args`: parse the arguments, print `arguments ok` and exit 0 (the tester
    /// build's launcher test checks its command lines with it).
    pub check_args: bool,
    /// `--help`: print the flag table ([`help`]) and exit 0.
    pub help: bool,
    /// `--keys`: print the key tree at the start modes (`hud::menu::keys_text`) and exit 0.
    pub keys: bool,
    /// `--profile NAME`: the render profile the other flags edit (`floor` by default).
    pub(crate) profile: svet_render::Profile,
    /// Slots of the list of lights shaded, the headlamp's included
    /// (`svet_render::Frame::set_light_cap`): the profile's.
    pub(crate) light_cap: u32,
    /// The output size of a headless run with no `--render`, and the window's first size:
    /// the `--profile`'s hint when one is given, else none (1280 x 720). The portable
    /// profile's renders in a window too ([`Args::fixed_output`]).
    pub(crate) output_hint: Option<[u32; 2]>,
    /// `--settings`: print the render settings the flags give ([`settings_lines`]) and exit 0.
    pub settings: bool,
    /// Layered render settings (`profile < file < flags < window`, ADR-0058, Plan 0073).
    pub settings_layers: crate::settings_file::Layers,
    /// Resolved `settings.toml` path target for this run (`SVET_CONFIG` / per-OS default / disabled).
    pub config_target: crate::settings_file::ConfigTarget,
    /// Line-numbered warnings produced while loading `settings.toml` at startup.
    pub config_warnings: Vec<crate::settings_file::LoadWarning>,
    /// `--tester`: only movement, look, the dig, `F1`, `T` and `Esc` act
    /// (`flythrough::path::tester_action`), and the banner shows the path's mode alone.
    pub(crate) tester: bool,
    /// The flags as given, which the in-process source switch parses again under the next
    /// `--source` (`run::switch`).
    pub(crate) argv: Vec<String>,
    /// `--switch-at`: frames at which the source switches, as the menu's `source` entry does.
    pub(crate) switch_at: Vec<u32>,
    /// `--switch-to`: the source an in-process switch goes to; `None` steps to the next in
    /// [`SOURCES`]' order.
    pub(crate) switch_to: Option<RunMode>,
    /// `--spawn-hash`: print the hash of the chunks within 2 of the spawn's at the end.
    pub(crate) spawn_hash: bool,
    /// `--spawn-hash` given on the command line, set by the flag's parser alone: before the
    /// hash the run waits for the stream to go idle (`run::switch::wait_for_stream`). A line
    /// only implied by `--switch-at` does not wait.
    pub(crate) spawn_hash_wait: bool,
    pub(crate) outdoor: OutdoorArgs,
    pub(crate) audio: AudioArgs,
    pub(crate) light: LightingArgs,
    pub(crate) look: LookArgs,
    pub(crate) bake: BakeArgs,
    pub(crate) loading: LoadingArgs,
    pub(crate) extra: ExtraSettings,
    /// `--flight-trace` and `--exit-after` (`run::flight_trace`).
    #[cfg(feature = "flight-trace")]
    pub(crate) flight: FlightArgs,
}

/// The internal scale by default (`--internal-scale`): the floor profile's, 2, so the
/// fly-through starts in FSR 2 at 960 x 540 for 1080p with the lighting at that resolution
/// (ADR-0113). `--upscaler off` or `--internal-scale 1` is Plan 0024's frame.
pub const DEFAULT_SCALE: RenderScale = RenderScale::Two;

/// FSR 2's sharpening strength by default (`--sharpen`).
pub const DEFAULT_SHARPEN: f32 = 0.5;

/// The light radius of `--source showcase` unless `--light-radius` is given, in chunks: the
/// farthest pair of its 14 x 12 x 7 chunks is `sqrt(13^2 + 11^2 + 6^2) = 18.06` apart.
pub(crate) const SHOWCASE_LIGHT_RADIUS: i32 = 19;

/// Why `--save` and `--replay` are refused while streaming: a replay regenerates a bounded
/// world, and a streaming session's residency is not in its log.
pub(crate) const SAVE_NEEDS_LEVEL: &str =
    "--save and --replay need --level (replay rebuilds a bounded world)";

impl Args {
    /// `--profiler-dump`'s directory (`flythrough::profiler`).
    pub fn profiler_dump(&self) -> Option<&std::path::Path> {
        self.profiler_dump.as_deref()
    }

    /// What the dump's trace keeps: wgpu's own scopes (`--profiler-dump-wgpu`), every call
    /// unfolded (`--profiler-dump-all`).
    pub fn profiler_export(&self) -> crate::profiler::Export {
        crate::profiler::Export {
            wgpu: self.profiler_dump_wgpu,
            all: self.profiler_dump_all,
        }
    }

    /// Whether the run reads a gamepad: `--pad on` in a window, without the autopilot.
    pub(crate) fn wants_pad(&self) -> bool {
        self.pad && !self.headless && !self.autopilot
    }

    /// Whether the live queue's sliced steps run on the bake thread: `--bake-thread` or a
    /// settings row where given, else on in a window and off (lockstep) under `--headless`
    /// (ADR-0083: a window defaults to the thread).
    pub(crate) fn bake_thread(&self) -> bool {
        self.bake.thread.unwrap_or(!self.headless)
    }

    /// Where the start-up's light pre-roll ends: `--pre-roll` where given, else
    /// [`default_pre_roll`] for the run.
    pub(crate) fn pre_roll(&self) -> PreRollMode {
        self.bake.pre_roll.unwrap_or_else(|| {
            default_pre_roll(self.headless, self.mode, self.bake.pre_roll_drain.is_some())
        })
    }

    /// Effective `lod.r_full`: explicit `settings.toml` override when set, else `residency.r_full`.
    pub(crate) fn lod_r_full(&self) -> i32 {
        self.extra.lod_r_full.unwrap_or(self.residency.r_full)
    }

    /// The auto exposure of `--adaptation`, `--adapt` and `--metering`, with the outdoor
    /// source's floor unless `--exposure` or `--adaptation` is given, then `--exposure-rate`'s
    /// and `--exposure-strength`'s.
    pub(crate) fn start_auto(&self) -> AutoExposure {
        let mut a = self
            .extra
            .auto_base
            .unwrap_or_else(|| self.light.adaptation.preset());
        if let Some([light, cone, rod, floor]) = self.light.adapt {
            a.tau_light = light;
            a.tau_cone = cone;
            a.tau_rod = rod;
            a.cone_floor = floor;
        }
        a.metering = self.light.metering;
        a.compensation_ev = self.light.exposure_comp.unwrap_or(0.0);
        if self.outdoor.auto {
            a.min = outdoor::OUTDOOR_MIN;
        }
        if let Some(r) = self.outdoor.exposure_rate {
            a.rate_ev_s = r;
        }
        if let Some(k) = self.outdoor.exposure_strength {
            a.strength = k;
        }
        a
    }

    /// A sky is set: `--sky`, else on under an open sky (the outdoor hills and the ruins).
    pub(crate) fn sky_on(&self) -> bool {
        self.outdoor.sky.unwrap_or(self.mode.open_sky())
    }

    /// The streamer's priority footprint: the near chunks (`--near`) dilated by the light
    /// radius (ADR-0104), loaded before the rest of the full ball at start and in flight.
    pub(crate) fn footprint(&self) -> svet_world::stream::Footprint {
        svet_world::stream::Footprint {
            half: self.bake.near,
            reach: self.light.radius(),
        }
    }

    /// The live queue's full-first radius: `--full-first`, else `--near`'s.
    pub(crate) fn full_first(&self) -> Option<i32> {
        self.bake.full_first.unwrap_or(Some(self.bake.near))
    }

    /// The live queue's order and withdrawal in words: `order score, angle 4, refine 2;
    /// withdraw on`.
    pub(crate) fn queue_words(&self) -> String {
        format!(
            "{}; withdraw {}",
            self.queue_order().words(),
            if self.bake.queue_withdraw {
                "on"
            } else {
                "off"
            }
        )
    }

    /// The live queue's order from `--queue-order` and `--queue-weights` (and their keys).
    pub(crate) fn queue_order(&self) -> svet_render::bake::QueueOrder {
        use svet_render::bake::{QueueOrder, Refine};
        if self.bake.queue_distance {
            QueueOrder::Distance
        } else {
            QueueOrder::Score {
                angle: self.bake.queue_angle,
                refine: if self.bake.queue_tier {
                    Refine::Tier
                } else {
                    Refine::Weight(self.bake.queue_refine)
                },
            }
        }
    }

    /// Edge of one voxel in metres for the scene selected by these arguments (`0.10 m` default,
    /// `0.05 m` on `--source notre-dame`).
    pub fn voxel_size(&self) -> f32 {
        if self.mode.is_notre_dame() {
            crate::notre_dame::VOXEL_SIZE_M
        } else {
            svet_world::World::DEFAULT_VOXEL_SIZE
        }
    }

    /// Every toggle's mode at the start (`toggles::TOGGLES`), the banner shown from `now_ms`, the auto exposure's
    /// slot `start_auto` under `--adaptation`'s name; the line names the world's source first, then
    /// the clock while a sky is set,
    /// and the probe spacing while the lamp's bounce is on, and the look's rows `--view`'s view.
    pub fn start_modes(&self, now_ms: f64) -> hud::Modes {
        let mut m = hud::Modes::new(self.start_lighting(), now_ms)
            .with_source(if self.mode.is_outdoor() {
                Some(self.outdoor.source_words())
            } else {
                self.mode.source_name()
            })
            .with_probe_spacing(self.light.probe_spacing);
        m.lamp_color = self.light.lamp_color;
        m.ore = matches!(self.mode, RunMode::Cave | RunMode::Level).then_some(self.light.ore_kinds);
        m.beacon_lights = m.ore.map(|_| self.light.beacon_lights);
        m.beacon_share =
            (m.ore == Some(crate::cave::OreChoice::Three)).then_some(self.light.beacon_share);
        m.beacon_intensity = self.light.beacon_intensity;
        m.sky = self.sky_on();
        m.clock = self.outdoor.clock;
        m.leaf_shadow = self.outdoor.leaf_shadow;
        m.media = self.media();
        self.color_modes(&mut m);
        m.vines = self.mode.is_outdoor() && self.outdoor.vines;
        m.show_belt = !self.mode.is_specimens();
        m.light_cap = self.light_cap;
        m.far = self.far_draw.then(|| crate::run::far::far_row(self));
        m.profile = self.profile_row(&self.render_settings(), &[]);
        m.set_auto(self.light.adaptation, self.start_auto());
        m.show_look(&self.look.preset, self.look.preset.far_normal, now_ms);
        m.show_view(self.look.view, now_ms);
        let upscaler = self.start_upscaler();
        m.upscaler = hud::UpscalerBanner::shown_from(
            upscaler,
            self.upscaler_settings(upscaler).1.name(),
            now_ms,
        )
        .with_sharpen(self.look.sharpen)
        .with_fsr2_knobs(hud::fsr2_knob_words(
            self.look.jitter_phases,
            self.look.dither,
        ));
        m.scale = self.look.internal_scale.name();
        m.pan = self.look.pan.map(|d| hud::Pan::new(d, now_ms));
        m.look = self.start_look();
        m.preset = self.look.preset;
        m.mirror_pack = self.mirror_pack;
        m.cutaway = self.look.cutaway;
        let b = &self.bake;
        m.queue = hud::QueueModes {
            distance: b.queue_distance,
            tier: b.queue_tier,
            angle: b.queue_angle,
            refine: b.queue_refine,
            withdraw: b.queue_withdraw,
            full_first: self.full_first(),
            missing_light: b.missing_light,
            reach: b.reach,
        };
        m
    }

    /// The upscaler the fly-through starts with: `--upscaler`, else `off` at scale 1, else
    /// `fsr2`.
    pub fn start_upscaler(&self) -> hud::UpscalerMode {
        self.look
            .upscaler
            .unwrap_or(if self.look.internal_scale == RenderScale::One {
                hud::UpscalerMode::Off
            } else {
                hud::UpscalerMode::Fsr2
            })
    }

    /// The frame's settings in upscaler `mode`: the upscaler and the internal scale. `off`
    /// renders at the output size, unjittered; FSR 2 jitters by its own sequence.
    pub fn upscaler_settings(&self, mode: hud::UpscalerMode) -> (UpscalerKind, RenderScale) {
        match mode {
            hud::UpscalerMode::Off => (UpscalerKind::Off, RenderScale::One),
            hud::UpscalerMode::Fsr2 => (
                UpscalerKind::Fsr2(svet_render::settings::Fsr2Settings {
                    sharpness: self.look.sharpen,
                    reactive_translucent: self.extra.reactive_translucent,
                    jitter_phases: self.look.jitter_phases,
                    dither: self.look.dither,
                }),
                self.look.internal_scale,
            ),
        }
    }

    /// Whether the flags pick a light pass arm at start (`--leaf-shadow absorb`, or outdoor
    /// `--castle` whose cypress/palm/bloom rows absorb by default), whose pipelines the loading
    /// stage then builds. The approach penumbra needs none.
    pub(crate) fn light_arms_at_start(&self) -> bool {
        self.outdoor.leaf_shadow() == crate::LeafShadow::Absorb
            || (self.mode.is_outdoor()
                && self.castle
                && self.outdoor.leaf_shadow() != crate::LeafShadow::Brick)
    }

    /// The lighting the fly-through starts in, from its flags and file layer.
    pub fn start_lighting(&self) -> Lighting {
        self.light.apply(Lighting {
            exposure: match self.light.exposure {
                Some(e) => Exposure::Manual(e),
                None => Exposure::Auto(self.start_auto()),
            },
            tone_map: self.extra.tone_map,
            atrous_iterations: self.extra.atrous_iterations,
            probe_freeze: self.extra.probe_freeze,
            lamp_reach: self.extra.lamp_reach,
            probe_move_blend: self.extra.probe_move_blend,
            bake_pool_bytes: self.extra.bake_pool_bytes,
            entity_sun_shadow: self.outdoor.entity_sun_shadow,
            ..Lighting::default()
        })
    }

    /// The look the fly-through starts in.
    pub(crate) fn start_look(&self) -> LookSettings {
        LookSettings {
            normal_mode: self.look.preset.normal_mode,
            view: self.look.view,
            translucent_layers: self.look.translucent_layers,
            cutaway: self.look.cutaway == CutawayMode::On,
            far_normal: self.look.preset.far_normal,
        }
    }
}

#[cfg(test)]
mod tests;
