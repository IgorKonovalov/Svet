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
    /// Enters or exits 3D participating-media bounds placement preview (Plan 0181 Phase 3).
    fn set_media_place(&mut self, _kind: Option<crate::lights::MediaPlaceKind>) {}
    /// Handles `media\tlist`: pushes live `media` rows.
    fn media_list(&mut self, out: &mut Vec<String>) {
        for vol in &self.modes().lights.media.items {
            out.push(vol.protocol_row());
        }
    }
    /// Handles `media\tadd\t<fog|smoke|fire>[\t<x>\t<y>\t<z>[\t...]]`.
    fn media_add(&mut self, _args: &[&str], out: &mut Vec<String>) {
        out.push(err(1, "media not supported"));
    }
    /// Handles `media\tmove\t<id>\t<x>\t<y>\t<z>`.
    fn media_move(&mut self, _args: &[&str], out: &mut Vec<String>) {
        out.push(err(1, "media not supported"));
    }
    /// Handles `media\tset\t<id>\t<key>\t<val>`.
    fn media_set(&mut self, _args: &[&str], out: &mut Vec<String>) {
        out.push(err(1, "media not supported"));
    }
    /// Handles `media\tremove\t<id>`.
    fn media_remove(&mut self, _id: &str, out: &mut Vec<String>) {
        out.push(err(1, "media not supported"));
    }
    /// Selects a named clip on the active entity (ghost, aimed, or newest).
    fn set_clip(&mut self, _name: &str) -> Result<String, String> {
        Err("clip selection not supported".to_owned())
    }
    /// Selects a named variant on the active entity (ghost, aimed, or newest; ADR-0068).
    fn set_variant(&mut self, _name: &str) -> Result<String, String> {
        Err("variant selection not supported".to_owned())
    }
    /// Sets the sky clock directly to `minutes` (`0.0..1440.0`) for `set\ttime\tHH:MM`.
    fn set_time_minutes(&mut self, _minutes: f64) -> bool {
        false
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
    /// Ensures default belt slots are populated before answering `belt`.
    fn prepare_belt(&mut self) {}
    /// Assigns `item` (or clears when `None` / `"none"`) into 1-based belt slot `1..=9` without
    /// entering world placement.
    fn belt_assign(&mut self, _slot: u32, _item: Option<&str>) -> Result<String, String> {
        Err("belt assign not supported".to_owned())
    }
    /// Arms 1-based belt slot `Some(1..=9)` or holsters (`None`).
    fn belt_select(&mut self, _slot: Option<u32>) -> Result<String, String> {
        Err("belt select not supported".to_owned())
    }
    /// Eyedropper picks the aimed 3D object onto the belt and arms placement.
    fn belt_pick(&mut self) -> Result<String, String> {
        Err("belt pick not supported".to_owned())
    }
    /// Lists registered flora specimens (`specimen\t<id>\t<category>\t<label>`).
    fn specimen_list(&mut self, out: &mut Vec<String>) {
        crate::specimens::SpecimenStage::write_list(out);
    }
    /// Loads a catalog specimen onto the stage, returning `ok`, `knob` and `stat` lines.
    fn specimen_load(&mut self, _id: &str, out: &mut Vec<String>) {
        out.push(err(1, "specimen not supported"));
    }
    /// Mutates one specimen knob, regrows and restamps the stage.
    fn specimen_set(&mut self, _key: &str, _val: &str, out: &mut Vec<String>) {
        out.push(err(1, "specimen not supported"));
    }
    /// Restores the active specimen's default preset parameters.
    fn specimen_reset(&mut self, out: &mut Vec<String>) {
        out.push(err(1, "specimen not supported"));
    }
    /// Switches studio layout (`single`, `lifecycle`, `gallery`).
    fn specimen_view(&mut self, _mode: &str, out: &mut Vec<String>) {
        out.push(err(1, "specimen not supported"));
    }
}

/// Encodes all 9 belt slots as game-agnostic `slot` protocol rows (Plan 0198 Phase 4).
pub(crate) fn menu_belt(host: &mut dyn MenuHost, out: &mut Vec<String>) {
    host.prepare_belt();
    use crate::entities::belt::{self, Item, SLOTS};
    let m = host.modes();
    let b = &m.walkers.belt;
    for s in 0..SLOTS {
        let slot_num = s + 1;
        let armed = if b.on && b.selected == s {
            "armed"
        } else {
            "holstered"
        };
        match b.slots[s] {
            Some(item) => {
                let id = belt_item_id(m, item);
                let label = belt_item_label(m, item);
                let kind = match item {
                    Item::Entity(_) => "E",
                    Item::Structure(_) => "S",
                    Item::Light(_) => "L",
                    Item::Prop(_) => "P",
                    Item::Media(_) => "M",
                };
                let tile = belt::tile_of(m, item);
                let tile_str = if m.walkers.icons.ready(tile) {
                    tile.to_string()
                } else {
                    "none".to_owned()
                };
                out.push(format!(
                    "slot\t{slot_num}\t{}\t{}\t{kind}\t{tile_str}\t{armed}",
                    field(&id),
                    field(label)
                ));
            }
            None => {
                out.push(format!("slot\t{slot_num}\tnone\t-\t-\tnone\t{armed}"));
            }
        }
    }
}

/// Human-readable display label for a `BeltItem`.
fn belt_item_label(m: &Modes, item: crate::entities::belt::Item) -> &str {
    use crate::entities::belt::{self, Item};
    match item {
        Item::Entity(i) => m
            .walkers
            .library
            .entries
            .get(i)
            .map_or("entity", |e| e.name.as_str()),
        Item::Structure(j) => m
            .structures
            .entries
            .get(j)
            .map_or("structure", |e| e.name.as_str()),
        Item::Light(k) => k.name(),
        Item::Prop(p) => belt::prop_name(p),
        Item::Media(k) => k.name(),
    }
}

/// Stable protocol item identifier for a `BeltItem`.
pub(crate) fn belt_item_id(m: &Modes, item: crate::entities::belt::Item) -> String {
    use crate::entities::belt::{self, Item};
    match item {
        Item::Entity(i) => format!("entity:{}", belt_item_label(m, Item::Entity(i))),
        Item::Structure(j) => format!("structure:{}", belt_item_label(m, Item::Structure(j))),
        Item::Light(crate::lights::LightPlaceKind::Analytic) => "light:analytic".to_owned(),
        Item::Light(crate::lights::LightPlaceKind::VoxelLamp) => "light:voxel".to_owned(),
        Item::Prop(p) => format!("prop:{}", belt::prop_name(p)),
        Item::Media(k) => format!("media:{}", k.protocol_kind()),
    }
}

/// Resolves a protocol belt item token (`entity:<name>`, `structure:<name>`, `light:<kind>`,
/// `prop:<name>`, `media:<kind>`, file path stem, or bare asset name) against `m`.
pub(crate) fn resolve_belt_item(m: &Modes, token: &str) -> Option<crate::entities::belt::Item> {
    use crate::entities::belt::{self, Item};
    use crate::entities::bodies::PROP_COUNT;
    use crate::lights::{LightPlaceKind, MediaPlaceKind};
    let tok = token.trim();
    if let Some(kind) = tok.strip_prefix("media:") {
        return MediaPlaceKind::parse(kind).map(Item::Media);
    }
    if let Some(kind) = MediaPlaceKind::parse(tok) {
        return Some(Item::Media(kind));
    }
    if let Some(name) = tok.strip_prefix("entity:") {
        return m
            .walkers
            .library
            .entries
            .iter()
            .position(|e| e.name.eq_ignore_ascii_case(name))
            .map(Item::Entity);
    }
    if let Some(name) = tok.strip_prefix("structure:") {
        return m
            .structures
            .entries
            .iter()
            .position(|e| e.name.eq_ignore_ascii_case(name))
            .map(Item::Structure);
    }
    if let Some(kind) = tok.strip_prefix("light:") {
        return match kind {
            "analytic" | "analytic point light" => Some(Item::Light(LightPlaceKind::Analytic)),
            "voxel" | "emissive voxel lamp" => Some(Item::Light(LightPlaceKind::VoxelLamp)),
            _ => None,
        };
    }
    if let Some(name) = tok.strip_prefix("prop:") {
        return (0..PROP_COUNT)
            .find(|&p| belt::prop_name(p).eq_ignore_ascii_case(name))
            .map(Item::Prop);
    }
    let stem = std::path::Path::new(tok)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(tok);
    if let Some(i) = m
        .walkers
        .library
        .entries
        .iter()
        .position(|e| e.name.eq_ignore_ascii_case(stem))
    {
        return Some(Item::Entity(i));
    }
    if let Some(j) = m
        .structures
        .entries
        .iter()
        .position(|e| e.name.eq_ignore_ascii_case(stem))
    {
        return Some(Item::Structure(j));
    }
    if let Some(p) = (0..PROP_COUNT).find(|&p| belt::prop_name(p).eq_ignore_ascii_case(stem)) {
        return Some(Item::Prop(p));
    }
    match stem.to_ascii_lowercase().as_str() {
        "analytic" | "analytic point light" => Some(Item::Light(LightPlaceKind::Analytic)),
        "voxel" | "emissive voxel lamp" => Some(Item::Light(LightPlaceKind::VoxelLamp)),
        _ => None,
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

            fn belt(&mut self, out: &mut Vec<String>) {
                $crate::inspect::session::menu_belt(self, out);
            }

            fn belt_assign(&mut self, slot: u32, item: Option<&str>) -> String {
                match $crate::inspect::session::MenuHost::belt_assign(self, slot, item) {
                    Ok(words) => format!(
                        "ok\tbelt\tassign\t{slot}\t{}",
                        $crate::inspect::tree::field(&words)
                    ),
                    Err(why) => $crate::inspect::session::err(4, why),
                }
            }

            fn belt_select(&mut self, slot: Option<u32>) -> String {
                match $crate::inspect::session::MenuHost::belt_select(self, slot) {
                    Ok(words) => {
                        let which = slot.map_or_else(|| "off".to_owned(), |s| s.to_string());
                        format!(
                            "ok\tbelt\tselect\t{which}\t{}",
                            $crate::inspect::tree::field(&words)
                        )
                    }
                    Err(why) => $crate::inspect::session::err(3, why),
                }
            }

            fn belt_pick(&mut self) -> String {
                match $crate::inspect::session::MenuHost::belt_pick(self) {
                    Ok(words) => {
                        format!("ok\tbelt\tpick\t{}", $crate::inspect::tree::field(&words))
                    }
                    Err(why) => $crate::inspect::session::err(1, why),
                }
            }

            fn specimen_list(&mut self, out: &mut Vec<String>) {
                $crate::inspect::session::MenuHost::specimen_list(self, out);
            }

            fn specimen_load(&mut self, id: &str, out: &mut Vec<String>) {
                $crate::inspect::session::MenuHost::specimen_load(self, id, out);
            }

            fn specimen_set(&mut self, key: &str, val: &str, out: &mut Vec<String>) {
                $crate::inspect::session::MenuHost::specimen_set(self, key, val, out);
            }

            fn specimen_reset(&mut self, out: &mut Vec<String>) {
                $crate::inspect::session::MenuHost::specimen_reset(self, out);
            }

            fn specimen_view(&mut self, mode: &str, out: &mut Vec<String>) {
                $crate::inspect::session::MenuHost::specimen_view(self, mode, out);
            }

            fn media_list(&mut self, out: &mut Vec<String>) {
                $crate::inspect::session::MenuHost::media_list(self, out);
            }

            fn media_add(&mut self, args: &[&str], out: &mut Vec<String>) {
                $crate::inspect::session::MenuHost::media_add(self, args, out);
            }

            fn media_move(&mut self, args: &[&str], out: &mut Vec<String>) {
                $crate::inspect::session::MenuHost::media_move(self, args, out);
            }

            fn media_set(&mut self, args: &[&str], out: &mut Vec<String>) {
                $crate::inspect::session::MenuHost::media_set(self, args, out);
            }

            fn media_remove(&mut self, id: &str, out: &mut Vec<String>) {
                $crate::inspect::session::MenuHost::media_remove(self, id, out);
            }
        }
    };
}
pub(super) use impl_menu_host_as_inspect_host;

/// Shared `media\tadd` parser & applicator used by both [`crate::run::Run`] and [`Sink`].
pub(crate) fn apply_media_add(
    list: &mut crate::lights::PlacedMediaList,
    args: &[&str],
    default_pos: impl FnOnce(crate::lights::MediaPlaceKind) -> [f32; 3],
) -> Result<String, String> {
    let kind_tok = args
        .first()
        .copied()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "media add needs a kind (fog, smoke, fire)".to_owned())?;
    let kind = crate::lights::MediaPlaceKind::parse(kind_tok)
        .ok_or_else(|| format!("unknown media kind \"{kind_tok}\"; use fog, smoke, fire"))?;
    let parse_f = |tok: &str, name: &str| {
        tok.trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("invalid {name} \"{tok}\""))
    };
    let pos_m = if args.len() >= 4 {
        [
            parse_f(args[1], "x")?,
            parse_f(args[2], "y")?,
            parse_f(args[3], "z")?,
        ]
    } else if args.len() == 1 {
        default_pos(kind)
    } else {
        return Err("media add position needs x, y, z in metres".to_owned());
    };
    let vol = list.add(kind, pos_m)?;
    let id = vol.id;
    let pairs: &[(&str, usize)] = &[
        ("radius", 4),
        ("height", 5),
        ("density", 6),
        ("peak_temp_k", 7),
        ("buoyancy", 8),
        ("coupled_light", 9),
    ];
    for &(key, idx) in pairs {
        if let Some(val) = args.get(idx).copied().filter(|s| !s.is_empty())
            && let Err(why) = list.set_field(id, key, val)
        {
            let _ = list.remove(id);
            return Err(why);
        }
    }
    let final_vol = list
        .items
        .iter()
        .find(|v| v.id == id)
        .expect("just inserted");
    Ok(format!(
        "ok\tmedia\tadd\t{}\t{}",
        final_vol.id,
        final_vol.kind.protocol_kind()
    ))
}

/// Shared `media\tmove` parser & applicator.
pub(crate) fn apply_media_move(
    list: &mut crate::lights::PlacedMediaList,
    args: &[&str],
) -> Result<String, String> {
    if args.len() < 4 {
        return Err("media move needs id, x, y, z".to_owned());
    }
    let id = parse_media_id(args[0])?;
    let parse_f = |tok: &str, name: &str| {
        tok.trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("invalid {name} \"{tok}\""))
    };
    let pos = [
        parse_f(args[1], "x")?,
        parse_f(args[2], "y")?,
        parse_f(args[3], "z")?,
    ];
    let vol = list.move_id(id, pos)?;
    Ok(format!(
        "ok\tmedia\tmove\t{}\t{:.3}\t{:.3}\t{:.3}",
        vol.id, vol.center_m[0], vol.center_m[1], vol.center_m[2]
    ))
}

/// Shared `media\tset` parser & applicator.
pub(crate) fn apply_media_set(
    list: &mut crate::lights::PlacedMediaList,
    args: &[&str],
) -> Result<String, String> {
    if args.len() < 3 {
        return Err("media set needs id, key, value".to_owned());
    }
    let id = parse_media_id(args[0])?;
    let vol = list.set_field(id, args[1], args[2])?;
    Ok(format!(
        "ok\tmedia\tset\t{}\t{}\t{}",
        vol.id,
        field(args[1]),
        field(args[2])
    ))
}

/// Shared `media\tremove` parser & applicator.
pub(crate) fn apply_media_remove(
    list: &mut crate::lights::PlacedMediaList,
    raw_id: &str,
) -> Result<String, String> {
    let id = parse_media_id(raw_id)?;
    let vol = list.remove(id)?;
    Ok(format!("ok\tmedia\tremove\t{}", vol.id))
}

fn parse_media_id(raw: &str) -> Result<u32, String> {
    let trimmed = raw.trim().strip_prefix("media-").unwrap_or(raw.trim());
    trimmed
        .parse::<u32>()
        .map_err(|_| format!("invalid media id \"{raw}\""))
}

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
    /// Headless specimen staging state for protocol tests (`Plan 0199 Phase 2`).
    pub specimen_stage: crate::specimens::SpecimenStage,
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
            specimen_stage: crate::specimens::SpecimenStage::new(false),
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
        self.modes.lights.media.placing = None;
    }

    fn set_light_place(&mut self, kind: Option<crate::lights::LightPlaceKind>) {
        if let Some(k) = kind {
            self.modes.walkers.belt.end();
            self.modes.light_kind = k;
            self.modes.lights.media.placing = None;
        }
        self.modes.light_place = kind;
    }

    fn set_media_place(&mut self, kind: Option<crate::lights::MediaPlaceKind>) {
        if kind.is_some() {
            self.modes.walkers.belt.end();
            self.modes.light_place = None;
        }
        self.modes.lights.media.placing = kind;
    }

    fn media_add(&mut self, args: &[&str], out: &mut Vec<String>) {
        match apply_media_add(&mut self.modes.lights.media, args, |_| [0.0, 0.0, 0.0]) {
            Ok(line) => out.push(line),
            Err(why) => out.push(err(3, why)),
        }
    }

    fn media_move(&mut self, args: &[&str], out: &mut Vec<String>) {
        match apply_media_move(&mut self.modes.lights.media, args) {
            Ok(line) => out.push(line),
            Err(why) => out.push(err(3, why)),
        }
    }

    fn media_set(&mut self, args: &[&str], out: &mut Vec<String>) {
        match apply_media_set(&mut self.modes.lights.media, args) {
            Ok(line) => out.push(line),
            Err(why) => out.push(err(3, why)),
        }
    }

    fn media_remove(&mut self, id: &str, out: &mut Vec<String>) {
        match apply_media_remove(&mut self.modes.lights.media, id) {
            Ok(line) => out.push(line),
            Err(why) => out.push(err(3, why)),
        }
    }

    fn set_clip(&mut self, name: &str) -> Result<String, String> {
        self.modes.walkers.select_clip(name)
    }

    fn set_variant(&mut self, name: &str) -> Result<String, String> {
        self.modes.walkers.select_variant(name)
    }

    fn set_time_minutes(&mut self, minutes: f64) -> bool {
        self.modes.clock.minutes = minutes;
        true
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

    fn belt_assign(&mut self, slot: u32, item: Option<&str>) -> Result<String, String> {
        let idx = (slot as usize).saturating_sub(1);
        match item {
            None | Some("none") | Some("-") => {
                self.modes.walkers.belt.clear_slot(idx);
                Ok("none".to_owned())
            }
            Some(tok) => {
                let resolved = resolve_belt_item(&self.modes, tok)
                    .ok_or_else(|| format!("unknown belt item \"{tok}\""))?;
                self.modes.walkers.belt.assign(idx, resolved);
                Ok(belt_item_id(&self.modes, resolved))
            }
        }
    }

    fn belt_select(&mut self, slot: Option<u32>) -> Result<String, String> {
        match slot {
            None => {
                self.clear_placement();
                Ok("off".to_owned())
            }
            Some(s) => {
                let idx = (s as usize).saturating_sub(1);
                if self.modes.walkers.belt.slots[idx].is_none() {
                    return Err(format!("belt slot {s} is empty"));
                }
                self.modes.walkers.belt.select(idx, self.now_ms);
                let item = self.modes.walkers.belt.slots[idx].unwrap();
                Ok(belt_item_id(&self.modes, item))
            }
        }
    }

    fn specimen_load(&mut self, id: &str, out: &mut Vec<String>) {
        let pal = flora::FloraPalette::test_palette();
        match self.specimen_stage.load_dry(id, &pal) {
            Ok(()) => {
                out.push(format!(
                    "ok\tspecimen\tload\t{}\t{:016x}",
                    self.specimen_stage.preset_id, self.specimen_stage.last_prefab_id
                ));
                self.specimen_stage.write_knobs_and_stats(out);
            }
            Err(why) => out.push(err(3, why)),
        }
    }

    fn specimen_set(&mut self, key: &str, val: &str, out: &mut Vec<String>) {
        let pal = flora::FloraPalette::test_palette();
        match self.specimen_stage.set_dry(key, val, &pal) {
            Ok(()) => {
                out.push(format!("ok\tspecimen\tset\t{key}\t{val}"));
                self.specimen_stage.write_knobs_and_stats(out);
            }
            Err(why) => out.push(err(3, why)),
        }
    }

    fn specimen_reset(&mut self, out: &mut Vec<String>) {
        let pal = flora::FloraPalette::test_palette();
        match self.specimen_stage.reset_dry(&pal) {
            Ok(()) => {
                out.push(format!(
                    "ok\tspecimen\treset\t{}\t{:016x}",
                    self.specimen_stage.preset_id, self.specimen_stage.last_prefab_id
                ));
                self.specimen_stage.write_knobs_and_stats(out);
            }
            Err(why) => out.push(err(2, why)),
        }
    }

    fn specimen_view(&mut self, mode: &str, out: &mut Vec<String>) {
        let Some(view) = flora::StudioView::from_name(mode) else {
            out.push(err(
                3,
                format!("unknown specimen view \"{mode}\"; use single, lifecycle or gallery"),
            ));
            return;
        };
        let pal = flora::FloraPalette::test_palette();
        match self.specimen_stage.view_dry(view, &pal) {
            Ok(()) => {
                out.push(format!("ok\tspecimen\tlayout\t{}", view.name()));
                self.specimen_stage.write_knobs_and_stats(out);
            }
            Err(why) => out.push(err(3, why)),
        }
    }
}

impl_menu_host_as_inspect_host!(Sink);
