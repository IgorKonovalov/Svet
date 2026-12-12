//! The HUD and the banner follow the run's live state: every render settings row the run
//! holds changes their text when its value changes, or is listed with the reason the HUD does
//! not name it; and every menu entry that changes the run's settings or modes changes the text.

use super::*;
use crate::hud::menu::Activated;
use crate::test_support::{argv, bare_run, carved_rock};
use svet_render::RenderSettings;

/// The rows no flag sets: [`crate::cli::Args::render_settings`] writes a library default or a
/// value another row gives. A run starts with the base's value; those a menu entry changes are
/// walked by `every_entry_that_changes_the_run_moves_the_hud`.
const NO_FLAG: &[(&str, &str)] = &[
    ("lighting.tone_map", "the library's default"),
    ("lighting.candidates", "the library's default"),
    ("lighting.probe_freeze", "the library's default"),
    ("lighting.lamp_reach", "the library's default"),
    ("lighting.probe_move_blend", "the library's default"),
    ("lighting.bake_pool_bytes", "the library's default"),
    ("lighting.key_step", "the library's default"),
    ("look.cutaway", "a key's, off at the start"),
    (
        "look.far_sun_step",
        "a menu entry's, key at the start (no flag: Plan 0033 brief 7b's temporary arm)",
    ),
    ("lod.r_full", "follows build.residency's full radius"),
    ("lod.forced_level", "none in the fly-through"),
    ("fsr2.reactive_translucent", "FSR 2's default"),
    ("fsr2.reactive_light", "FSR 2's default"),
    ("field_split", "on in the fly-through"),
    (
        "probe_axis",
        "none in the fly-through: the volume follows the lamp's reach",
    ),
    ("build.record_chunks", "follows build.residency"),
    ("build.light_samples", "the mirror's default"),
    ("build.light_chunk_cap", "the mirror's default"),
    ("build.light_sync_samples", "the mirror's default"),
    ("build.entity_pool_bytes", "the entity pool's default"),
    ("mark_colors", "the library's colours"),
];

/// The rows a flag sets that the HUD and the banner do not name, and why. None is a key's or
/// a menu entry's mode (those show theirs, ADR-0055's rule on toggles).
const UNNAMED: &[(&str, &str)] = &[
    (
        "color.grain_cells",
        "--color-grain-cells: named on the look row while the grain is on",
    ),
    (
        "color.grain_px",
        "--color-grain-px: named on the look row while the grain is on",
    ),
    (
        "lighting.light_floor",
        "--light-floor: a list light's reach, a start-up value",
    ),
    (
        "look.translucent_layers",
        "a start-up value, the profile's unless --translucent-layers",
    ),
    (
        "look.tuning.face_mix",
        "a part of --look's preset, read off the face look alone",
    ),
    (
        "metering",
        "--metering: the meter's weights, a start-up value",
    ),
    (
        "bake.drain",
        "a start-up value, the profile's unless --bake-drain",
    ),
    (
        "build.mirror_budget_bytes",
        "a rebuild value; the HUD reads the mirror's own bytes",
    ),
    ("build.light_radius", "--light-radius: a rebuild value"),
    (
        "build.sync_budget_bytes",
        "a rebuild value; the HUD reads the sync's own bytes",
    ),
    (
        "build.sync_budget_time",
        "a rebuild value; the HUD reads the sync's own time",
    ),
    (
        "build.residency",
        "a rebuild value; the HUD reads the streamer's own radii",
    ),
    (
        "build.workers",
        "a rebuild value: generation threads, which cost only time",
    ),
    (
        "output_hint",
        "a rebuild value; the HUD reads the frame's own sizes",
    ),
];

/// The flags of a bare run under the sky (`--level --sky on`), so the banner's sky words show.
pub(super) fn sky_args() -> crate::cli::Args {
    crate::cli::parse_args_from(argv(&["--level", "--sky", "on"])).expect("parses")
}

/// A bare run started from `args`: its modes are the ones `args` starts.
pub(super) fn run_of(args: crate::cli::Args) -> Run {
    let mut run = bare_run(carved_rock());
    run.modes = args.start_modes(0.0);
    run.args = args;
    run
}

/// Writes `s` into the flags [`crate::cli::Args::render_settings`] reads, as the flags that
/// set them would: what a run started with those flags holds.
pub(super) fn hold(a: &mut crate::cli::Args, s: &RenderSettings) {
    use crate::hud::UpscalerMode;
    let l = &s.lighting;
    let base = a.start_lighting();
    let g = &mut a.light;
    g.exposure = match l.exposure {
        svet_render::exposure::Exposure::Manual(e) => Some(e),
        svet_render::exposure::Exposure::Auto(_) => None,
    };
    g.lamp = Some(l.lamp);
    g.lamp_bounce = l.lamp_bounce;
    g.shadow_walk = l.shadow_walk;
    g.store_read = l.store_read;
    g.light_weights = l.light_weights;
    g.young_filter = l.young_filter;
    g.entity_light = l.entity_light;
    g.filter = l.filter;
    g.atrous_iterations = l.atrous_iterations;
    g.light_floor = l.light_floor;
    g.history = l.history;
    g.probe_rays = l.probe_rays;
    g.probe_slices = l.probe_slices;
    g.resolution = s.lighting_resolution;
    g.probe_spacing = s.probe_spacing;
    g.metering = s.metering;
    g.radius = Some(s.build.light_radius);
    let o = &mut a.outdoor;
    o.sky_rays = Some(l.sky_rays);
    o.sky_history = Some(l.sky_history);
    o.key_history = Some(l.key_history);
    o.light_history = Some(l.light_history);
    o.light_history_far = Some(l.light_history_far);
    o.landing_fade = Some(l.landing_fade);
    o.source_fade = Some(l.source_fade);
    o.dig_hold = Some(l.dig_hold);
    o.dig_estimate = Some(l.dig_estimate);
    o.penumbra = Some(l.penumbra);
    o.key_far = l.key_far;
    o.key_far_mix = l.key_far_mix;
    o.sky_normal = l.sky_normal;
    o.sky_bounce = l.sky_bounce;
    o.column_wait = l.column_wait;
    o.key_cap = l.key_cap;
    o.sky_down_skip = l.sky_down_skip;
    o.key_cover = l.key_cover;
    o.no_record_sky = l.no_record_sky;
    o.no_record_hold = l.no_record_hold;
    if let svet_render::exposure::Exposure::Auto(auto) = l.exposure
        && base.exposure != l.exposure
    {
        a.outdoor.exposure_rate = Some(auto.rate_ev_s);
    }
    let k = &mut a.look;
    k.upscaler = Some(match s.upscaler {
        svet_render::settings::UpscalerChoice::Off => UpscalerMode::Off,
        svet_render::settings::UpscalerChoice::Fsr2 => UpscalerMode::Fsr2,
    });
    if s.upscaler == svet_render::settings::UpscalerChoice::Fsr2 {
        k.internal_scale = s.scale;
    }
    k.sharpen = s.fsr2.sharpness;
    k.jitter_phases = s.fsr2.jitter_phases;
    k.dither = s.fsr2.dither;
    k.translucent_layers = s.look.translucent_layers;
    k.preset.normal_mode = s.look.normal_mode;
    k.preset.tuning = s.look.tuning;
    k.preset.far_normal = s.look.far_normal;
    k.view = s.look.view;
    if s.build.field_surface {
        k.preset.normal_mode = svet_render::settings::NormalMode::Contour;
    }
    a.set_color_layers(s.color);
    a.look.bloom = crate::cli::settings::BloomArgs::of(s);
    a.look.aerial = s.aerial;
    a.light_cap = s.light_cap;
    let b = &mut a.bake;
    b.budget = s.bake.budget;
    b.coarse = s.bake.coarse_samples;
    b.near = s.bake.near;
    b.full_first = Some(s.bake.full_first);
    b.reach = s.bake.reach;
    b.edit_ms = s.bake.edit_ms;
    b.dig_reach = s.bake.dig_reach;
    b.ring1_stretch = s.bake.ring1_stretch;
    b.tiers = s.bake.tiers;
    b.drain = s.bake.drain;
    b.thread = Some(s.bake_thread);
    b.missing_light = s.missing_light;
    a.mirror_budget = Some(s.build.mirror_budget_bytes);
    a.sync_budget = s.build.sync_budget_bytes;
    a.sync_time = s.build.sync_budget_time;
    a.residency = s.build.residency;
    a.workers = s.build.workers;
    a.far_draw = s.build.far_draw;
    a.output_hint = s.output_hint;
}

/// Every row of the HUD and the banner as the window draws them with the stats HUD shown,
/// the passes timed and a frame sample (all zero) given: the readings rows read no clock. The
/// profile row is left out: it counts the fields edited off the profile (`profile: floor +1`)
/// whatever their values, so it moves for every row and names none.
fn hud_text(run: &mut Run) -> String {
    run.modes.profile.clear();
    run.start = now();
    run.hud.visible = true;
    run.hud.format_us = 0;
    run.hud.pass_ms = Some(vec![0.0; svet_render::FRAME_PASSES.len()]);
    // Every page in turn, then the modes block and the whole banner: the window draws the
    // pages, and the menu, the inspector's `tree` and `--mode-text` the rest.
    let mut text = String::new();
    for page in crate::hud::pages::Page::ALL {
        run.hud.window.page = page;
        // The badge counts the fields off the profile whatever their values, as the profile
        // row does: it moves for every row and names none.
        run.hud.window.off_profile = Some(0);
        run.hud.format_us = 0;
        run.fill_hud(Some(crate::setup::GfxSample {
            mirror_bytes: 0,
            pool_live: 0,
            pool_free: 0,
            pressure: 0.0,
            terms: [0.0; 2],
            budget_bytes: 0,
            light_samples: 0,
            sizes: None,
        }));
        text.push_str(&run.hud.text);
    }
    text.push_str(&run.hud.stats.modes);
    text.push_str(&run.banner().unwrap_or_default());
    text
}

/// The rows of `list`.
fn names(list: &[(&'static str, &str)]) -> Vec<&'static str> {
    list.iter().map(|&(n, _)| n).collect()
}

/// For every row of `RenderSettings::FIELDS`, from the settings a run under the sky starts
/// with: the row's test value (`RenderSettings::with_test_value`) written into the flags
/// (`hold`) reads back from the started run's `Run::live_settings` (as the frame clamps it),
/// and the HUD's text differs from the base run's. A `NO_FLAG` row cannot be written (the run
/// starts with the base's value) and an `UNNAMED` row leaves the text as the base's. A row in
/// neither list whose text does not move fails: the HUD prints a constant, or names it
/// nowhere.
#[test]
fn every_settings_row_a_flag_sets_moves_the_hud() {
    let no_flag = names(NO_FLAG);
    let unnamed = names(UNNAMED);
    let base = run_of(sky_args()).live_settings();
    let mut args = sky_args();
    hold(&mut args, &base);
    let mut held = run_of(args);
    assert_eq!(
        held.live_settings().changed_fields(&base),
        Vec::<&str>::new(),
        "hold round-trips the base"
    );
    let text = hud_text(&mut held);
    assert_eq!(hud_text(&mut run_of(sky_args())), text, "the base's text");
    let (mut unheld, mut silent) = (Vec::new(), Vec::new());
    for &(name, _) in RenderSettings::FIELDS {
        let s = base.with_test_value(name).expect("a test value");
        let mut args = sky_args();
        hold(&mut args, &s);
        let mut run = run_of(args);
        // The row itself reads back; a row another follows (`lod.r_full` the residency's)
        // moves with it.
        let held = !run
            .live_settings()
            .changed_fields(&s.clamped())
            .contains(&name);
        if no_flag.contains(&name) {
            assert!(
                !held,
                "{name} is listed as set by no flag, yet a flag sets it"
            );
            continue;
        }
        if !held {
            unheld.push(name);
            continue;
        }
        let moved = hud_text(&mut run) != text;
        if unnamed.contains(&name) {
            assert!(!moved, "{name} is listed unnamed, yet the HUD names it");
        } else if !moved {
            silent.push(name);
        }
    }
    assert!(unheld.is_empty(), "rows no flag sets: {unheld:?}");
    assert!(
        silent.is_empty(),
        "rows the HUD does not follow: {silent:?}"
    );
    for n in no_flag.iter().chain(&unnamed) {
        assert!(RenderSettings::class_of(n).is_some(), "{n} is no row");
    }
}

/// Every menu entry available on a run under the sky, activated as a player does (`Tab`, its
/// words, `Enter`; a number then `Up`, or `Down` at its top): an entry that changes the run's
/// render settings (`Run::live_settings`) changes the HUD's text too, so no key or entry
/// changes the frame while the window names the old value. Reports the rows each changed.
#[test]
fn every_entry_that_changes_the_settings_moves_the_hud() {
    use super::menu_tests::{frame_keys, pressed, select};
    use svet_app::KeyCode;
    let mut silent = Vec::new();
    let mut moved = 0;
    for e in crate::hud::menu::entries() {
        let mut run = run_of(sky_args());
        if e.available(&run.modes, &run.run_view()).is_err() {
            continue;
        }
        select(&mut run, &e);
        let before = run.live_settings();
        let text = hud_text(&mut run);
        // The menu's own keys, typed as a player types them.
        // keys:typed-begin
        frame_keys(&mut run, &pressed(KeyCode::Enter));
        if e.is_number() {
            frame_keys(&mut run, &pressed(KeyCode::ArrowUp));
            if run.live_settings() == before {
                frame_keys(&mut run, &pressed(KeyCode::ArrowDown));
            }
        }
        // keys:typed-end
        let changed = before.changed_fields(&run.live_settings());
        if changed.is_empty() {
            continue;
        }
        moved += 1;
        if hud_text(&mut run) == text {
            silent.push(format!("{}: {changed:?}", e.label));
        }
    }
    assert!(
        silent.is_empty(),
        "entries the HUD does not follow: {silent:?}"
    );
    assert!(moved > 10, "{moved} entries changed the settings");
}

/// `--bake-thread off` and `on` parse to the mode they name, and the HUD's queue row and the
/// banner's queue row name it; unset it reads `on` in a window and `off` under `--headless`; a
/// profile picked in the menu leaves the mode as it was; every profile's is `off` (Plan 0099
/// Phase 3b, done-when 6, as Phase 3's (6) was first written).
#[test]
fn the_flag_and_the_row_name_the_mode() {
    let parse = |extra: &[&str]| {
        let mut v = vec!["--level", "--sky", "on"];
        v.extend_from_slice(extra);
        crate::cli::parse_args_from(argv(&v)).expect("parses")
    };
    for (extra, on) in [
        (&["--bake-thread", "off"][..], false),
        (&["--bake-thread", "on"][..], true),
        (&[][..], true),
        (&["--headless"][..], false),
        (&["--headless", "--bake-thread", "on"][..], true),
    ] {
        let args = parse(extra);
        assert_eq!(args.bake_thread(), on, "{extra:?}");
        assert_eq!(args.render_settings().bake_thread, on, "{extra:?}");
        let word = if on { "on" } else { "off" };
        let mut banner = String::new();
        crate::run::hud_feed::write_queue_banner_row(&mut banner, &args, "");
        assert!(
            banner.contains(&format!(", bake thread {word};")),
            "{extra:?}: {banner}"
        );
        let mut run = run_of(args);
        let hud = hud_text(&mut run);
        assert!(
            hud.contains(&format!("; bake thread {word}")),
            "{extra:?}: {hud}"
        );
        // The menu's profile entry, through every profile: the mode stays.
        for _ in svet_render::Profile::ALL {
            run.cycle_profile();
            assert_eq!(
                run.args.bake_thread(),
                on,
                "{extra:?} after a profile switch"
            );
            assert!(
                !run.modes.profile.contains("bake_thread"),
                "{extra:?}: {}",
                run.modes.profile
            );
            let hud = hud_text(&mut run);
            assert!(
                hud.contains(&format!("; bake thread {word}")),
                "{extra:?} after a profile switch: {hud}"
            );
        }
    }
    for p in svet_render::Profile::ALL {
        assert!(
            !svet_render::RenderSettings::profile(p).bake_thread,
            "{p:?}: lockstep in every profile"
        );
    }
    assert!(crate::cli::parse_args_from(argv(&["--bake-thread", "maybe"])).is_err());
}

/// `--bake-ring1-stretch 1.0` parses to the setting, and the HUD's queue row and the banner's
/// queue row name it as `stretch 1.0`; unset or at the default 1.5 neither holds the word; a
/// value outside 1.0 to 2.0 is refused (Plan 0099 Phase 2e, done-when 2, restated at Phase 3b's
/// default, done-when 7).
#[test]
fn the_stretch_is_named_on_the_row_when_not_one() {
    let parse = |extra: &[&str]| {
        let mut v = vec!["--level", "--sky", "on"];
        v.extend_from_slice(extra);
        crate::cli::parse_args_from(argv(&v)).expect("parses")
    };
    assert_eq!(
        svet_render::settings::QueueSettings::DEFAULT_RING1_STRETCH,
        1.5
    );
    for (extra, stretch) in [
        (&["--bake-ring1-stretch", "1.0"][..], 1.0),
        (&[][..], 1.5),
        (&["--bake-ring1-stretch", "1.5"][..], 1.5),
    ] {
        let args = parse(extra);
        assert_eq!(args.bake.ring1_stretch, stretch, "{extra:?}");
        assert_eq!(
            args.render_settings().bake.ring1_stretch,
            stretch,
            "{extra:?}"
        );
        let mut banner = String::new();
        crate::run::hud_feed::write_queue_banner_row(&mut banner, &args, "");
        let hud = hud_text(&mut run_of(args));
        if stretch == 1.5 {
            assert!(!banner.contains("stretch"), "{extra:?}: {banner}");
            assert!(!hud.contains("stretch"), "{extra:?}: {hud}");
        } else {
            assert!(banner.contains(", stretch 1.0,"), "{extra:?}: {banner}");
            assert!(hud.contains("; stretch 1.0"), "{extra:?}: {hud}");
        }
    }
    for bad in ["0.5", "2.5", "x"] {
        assert!(
            crate::cli::parse_args_from(argv(&["--bake-ring1-stretch", bad])).is_err(),
            "{bad}"
        );
    }
}

/// Under `--tester` the banner the window draws (`write_banner`, with the stats HUD out of
/// reach) carries one frame row under the path's rows, read live from the frame window: none
/// before a frame is recorded, `fps 59.9  frame 16.7 ms p99 16.7` after sixty 16.7 ms frames,
/// and `fps 30.0  frame 33.3 ms p99 33.3` once a full window of 33.3 ms frames replaces them.
/// The same run without `--tester` draws no frame row in its banner.
#[test]
fn the_tester_banner_carries_the_live_frame_row() {
    use crate::path::{PathMode, PathPlayer, Scene};
    let args_of = |tester: bool| {
        let scene = Scene::Cave;
        let mode = PathMode::Bench;
        let mut a: Vec<&str> = scene.flags().iter().chain(mode.flags()).copied().collect();
        a.extend(["--path", scene.name(), "--path-mode", mode.name()]);
        if tester {
            a.push("--tester");
        }
        crate::cli::parse_args_from(argv(&a)).expect("parses")
    };
    let banner = |run: &mut Run| {
        run.write_banner();
        run.hud.banner.clone()
    };
    let frame_row = |text: &str| {
        text.lines()
            .find(|l| l.starts_with("fps "))
            .map(str::to_owned)
    };
    for tester in [true, false] {
        let mut run = run_of(args_of(tester));
        run.start = now();
        run.player = Some(PathPlayer::new(&crate::path::CAVE, PathMode::Bench));
        let text = banner(&mut run);
        assert!(text.contains("benchmark "), "{text}");
        assert_eq!(frame_row(&text), None, "no frame yet: {text}");
        for _ in 0..60 {
            run.hud.frames.record(0.0167);
        }
        let text = banner(&mut run);
        if !tester {
            assert_eq!(frame_row(&text), None, "outside --tester: {text}");
            continue;
        }
        assert_eq!(
            frame_row(&text).as_deref(),
            Some("fps 59.9  frame 16.7 ms p99 16.7"),
            "{text}"
        );
        for _ in 0..crate::hud::RING {
            run.hud.frames.record(0.0333);
        }
        let text = banner(&mut run);
        assert_eq!(
            frame_row(&text).as_deref(),
            Some("fps 30.0  frame 33.3 ms p99 33.3"),
            "{text}"
        );
    }
}

/// `F4` (the menu's `profile` entry) into the rich profile turns the colour's AO ramp on and
/// out of it turns it off, from the next frame (`color.ao_ramp` is `Live`), and leaves the
/// grain off in every profile: the run's settings, the look row (`+ ramp`, never `grain`) and
/// the profile row follow, and the profile row never lists a colour field under `restart for:`.
#[test]
fn the_profile_cycle_applies_the_color_layers() {
    let mut run = run_of(sky_args());
    assert_eq!(run.args.profile, svet_render::Profile::Floor);
    assert!(!run.live_settings().color.ao_ramp);
    for _ in svet_render::Profile::ALL {
        run.cycle_profile();
        let p = run.args.profile;
        let want = svet_render::RenderSettings::profile(p).color.ao_ramp;
        assert_eq!(want, p == svet_render::Profile::Rich, "{p:?}");
        assert_eq!(run.live_settings().color.ao_ramp, want, "{p:?}");
        assert_eq!(run.modes.color.ao_ramp, want, "{p:?}");
        assert!(!run.live_settings().color.grain, "{p:?}");
        assert!(!run.modes.color.grain, "{p:?}");
        assert!(
            !run.modes.profile.contains("color."),
            "{p:?}: {}",
            run.modes.profile
        );
        let look = run.modes.row(crate::hud::HudRow::Look);
        assert_eq!(look.contains("+ ramp"), want, "{p:?}: {look}");
        assert!(!look.contains("grain"), "{p:?}: {look}");
    }
    assert_eq!(run.args.profile, svet_render::Profile::Floor);
    assert!(!run.live_settings().color.ao_ramp, "back at the floor");
}

/// `F4` through every profile twice, the lamp flipped by its key (a live toggle) between the
/// rounds, so in some rows the run's lamp differs from the profile's: the profile row's
/// `restart for:` names only `Rebuild`-class fields the fly-through does not set itself (never
/// `lighting.lamp`, a `Live` field, nor `build.record_chunks`, which the fly-through sizes to
/// the residency), and into the portable profile it names the residency, which only a restart
/// changes.
#[test]
fn the_restart_row_names_only_rebuild_fields() {
    use svet_render::{Profile, RenderSettings, settings::ApplyClass};
    let mut run = run_of(sky_args());
    let (mut lamp_differs, mut portable) = (false, 0);
    for round in 0..2 {
        if round == 1 {
            run.modes.press(crate::hud::ModeKey::Lamp, 0.0);
        }
        for _ in Profile::ALL {
            run.cycle_profile();
            let p = run.args.profile;
            let live = run.live_settings();
            lamp_differs |= RenderSettings::profile(p)
                .changed_fields(&live)
                .contains(&"lighting.lamp");
            let row = run.modes.profile.clone();
            let fields: Vec<&str> = row
                .split_once(", restart for: ")
                .map_or_else(Vec::new, |(_, f)| f.split(", ").collect());
            for f in &fields {
                assert_eq!(
                    RenderSettings::class_of(f),
                    Some(ApplyClass::Rebuild),
                    "{f} in {row}"
                );
                assert!(
                    !crate::cli::settings::FLYTHROUGH_REBUILD_FIELDS.contains(f),
                    "{f} in {row}"
                );
            }
            if p == Profile::Portable {
                assert!(fields.contains(&"build.residency"), "{row}");
                portable += 1;
            }
        }
    }
    assert!(
        lamp_differs,
        "a row was made with the lamp flipped from the profile's"
    );
    assert_eq!(portable, 2);
}

/// A ring of 240 frames fed by hand, 16 ms each but frame 200 at 30 ms: on `main` a `frame`
/// scope with `sync` (4 ms, 20 ms in frame 100) and `present` (2 ms) inside, and a 3 ms
/// `bake step` on `svet bake`.
fn fed_ring() -> crate::profiler::Dump {
    use crate::profiler::{Category, FrameRecord, ScopeRecord};
    let ms = 1_000_000i64;
    let frames = (0..240u64)
        .map(|k| {
            let start = k as i64 * 40 * ms;
            let (len, sync) = if k == 200 { (30, 20) } else { (16, 4) };
            let s = |tid, name: &str, from: i64, to: i64, depth| ScopeRecord {
                tid,
                name: name.to_owned(),
                cat: Category::Engine,
                start_ns: start + from * ms,
                end_ns: start + to * ms,
                depth,
            };
            FrameRecord {
                index: k,
                start_ns: start,
                end_ns: start + len * ms,
                scopes: vec![
                    s(0, "frame", 0, len, 0),
                    s(0, "sync", 0, sync, 1),
                    s(0, "present", sync, sync + 2, 1),
                    s(1, "bake step", 0, 3, 0),
                ],
                gpu_ms: None,
                bake_gpu_ms: None,
                allocs: None,
                counters: Vec::new(),
            }
        })
        .collect();
    crate::profiler::Dump {
        frames,
        threads: vec!["main".to_owned(), "svet bake".to_owned()],
        marks: Vec::new(),
    }
}

/// Plan 0091 Phases 7 and 13: frozen on a fed ring of 240 frames, the snapshot keeps the
/// last 2 s (frames 116 to 239: 123 of 16 ms and frame 200's 30 ms, 1998 ms), the pick starts
/// on the newest bar and the overlay shows; 39 `Left` presses move it to frame 200, the 30 ms
/// one; the overlay's two rows are then the page on that frame: `frame 30.00  main 30.00
/// bake 3.00` at a glance in red, and the state row naming the frame and its bar (the
/// banner's rows follow); the
/// ticker's bars are the 124 frames with the pick on bar 84. Turned on with the stats overlay
/// hidden, the `profiler page` entry shows the overlay and the page, live; turned off, the
/// stats' rows come back.
#[test]
fn the_frozen_ticker_picks_a_frame_with_left_and_shows_its_rows() {
    let mut run = bare_run(carved_rock());
    run.hud = crate::run::hud_feed::Hud::new(false);
    run.freeze_with(Some(fed_ring()));
    assert!(run.hud.visible);
    assert_eq!(run.hud.frozen.as_ref().map(|f| f.pick()), Some(123));
    let mut input = svet_app::Input::default();
    for _ in 0..39 {
        input.end_frame();
        input.key_up(svet_app::KeyCode::ArrowLeft);
        input.key_down(svet_app::KeyCode::ArrowLeft);
        run.handle_input(&input);
    }
    run.start = crate::now();
    run.fill_hud(None);
    assert_eq!(run.hud.pick, Some(84));
    assert_eq!(run.hud.strip.len(), 124);
    assert_eq!((run.hud.strip[83], run.hud.strip[84]), (16.0, 30.0));
    let text = run.hud.text.clone();
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(
        rows[0], "frame 30.00  main 30.00  bake 3.00  gpu - ms",
        "{text}"
    );
    assert_eq!(run.hud.colors[0], svet_render::hud::HudColor::Red);
    assert_eq!(
        rows[1], "profiler: frozen on frame 200, bar 85/124, Left/Right pick",
        "{text}"
    );
    run.freeze_with(None);
    run.hud.visible = false;
    run.act(crate::toggles::Act::ProfilerPage);
    assert!(run.hud.visible && run.modes.diag.profiler_page);
    run.fill_hud(None);
    assert!(
        run.hud.text.contains("\nprofiler: live"),
        "{}",
        run.hud.text
    );
    run.act(crate::toggles::Act::ProfilerPage);
    run.fill_hud(None);
    // The notice row names the change (`profiler: the stats rows again`); the page is gone.
    assert!(!run.hud.text.contains("profiler: live"), "{}", run.hud.text);
}

/// Plan 0091 Phase 13: `F3` (the `profiler freeze` entry's key) arms the freeze: the entry
/// reads `armed`, the overlay and the page show, and the state row says it waits for a frame
/// over 16.7 ms. A 16 ms frame leaves it armed; a 30 ms frame freezes it (with the feature;
/// without it nothing collects and the run says so, unarmed). A second `F3` while armed
/// freezes at once; one while frozen runs again.
#[test]
fn f3_arms_a_freeze_on_the_next_frame_over_the_line() {
    let mut run = bare_run(carved_rock());
    run.hud = crate::run::hud_feed::Hud::new(false);
    let mut input = svet_app::Input::default();
    let mut press = |run: &mut Run| {
        input.end_frame();
        input.key_up(crate::profiler::freeze::KEY_FREEZE);
        input.key_down(crate::profiler::freeze::KEY_FREEZE);
        run.handle_input(&input);
    };
    press(&mut run);
    if !crate::profiler::BUILT {
        assert!(!run.hud.armed && run.hud.frozen.is_none());
        return;
    }
    assert!(run.hud.armed && run.modes.diag.profiler_armed);
    assert!(run.hud.visible && run.hud.profiler_page);
    assert_eq!(
        crate::profiler::freeze::mode_words(
            run.modes.diag.profiler_frozen,
            run.modes.diag.profiler_armed
        ),
        "armed"
    );
    run.start = crate::now();
    run.fill_hud(None);
    assert!(
        run.hud
            .text
            .contains("profiler: armed, freezes on the next frame over 16.7 ms"),
        "{}",
        run.hud.text
    );
    run.freeze_if_over(16.0);
    assert!(run.hud.armed && run.hud.frozen.is_none());
    // No collecting session in a unit test: the freeze over the line finds no ring, disarms
    // and runs on; the frozen path is the fed ring's, above.
    run.freeze_if_over(30.0);
    assert!(!run.hud.armed && !run.modes.diag.profiler_armed);
    press(&mut run);
    assert!(run.hud.armed);
    press(&mut run);
    assert!(!run.hud.armed);
}

/// Plan 0118 Phase 4: a freeze is named once in the window, by the profiler page's row
/// (`profiler: frozen on frame N, bar B/M, ...`), with no notice row repeating it; stdout and
/// the modes banner (`--mode-text`, the tester) keep `profiler: frozen at frame N`.
#[test]
fn a_freeze_is_named_by_one_row() {
    let mut run = level_run();
    started_ago(&mut run, 3100);
    run.freeze_with(Some(fed_ring()));
    run.fill_hud(None);
    let text = run.hud.text.clone();
    let frozen: Vec<&str> = text.lines().filter(|r| r.contains("frozen")).collect();
    assert_eq!(
        frozen,
        ["profiler: frozen on frame 239, bar 124/124, Left/Right pick"],
        "{text:?}"
    );
    let banner = run.banner().expect("the banner");
    assert!(
        banner.lines().any(|l| l == "profiler: frozen at frame 239"),
        "{banner}"
    );
}

/// The `profiler freeze` entry's row in its three states and the banner: `off` at the start;
/// `frozen at frame 239` with the banner's row `profiler: frozen at frame 239` once frozen;
/// `off` again with no frozen row after a second press; and, in a build without the feature,
/// grey with `profiler: built without the feature` (both entries), which a build with it
/// never shows.
#[test]
fn the_freeze_entry_reads_off_frozen_and_built_without_the_feature() {
    let mut run = bare_run(carved_rock());
    let row = |run: &Run, label: &str| {
        let mut tree = String::new();
        crate::hud::menu::write_tree(&run.modes, &run.run_view(), &mut tree);
        tree.lines()
            .find(|l| l.trim_start().starts_with(label))
            .unwrap_or_else(|| panic!("{label} in the tree: {tree}"))
            .to_owned()
    };
    let not_built = "unavailable: profiler: built without the feature";
    let off = row(&run, "profiler freeze");
    assert!(off.split_whitespace().nth(2) == Some("off"), "{off}");
    assert_eq!(off.ends_with(not_built), !crate::profiler::BUILT, "{off}");
    assert_eq!(
        row(&run, "profiler dump").ends_with(not_built),
        !crate::profiler::BUILT
    );
    run.freeze_with(Some(fed_ring()));
    let frozen = row(&run, "profiler freeze");
    assert!(frozen.contains("frozen at frame 239"), "{frozen}");
    let banner = run.banner().expect("the banner");
    assert!(
        banner.lines().any(|l| l == "profiler: frozen at frame 239"),
        "{banner}"
    );
    run.freeze_with(None);
    assert!(row(&run, "profiler freeze").split_whitespace().nth(2) == Some("off"));
    assert!(
        !run.banner()
            .expect("the banner")
            .contains("profiler: frozen")
    );
    // `--profiler-freeze-at`, the entry's headless lever, parses only with the feature.
    let freeze_at = crate::cli::parse_args_from(argv(&["--profiler-freeze-at", "12"]))
        .map(|a| a.profiler_freeze_at)
        .map_err(|e| e.contains(crate::profiler::NOT_BUILT));
    let want = if crate::profiler::BUILT {
        Ok(Some(12))
    } else {
        Err(true)
    };
    assert_eq!(freeze_at, want);
}

/// A bounded-level run as `--level` starts it: no field off its profile.
fn level_run() -> Run {
    run_of(crate::cli::parse_args_from(argv(&["--level"])).expect("parses"))
}

/// The run started `ms` ago by its clock.
fn started_ago(run: &mut Run, ms: u64) {
    run.start = crate::now() - std::time::Duration::from_millis(ms);
}

/// The banner's rows this frame, the glance row fed from thirty 16.8 ms frames, 9.1 ms of
/// main and 7.2 ms of GPU.
fn window_rows(run: &mut Run) -> Vec<String> {
    for _ in 0..30 {
        run.hud.frames.record(0.0168);
    }
    run.hud.cpu_ms = 9.1;
    run.hud.march_ms = Some(7.2);
    run.write_banner();
    run.hud.banner.lines().map(str::to_owned).collect()
}

/// Whether `row` reads `frame N.N  main N.N  bake (N.N|-)  gpu N.N ms`, with the badge
/// after it if any.
fn is_glance_row(row: &str) -> bool {
    let Some(figures) = row.split(" ms").next() else {
        return false;
    };
    let parts: Vec<&str> = figures.split("  ").collect();
    let one_place = |v: &str| v.split_once('.').is_some_and(|(_, d)| d.len() == 1);
    parts.len() == 4
        && ["frame", "main", "bake", "gpu"]
            .iter()
            .zip(&parts)
            .all(|(label, p)| {
                p.strip_prefix(label)
                    .and_then(|v| v.strip_prefix(' '))
                    .is_some_and(|v| one_place(v) || (*label == "bake" && v == "-"))
            })
}

/// The toggle named `name`.
fn toggle(name: &str) -> &'static crate::toggles::Toggle {
    crate::toggles::TOGGLES
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no toggle {name}"))
}

/// Plan 0118 Phase 4: 3.1 s after the start with no change the window's overlay is the glance
/// row alone, `frame 16.8  main 9.1  bake 0.0  gpu 7.2 ms` (the crosshair is the frame's, not
/// the overlay's); 0.5 s after a `lamp` flip it is that row and the lamp's notice (`lamp: on
/// (profile: off)`), and no row
/// holds the modes line's words. Within the first 3 s the start's notice names the profile
/// and the source.
#[test]
fn the_default_overlay_is_one_row() {
    let mut run = level_run();
    started_ago(&mut run, 100);
    let rows = window_rows(&mut run);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows[1].starts_with("profile floor"), "{rows:?}");
    started_ago(&mut run, 3100);
    let rows = window_rows(&mut run);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(
        rows[0].starts_with("frame 16.8  main 9.1  bake "),
        "{rows:?}"
    );
    assert!(rows[0].ends_with("  gpu 7.2 ms"), "{rows:?}");
    assert!(is_glance_row(&rows[0]));
    let lamp = toggle("lamp");
    let before = (lamp.get)(&run.modes);
    run.menu_act(Activated::Toggle(lamp));
    let after = (lamp.get)(&run.modes);
    started_ago(&mut run, 3600);
    let rows = window_rows(&mut run);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(is_glance_row(&rows[0]), "{rows:?}");
    // The lamp writes `lighting.lamp`, a profile field: `lamp: on (profile: off)` on the
    // level, whose profile starts it off.
    let value = |w: &str| w.strip_prefix("lamp ").unwrap().to_owned();
    assert_eq!(
        rows[1],
        format!("lamp: {} (profile: {})", value(&after), value(&before))
    );
    for row in &rows {
        for word in ["source", "lighting", "store read"] {
            assert!(!row.contains(word), "{row:?} holds {word:?}");
        }
    }
}

/// Plan 0118 Phase 4: flipping an entry that writes a profile field off the profile's value
/// names both, `<label>: <value> (profile: <value>)`; flipping it back names the value alone.
/// An entry that writes no field (`dig radius`) says its words.
#[test]
fn the_notice_names_the_profiles_value() {
    let mut run = level_run();
    let t = toggle("shadow walk");
    let start = (t.get)(&run.modes);
    run.menu_act(Activated::Toggle(t));
    let now = (t.get)(&run.modes);
    let value = |w: &str| w.strip_prefix("shadow walk ").unwrap().to_owned();
    assert_eq!(
        run.notice.as_ref().unwrap().0,
        format!("shadow walk: {} (profile: {})", value(&now), value(&start))
    );
    while (t.get)(&run.modes) != start {
        run.menu_act(Activated::Toggle(t));
    }
    assert_eq!(
        run.notice.as_ref().unwrap().0,
        format!("shadow walk: {}", value(&start))
    );
    let dig = toggle("dig radius");
    run.menu_act(Activated::Step(dig, 1));
    assert_eq!(run.notice.as_ref().unwrap().0, (dig.get)(&run.modes));
}

/// The badge at the glance row's right end, empty with none.
fn badge(run: &mut Run) -> String {
    started_ago(run, 3100);
    let rows = window_rows(run);
    let tail = rows[0]
        .strip_prefix("frame ")
        .unwrap()
        .split(" ms")
        .nth(1)
        .unwrap();
    tail.trim().to_owned()
}

/// Plan 0118 Phase 4: one profile field edited gives the badge `1 off profile`, a second `2
/// off profile`; `F4` to another profile keeps the count its profile row reports (`+N`); a
/// debug hook on adds `, diag`; both fields back and the hook off leave no badge.
#[test]
fn the_badge_counts_the_edits() {
    let mut run = level_run();
    assert_eq!(badge(&mut run), "");
    let (a, b) = (toggle("shadow walk"), toggle("history"));
    let (a0, b0) = ((a.get)(&run.modes), (b.get)(&run.modes));
    run.menu_act(Activated::Toggle(a));
    assert_eq!(badge(&mut run), "1 off profile");
    run.menu_act(Activated::Toggle(b));
    assert_eq!(badge(&mut run), "2 off profile");
    run.modes.diag.queue_frozen = true;
    assert_eq!(badge(&mut run), "2 off profile, diag");
    run.modes.diag.queue_frozen = false;
    for (t, w) in [(a, &a0), (b, &b0)] {
        while (t.get)(&run.modes) != *w {
            run.menu_act(Activated::Toggle(t));
        }
    }
    assert_eq!(badge(&mut run), "");
    run.menu_act(Activated::Toggle(a));
    run.act(crate::toggles::Act::Profile);
    let n = run
        .modes
        .profile
        .split_once(" +")
        .map_or(0, |(_, n)| n.split(',').next().unwrap().parse().unwrap());
    let want = match n {
        0 => String::new(),
        n => format!("{n} off profile"),
    };
    assert_eq!(badge(&mut run), want, "{}", run.modes.profile);
}

/// Plan 0118 Phase 4: five `F2` presses walk `off, place, perf, light, memory, off`, the
/// window's rows under 15 on each page, over the page's backdrop; `--hud` starts on `perf`;
/// the readings entries pick a page by name (`light page`), and the same entry again turns
/// the overlay off.
#[test]
fn f2_cycles_the_pages() {
    use crate::hud::pages::Page;
    let mut run = level_run();
    started_ago(&mut run, 3100);
    let mut input = svet_app::Input::default();
    let mut f2 = |run: &mut Run| {
        input.end_frame();
        input.key_up(svet_app::KeyCode::F2);
        input.key_down(svet_app::KeyCode::F2);
        run.key_step(&input);
    };
    assert_eq!(run.shown_page(), None);
    let mut walked = Vec::new();
    for _ in 0..5 {
        f2(&mut run);
        walked.push(run.shown_page());
        if run.hud.visible {
            run.hud.pass_ms = Some(vec![0.25; svet_render::FRAME_PASSES.len()]);
            let sample = crate::setup::GfxSample {
                mirror_bytes: 0,
                pool_live: 0,
                pool_free: 0,
                pressure: 0.0,
                terms: [0.0; 2],
                budget_bytes: 1,
                light_samples: 0,
                sizes: None,
            };
            let [backdrop, _] = run.layout_stats(Some(sample), [1280, 720]);
            let n = run.hud.text.lines().count();
            assert!(n < 15, "{:?}: {n} rows\n{}", run.shown_page(), run.hud.text);
            // The page draws over its backdrop: every row, and a cell past the widest.
            let widest = run.hud.text.lines().map(str::len).max().unwrap_or(0);
            assert_eq!(
                (backdrop.col, backdrop.row, backdrop.cols, backdrop.rows),
                (0, 0, widest as u32 + 1, n as u32),
                "{:?}\n{}",
                run.shown_page(),
                run.hud.text
            );
        }
    }
    use Page::*;
    assert_eq!(
        walked,
        [Some(Place), Some(Perf), Some(Light), Some(Memory), None]
    );
    let args = crate::cli::parse_args_from(argv(&["--level", "--hud"])).expect("parses");
    assert_eq!(crate::hud::menu::start_state(&args).1.stats, Some(Perf));
    let hud = crate::run::hud_feed::Hud::new(true);
    assert!(hud.visible && hud.window.page == Perf);
    run.act(crate::toggles::Act::StatsPage(Light));
    assert_eq!(run.shown_page(), Some(Light));
    run.act(crate::toggles::Act::StatsPage(Light));
    assert_eq!(run.shown_page(), None);
    if crate::profiler::BUILT {
        let mut f3 = svet_app::Input::default();
        f3.end_frame();
        f3.key_down(crate::profiler::freeze::KEY_FREEZE);
        run.handle_input(&f3);
        assert_eq!(run.shown_page(), Some(Perf), "F3 arms and shows perf");
    }
}
