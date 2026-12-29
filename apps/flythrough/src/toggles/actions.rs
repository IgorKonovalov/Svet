//! Actions (`ACTIONS`, `Act`, `Action`, `Bind`) and shortcut key constants for the
//! fly-through's menu and key dispatch (`super`).

use super::{Needs, on};
use crate::hud::Modes;
use crate::hud::menu::{AudioView, Group, RunView};
use svet_app::{Input, KeyCode, PadButton};

/// `1`: legacy constant kept for `BELT_KEYS` (top-row digits `1..9` always equip/holster
/// belt slots `1..9`, ADR-0140).
pub const KEY_DROP: KeyCode = KeyCode::Digit1;
/// `4`: legacy constant kept for `BELT_KEYS`.
pub const KEY_REMOVE: KeyCode = KeyCode::Digit4;
/// `6`: legacy constant kept for `BELT_KEYS`.
pub const KEY_FIRE: KeyCode = KeyCode::Digit6;
/// `B`: open the Unified Asset Palette (ADR-0140).
pub const KEY_PALETTE: KeyCode = KeyCode::KeyB;
/// `` ` `` (Backquote): alternate bind for the Unified Asset Palette.
pub const KEY_WALKER: KeyCode = KeyCode::Backquote;
/// `R`: turn the ghost one step in placement mode (`crate::entities::belt`).
pub const KEY_TURN: KeyCode = KeyCode::KeyR;
/// The belt's slots' keys, `1`..`9`: always address belt slots `1..9` in free-fly (arming a
/// slot or holstering back to `SCULPT` when pressing the already-armed slot; ADR-0140).
/// No action binds them: `hud::menu::bound_keys` counts them as read.
pub const BELT_KEYS: [KeyCode; 9] = [
    KEY_DROP,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KEY_REMOVE,
    KeyCode::Digit5,
    KEY_FIRE,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];
/// `P`: drop an interactive rigid-body prop (`crate` / `boulder`, ADR-0127).
pub const KEY_DROP_PROP: KeyCode = KeyCode::KeyP;
/// `F4`: the next render profile (`run::profile`).
pub const KEY_PROFILE: KeyCode = KeyCode::F4;
/// `Delete`: remove the placed entity under the crosshair.
pub const KEY_REMOVE_AIMED: KeyCode = KeyCode::Delete;
/// `Left` and `Right`: the aimed (else the newest) placed entity's clip before and after
/// (`crate::entities`).
pub const KEY_CLIP_BACK: KeyCode = KeyCode::ArrowLeft;
pub const KEY_CLIP_ON: KeyCode = KeyCode::ArrowRight;
/// `Down`: that entity's clip paused or playing.
pub const KEY_CLIP_PAUSE: KeyCode = KeyCode::ArrowDown;

/// What an action does: the run's method its entry and its binds call (`Run::act`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Toggles walk mode (the body under the camera) or flight.
    Walk,
    /// Resumes a tour path from its point nearest the camera (`crate::path`).
    ResumePath,
    /// Moves the camera to the next castle shot.
    CastleShot,
    /// Drops a light at the looked-at surface.
    DropLight,
    /// Enters or switches 3D wall/surface light placement preview (Analytic or VoxelLamp).
    LightPicker,
    MediaPicker,
    /// Removes the newest light or walker.
    Remove,
    /// Fires a light along the view ray.
    FireLight,
    /// Opens the chooser: the library's entries, each into a belt slot.
    Picker,
    /// Opens the structures' chooser: the structures library's entries, each into a slot.
    StructurePicker,
    /// Advances the active staged structure by one stage (`IntoAir`).
    NextStage,
    /// Reveals the active staged structure's next stage slab by slab (`IntoAir`).
    RevealStage,
    /// Demolishes the most recently placed structure slab by slab (`Erase` + support collapse).
    DemolishStructure,
    /// The belt's selection one slot on (`1`) or back (`-1`), entering the mode.
    BeltStep(i8),
    /// Turns the ghost one step in placement mode.
    Turn,
    /// Removes the placed entity under the crosshair.
    RemoveAimed,
    /// Bakes the aimed (else newest) placed entity and stamps it into the world (`IntoAir`,
    /// ADR-0069).
    EntityIntoWorld,
    /// The wander on or off: every body wanders.
    WalkersWalk,
    /// The walkers' eye lights on or off.
    EyeLights,
    /// The aimed (else the newest) placed entity's clip before.
    ClipBack,
    /// Its clip after.
    ClipOn,
    /// Its clip paused or playing.
    ClipPause,
    /// Selects a named clip on the active entity (Plan 0170 Phase 3 / 0169 UX tweak).
    ClipSelect,
    /// Cycles or selects a named variant on the active entity (ADR-0068).
    VariantSelect,
    /// Plays a knock at the dig point.
    Knock,
    /// Plays a looping pulse.
    Pulse,
    /// Plays a looping hum, the next note each time.
    Hum,
    /// The early reflections on or off.
    Echoes,
    /// The reverb tail on or off.
    Tail,
    /// The echoes' trim, 3 dB down (`-1`) or up (`1`): a number the menu edits.
    EchoTrim(i8),
    /// The tail's trim, 3 dB down or up: a number.
    TailTrim(i8),
    /// The tail's pre-delay, 10 ms down or up: a number.
    PreDelay(i8),
    /// The tail's lines: glide or handover.
    Glide,
    /// The direct path's propagation delay on or off.
    DirectDelay,
    /// Takes the frame readings over the next frames and prints their line.
    Readings,
    /// Shows a stats page, or turns the overlay off when it shows already.
    StatsPage(crate::hud::pages::Page),
    /// Runs the dig benchmark.
    Bench,
    /// Stamps the castle prefab at the looked-at surface.
    Stamp,
    /// Drops an interactive rigid-body prop (`crate` / `boulder`) in front of the camera (ADR-0127).
    DropProp,
    /// Sends a crumble input to the collapse.
    Crumble,
    /// Prints the coarse grid's line.
    CoarsePrint,
    /// The next render profile (ADR-0055).
    Profile,
    /// Atomically saves profile + file/window setting deltas to `settings.toml` (ADR-0058).
    SettingsSave,
    /// Resets persisted and in-window render setting overrides back to the active profile (ADR-0058).
    SettingsReset,
    /// The next world source, rebuilt in process (`run::switch`).
    NextSource,
    /// The outdoor hills' next tree density, rebuilt in process as the source switch is.
    Trees,
    /// The upscaler's next internal scale (1.5, 1, 2), applied from the next frame
    /// (`Run::cycle_scale`).
    RenderScale,
    /// FSR 2's next jitter phase count (its own, 8, 32), applied from the next frame
    /// (`Run::cycle_jitter_phases`).
    JitterPhases,
    /// The frame profiler's ring frozen or running again (`crate::profiler::freeze`).
    ProfilerFreeze,
    /// The frame profiler's ring written to a directory at once.
    ProfilerDump,
    /// The stats overlay's profiler page shown or the stats' rows again
    /// (`crate::hud::profiler_page`).
    ProfilerPage,
    /// The WGSL modules read again and reloaded at once (`crate::shaders`).
    ReloadShaders,
}

impl Act {
    /// The step of a number's act in direction `sign` (`1` up, `-1` down); any other act as
    /// it is.
    pub fn signed(self, sign: i32) -> Self {
        let d = if sign < 0 { -1 } else { 1 };
        match self {
            Self::EchoTrim(_) => Self::EchoTrim(d),
            Self::TailTrim(_) => Self::TailTrim(d),
            Self::PreDelay(_) => Self::PreDelay(d),
            a => a,
        }
    }
}

/// A bind of an action: a key, or the pad button that does the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bind {
    Key(KeyCode),
    Pad(PadButton),
}

/// One action: its binds (none for a menu-only one), its label, its menu page, its mode in
/// words when it has one (read from the modes and the few run flags in [`RunView`]), and the
/// run's method it calls.
pub struct Action {
    pub binds: &'static [Bind],
    pub label: &'static str,
    pub group: Group,
    pub mode: Option<fn(&Modes, &RunView) -> String>,
    pub act: Act,
    /// What the action needs of the run to act; `None` for always.
    pub needs: Option<Needs>,
    /// A number's range in words: `Enter` edits it with the arrows, each step the act
    /// [`Act::signed`]; `None` for an action `Enter` runs.
    pub range: Option<fn(&Modes, &RunView) -> String>,
}

impl Action {
    /// Whether `input` presses one of this action's binds this frame.
    pub fn pressed(&self, input: &Input) -> bool {
        self.binds.iter().any(|b| match *b {
            Bind::Key(k) => input.pressed(k),
            Bind::Pad(p) => input.pad_pressed(p),
        })
    }
}

/// The audio's mode in words, or `no audio` in a run without it.
fn audio_words(v: &RunView, words: fn(&AudioView) -> String) -> String {
    v.audio
        .as_ref()
        .map_or_else(|| "no audio".to_owned(), words)
}

/// A trim's range in words, `-24..+12 dB`.
fn db_range((lo, hi): (f32, f32)) -> String {
    format!("{lo:+.0}..{hi:+.0} dB")
}

/// An action with no mode, bound to `binds`.
macro_rules! action {
    ($label:literal, $group:ident, $act:expr, [$($bind:expr),*]) => {
        action!($label, $group, $act, [$($bind),*], None)
    };
    ($label:literal, $group:ident, $act:expr, [$($bind:expr),*], $needs:expr) => {
        Action {
            binds: &[$($bind),*],
            label: $label,
            group: Group::$group,
            mode: None,
            act: $act,
            needs: $needs,
            range: None,
        }
    };
}

/// Every action of the fly-through, in its pages' order: walking, the paths and the castle
/// shot, the lights' drop, removal and shot, the walkers and the viewer's clips, the audio's
/// sounds and mix, the readings, and the debug actions. The run dispatches the binds
/// (`run::keys`); the menu calls the same [`Act`]. The movement keys, `Tab`, `F1`, `F2` and
/// `Esc` are the fixed keys (`hud::menu::FIXED_KEYS`), not actions.
pub static ACTIONS: &[Action] = &[
    Action {
        binds: &[Bind::Key(KeyCode::KeyG), Bind::Pad(PadButton::North)],
        label: "walk",
        group: Group::Moving,
        mode: Some(|_, v| if v.walking { "walk" } else { "fly" }.to_owned()),
        act: Act::Walk,
        needs: None,
        range: None,
    },
    action!(
        "resume the tour",
        Camera,
        Act::ResumePath,
        [Bind::Key(KeyCode::KeyT)],
        Some(Needs::Path)
    ),
    action!(
        "next castle shot",
        Camera,
        Act::CastleShot,
        [],
        Some(Needs::Castle)
    ),
    Action {
        binds: &[],
        label: "source",
        group: Group::World,
        mode: Some(|m, _| {
            let s = m
                .source
                .map_or("none", |s| s.split(',').next().unwrap_or(s));
            format!("source {s}")
        }),
        act: Act::NextSource,
        needs: None,
        range: None,
    },
    Action {
        binds: &[],
        label: "trees",
        group: Group::World,
        mode: Some(|m, _| {
            m.source
                .and_then(|s| s.split_once(", "))
                .map_or("trees none", |(_, t)| t)
                .to_owned()
        }),
        act: Act::Trees,
        needs: Some(Needs::Outdoor),
        range: None,
    },
    Action {
        binds: &[],
        label: "render scale",
        group: Group::Debug,
        mode: Some(|m, _| format!("scale {}", m.scale)),
        act: Act::RenderScale,
        needs: None,
        range: None,
    },
    Action {
        binds: &[],
        label: "jitter phases",
        group: Group::Debug,
        mode: Some(|m, _| {
            let phases = m
                .upscaler
                .fsr2_knobs
                .split(", ")
                .find_map(|w| w.strip_prefix("phases "));
            format!("jitter phases {}", phases.unwrap_or("8"))
        }),
        act: Act::JitterPhases,
        needs: None,
        range: None,
    },
    Action {
        binds: &[Bind::Key(KEY_PROFILE)],
        label: "profile",
        group: Group::Upscaler,
        mode: Some(|m, _| m.profile.clone()),
        act: Act::Profile,
        needs: None,
        range: None,
    },
    action!("settings save", Upscaler, Act::SettingsSave, []),
    action!("settings reset", Upscaler, Act::SettingsReset, []),
    action!("drop a light", Lights, Act::DropLight, []),
    Action {
        binds: &[],
        label: "place a light",
        group: Group::Lights,
        mode: Some(|m, _| m.light_place.map_or("none", |k| k.name()).to_owned()),
        act: Act::LightPicker,
        needs: None,
        range: None,
    },
    Action {
        binds: &[],
        label: "place media",
        group: Group::Lights,
        mode: Some(|m, _| {
            m.lights
                .media
                .placing
                .map_or("none", |k| k.name())
                .to_owned()
        }),
        act: Act::MediaPicker,
        needs: None,
        range: None,
    },
    action!(
        "remove the newest",
        Lights,
        Act::Remove,
        [Bind::Key(KeyCode::Backspace)],
        Some(Needs::Removable)
    ),
    action!("fire a light", Lights, Act::FireLight, []),
    Action {
        binds: &[Bind::Key(KEY_PALETTE), Bind::Key(KEY_WALKER)],
        label: "choose an entity",
        group: Group::Entities,
        mode: Some(|m, _| {
            m.walkers
                .belt
                .entry()
                .filter(|_| m.walkers.belt.on)
                .and_then(|i| m.walkers.library.entries.get(i))
                .map_or("none", |e| e.name.as_str())
                .to_owned()
        }),
        act: Act::Picker,
        needs: None,
        range: None,
    },
    action!(
        "belt next",
        Entities,
        Act::BeltStep(1),
        [Bind::Pad(PadButton::DpadRight)]
    ),
    action!(
        "belt before",
        Entities,
        Act::BeltStep(-1),
        [Bind::Pad(PadButton::DpadLeft)]
    ),
    action!(
        "turn the ghost",
        Entities,
        Act::Turn,
        [Bind::Key(KEY_TURN)],
        Some(Needs::Placing)
    ),
    Action {
        binds: &[],
        label: "choose a structure",
        group: Group::Structures,
        mode: Some(|m, _| {
            m.walkers
                .belt
                .structure()
                .filter(|_| m.walkers.belt.on)
                .and_then(|j| m.structures.entries.get(j))
                .map_or("none", |e| e.name.as_str())
                .to_owned()
        }),
        act: Act::StructurePicker,
        needs: None,
        range: None,
    },
    Action {
        binds: &[],
        label: "next stage",
        group: Group::Structures,
        mode: Some(|m, _| m.staged_status.clone().unwrap_or_else(|| "none".to_owned())),
        act: Act::NextStage,
        needs: None,
        range: None,
    },
    Action {
        binds: &[],
        label: "reveal",
        group: Group::Structures,
        mode: Some(|m, _| m.staged_status.clone().unwrap_or_else(|| "none".to_owned())),
        act: Act::RevealStage,
        needs: None,
        range: None,
    },
    Action {
        binds: &[],
        label: "demolish",
        group: Group::Structures,
        mode: Some(|m, _| m.staged_status.clone().unwrap_or_else(|| "none".to_owned())),
        act: Act::DemolishStructure,
        needs: None,
        range: None,
    },
    Action {
        binds: &[Bind::Key(KEY_DROP_PROP)],
        label: "drop a prop",
        group: Group::Entities,
        mode: Some(|m, _| {
            let spec = crate::entities::bodies::next_prop_spec(m.walkers.bodies.next_prop);
            format!("{} ({} live)", spec.hud_label, m.walkers.bodies.total)
        }),
        act: Act::DropProp,
        needs: None,
        range: None,
    },
    action!(
        "remove aimed entity",
        Entities,
        Act::RemoveAimed,
        [Bind::Key(KEY_REMOVE_AIMED)],
        Some(Needs::Placed)
    ),
    action!(
        "entity into the world",
        Entities,
        Act::EntityIntoWorld,
        [],
        Some(Needs::Placed)
    ),
    Action {
        binds: &[],
        label: "wander",
        group: Group::Entities,
        mode: Some(|m, _| format!("wander {}", on(m.walkers.walking))),
        act: Act::WalkersWalk,
        needs: None,
        range: None,
    },
    Action {
        binds: &[],
        label: "eye lights",
        group: Group::Entities,
        mode: Some(|m, _| format!("eye lights {}", on(!m.walkers.eye_lights_off))),
        act: Act::EyeLights,
        needs: None,
        range: None,
    },
    Action {
        binds: &[],
        label: "clip",
        group: Group::Entities,
        mode: Some(|m, _| {
            let w = &m.walkers;
            let current = w
                .preview
                .as_ref()
                .or_else(|| w.aimed.and_then(|id| w.placed.iter().find(|p| p.id == id)))
                .or_else(|| w.placed.last())
                .and_then(|p| {
                    let loaded = w.library.entries.get(p.entry)?.viewer()?.loaded.as_ref()?;
                    p.play.clip_name(loaded)
                });
            current.unwrap_or("none").to_owned()
        }),
        act: Act::ClipSelect,
        needs: Some(Needs::Placed),
        range: None,
    },
    Action {
        binds: &[],
        label: "variant",
        group: Group::Entities,
        mode: Some(|m, _| m.walkers.active_variant_name().unwrap_or("base").to_owned()),
        act: Act::VariantSelect,
        needs: Some(Needs::Placed),
        range: None,
    },
    action!(
        "clip before",
        Entities,
        Act::ClipBack,
        [Bind::Key(KEY_CLIP_BACK)],
        Some(Needs::Placed)
    ),
    action!(
        "clip after",
        Entities,
        Act::ClipOn,
        [Bind::Key(KEY_CLIP_ON)],
        Some(Needs::Placed)
    ),
    action!(
        "clip pause",
        Entities,
        Act::ClipPause,
        [Bind::Key(KEY_CLIP_PAUSE)],
        Some(Needs::Placed)
    ),
    action!(
        "knock",
        Audio,
        Act::Knock,
        [Bind::Pad(PadButton::East)],
        Some(Needs::Audio)
    ),
    action!("pulse", Audio, Act::Pulse, [], Some(Needs::Audio)),
    action!("hum", Audio, Act::Hum, [], Some(Needs::Audio)),
    Action {
        binds: &[],
        label: "echoes",
        group: Group::Audio,
        mode: Some(|_, v| audio_words(v, |a| format!("echoes {}", on(a.echoes)))),
        act: Act::Echoes,
        needs: Some(Needs::Audio),
        range: None,
    },
    Action {
        binds: &[],
        label: "tail",
        group: Group::Audio,
        mode: Some(|_, v| audio_words(v, |a| format!("tail {}", on(a.tail)))),
        act: Act::Tail,
        needs: Some(Needs::Audio),
        range: None,
    },
    Action {
        binds: &[],
        label: "echo trim",
        group: Group::Audio,
        mode: Some(|_, v| audio_words(v, |a| format!("echo trim {:+.0} dB", a.echo_db))),
        act: Act::EchoTrim(1),
        needs: Some(Needs::Audio),
        range: Some(|_, v| audio_words(v, |a| db_range(a.echo_range))),
    },
    Action {
        binds: &[],
        label: "tail trim",
        group: Group::Audio,
        mode: Some(|_, v| audio_words(v, |a| format!("tail trim {:+.0} dB", a.tail_db))),
        act: Act::TailTrim(1),
        needs: Some(Needs::Audio),
        range: Some(|_, v| audio_words(v, |a| db_range(a.tail_range))),
    },
    Action {
        binds: &[],
        label: "pre-delay",
        group: Group::Audio,
        mode: Some(|_, v| audio_words(v, |a| format!("pre-delay {:.0} ms", a.predelay_ms))),
        act: Act::PreDelay(1),
        needs: Some(Needs::Audio),
        range: Some(|_, _| {
            let r = crate::audio::Mix::PREDELAY_MS;
            format!("{:.0}..{:.0} ms", r.start(), r.end())
        }),
    },
    Action {
        binds: &[],
        label: "tail lines",
        group: Group::Audio,
        mode: Some(|_, v| {
            audio_words(v, |a| {
                format!("tail lines {}", if a.glide { "glide" } else { "handover" })
            })
        }),
        act: Act::Glide,
        needs: Some(Needs::Audio),
        range: None,
    },
    Action {
        binds: &[],
        label: "direct delay",
        group: Group::Audio,
        mode: Some(|_, v| audio_words(v, |a| format!("direct delay {}", on(a.direct_delay)))),
        act: Act::DirectDelay,
        needs: Some(Needs::Audio),
        range: None,
    },
    action!(
        "frame readings",
        Readings,
        Act::Readings,
        [Bind::Key(KeyCode::Enter)]
    ),
    action!("bench", Debug, Act::Bench, []),
    action!("stamp", Debug, Act::Stamp, []),
    action!("crumble", Debug, Act::Crumble, [], Some(Needs::Coarse)),
    action!(
        "coarse print",
        Debug,
        Act::CoarsePrint,
        [],
        Some(Needs::Coarse)
    ),
    crate::profiler::freeze::FREEZE,
    crate::profiler::freeze::DUMP,
    crate::profiler::freeze::PAGE,
    crate::hud::notice::PLACE_PAGE,
    crate::hud::notice::PERF_PAGE,
    crate::hud::notice::LIGHT_PAGE,
    crate::hud::notice::MEMORY_PAGE,
    crate::shaders::ENTRY,
];
