//! The fly-through's host adapter over [`svet_runtime::inspect`]: maps the menu's entries,
//! HUD pages, files and hold state onto the game-agnostic `svet-inspect` [`Host`] trait, and
//! provides [`Sink`] for headless tests.

use super::tree::{entry_row, entry_row_with_layers, field};
use super::verbs::entry_at;
use crate::hud::menu::{Activated, RunView, entries};
use crate::hud::pages::{self, Page};
use crate::hud::{HudStats, Modes};
use crate::toggles::{Act, press};
use svet_render::hud::HudColor;

pub use svet_runtime::inspect::session::{
    ElevationGrid, Glance, Hello, Hold, Host, REPLIES, Roles, STREAMS, Session, VERBS, VERSION, err,
};

/// The pages `rows` answers for the fly-through.
pub const PAGES: &[&str] = &["place", "perf", "light", "memory", "notice"];

/// The fly-through's `hello` identity.
pub fn flythrough_hello() -> Hello {
    Hello {
        app: "flythrough",
        label: "fly-through",
        version: env!("CARGO_PKG_VERSION"),
        pages: PAGES,
    }
}

/// Internal fly-through host interface bridged onto [`svet_runtime::inspect::Host`] for both
/// `Run` and [`Sink`].
pub(crate) trait MenuHost {
    fn modes(&self) -> &Modes;
    fn view(&self) -> RunView;
    fn activate(&mut self, a: Activated);
    fn notice(&self) -> Option<&str>;
    fn show(&mut self, label: &str, text: String);
    fn page(&mut self, page: Page, text: &mut String, colors: &mut Vec<HudColor>);
    fn open(&mut self, kind: super::files::Kind, value: &str) -> Result<(), String>;
    fn hold(&mut self, hold: Hold) -> (bool, u64);
    /// Switches the world source directly by name (`cave`, `outdoor`, `ruins`, `showcase`).
    fn open_source(&mut self, _name: &str) -> Result<(), String> {
        Err("source switching not supported".to_owned())
    }
    /// Focuses/selects a live scene hierarchy node by id (`entity-N`, `light-N`, `structure-N`).
    fn focus(&mut self, _id: &str) -> Result<String, String> {
        Err("focus not supported".to_owned())
    }
    /// Imports a `.vox` file live without reloading the world (`import\t<path>[\tcopy]`).
    fn import_vox(&mut self, _path: &str, _copy: bool) -> Result<String, String> {
        Err("import not supported".to_owned())
    }
    /// Exits any active placement mode (entity, structure, or light preview).
    fn clear_placement(&mut self) {}
    /// Enters or exits 3D wall/surface light placement preview.
    fn set_light_place(&mut self, _kind: Option<crate::lights::LightPlaceKind>) {}
    /// Selects a named clip on the active entity (ghost, aimed, or newest).
    fn set_clip(&mut self, _name: &str) -> Result<String, String> {
        Err("clip selection not supported".to_owned())
    }
    /// Selects a named variant on the active entity (ghost, aimed, or newest; ADR-0068).
    fn set_variant(&mut self, _name: &str) -> Result<String, String> {
        Err("variant selection not supported".to_owned())
    }
    /// Monotonic generation bumped when host settings, scene hierarchy, or placements mutate.
    fn state_generation(&self) -> u64 {
        0
    }
    /// Whether the host is embedded inside `svet-editor`, hiding redundant keyboard-belt and
    /// clip-step entries in favour of `egui` pickers and the `clip` dropdown (Plan 0170 Phase 3).
    fn embedded(&self) -> bool {
        false
    }
    fn contour(&self, _size: u32, _step: u32) -> Option<ElevationGrid> {
        None
    }
    /// Atomically refreshes `live/profiles/latest/` (or `root/latest/`) with `{trace.json,
    /// tree.txt, frame.png, pose.json}` (Plan 0193 Phase 1).
    fn dump_profile(&mut self, _root: Option<&str>) -> Result<std::path::PathBuf, String> {
        Err("dump-profile not supported".to_owned())
    }
    /// Current render settings and layer attribution for enriching `tree` rows with optional 10th
    /// column `[metres]` / `[source]` metadata (`None` on [`Sink`], `Some` on [`crate::run::Run`]).
    fn settings_layers(
        &self,
    ) -> Option<(svet_render::RenderSettings, &crate::settings_file::Layers)> {
        None
    }
}

/// Entries hidden when embedded inside `svet-editor`: replaced by `egui` pickers and the `clip`
/// dropdown (Plan 0170 Phase 3).
const EMBEDDED_HIDDEN: &[&str] = &["belt next", "belt before", "clip before", "clip after"];

pub(crate) fn menu_tree(host: &dyn MenuHost, out: &mut Vec<String>) {
    let (m, v) = (host.modes(), host.view());
    let hide = host.embedded();
    let sl = host.settings_layers();
    out.extend(
        entries()
            .filter(|e| !hide || !EMBEDDED_HIDDEN.contains(&e.label))
            .map(|e| match &sl {
                Some((settings, layers)) => entry_row_with_layers(&e, m, &v, settings, layers),
                None => entry_row(&e, m, &v),
            }),
    );
}

pub(crate) fn menu_scene(host: &dyn MenuHost, out: &mut Vec<String>) {
    let (m, v) = (host.modes(), host.view());
    out.extend(
        super::scene::nodes(m, &v)
            .iter()
            .map(super::scene::node_row),
    );
}

pub(crate) fn menu_get(host: &dyn MenuHost, label: Option<&str>) -> String {
    match entry_at(label) {
        Ok(e) => format!(
            "value\t{}\t{}",
            e.label,
            field(&e.words(host.modes(), &host.view()))
        ),
        Err(e) => e,
    }
}

pub(crate) fn menu_open(host: &mut dyn MenuHost, target: Option<&str>) -> String {
    match super::files::target(target) {
        Ok((kind, value)) => match host.open(kind, &value) {
            Ok(()) => format!("ok\topen\t{}\t{}", kind.name(), field(&value)),
            Err(why) => err(2, why),
        },
        Err(line) => line,
    }
}

pub(crate) fn menu_page(
    host: &mut dyn MenuHost,
    page: &str,
    text: &mut String,
    colors: &mut Vec<HudColor>,
) -> bool {
    let Some(p) = Page::of_name(page) else {
        return false;
    };
    host.page(p, text, colors);
    true
}

macro_rules! impl_menu_host_as_inspect_host {
    ($ty:ty) => {
        impl $crate::inspect::Host for $ty {
            fn hello(&self) -> $crate::inspect::session::Hello {
                $crate::inspect::session::flythrough_hello()
            }

            fn state_generation(&self) -> u64 {
                $crate::inspect::session::MenuHost::state_generation(self)
            }

            fn tree(&mut self, out: &mut Vec<String>) {
                $crate::inspect::session::menu_tree(self, out);
            }

            fn scene(&mut self, out: &mut Vec<String>) {
                $crate::inspect::session::menu_scene(self, out);
            }

            fn files(&mut self, dir: Option<&str>, out: &mut Vec<String>) {
                $crate::inspect::files::files(dir, out);
            }

            fn open(&mut self, target: Option<&str>) -> String {
                $crate::inspect::session::menu_open(self, target)
            }

            fn import(&mut self, path: Option<&str>, copy: bool) -> String {
                match path {
                    Some(p) => {
                        match $crate::inspect::session::MenuHost::import_vox(self, p, copy) {
                            Ok(rest) => format!("ok\timport\t{rest}"),
                            Err(why) => $crate::inspect::session::err(2, why),
                        }
                    }
                    None => $crate::inspect::session::err(2, "import needs a .vox path"),
                }
            }

            fn get(&mut self, label: Option<&str>) -> String {
                $crate::inspect::session::menu_get(self, label)
            }

            fn flip(&mut self, label: Option<&str>) -> String {
                $crate::inspect::verbs::flip(label, self)
            }

            fn step(&mut self, label: Option<&str>, dir: Option<&str>) -> String {
                $crate::inspect::verbs::step(label, dir, self)
            }

            fn set(&mut self, label: Option<&str>, want: Option<&str>) -> String {
                $crate::inspect::verbs::set(label, want, self)
            }

            fn act(&mut self, label: Option<&str>) -> String {
                $crate::inspect::verbs::act(label, self)
            }

            fn notice(&self) -> Option<&str> {
                $crate::inspect::session::MenuHost::notice(self)
            }

            fn page(&mut self, page: &str, text: &mut String, colors: &mut Vec<HudColor>) -> bool {
                $crate::inspect::session::menu_page(self, page, text, colors)
            }

            fn hold(&mut self, hold: $crate::inspect::session::Hold) -> (bool, u64) {
                $crate::inspect::session::MenuHost::hold(self, hold)
            }

            fn contour(
                &mut self,
                size: u32,
                step: u32,
            ) -> Option<$crate::inspect::session::ElevationGrid> {
                $crate::inspect::session::MenuHost::contour(self, size, step)
            }

            fn focus(&mut self, id: Option<&str>) -> String {
                match id {
                    Some(id) => match $crate::inspect::session::MenuHost::focus(self, id) {
                        Ok(words) => format!(
                            "ok\tfocus\t{}\t{}",
                            $crate::inspect::tree::field(id),
                            $crate::inspect::tree::field(&words)
                        ),
                        Err(why) => $crate::inspect::session::err(2, why),
                    },
                    None => $crate::inspect::session::err(2, "focus needs a node id"),
                }
            }

            fn dump_profile(&mut self, root: Option<&str>) -> String {
                match $crate::inspect::session::MenuHost::dump_profile(self, root) {
                    Ok(path) => format!(
                        "ok\tdump-profile\t{}",
                        $crate::inspect::tree::field(&path.display().to_string())
                    ),
                    Err(why) => $crate::inspect::session::err(1, why),
                }
            }
        }
    };
}
pub(super) use impl_menu_host_as_inspect_host;

/// A host over modes alone: a toggle flips and a number steps as the run's would, an action
/// is kept in [`Sink::acts`] in place of the run's, and the notice is what the session shows.
/// The tests' host.
pub struct Sink {
    pub modes: Modes,
    pub view: RunView,
    pub acts: Vec<Act>,
    pub notice: Option<String>,
    /// The run's clock the flips read, ms.
    pub now_ms: f64,
    /// The stats the pages are written from: [`HudStats::fixed`] to start.
    pub stats: HudStats,
    /// Each `open` taken, its kind's name and value, in place of the run's restart.
    pub opens: Vec<(&'static str, String)>,
    /// `pause`'s hold and the tick a `step` moves, in place of the run's.
    pub paused: bool,
    pub tick: u64,
}

impl Sink {
    pub fn new(modes: Modes, view: RunView) -> Self {
        Self {
            modes,
            view,
            acts: Vec::new(),
            notice: None,
            now_ms: 0.0,
            stats: HudStats::fixed(),
            opens: Vec::new(),
            paused: false,
            tick: 0,
        }
    }
}

impl MenuHost for Sink {
    fn modes(&self) -> &Modes {
        &self.modes
    }

    fn view(&self) -> RunView {
        self.view
    }

    fn activate(&mut self, a: Activated) {
        match a {
            Activated::Toggle(t) => {
                press(t, &mut self.modes, self.now_ms);
            }
            Activated::Step(t, d) => {
                if let Some(n) = t.number {
                    (n.step)(&mut self.modes, d);
                }
            }
            Activated::Action(act) => self.acts.push(act),
            Activated::Choose { item } => {
                if !self.modes.walkers.belt.filled() {
                    let structures = self.modes.structures.order();
                    let order = crate::entities::belt::entity_order(&self.modes.walkers.library);
                    self.modes.walkers.belt.fill(&order, &structures);
                }
                let belt = &mut self.modes.walkers.belt;
                let s = match belt.slot_of(item) {
                    Some(s) => s,
                    None => {
                        belt.assign(belt.selected, item);
                        belt.selected
                    }
                };
                belt.select(s, self.now_ms);
            }
            Activated::Refused(_)
            | Activated::Assign { .. }
            | Activated::SwapSlots { .. }
            | Activated::ClearSlot { .. } => {}
        }
    }

    fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    fn clear_placement(&mut self) {
        self.modes.walkers.belt.end();
        self.modes.walkers.clear_preview();
        self.modes.walkers.clear_frame();
        self.modes.walkers.clear_overlay();
        self.modes.light_place = None;
    }

    fn set_light_place(&mut self, kind: Option<crate::lights::LightPlaceKind>) {
        if let Some(k) = kind {
            self.modes.walkers.belt.end();
            self.modes.light_kind = k;
        }
        self.modes.light_place = kind;
    }

    fn set_clip(&mut self, name: &str) -> Result<String, String> {
        self.modes.walkers.select_clip(name)
    }

    fn set_variant(&mut self, name: &str) -> Result<String, String> {
        self.modes.walkers.select_variant(name)
    }

    fn show(&mut self, _label: &str, text: String) {
        self.notice = Some(text);
    }

    fn page(&mut self, page: Page, text: &mut String, colors: &mut Vec<HudColor>) {
        pages::write(page, &self.stats, None, text, colors);
    }

    fn open(&mut self, kind: super::files::Kind, value: &str) -> Result<(), String> {
        self.opens.push((kind.name(), value.to_owned()));
        Ok(())
    }

    fn hold(&mut self, hold: Hold) -> (bool, u64) {
        self.paused = hold != Hold::Play;
        self.tick += u64::from(hold == Hold::Step);
        (self.paused, self.tick)
    }
}

impl_menu_host_as_inspect_host!(Sink);
