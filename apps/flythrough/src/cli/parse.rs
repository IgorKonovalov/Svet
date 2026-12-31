//! The argument parser: [`parse_args_from`] reads the flags through the flag table
//! ([`super::flags`]) into [`Args`], then settles the defaults that depend on other flags.

use super::flags::{Given, Parsing, table};
use super::{AudioArgs, BakeArgs, LightingArgs, LoadingArgs, LookArgs, RunMode, StillArgs};
use crate::audio::{CAVE_ACOUSTIC, Mix};
use crate::castle;
use crate::cli::{Args, DEFAULT_SCALE, DEFAULT_SHARPEN, SAVE_NEEDS_LEVEL, SHOWCASE_LIGHT_RADIUS};
use crate::fly::CutawayMode;
use crate::outdoor::Spawn;
use crate::path::{PATH_SEED, PathMode, Scene};
use crate::showcase::SHOTS;
use crate::streaming::SYNC_MS;
use crate::trees::TreeDensity;
use crate::{LogicChoice, LookPreset, RESIDENCY};
use svet_app::Pacing;
use svet_render::settings::{LookSettings, ViewMode};
use svet_world::stream::Residency;

/// `--keys`' row: print the key tree ([`crate::hud::menu::keys_text`]) and exit.
pub(super) fn keys_flag() -> super::table::Flag<Parsing> {
    super::table::Flag::switch(
        &["--keys"],
        "print the keys and the menu's tree at the start modes, and exit",
        |p: &mut Parsing| p.args.keys = true,
    )
}

pub fn parse_args() -> Result<Args, String> {
    parse_args_with_env(
        std::env::args().skip(1),
        crate::settings_file::Os::current(),
        |k| std::env::var(k).ok(),
    )
}

/// The arguments after the program name, without reading host environment or disk config files.
pub fn parse_args_from(argv: impl IntoIterator<Item = String>) -> Result<Args, String> {
    parse_args_with_env(argv, crate::settings_file::Os::current(), |_| None)
}

/// Parses `argv` layered over `settings.toml` resolved for `os` and injected `env`
/// (`profile < file < flags`, ADR-0058, Plan 0073).
pub fn parse_args_with_env<F: Fn(&str) -> Option<String>>(
    argv: impl IntoIterator<Item = String>,
    os: crate::settings_file::Os,
    env: F,
) -> Result<Args, String> {
    use crate::settings_file::{APP_FLYTHROUGH, Layer, Layers, load_target, resolve_config_target};

    let argv: Vec<String> = argv.into_iter().collect();
    let headless_hint = argv.iter().any(|a| a == "--headless");
    let tester_hint = argv.iter().any(|a| a == "--tester");
    let flag_profile = super::settings::profile_in(&argv)?;

    let config_target = resolve_config_target(os, APP_FLYTHROUGH, headless_hint, tester_hint, &env);
    let (_, loaded) = load_target(&config_target);

    let mut layers = Layers::default();
    layers.set_profile(Layer::File, loaded.profile);
    layers.set_profile(Layer::Flag, flag_profile);
    layers.edits[Layer::File as usize] = loaded.edits;

    let mut args = parse_args_with_layers(argv, config_target, loaded.warnings, layers)?;
    if let Some(raw) = env("SVET_QUIT_AT_LOADING_FRAME") {
        args.loading.quit_at = Some(
            raw.parse::<u32>()
                .map_err(|e| format!("SVET_QUIT_AT_LOADING_FRAME: {e}"))?,
        );
    }
    Ok(args)
}

/// Parses `argv` for an in-process scene/source/file switch while preserving `prev`'s resolved
/// `config_target`, `config_warnings`, and `File`/`Window` setting layers (ADR-0058).
pub fn parse_args_preserving(argv: Vec<String>, prev: &Args) -> Result<Args, String> {
    use crate::settings_file::{Layer, Layers};

    let flag_profile = super::settings::profile_in(&argv)?;
    let mut layers = Layers::default();
    layers.set_profile(
        Layer::File,
        prev.settings_layers.profile[Layer::File as usize],
    );
    layers.set_profile(Layer::Flag, flag_profile);
    layers.set_profile(
        Layer::Window,
        prev.settings_layers.profile[Layer::Window as usize],
    );
    layers.edits[Layer::File as usize] = prev.settings_layers.edits[Layer::File as usize].clone();
    layers.edits[Layer::Window as usize] =
        prev.settings_layers.edits[Layer::Window as usize].clone();

    parse_args_with_layers(
        argv,
        prev.config_target.clone(),
        prev.config_warnings.clone(),
        layers,
    )
}

fn parse_args_with_layers(
    argv: Vec<String>,
    config_target: crate::settings_file::ConfigTarget,
    config_warnings: Vec<crate::settings_file::LoadWarning>,
    mut layers: crate::settings_file::Layers,
) -> Result<Args, String> {
    use crate::settings_file::Layer;

    let mut args = Args::defaults();
    args.argv = argv.clone();
    args.config_target = config_target;
    args.config_warnings = config_warnings;
    let effective_profile = layers.effective_profile();
    let has_explicit_profile = layers.profile.iter().any(Option::is_some);
    if has_explicit_profile {
        args.seed_profile(effective_profile);
    }

    let mut given = Given::default();
    if !layers.edits[Layer::File as usize].is_empty() {
        let mut file_only = crate::settings_file::Layers::default();
        file_only.set_profile(Layer::File, Some(effective_profile));
        file_only.edits[Layer::File as usize] = layers.edits[Layer::File as usize].clone();
        let (file_resolved, _) = file_only.resolve();
        args.apply_file_settings(
            &file_resolved,
            &layers.edits[Layer::File as usize],
            &mut given,
        );
    }
    let pre_cli_args = args.clone();
    let pre_cli_exposure = given.exposure;
    let pre_cli_residency = given.residency;
    let pre_cli_water_foam = given.water_foam;
    let pre_cli_far_field = given.far_field;
    let file_probe_spacing = layers.edits[Layer::File as usize].contains_key("probe_spacing");
    let file_lamp_reach = layers.edits[Layer::File as usize].contains_key("lighting.lamp_reach");
    let cli_probe_spacing = args
        .argv
        .iter()
        .any(|a| a == "--probe-spacing" || a.starts_with("--probe-spacing="));

    let mut p = Parsing { args, given };
    table().parse_into(argv, &mut p)?;
    settle(&mut p.args, &p.given)?;
    if file_probe_spacing && !cli_probe_spacing {
        p.args.light.probe_spacing = pre_cli_args.light.probe_spacing;
    }
    if file_lamp_reach {
        p.args.extra.lamp_reach = pre_cli_args.extra.lamp_reach;
    }

    // Record CLI flag overrides relative to the pre-CLI (profile + file) baseline so flags win
    // over file edits even when a flag resets a setting back to the profile's default, without
    // fabricating phantom `[flag]` edits on leaves that have no CLI flag.
    let mut base = pre_cli_args;
    base.argv.clear();
    base.headless = p.args.headless;
    base.mode = p.args.mode;
    base.shot = p.args.shot;
    base.ruins_shot = p.args.ruins_shot;
    base.beach_shot = p.args.beach_shot;
    base.mountain_shot = p.args.mountain_shot;
    base.notre_dame_shot = p.args.notre_dame_shot;
    base.specimens_shot = p.args.specimens_shot;
    base.nepal_shot = p.args.nepal_shot;
    (base.castle, base.vox_op) = (p.args.castle, p.args.vox_op);
    base.vox.clone_from(&p.args.vox);
    base.settle_source(
        pre_cli_exposure,
        false,
        pre_cli_residency,
        pre_cli_water_foam,
    );
    if file_probe_spacing {
        base.light.probe_spacing = p.args.light.probe_spacing;
    }
    if file_lamp_reach {
        base.extra.lamp_reach = p.args.extra.lamp_reach;
    }
    base.far_draw = pre_cli_far_field.unwrap_or_else(|| {
        svet_render::RenderSettings::profile(effective_profile)
            .build
            .far_draw
            && base.coarse_path()
    });
    base.output_hint = p.args.output_hint;
    let before_settings = base.render_settings();
    let after_settings = p.args.render_settings();
    for row in crate::settings_file::FIELDS {
        if row.name == "build.record_chunks" {
            continue;
        }
        let after_val = (row.get)(&after_settings);
        if after_val != (row.get)(&before_settings) {
            layers.edits[Layer::Flag as usize].insert(row.name, after_val);
        }
    }

    // Re-apply preserved `Layer::Window` overrides on top of CLI flags (`profile < file < flags < window`).
    if !layers.edits[Layer::Window as usize].is_empty() {
        let (window_resolved, _) = layers.resolve();
        let mut window_given = Given::default();
        p.args.apply_file_settings(
            &window_resolved,
            &layers.edits[Layer::Window as usize],
            &mut window_given,
        );
        if let Some(fnm) = window_given.far_normal {
            p.args.look.preset.far_normal = fnm;
        }
        if let Some(ff) = window_given.far_field {
            p.args.far_draw = ff;
        }
        if window_given.exposure {
            p.args.outdoor.auto = false;
        }
    }

    p.args.settings_layers = layers;
    Ok(p.args)
}

impl Args {
    /// Whether the run's world source has the far field's coarse path (ADR-0028): the outdoor
    /// hills, the ruins, the atoll beach, the mountains and Notre-Dame, including when wrapped
    /// by `--castle` or `--vox` (`StampedSource` and `ClearedSource` composite coarse levels
    /// over coarse-capable bases).
    pub(crate) fn coarse_path(&self) -> bool {
        matches!(
            self.mode,
            RunMode::Outdoor
                | RunMode::Ruins
                | RunMode::Beach
                | RunMode::Mountains
                | RunMode::NotreDame
                | RunMode::Specimens
                | RunMode::Nepal
        )
    }

    /// Every flag's default.
    pub(super) fn defaults() -> Self {
        let lighting = svet_render::settings::Lighting::default();
        // The colour layers are the floor profile's, as every other setting is.
        let floor = svet_render::RenderSettings::profile(svet_render::Profile::Floor);
        Args {
            seed: 1,
            render: None,
            frames: None,
            pace: Pacing::Unthrottled,
            pace_set: false,
            bench: 0,
            mode: RunMode::Cave,
            shot: SHOTS[0],
            ruins_shot: ruins::SHOT_NAMES[0],
            beach_shot: atoll::SHOT_NAMES[0],
            mountain_shot: terrain::MOUNTAIN_SHOT_NAMES[0],
            notre_dame_shot: ::notre_dame::SHOT_NAMES[0],
            specimens_shot: flora::SHOT_NAMES[0],
            nepal_shot: nepal::SHOT_NAMES[0],
            pose: None,
            eye: None,
            autopilot: false,
            headless: false,
            adapter: None,
            walk: false,
            vault: false,
            castle: false,
            castle_out: None,
            castle_shot: castle::CastleShot::Gate,
            entities: 0,
            entities_walk: false,
            model: None,
            clip: None,
            materials: None,
            watch_shaders: None,
            inspect: Default::default(),
            vox: None,
            vox_clear: true,
            vox_op: false,
            library_dir: None,
            structures_dir: None,
            library: false,
            sync_time: Some(std::time::Duration::from_millis(SYNC_MS)),
            workers: None,
            mirror_pack: svet_render::Packing::Workers,
            mirror_budget: None,
            residency: RESIDENCY,
            far_draw: false,
            settle_far: false,
            hud: false,
            census: false,
            save: None,
            profiler_dump: None,
            profiler_dump_wgpu: false,
            profiler_dump_all: false,
            profiler_freeze_at: None,
            profiler_tracy_sampling: false,
            replay: None,
            logic: LogicChoice::Native,
            pad: true,
            dig_at: Vec::new(),
            glide: None,
            path: None,
            path_mode: PathMode::Bench,
            report: None,
            still: StillArgs::default(),
            tester: false,
            check_args: false,
            help: false,
            keys: false,
            settings: false,
            settings_layers: crate::settings_file::Layers::default(),
            config_target: crate::settings_file::ConfigTarget::Disabled,
            config_warnings: Vec::new(),
            profile: svet_render::Profile::Floor,
            light_cap: svet_render::MAX_LIGHTS as u32,
            output_hint: None,
            audio: AudioArgs {
                on: false,
                debug: false,
                room_line: false,
                absorption: CAVE_ACOUSTIC[0],
                mic: false,
                mix: Mix::default(),
            },
            light: LightingArgs {
                lamp_bounce: true,
                ..LightingArgs::from_lighting(
                    &lighting,
                    svet_render::RenderSettings::DEFAULT_PROBE_SPACING,
                )
            },
            look: Self::default_look(&floor),
            bake: BakeArgs {
                slice: svet_render::settings::QueueSettings::DEFAULT_SLICE,
                coarse: svet_render::settings::QueueSettings::DEFAULT_COARSE_SAMPLES,
                tiers: svet_render::settings::QueueSettings::DEFAULT_TIERS,
                near: svet_render::settings::QueueSettings::DEFAULT_NEAR,
                full_first: None,
                missing_light: svet_render::settings::MissingLight::Chain,
                reach: svet_render::bake::ReachMode::Full,
                queue_distance: false,
                queue_angle: svet_render::bake::QUEUE_ANGLE_WEIGHT,
                queue_refine: svet_render::bake::QUEUE_REFINE_WEIGHT,
                queue_tier: true,
                queue_withdraw: true,
                queue_census: false,
                dig_reach: true,
                thread: None,
                apply_mib: svet_render::bake::DEFAULT_APPLY_CAP >> 20,
                pre_roll_drain: None,
                pre_roll: None,
            },
            loading: LoadingArgs::default(),
            extra: super::ExtraSettings::default(),
            #[cfg(feature = "flight-trace")]
            flight: super::FlightArgs::default(),
            argv: Vec::new(),
            switch_at: Vec::new(),
            switch_to: None,
            spawn_hash: false,
            spawn_hash_wait: false,
            outdoor: super::OutdoorArgs::default(),
        }
    }

    fn default_look(floor: &svet_render::RenderSettings) -> LookArgs {
        LookArgs {
            preset: LookPreset::DEFAULT,
            view: ViewMode::Shaded,
            translucent_layers: LookSettings::default().translucent_layers,
            cutaway: CutawayMode::Auto,
            internal_scale: DEFAULT_SCALE,
            sharpen: DEFAULT_SHARPEN,
            pan: None,
            jitter_phases: None,
            dither: false,
            upscaler: None,
            color: super::color::ColorArgs {
                layers: floor.color,
                speckle_amount: None,
            },
            bloom: super::settings::BloomArgs::of(floor),
            aerial: floor.aerial,
            water_reflection: floor.water_reflection,
            water_foam: floor.water_foam,
            water_caustics: floor.water_caustics,
            volumetrics: floor.volumetrics,
            volumetrics_given: false,
            clouds: floor.clouds,
            clouds_given: false,
            weather: floor.weather,
            weather_preset: crate::hud::weather::WeatherPreset::Clear,
            weather_given: false,
            grass: floor.grass,
            grass_given: false,
            foliage_detail: floor.foliage_detail,
            foliage_detail_given: false,
            wind: floor.wind,
            wind_given: false,
        }
    }
}

/// The world the world flags pick, refusing two that exclude each other.
fn run_mode(g: &Given) -> Result<RunMode, String> {
    if g.showcase && g.room.is_some() {
        return Err(SHOWCASE_REFUSES.to_owned());
    }
    if g.room.is_some() && g.level {
        return Err(ROOM_REFUSES.to_owned());
    }
    if g.outdoor && (g.level || g.room.is_some()) {
        return Err(super::outdoor::OUTDOOR_REFUSES.to_owned());
    }
    if g.ruins && (g.level || g.room.is_some()) {
        return Err(RUINS_REFUSES.to_owned());
    }
    if g.beach && (g.level || g.room.is_some()) {
        return Err(BEACH_REFUSES.to_owned());
    }
    if g.mountains && (g.level || g.room.is_some()) {
        return Err(MOUNTAINS_REFUSES.to_owned());
    }
    if g.notre_dame && (g.level || g.room.is_some()) {
        return Err(NOTRE_DAME_REFUSES.to_owned());
    }
    if g.specimens && (g.level || g.room.is_some()) {
        return Err(SPECIMENS_REFUSES.to_owned());
    }
    if g.crystals && (g.level || g.room.is_some()) {
        return Err(CRYSTALS_REFUSES.to_owned());
    }
    if g.nepal && (g.level || g.room.is_some()) {
        return Err(NEPAL_REFUSES.to_owned());
    }
    Ok(if let Some(edge) = g.room {
        RunMode::Room(edge)
    } else if g.crystals {
        RunMode::Crystals
    } else if g.showcase {
        RunMode::Showcase
    } else if g.outdoor {
        RunMode::Outdoor
    } else if g.ruins {
        RunMode::Ruins
    } else if g.beach {
        RunMode::Beach
    } else if g.mountains {
        RunMode::Mountains
    } else if g.notre_dame {
        RunMode::NotreDame
    } else if g.specimens {
        RunMode::Specimens
    } else if g.nepal {
        RunMode::Nepal
    } else if g.level {
        RunMode::Level
    } else {
        RunMode::Cave
    })
}

const CRYSTALS_REFUSES: &str = "--source crystals builds its own crystal cavern; it does not take \
     --level, --castle, --vault, --room, --save or --replay";
const RUINS_REFUSES: &str = "--source ruins builds its own canyon; it does not take --level, \
     --castle, --vault, --room, --save or --replay";
const BEACH_REFUSES: &str = "--source beach builds its own atoll; it does not take --level, \
     --castle, --vault, --room, --save or --replay";
const MOUNTAINS_REFUSES: &str = "--source mountains builds its own alpine range; it does not take \
     --level, --castle, --vault, --room, --save or --replay";
const NOTRE_DAME_REFUSES: &str = "--source notre-dame builds its own 5 cm site; it does not take \
     --level, --castle, --vault, --room, --save or --replay";
const SPECIMENS_REFUSES: &str = "--source specimens builds its own plinth studio; it does not take \
     --level, --castle, --vault, --room, --save or --replay";
const NEPAL_REFUSES: &str = "--source nepal builds its own Himalayan massif; it does not take \
     --level, --castle, --vault, --room, --save or --replay";
const SHOWCASE_REFUSES: &str = "--source showcase builds its own bounded hall; it does not take \
     --save, --replay, --vault, --autopilot, --room or --castle";
const ROOM_REFUSES: &str = "--room builds its own world; it does not take --level, --autopilot, \
     --vault, --save or --replay";

impl Args {
    /// The start values the source (`self.mode`, and its shot) gives the flags left unset: the
    /// headlamp off, the light radius, the showcase's manual exposure and an open sky's auto
    /// exposure range, but where `--exposure` or `--adaptation` is `given`. The profile's base
    /// takes them too, so a plain start of any source edits no field.
    pub(super) fn settle_source(
        &mut self,
        exposure_given: bool,
        adaptation_given: bool,
        residency_given: bool,
        water_foam_given: bool,
    ) {
        let mode = self.mode;
        // The headlamp starts off on every source unless `--lamp on`: the world's own light is
        // the default view. The showcase's light radius keeps every emitter of the hall in the
        // buffer from any eye.
        self.light.lamp = Some(self.light.lamp.unwrap_or(false));
        self.light.radius = Some(self.light.radius.unwrap_or(if mode.is_showcase() {
            SHOWCASE_LIGHT_RADIUS
        } else if mode.is_notre_dame() {
            crate::notre_dame::default_light_radius(self.profile)
        } else {
            svet_render::GpuWorldConfig::DEFAULT_LIGHT_RADIUS
        }));
        // The showcase starts at its shot's manual exposure unless `--exposure` is given.
        if mode.is_showcase() && !exposure_given {
            self.light.exposure = Some(self.shot.exposure_milli as f32 / 1000.0);
        }
        if mode.is_notre_dame() && !residency_given {
            self.residency = crate::notre_dame::default_residency(self.profile);
        }
        if mode.is_notre_dame() {
            let cli_probe_spacing = self
                .argv
                .iter()
                .any(|a| a == "--probe-spacing" || a.starts_with("--probe-spacing="));
            if !cli_probe_spacing {
                self.light.probe_spacing = crate::notre_dame::DEFAULT_PROBE_SPACING;
            }
            self.extra.lamp_reach = crate::notre_dame::DEFAULT_LAMP_REACH;
        }
        if mode.is_specimens() && !residency_given {
            self.residency = crate::specimens::STUDIO_RESIDENCY;
        }
        if !water_foam_given {
            self.look.water_foam = mode.default_water_foam();
        }
        self.outdoor.auto = mode.open_sky() && !exposure_given && !adaptation_given;
    }
}

/// `--shot NAME` on `mode`: a showcase, ruins or Notre-Dame shot by name; another source has none.
fn settle_shot(args: &mut Args, mode: RunMode, name: &str) -> Result<(), String> {
    let takes = |names: &[&str]| format!("--shot takes {}, not {name}", names.join(", "));
    match mode {
        RunMode::Showcase => {
            args.shot =
                crate::showcase::Shot::named(name).ok_or_else(|| takes(&SHOTS.map(|s| s.name)))?;
        }
        RunMode::Ruins => {
            args.ruins_shot = ruins::SHOT_NAMES
                .into_iter()
                .find(|&n| n == name)
                .ok_or_else(|| takes(&ruins::SHOT_NAMES))?;
        }
        RunMode::Beach => {
            args.beach_shot = atoll::SHOT_NAMES
                .into_iter()
                .find(|&n| n == name)
                .ok_or_else(|| takes(&atoll::SHOT_NAMES))?;
        }
        RunMode::Mountains => {
            args.mountain_shot = terrain::MOUNTAIN_SHOT_NAMES
                .into_iter()
                .find(|&n| n == name)
                .ok_or_else(|| takes(&terrain::MOUNTAIN_SHOT_NAMES))?;
        }
        RunMode::NotreDame => {
            args.notre_dame_shot = ::notre_dame::SHOT_NAMES
                .into_iter()
                .find(|&n| n == name)
                .ok_or_else(|| takes(&::notre_dame::SHOT_NAMES))?;
        }
        RunMode::Specimens => {
            args.specimens_shot = flora::SHOT_NAMES
                .into_iter()
                .find(|&n| n == name)
                .ok_or_else(|| takes(&flora::SHOT_NAMES))?;
        }
        RunMode::Nepal => {
            args.nepal_shot = nepal::SHOT_NAMES
                .into_iter()
                .find(|&n| n == name)
                .ok_or_else(|| takes(&nepal::SHOT_NAMES))?;
        }
        _ => {
            return Err(
                "--shot frames a source with shots; it needs --source showcase, --source ruins, \
                 --source beach, --source mountains, --source notre-dame, --source specimens or \
                 --source nepal"
                    .to_owned(),
            );
        }
    }
    Ok(())
}

/// What every flag read settles: the world, the defaults that depend on the source, the
/// look's parts, and the refusals of flags that do not combine.
fn settle(args: &mut Args, given: &Given) -> Result<(), String> {
    args.mode = run_mode(given)?;
    let mode = args.mode;
    args.far_draw = given.far_field.unwrap_or_else(|| {
        svet_render::RenderSettings::profile(args.profile)
            .build
            .far_draw
            && args.coarse_path()
    });
    if let Some(name) = &given.shot {
        settle_shot(args, mode, name)?;
    }
    args.settle_source(
        given.exposure,
        given.adaptation,
        given.residency,
        given.water_foam,
    );
    if args.pose.is_some() && !mode.is_level() {
        let names: Vec<&str> = crate::START_POSES.iter().map(|p| p.name).collect();
        return Err(format!(
            "--pose places the camera on the bounded level ({}); it needs --level",
            names.join(", ")
        ));
    }
    let saves = args.save.is_some() || args.replay.is_some();
    if mode.is_showcase() && (saves || args.vault || args.autopilot || args.castle) {
        return Err(SHOWCASE_REFUSES.to_owned());
    }
    if mode.is_outdoor() && (saves || args.vault) {
        return Err(super::outdoor::OUTDOOR_REFUSES.to_owned());
    }
    if mode.is_ruins() && (saves || args.vault || args.castle) {
        return Err(RUINS_REFUSES.to_owned());
    }
    if mode.is_beach() && (saves || args.vault || args.castle) {
        return Err(BEACH_REFUSES.to_owned());
    }
    if mode.is_mountains() && (saves || args.vault || args.castle) {
        return Err(MOUNTAINS_REFUSES.to_owned());
    }
    if mode.is_notre_dame() && (saves || args.vault || args.castle) {
        return Err(NOTRE_DAME_REFUSES.to_owned());
    }
    if mode.is_specimens() && (saves || args.vault || args.castle) {
        return Err(SPECIMENS_REFUSES.to_owned());
    }
    if mode.is_crystals() && (saves || args.vault || args.castle) {
        return Err(CRYSTALS_REFUSES.to_owned());
    }
    if mode.is_nepal() && (saves || args.vault || args.castle) {
        return Err(NEPAL_REFUSES.to_owned());
    }
    args.look.preset.far_normal = given.far_normal.unwrap_or(args.look.preset.far_normal);
    if args.autopilot && mode.is_level() {
        return Err("--autopilot streams; it does not take --level".to_owned());
    }
    if mode.room().is_some() && (args.autopilot || args.vault || saves) {
        return Err(ROOM_REFUSES.to_owned());
    }
    if args.castle && (mode.is_level() || args.vault || mode.room().is_some()) {
        return Err(
            "--castle stands in the streamed cave or on the outdoor hills; it does not take \
             --level (too short for it), --vault (inside its box) or --room"
                .to_owned(),
        );
    }
    if args.castle {
        castle_shot_on_site(args.castle_shot, mode.is_outdoor())?;
    }
    if saves && !mode.is_level() {
        return Err(SAVE_NEEDS_LEVEL.to_owned());
    }
    if args.save.is_some() && args.replay.is_some() {
        return Err("--save and --replay do not combine".to_owned());
    }
    if matches!(args.logic, LogicChoice::Wasm(_)) && !cfg!(feature = "wasm") {
        return Err(crate::WASM_NEEDS_FEATURE.to_owned());
    }
    if args.clip.is_some() && args.model.is_none() {
        return Err("--clip picks a --model clip; it needs --model".to_owned());
    }
    args.audio.mix.check()?;
    check_path(args, given.path_mode)?;
    args.still.check_take(
        args.headless,
        args.path.is_some(),
        args.path_mode,
        args.tester,
    )?;
    if let Some(dir) = &args.still.take {
        args.still.settled = true;
        if args.far_draw {
            args.settle_far = true;
        }
        args.loading.pre_roll_stepped = true;
        if args.report.is_none() {
            args.report = Some(dir.clone());
        }
    }
    args.still.check(args.headless, args.frames)?;
    args.loading.check(args.headless)?;
    if let Some(m) = args.bake.pre_roll
        && m != super::PreRollMode::Full
        && args.bake.pre_roll_drain.is_some()
    {
        return Err(format!(
            "--pre-roll {} ends the pre-roll sooner and --pre-roll-drain holds the camera to bake \
             longer after it; they pull opposite ways, pick one",
            m.name()
        ));
    }
    Ok(())
}

/// `--path`'s rules: the path's scene and seed, nothing else steering the camera; `--path-mode`,
/// `--report` and `--tester` only with a path.
pub(crate) fn check_path(args: &Args, path_mode_flag: bool) -> Result<(), String> {
    if args.tester && args.inspect.addr.is_some() {
        return Err(crate::inspect::TESTER_REFUSAL.to_owned());
    }
    let Some(path) = args.path else {
        if path_mode_flag || args.report.is_some() || args.tester {
            return Err(
                "--path-mode, --report and --tester play a camera path; they need --path"
                    .to_owned(),
            );
        }
        return Ok(());
    };
    if args.tester && args.hud {
        return Err("--tester keeps the stats HUD out of reach; it does not take --hud".to_owned());
    }
    let scene = if args.castle && args.mode.is_outdoor() {
        // The fortress clears its box, but the hills' trees stand on the bank around it.
        let o = &args.outdoor;
        (o.trees == TreeDensity::Sparse).then_some(Scene::CastleSun)
    } else if args.castle {
        // The castle's path is laid in the cave's hall.
        Some(Scene::Castle)
    } else if args.mode.is_showcase() {
        Some(Scene::Showcase)
    } else if args.mode.is_outdoor() {
        // The spawn and the trees place voxels the path is laid around;
        // `--sun` and `--time` move none and stay free.
        let o = &args.outdoor;
        if o.spawn == Spawn::Edge {
            // The woods' path is laid around the grown trees of the biomes at the sparse
            // scale of their densities.
            (o.trees == TreeDensity::Sparse && o.woods() == crate::trees::Woods::Biomes)
                .then_some(Scene::Woods)
        } else {
            (o.spawn == Spawn::Outside && o.trees == TreeDensity::Sparse).then_some(Scene::Outdoor)
        }
    } else if args.mode.is_ruins() {
        Some(Scene::Ruins)
    } else if args.mode.is_notre_dame() {
        Some(Scene::NotreDame)
    } else if args.mode.is_crystals() {
        if path.name != "crystals" {
            return Err(format!(
                "--path {} flies the {} scene; it needs {}",
                path.name,
                path.scene.name(),
                needed_flags(path.scene)
            ));
        }
        Some(path.scene)
    } else if path.name == "crystals" {
        return Err(
            "--path crystals flies the crystals scene; it needs --source crystals".to_owned(),
        );
    } else if args.mode.is_beach()
        || args.mode.is_mountains()
        || args.mode.is_level()
        || args.mode.room().is_some()
        || args.mode.is_specimens()
        || args.mode.is_nepal()
    {
        None
    } else {
        Some(Scene::Cave)
    };
    if scene != Some(path.scene) {
        return Err(format!(
            "--path {} flies the {} scene; it needs {}",
            path.name,
            path.scene.name(),
            needed_flags(path.scene)
        ));
    }
    if args.seed != PATH_SEED {
        return Err(format!(
            "--path {} is laid against seed {PATH_SEED}; it does not take --seed {}",
            path.name, args.seed
        ));
    }
    if args.autopilot || args.walk || args.glide.is_some() || args.look.pan.is_some() {
        return Err(
            "--path drives the camera; it does not take --autopilot, --walk, --glide or --pan"
                .to_owned(),
        );
    }
    if args.eye.is_some() {
        return Err("--path drives the camera; it does not take --eye".to_owned());
    }
    Ok(())
}

/// The flags `--path` requires of `scene`: its [`Scene::flags`] less the `--sun`, `--time`,
/// `--entities` and `--entities-walk` pairs, which move no voxel.
fn needed_flags(scene: Scene) -> String {
    let flags = scene.flags();
    let mut out = Vec::new();
    let mut i = 0;
    while i < flags.len() {
        if ["--sun", "--time", "--entities", "--entities-walk"].contains(&flags[i]) {
            i += 2;
            continue;
        }
        out.push(flags[i]);
        i += 1;
    }
    out.join(" ")
}

/// `R_FULL,R_LOD`: radii in chunks with `1 <= R_FULL <= R_LOD`, hysteresis as
/// [`RESIDENCY`]'s.
/// `--exposure`: `auto` (`None`) or a positive finite manual exposure.
pub(crate) fn parse_exposure(v: &str) -> Result<Option<f32>, String> {
    if v == "auto" {
        return Ok(None);
    }
    v.parse::<f32>()
        .ok()
        .filter(|e| e.is_finite() && *e > 0.0)
        .map(Some)
        .ok_or(format!(
            "--exposure takes auto or a positive number, not {v}"
        ))
}

pub(crate) fn parse_residency(v: &str) -> Result<Residency, String> {
    let err = || format!("--residency takes R_FULL,R_LOD (e.g. 14,22), not {v}");
    let (full, lod) = v.split_once(',').ok_or_else(err)?;
    let parse = |s: &str| s.trim().parse::<i32>().map_err(|_| err());
    let [r_full, r_lod] = [parse(full)?, parse(lod)?];
    if r_full < 1 || r_lod < r_full {
        return Err(err());
    }
    Ok(Residency {
        r_full,
        r_lod,
        ..RESIDENCY
    })
}

/// `--far-normal LO,HI`: pixels per voxel, `0 <= LO < HI`.
/// `--pan`'s degrees a second: a finite number other than 0.
pub(crate) fn parse_pan(v: &str) -> Result<f32, String> {
    v.parse()
        .ok()
        .filter(|d: &f32| d.is_finite() && *d != 0.0)
        .ok_or(format!(
            "--pan takes degrees a second other than 0, not {v}"
        ))
}

/// The far normal `V` steps through: `[4, 8]` (the default, ADR-0082), `[8, 12]`, `[2, 6]`,
/// `[1, 2]`, off, then `[4, 8]` again; any other band steps to `[4, 8]`.
pub(crate) fn next_far_normal(f: [f32; 2]) -> [f32; 2] {
    const CYCLE: [[f32; 2]; 5] = [[4.0, 8.0], [8.0, 12.0], [2.0, 6.0], [1.0, 2.0], [0.0, 0.0]];
    CYCLE
        .iter()
        .position(|&b| b == f)
        .map_or(CYCLE[0], |i| CYCLE[(i + 1) % CYCLE.len()])
}

pub(crate) fn parse_far_normal(v: &str) -> Result<[f32; 2], String> {
    let err = || format!("--far-normal takes LO,HI with 0 <= LO < HI, not {v}");
    let (lo, hi) = v.split_once(',').ok_or_else(err)?;
    let lo: f32 = lo.trim().parse().map_err(|_| err())?;
    let hi: f32 = hi.trim().parse().map_err(|_| err())?;
    if lo >= 0.0 && lo < hi {
        Ok([lo, hi])
    } else {
        Err(err())
    }
}

/// Whether castle shot `shot` stands in the fortress `--castle` builds: the crusader's on the
/// hills (`outdoor`), the hall's in the cave; an error naming the source that has it.
fn castle_shot_on_site(shot: crate::castle::CastleShot, outdoor: bool) -> Result<(), String> {
    use crate::castle::Fortress;
    let here = if outdoor {
        Fortress::Crusader
    } else {
        Fortress::Hall
    };
    if shot.on(here) {
        return Ok(());
    }
    let name = shot.name();
    Err(if outdoor {
        format!("--castle-shot {name} is in the cave's fortress: drop --source outdoor")
    } else {
        format!("--castle-shot {name} is in the hills' fortress: add --source outdoor")
    })
}
