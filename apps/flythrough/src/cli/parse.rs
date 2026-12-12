//! The argument parser: [`parse_args_from`] reads the flags through the flag table
//! ([`super::flags`]) into [`Args`], then settles the defaults that depend on other flags.

use super::flags::{Given, Parsing, table};
use super::{AudioArgs, BakeArgs, LightingArgs, LoadingArgs, LookArgs, RunMode, StillArgs};
use crate::audio::{CAVE_ACOUSTIC, Mix};
use crate::castle;
use crate::cli::{
    Args, DEFAULT_SCALE, DEFAULT_SHARPEN, SAVE_NEEDS_LEVEL, SHOWCASE_LIGHT_RADIUS, walk_allowed,
};
use crate::fly::CutawayMode;
use crate::outdoor::Spawn;
use crate::path::{PATH_SEED, PathMode, Scene};
use crate::setup::CrispRows;
use crate::showcase::SHOTS;
use crate::streaming::{SYNC_BUDGET_MIB, SYNC_MS};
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
    parse_args_from(std::env::args().skip(1))
}

/// The arguments after the program name.
pub fn parse_args_from(argv: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let argv: Vec<String> = argv.into_iter().collect();
    let mut args = Args::defaults();
    args.argv = argv.clone();
    if let Some(p) = super::settings::profile_in(&argv)? {
        args.seed_profile(p);
    }
    let mut p = Parsing {
        args,
        given: Given::default(),
    };
    table().parse_into(argv, &mut p)?;
    settle(&mut p.args, &p.given)?;
    Ok(p.args)
}

impl Args {
    /// Whether the run's world source has the far field's coarse path (ADR-0028): the outdoor
    /// hills and the ruins, not wrapped by a stamped castle or `--vox` scene (those answer
    /// `ClipFill::Unsupported`).
    pub(crate) fn coarse_path(&self) -> bool {
        matches!(self.mode, RunMode::Outdoor | RunMode::Ruins)
            && !self.castle
            && (self.vox.is_none() || self.vox_op)
    }

    /// Every flag's default.
    pub(super) fn defaults() -> Self {
        let lighting = crate::default_lighting();
        // The colour layers are the floor profile's, as every other setting is.
        let floor = svet_render::RenderSettings::profile(svet_render::Profile::Floor);
        let floor_color = floor.color;
        Args {
            seed: 1,
            render: None,
            frames: None,
            pace: Pacing::Unthrottled,
            bench: 0,
            mode: RunMode::Cave,
            shot: SHOTS[0],
            ruins_shot: ruins::SHOT_NAMES[0],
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
            sync_budget: SYNC_BUDGET_MIB << 20,
            sync_time: Some(std::time::Duration::from_millis(SYNC_MS)),
            workers: None,
            mirror_pack: svet_render::Packing::Workers,
            mirror_budget: None,
            residency: RESIDENCY,
            far_draw: false,
            settle_far: false,
            #[cfg(feature = "far-read")]
            far_read: None,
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
            bench_at: Vec::new(),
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
            profile: svet_render::Profile::Floor,
            light_cap: svet_render::MAX_LIGHTS as u32,
            light_samples: None,
            light_hooks: svet_render::settings::LightHooks::default(),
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
            look: LookArgs {
                preset: LookPreset::DEFAULT,
                view: ViewMode::Shaded,
                translucent_layers: LookSettings::default().translucent_layers,
                cutaway: CutawayMode::Auto,
                crisp: CrispRows::None,
                band_census: false,
                internal_scale: DEFAULT_SCALE,
                sharpen: DEFAULT_SHARPEN,
                pan: None,
                jitter_phases: None,
                dither: false,
                upscaler: None,
                color: super::color::ColorArgs {
                    layers: floor_color,
                    speckle_amount: None,
                    drift_amount: crate::PRESET_DRIFT_AMOUNT,
                },
                bloom: super::settings::BloomArgs::of(&floor),
                aerial: floor.aerial,
            },
            bake: BakeArgs {
                budget: svet_render::bake::Budget::default(),
                coarse: svet_render::settings::QueueSettings::DEFAULT_COARSE_SAMPLES,
                tiers: svet_render::settings::QueueSettings::DEFAULT_TIERS,
                drain: Some(svet_render::settings::QueueSettings::DEFAULT_DRAIN),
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
                queue_rule_reading: false,
                queue_rule_audit: false,
                edit_ms: svet_render::settings::QueueSettings::DEFAULT_BAKE_EDIT_MS,
                dig_reach: true,
                ring1_stretch: svet_render::settings::QueueSettings::DEFAULT_RING1_STRETCH,
                thread: None,
                depth: svet_render::bake::THREAD_DEPTH,
                apply_mib: svet_render::bake::DEFAULT_APPLY_CAP >> 20,
                slots: svet_render::bake::THREAD_SLOTS,
                read_missing: false,
                pre_roll_drain: None,
                pre_roll: None,
            },
            loading: LoadingArgs::default(),
            flight: super::FlightArgs::default(),
            argv: Vec::new(),
            switch_at: Vec::new(),
            switch_to: None,
            spawn_hash: false,
            spawn_hash_wait: false,
            outdoor: super::OutdoorArgs::default(),
        }
    }
}

/// The world the world flags pick, refusing two that exclude each other.
fn run_mode(g: &Given) -> Result<RunMode, String> {
    if g.thin_rig && g.seam_rig {
        return Err("--thin-rig and --seam-rig are two scenes; pick one".to_owned());
    }
    if g.showcase && g.room.is_some() {
        return Err(SHOWCASE_REFUSES.to_owned());
    }
    if g.room.is_some() && g.level {
        return Err(ROOM_REFUSES.to_owned());
    }
    if (g.thin_rig || g.seam_rig) && (g.level || g.showcase || g.room.is_some()) {
        return Err(RIGS_REFUSE.to_owned());
    }
    if g.outdoor && (g.level || g.room.is_some() || g.thin_rig || g.seam_rig) {
        return Err(super::outdoor::OUTDOOR_REFUSES.to_owned());
    }
    if g.ruins && (g.level || g.room.is_some() || g.thin_rig || g.seam_rig) {
        return Err(RUINS_REFUSES.to_owned());
    }
    Ok(if g.thin_rig {
        RunMode::ThinRig
    } else if g.seam_rig {
        RunMode::SeamRig
    } else if let Some(edge) = g.room {
        RunMode::Room(edge)
    } else if g.showcase {
        RunMode::Showcase
    } else if g.outdoor {
        RunMode::Outdoor
    } else if g.ruins {
        RunMode::Ruins
    } else if g.level {
        RunMode::Level
    } else {
        RunMode::Cave
    })
}

const RUINS_REFUSES: &str = "--source ruins builds its own canyon; it does not take --level, \
     --castle, --vault, --room, --thin-rig, --seam-rig, --save or --replay";
const SHOWCASE_REFUSES: &str = "--source showcase builds its own bounded hall; it does not take \
     --save, --replay, --vault, --autopilot, --room or --castle";
const ROOM_REFUSES: &str = "--room builds its own world; it does not take --level, --autopilot, \
     --vault, --save or --replay";
const RIGS_REFUSE: &str = "--thin-rig and --seam-rig build their own world; they do not take \
     --level, --source showcase, --castle, --autopilot, --vault, --room, --save or --replay";

impl Args {
    /// The start values the source (`self.mode`, and its shot) gives the flags left unset: the
    /// headlamp off, the light radius, the showcase's manual exposure and an open sky's auto
    /// exposure range, but where `--exposure` or `--adaptation` is `given`. The profile's base
    /// takes them too, so a plain start of any source edits no field.
    pub(super) fn settle_source(&mut self, exposure_given: bool, adaptation_given: bool) {
        let mode = self.mode;
        // The headlamp starts off on every source unless `--lamp on`: the world's own light is
        // the default view. The showcase's light radius keeps every emitter of the hall in the
        // buffer from any eye.
        self.light.lamp = Some(self.light.lamp.unwrap_or(false));
        self.light.radius = Some(self.light.radius.unwrap_or(if mode.is_showcase() {
            SHOWCASE_LIGHT_RADIUS
        } else {
            svet_render::GpuWorldConfig::DEFAULT_LIGHT_RADIUS
        }));
        // The showcase starts at its shot's manual exposure unless `--exposure` is given.
        if mode.is_showcase() && !exposure_given {
            self.light.exposure = Some(self.shot.exposure_milli as f32 / 1000.0);
        }
        self.outdoor.auto = mode.open_sky() && !exposure_given && !adaptation_given;
    }
}

/// `--shot NAME` on `mode`: a showcase shot or a ruins shot by name; another source has none.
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
        _ => {
            return Err(
                "--shot frames a source with shots; it needs --source showcase or --source ruins"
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
    args.settle_source(given.exposure, given.adaptation);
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
    args.look.preset.tuning.face_mix = given.face_mix.unwrap_or(args.look.preset.tuning.face_mix);
    args.look.preset.far_normal = given.far_normal.unwrap_or(args.look.preset.far_normal);
    if args.autopilot && mode.is_level() {
        return Err("--autopilot streams; it does not take --level".to_owned());
    }
    if mode.room().is_some() && (args.autopilot || args.vault || saves) {
        return Err(ROOM_REFUSES.to_owned());
    }
    if matches!(mode, RunMode::ThinRig | RunMode::SeamRig)
        && (args.castle || args.autopilot || args.vault || saves)
    {
        return Err(RIGS_REFUSE.to_owned());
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
    if args.walk {
        walk_allowed(mode.streams()).map_err(|e| format!("--walk: {e}"))?;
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

/// `--path`'s rules: the path's scene and seed, nothing else steering the camera; `--path-mode`
/// and `--tester` only with a path, `--report` with a path or `--queue-rule-reading` (a run
/// whose `run.json` carries the queue's object alone).
pub(crate) fn check_path(args: &Args, path_mode_flag: bool) -> Result<(), String> {
    if args.tester && args.inspect.addr.is_some() {
        return Err(crate::inspect::TESTER_REFUSAL.to_owned());
    }
    let Some(path) = args.path else {
        let report = args.report.is_some() && !args.bake.queue_rule_reading;
        if path_mode_flag || report || args.tester {
            return Err(
                "--path-mode, --report and --tester play a camera path; they need --path (--report also runs with --queue-rule-reading)"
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
        (o.spawn == Spawn::Outside && o.trees == TreeDensity::Sparse).then_some(Scene::Outdoor)
    } else if args.mode.is_ruins() {
        Some(Scene::Ruins)
    } else if args.mode.is_level()
        || args.mode.room().is_some()
        || args.mode.is_thin_rig()
        || args.mode.is_seam_rig()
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

/// The flags `--path` requires of `scene`: its [`Scene::flags`] less the `--sun` and `--time`
/// pairs, which move no voxel.
fn needed_flags(scene: Scene) -> String {
    let flags = scene.flags();
    let mut out = Vec::new();
    let mut i = 0;
    while i < flags.len() {
        if flags[i] == "--sun" || flags[i] == "--time" {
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

/// `--adapt LIGHT,CONE,ROD,FLOOR`: three time constants in seconds and a cone floor, each
/// finite and not negative.
pub(crate) fn parse_adapt(v: &str) -> Result<[f32; 4], String> {
    let bad =
        || format!("--adapt takes LIGHT,CONE,ROD,FLOOR: four numbers, none negative, not {v}");
    let parts: Vec<f32> = v
        .split(',')
        .map(|p| p.trim().parse::<f32>().map_err(|_| bad()))
        .collect::<Result<_, _>>()?;
    let a: [f32; 4] = parts.try_into().map_err(|_| bad())?;
    if a.iter().any(|x| !x.is_finite() || *x < 0.0) {
        return Err(bad());
    }
    Ok(a)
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

/// A number in `[0, max]` for `flag`.
pub(crate) fn parse_unit(flag: &str, v: &str, max: f32) -> Result<f32, String> {
    let x: f32 = v
        .trim()
        .parse()
        .map_err(|_| format!("{flag} takes a number, not {v}"))?;
    if !(0.0..=max).contains(&x) {
        return Err(format!("{flag} must be in [0, {max}], not {x}"));
    }
    Ok(x)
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
