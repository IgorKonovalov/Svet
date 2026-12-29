//! The belt and placement mode: nine slots, each holding a library entry or nothing, one
//! selected; while the mode is on the selected slot's entry stands at the aim as the ghost (a
//! real instance in the set, `super::Walkers::preview`) and a click places it. The belt is
//! always visible along the bottom of the window in interactive free-fly (`!headless && !tester
//! && !embedded && !take`, [`append_belt`]). Where the ghost
//! stands is [`stand`]: the camera ray's first world hit within [`PLACE_REACH`], never nearer
//! than the model's own size allows, dropped to the floor under a wall or a ceiling hit (a
//! surface body's on the face it hits, [`Stand::Surface`]). A slot holds an entity or a
//! structure ([`Item`]); a structure's box stands by [`stand_box`].

use svet_render::hud::{BORDER_LEFT, BORDER_RIGHT, HudBorder, HudBox, HudColor, HudFill, HudTile};

use super::library::WALKER_NAME;
use crate::hud::Modes;
use crate::lights::{LightPlaceKind, MediaPlaceKind};

/// Fixed atlas tile indices reserved for built-in media, light and rigid-body prop items inside
/// `svet_render::hud::MAX_TILES = 64` (ADR-0140, Plan 0181).
pub const TILE_MEDIA_BASE: usize = 56;
pub const TILE_LIGHT_ANALYTIC: usize = 59;
pub const TILE_LIGHT_VOXEL: usize = 60;
pub const TILE_PROP_BASE: usize = 61;

/// Built-in rigid-body prop display names (matches `crate::entities::bodies::PROP_SPECS`).
pub const PROP_NAMES: [&str; crate::entities::bodies::PROP_COUNT] = ["crate", "plank", "boulder"];

/// Display name for rigid-body prop index `p`.
pub fn prop_name(p: usize) -> &'static str {
    PROP_NAMES[p % PROP_NAMES.len()]
}

/// What a belt slot holds: an entity, a `.vox` structure, a wall/surface light kind, a
/// rigid-body physics prop, or a participating-media volume kind (ADR-0140, Plan 0181).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeltItem {
    Entity(usize),
    Structure(usize),
    Light(LightPlaceKind),
    Prop(usize),
    Media(MediaPlaceKind),
}

/// Alias for [`BeltItem`] kept for internal callers.
pub type Item = BeltItem;

/// Visual chrome mode of the nine-slot creative belt (ADR-0140).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeltVisualMode {
    /// Holstered in free-fly / sculpt (`Slate` cards; `LMB` carve, `RMB` fill, `1..9` equips).
    SculptHolstered,
    /// Active world placement (`Amber` active card + non-expiring pill, or `Red` on refusal).
    WorldPlacing,
    /// Asset palette open (`Cyan` drop-target frames + free pointer drag-and-drop).
    PaletteAssign,
}

/// What the overlay lays over a belt's or a chooser's rows (`svet_render::hud::HudPaint`): the
/// semantic fills, pixel borders, spans recoloured and the icons' tiles, kept across frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paint {
    pub fills: Vec<(HudBox, HudFill)>,
    pub borders: Vec<HudBorder>,
    pub spans: Vec<(HudBox, HudColor)>,
    pub tiles: Vec<HudTile>,
}

impl Paint {
    pub fn clear(&mut self) {
        self.fills.clear();
        self.borders.clear();
        self.spans.clear();
        self.tiles.clear();
    }

    /// The overlay's paint over these fills, borders, spans and tiles, with the `backdrops`' boxes.
    pub fn with<'a>(&'a self, backdrops: &'a [HudBox]) -> svet_render::hud::HudPaint<'a> {
        svet_render::hud::HudPaint {
            backdrops,
            fills: &self.fills,
            borders: &self.borders,
            spans: &self.spans,
            tiles: &self.tiles,
        }
    }
}

/// The belt's slots, `1`..`9`.
pub const SLOTS: usize = 9;
/// A slot's cells across, its frame's two columns included.
pub const SLOT_COLS: usize = 8;
/// The belt's rows: the name row, the frame's top, four rows of the slots, the frame's
/// bottom.
pub const BELT_ROWS: usize = 7;
/// The belt's cells across.
pub const BELT_COLS: usize = SLOTS * SLOT_COLS;
/// The ghost's turn step about the up axis, in degrees (owner, 2026-11-18: 22.5, Valheim's).
pub const TURN_STEP_DEG: f32 = 22.5;
/// How far the camera ray looks for the ghost's stand, in voxels: 30 m.
pub const PLACE_REACH: f32 = 300.0;
/// The ghost is never nearer the eye than this, in voxels (3 m), ...
pub const NEAR_MIN: f32 = 30.0;
/// ... nor nearer than this many times its model's longest rest-pose extent.
pub const NEAR_SCALE: f32 = 1.5;
/// How far below a stand point the floor is looked for, in voxels: 10 m.
pub const FLOOR_DROP: f32 = 100.0;

/// The belt: what each slot holds, the selected slot, whether placement mode is on, the
/// ghost's turn in [`TURN_STEP_DEG`] steps (a structure's in quarter turns, four steps each),
/// and when the selection last changed (the run's clock, ms; the name row shows for
/// `hud::BANNER_MS` after it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Belt {
    pub slots: [Option<Item>; SLOTS],
    pub selected: usize,
    pub on: bool,
    pub turn: u8,
    pub changed_at: Option<f64>,
    filled: bool,
}

impl Belt {
    /// Fills the slots once from `entities` (the entities library's order,
    /// [`super::library::Library::order`])
    /// and then `structures` (the structures library's), the first nine; later calls change
    /// nothing, so a slot keeps its item for the run.
    pub fn fill(&mut self, entities: &[usize], structures: &[usize]) {
        self.fill_unified(entities, structures, &[], 0);
    }

    /// Fills the slots once with entities, then structures, then lights, then built-in props
    /// up to [`SLOTS`]; later calls change nothing, so custom belt assignments persist.
    pub fn fill_unified(
        &mut self,
        entities: &[usize],
        structures: &[usize],
        lights: &[LightPlaceKind],
        props: usize,
    ) {
        if self.filled {
            return;
        }
        self.filled = true;
        let items = entities
            .iter()
            .map(|&i| Item::Entity(i))
            .chain(structures.iter().map(|&j| Item::Structure(j)))
            .chain(lights.iter().map(|&k| Item::Light(k)))
            .chain((0..props).map(Item::Prop));
        for (s, i) in self.slots.iter_mut().zip(items) {
            *s = Some(i);
        }
    }

    /// Whether [`Belt::fill`] has run.
    pub fn filled(&self) -> bool {
        self.filled
    }

    /// The selected slot's item, when it holds one.
    pub fn item(&self) -> Option<Item> {
        self.slots[self.selected]
    }

    /// The selected slot's entity, when it holds one.
    pub fn entry(&self) -> Option<usize> {
        match self.item()? {
            Item::Entity(i) => Some(i),
            Item::Structure(_) | Item::Light(_) | Item::Prop(_) | Item::Media(_) => None,
        }
    }

    /// The selected slot's structure, when it holds one.
    pub fn structure(&self) -> Option<usize> {
        match self.item()? {
            Item::Structure(j) => Some(j),
            Item::Entity(_) | Item::Light(_) | Item::Prop(_) | Item::Media(_) => None,
        }
    }

    /// The selected slot's light kind, when it holds one.
    pub fn light(&self) -> Option<LightPlaceKind> {
        match self.item()? {
            Item::Light(k) => Some(k),
            Item::Entity(_) | Item::Structure(_) | Item::Prop(_) | Item::Media(_) => None,
        }
    }

    /// The selected slot's rigid-body prop index, when it holds one.
    pub fn prop(&self) -> Option<usize> {
        match self.item()? {
            Item::Prop(p) => Some(p),
            Item::Entity(_) | Item::Structure(_) | Item::Light(_) | Item::Media(_) => None,
        }
    }

    /// The selected slot's participating-media kind, when it holds one (Plan 0181).
    pub fn media(&self) -> Option<MediaPlaceKind> {
        match self.item()? {
            Item::Media(k) => Some(k),
            Item::Entity(_) | Item::Structure(_) | Item::Light(_) | Item::Prop(_) => None,
        }
    }

    /// The slot holding `item`, when one does.
    pub fn slot_of(&self, item: Item) -> Option<usize> {
        self.slots.iter().position(|&s| s == Some(item))
    }

    /// Moves the selection (the frame) to slot `s` (0-based) at `now`, the mode as it was.
    pub fn point(&mut self, s: usize, now: f64) {
        self.selected = s % SLOTS;
        self.changed_at = Some(now);
    }

    /// Selects slot `s` (0-based) at `now`, the mode on.
    pub fn select(&mut self, s: usize, now: f64) {
        self.point(s, now);
        self.on = true;
    }

    /// Equips and arms slot `s` (0-based), or holsters back to sculpt mode if slot `s` was
    /// already armed. Returns `true` when placement mode is armed after the call.
    pub fn select_or_holster(&mut self, s: usize, now: f64) -> bool {
        let s = s % SLOTS;
        if self.on && self.selected == s {
            self.end();
            false
        } else {
            self.select(s, now);
            true
        }
    }

    /// Clears slot `s` (0-based) to empty.
    pub fn clear_slot(&mut self, s: usize) {
        self.slots[s % SLOTS] = None;
    }

    /// The selection moved `d` slots (positive the next), wrapping at nine, the mode on.
    pub fn step(&mut self, d: i32, now: f64) {
        let s = (self.selected as i32 + d).rem_euclid(SLOTS as i32) as usize;
        self.select(s, now);
    }

    /// Puts `i` in slot `s`; nothing leaves the belt but by a full one. Slot `s` empty or
    /// holding `i`: `i` moves there from any other slot. Slot `s` holding another item: when
    /// `i` is in slot `t` the two swap (the same call undoes it); when `i` is in no slot the
    /// holder moves to the first empty slot after `s` (wrapping), or with none it leaves.
    /// Gives the holder moved and where to (`None` when it left the belt).
    pub fn assign(&mut self, s: usize, i: Item) -> Option<(Item, Option<usize>)> {
        let s = s % SLOTS;
        let from = self.slot_of(i);
        let old = self.slots[s].filter(|&o| o != i);
        if let Some(t) = from {
            self.slots[t] = None;
        }
        self.slots[s] = Some(i);
        let old = old?;
        let to = from.or_else(|| {
            (1..SLOTS)
                .map(|d| (s + d) % SLOTS)
                .find(|&t| self.slots[t].is_none())
        });
        if let Some(t) = to {
            self.slots[t] = Some(old);
        }
        Some((old, to))
    }

    /// The ghost turned one more step: a structure's a quarter turn (four steps, a stamp's
    /// turns being the cube's).
    pub fn turn_step(&mut self) {
        let steps = if self.structure().is_some() { 4 } else { 1 };
        self.turn = (self.turn + steps) % (360.0 / TURN_STEP_DEG) as u8;
    }

    /// The turn in whole quarter turns, as a structure takes it.
    pub fn quarters(&self) -> u8 {
        self.turn / 4
    }

    /// The turn in radians.
    pub fn turn_rad(&self) -> f32 {
        (f32::from(self.turn) * TURN_STEP_DEG).to_radians()
    }

    /// The mode ends: the turn goes back to none.
    pub fn end(&mut self) {
        self.on = false;
        self.turn = 0;
    }
}

/// Which rule [`stand`] stands a model by: a ground body's (and a body-less entry's) on the
/// floor, or a surface body's on whatever face the aim hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    Floor,
    Surface,
}

/// Where a model `extent` voxels across (x, y, z, standing in its rest pose) stands for an
/// eye at `eye` looking along the unit `fwd`, and the up it stands on, with `cast(origin,
/// dir, max)` the world's first hit along a unit ray within `max` voxels (its distance and the
/// entered face's outward normal; distance 0 when the origin is inside a solid voxel):
///
/// - `near = max(NEAR_MIN, NEAR_SCALE x the longest extent)`;
/// - [`Stand::Surface`]: a hit at `near` or beyond on any face: the point is the hit and the
///   up the face's normal;
/// - a hit at `near` or beyond on an upward face: the feet at the hit;
/// - a hit at `near` or beyond on a wall or a ceiling: the hit moved back along the view by
///   half the model's footprint (its longer horizontal extent), dropped to the floor;
/// - a hit nearer than `near`, or none within [`PLACE_REACH`]: the view's point at `near`,
///   dropped to the floor.
///
/// Dropped means the first floor within [`FLOOR_DROP`] below the point; when the point is
/// inside a solid voxel the drop starts at the eye's height above it instead. No floor found,
/// the point stands where it is. Every point but a surface hit's has the up `+z`.
pub fn stand(
    eye: [f32; 3],
    fwd: [f32; 3],
    extent: [f32; 3],
    kind: Stand,
    cast: impl Fn([f32; 3], [f32; 3], f32) -> Option<(f32, [f32; 3])>,
) -> ([f32; 3], [f32; 3]) {
    const UP: [f32; 3] = [0.0, 0.0, 1.0];
    let longest = extent[0].max(extent[1]).max(extent[2]);
    let near = NEAR_MIN.max(NEAR_SCALE * longest);
    let along = |t: f32| std::array::from_fn(|k| eye[k] + fwd[k] * t);
    let point = match cast(eye, fwd, PLACE_REACH) {
        Some((t, n)) if t >= near => {
            if kind == Stand::Surface && n != [0.0; 3] {
                return (along(t), n);
            }
            if n[2] > 0.5 {
                return (along(t), UP);
            }
            along(t - 0.5 * extent[0].max(extent[1]))
        }
        _ => along(near),
    };
    (drop_to_floor(eye, point, &cast), UP)
}

/// `point` dropped to the first floor within [`FLOOR_DROP`] below it; when it is inside a
/// solid voxel the drop starts at the eye's height above it instead. No floor found, the point
/// stands where it is.
fn drop_to_floor(
    eye: [f32; 3],
    point: [f32; 3],
    cast: &impl Fn([f32; 3], [f32; 3], f32) -> Option<(f32, [f32; 3])>,
) -> [f32; 3] {
    let down = [0.0, 0.0, -1.0];
    match cast(point, down, FLOOR_DROP) {
        Some((t, _)) if t > 0.0 => [point[0], point[1], point[2] - t],
        Some(_) if eye[2] > point[2] => {
            let from = [point[0], point[1], eye[2]];
            match cast(from, down, eye[2] - point[2] + FLOOR_DROP) {
                Some((t, _)) if t > 0.0 => [from[0], from[1], from[2] - t],
                _ => point,
            }
        }
        _ => point,
    }
}

/// How a structure's box finds its base ([`stand_box`]): on the terrain under its footprint,
/// or where the aim points, in the air too (the `structures` group's `snap`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Snap {
    #[default]
    Ground,
    Free,
}

impl Snap {
    pub fn name(self) -> &'static str {
        match self {
            Self::Ground => "ground",
            Self::Free => "free",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Ground => Self::Free,
            Self::Free => Self::Ground,
        }
    }
}

/// The most columns [`stand_box`]'s ground snap casts along an axis of the footprint.
pub const SNAP_COLUMNS: usize = 8;
/// How far over the stand point the ground snap's columns start, in voxels: inside the air
/// voxel over a floor hit.
pub const SNAP_START: f32 = 0.5;

/// Where a box `size` voxels across (x, y, z) stands for an eye at `eye` looking along the
/// unit `fwd` by the rule `snap`, as its minimum corner (`cast` as [`stand`]'s).
///
/// `p`, by [`Snap::Ground`]: the camera ray's first world hit within [`PLACE_REACH`] (on an
/// upward face, as it is; on a wall or a ceiling, half a voxel back along the view and
/// dropped to the floor), else the view's point at [`NEAR_MIN`] dropped to the floor. By
/// [`Snap::Free`]: the first hit on any face as it is, else the view's point at
/// [`PLACE_REACH`].
///
/// `h` is `fwd` level and of unit length (`+x` when `fwd` is vertical); the box's support
/// along `h` is `s = (|h.x| size.x + |h.y| size.y) / 2` and its footprint is centred on
/// `p + h s`. So its near side or corner is at `p` and it grows away from the eye, which is
/// never inside it.
///
/// The base: free, `p.z`. Ground, the lowest column's top over a lattice of
/// `n = min(SNAP_COLUMNS, ceil(size / 8) + 1)` columns an axis spanning the footprint corner
/// to corner, each cast straight down from `p.z + SNAP_START` to `p.z - FLOOR_DROP`: a hit
/// is its height, a cast that starts inside solid counts as its start, a miss as
/// `p.z - FLOOR_DROP`. The casts start just over `p`, not high above it, so a roof over the
/// footprint (a cave's) is never read as the ground; since the lowest column wins, a column
/// that starts in the terrain uphill changes nothing.
pub fn stand_box(
    eye: [f32; 3],
    fwd: [f32; 3],
    size: [f32; 3],
    snap: Snap,
    cast: impl Fn([f32; 3], [f32; 3], f32) -> Option<(f32, [f32; 3])>,
) -> [f32; 3] {
    let along = |t: f32| std::array::from_fn(|k| eye[k] + fwd[k] * t);
    let p = match (snap, cast(eye, fwd, PLACE_REACH)) {
        (Snap::Free, Some((t, _))) if t > 0.0 => along(t),
        (Snap::Free, _) => along(PLACE_REACH),
        (Snap::Ground, Some((t, n))) if t > 0.0 && n[2] > 0.5 => along(t),
        (Snap::Ground, Some((t, _))) if t > 0.0 => {
            drop_to_floor(eye, along((t - 0.5).max(0.0)), &cast)
        }
        (Snap::Ground, _) => drop_to_floor(eye, along(NEAR_MIN), &cast),
    };
    let len = fwd[0].hypot(fwd[1]);
    let h = if len < 1e-6 {
        [1.0, 0.0]
    } else {
        [fwd[0] / len, fwd[1] / len]
    };
    let s = (h[0].abs() * size[0] + h[1].abs() * size[1]) / 2.0;
    let c = [p[0] + h[0] * s, p[1] + h[1] * s];
    let lo = [c[0] - size[0] / 2.0, c[1] - size[1] / 2.0];
    let base = match snap {
        Snap::Free => p[2],
        Snap::Ground => lowest_column(lo, [size[0], size[1]], p[2], &cast),
    };
    [lo[0], lo[1], base]
}

/// [`stand_box`]'s ground base: the lowest column top over the footprint from `lo`, `size`
/// across, for a stand point at height `z`.
fn lowest_column(
    lo: [f32; 2],
    size: [f32; 2],
    z: f32,
    cast: &impl Fn([f32; 3], [f32; 3], f32) -> Option<(f32, [f32; 3])>,
) -> f32 {
    let n = size.map(|v| SNAP_COLUMNS.min((v / 8.0).ceil() as usize + 1).max(2));
    let top = z + SNAP_START;
    let mut base = f32::INFINITY;
    for i in 0..n[0] {
        let x = lo[0] + size[0] * i as f32 / (n[0] - 1) as f32;
        for j in 0..n[1] {
            let y = lo[1] + size[1] * j as f32 / (n[1] - 1) as f32;
            let column = match cast([x, y, top], [0.0, 0.0, -1.0], SNAP_START + FLOOR_DROP) {
                Some((t, _)) => top - t,
                None => z - FLOOR_DROP,
            };
            base = base.min(column);
        }
    }
    base
}

/// The entities in the belt's order: [`super::library::Library::order`] with the walker's
/// entry ([`WALKER_NAME`]) moved to the front, after `--model`'s when there is one.
pub fn entity_order(lib: &super::library::Library) -> Vec<usize> {
    let mut order = lib.order();
    let flagged = order
        .iter()
        .take_while(|&&i| lib.entries[i].flagged)
        .count();
    if let Some(at) = order
        .iter()
        .position(|&i| lib.entries[i].name == WALKER_NAME)
        .filter(|&at| at >= flagged)
    {
        let w = order.remove(at);
        order.insert(flagged, w);
    }
    order
}

/// Describes the active placement item's label and optional refusal reason (when placement is
/// impossible: empty slot, entity/structure error, scale refusal, castle building, or entity cap).
fn active_pill_info(m: &Modes) -> (String, Option<String>) {
    let belt = &m.walkers.belt;
    if let Some(kind) = m.light_place {
        return (kind.name().to_owned(), None);
    }
    if let Some(kind) = m.lights.media.placing {
        return (kind.name().to_owned(), None);
    }
    match belt.item() {
        None => (
            format!("slot {} empty", belt.selected + 1),
            Some(format!("slot {} empty (B Palette)", belt.selected + 1)),
        ),
        Some(Item::Light(kind)) => (kind.name().to_owned(), None),
        Some(Item::Prop(p)) => (prop_name(p).to_owned(), None),
        Some(Item::Media(kind)) => (kind.name().to_owned(), None),
        Some(Item::Structure(j)) => {
            if let Some(why) = crate::structures::words::refusal(m, j) {
                return (why.clone(), Some(why));
            }
            let mut label = String::new();
            let (gray, _) = crate::structures::words::write_name(m, j, &mut label);
            if gray {
                (label.clone(), Some(label))
            } else if m.walkers.placed.len() >= svet_render::entities::MAX_ENTITIES {
                (label, Some(super::picker::full_words()))
            } else {
                (label, None)
            }
        }
        Some(Item::Entity(i)) => match m.walkers.library.entries.get(i) {
            None => (WALKER_NAME.to_owned(), None),
            Some(e) => match e.error() {
                Some(err) => {
                    let why = format!("{}: {err}", e.name);
                    (e.name.clone(), Some(why))
                }
                None if m.walkers.placed.len() >= svet_render::entities::MAX_ENTITIES => {
                    (e.name.clone(), Some(super::picker::full_words()))
                }
                None => (e.name.clone(), None),
            },
        },
    }
}

/// Short label shown inside a slot card when its icon has not yet arrived (at most 6 chars).
fn slot_words(m: &Modes, i: Item) -> &str {
    let name = match i {
        Item::Entity(i) => m
            .walkers
            .library
            .entries
            .get(i)
            .map_or("", |e| e.name.as_str()),
        Item::Structure(j) => m.structures.entries.get(j).map_or("", |e| e.name.as_str()),
        Item::Light(LightPlaceKind::Analytic) => "light",
        Item::Light(LightPlaceKind::VoxelLamp) => "lamp",
        Item::Prop(p) => prop_name(p),
        Item::Media(MediaPlaceKind::FogBox) => "fog",
        Item::Media(MediaPlaceKind::SmokePlume) => "smoke",
        Item::Media(MediaPlaceKind::FirePlume) => "fire",
    };
    match name.char_indices().nth(SLOT_COLS - 2) {
        Some((end, _)) => &name[..end],
        None => name,
    }
}

/// Single-character kind badge drawn in the top-right corner of an occupied belt card.
fn slot_badge(i: Item) -> char {
    match i {
        Item::Entity(_) => 'E',
        Item::Structure(_) => 'S',
        Item::Light(_) => 'L',
        Item::Prop(_) => 'P',
        Item::Media(_) => 'M',
    }
}

/// The overlay tile an item's icon takes: entities at `0..E`, structures at `E..E+S`, and
/// built-in media/lights/props at fixed high atlas indices (`56..64` inside `MAX_TILES = 64`).
pub fn tile_of(m: &Modes, i: Item) -> usize {
    match i {
        Item::Entity(i) => i,
        Item::Structure(j) => m.walkers.library.entries.len().max(1) + j,
        Item::Media(MediaPlaceKind::FogBox) => TILE_MEDIA_BASE,
        Item::Media(MediaPlaceKind::SmokePlume) => TILE_MEDIA_BASE + 1,
        Item::Media(MediaPlaceKind::FirePlume) => TILE_MEDIA_BASE + 2,
        Item::Light(LightPlaceKind::Analytic) => TILE_LIGHT_ANALYTIC,
        Item::Light(LightPlaceKind::VoxelLamp) => TILE_LIGHT_VOXEL,
        Item::Prop(p) => TILE_PROP_BASE + (p % crate::entities::bodies::PROP_COUNT),
    }
}

/// Cell box of belt slot `slot` (`0..SLOTS`) for a grid of `(cols, rows)` cells.
pub fn slot_box(grid: (usize, usize), slot: usize) -> HudBox {
    let (cols, rows) = grid;
    let x0 = cols.saturating_sub(BELT_COLS) / 2;
    let card_top = rows.saturating_sub(BELT_ROWS) + 2;
    HudBox {
        col: (x0 + (slot % SLOTS) * SLOT_COLS) as u32,
        row: card_top as u32,
        cols: SLOT_COLS as u32,
        rows: 5,
    }
}

/// Appends the nine-slot pixel-card belt for `m` in its current visual mode (`WorldPlacing`
/// when armed, `SculptHolstered` otherwise).
pub fn append_belt(
    text: &mut String,
    colors: &mut Vec<HudColor>,
    grid: (usize, usize),
    m: &Modes,
    now_ms: f64,
    banner_ms: f64,
    paint: &mut Paint,
) -> HudBox {
    let mode = if m.walkers.belt.on || m.light_place.is_some() || m.lights.media.placing.is_some() {
        BeltVisualMode::WorldPlacing
    } else {
        BeltVisualMode::SculptHolstered
    };
    append_belt_mode(text, colors, grid, m, mode, None, now_ms, banner_ms, paint)
}

/// Semantic action pill text, foreground/border colour, card fill and refusal flag for `mode`.
fn belt_pill_style(m: &Modes, mode: BeltVisualMode) -> (String, HudColor, HudFill, bool) {
    let belt = &m.walkers.belt;
    match mode {
        BeltVisualMode::SculptHolstered => (
            "  SCULPT | LMB Carve  RMB Fill  1-9 Belt  B Palette  H Hide  Tab Menu  ".to_owned(),
            HudColor::Slate,
            HudFill::Slate,
            false,
        ),
        BeltVisualMode::PaletteAssign => (
            "  FILLING BELT | Drag card or click slot 1-9 | Hover + 1-9  ".to_owned(),
            HudColor::Cyan,
            HudFill::Cyan,
            false,
        ),
        BeltVisualMode::WorldPlacing => {
            let (label, refusal) = active_pill_info(m);
            match refusal {
                Some(why) => (
                    format!("  CANNOT PLACE: {why}  "),
                    HudColor::Red,
                    HudFill::Red,
                    true,
                ),
                None => {
                    let free_tag = if belt.structure().is_some() && m.snap == Snap::Free {
                        " [FREE]"
                    } else {
                        ""
                    };
                    let hint = match belt.item() {
                        Some(Item::Light(_) | Item::Prop(_) | Item::Media(_))
                            if m.light_place.is_none() && m.lights.media.placing.is_none() =>
                        {
                            "LMB/E Place  RMB/Esc Holster"
                        }
                        _ if m.light_place.is_some() || m.lights.media.placing.is_some() => {
                            "LMB/E Place  RMB/Esc Holster"
                        }
                        _ => "LMB/E Place  RMB/Esc Holster  R Turn",
                    };
                    (
                        format!("  PLACING: {label}{free_tag} | {hint}  "),
                        HudColor::Amber,
                        HudFill::Amber,
                        false,
                    )
                }
            }
        }
    }
}

/// Paints the 9 slot cards' semantic fills, 4-bit pixel borders and ready 4x4 icon tiles.
fn paint_belt_cards(
    m: &Modes,
    mode: BeltVisualMode,
    hover_slot: Option<usize>,
    refused: bool,
    x0: usize,
    card_top: usize,
    paint: &mut Paint,
) {
    let (walkers, belt) = (&m.walkers, &m.walkers.belt);
    for s in 0..SLOTS {
        let card = HudBox {
            col: (x0 + s * SLOT_COLS) as u32,
            row: card_top as u32,
            cols: SLOT_COLS as u32,
            rows: 5,
        };
        let (fill, border_color) = match mode {
            BeltVisualMode::SculptHolstered => (HudFill::Card, HudColor::Slate),
            BeltVisualMode::WorldPlacing => {
                if s == belt.selected && m.light_place.is_none() {
                    if refused {
                        (HudFill::Red, HudColor::Red)
                    } else {
                        (HudFill::Amber, HudColor::Amber)
                    }
                } else {
                    (HudFill::Card, HudColor::Slate)
                }
            }
            BeltVisualMode::PaletteAssign => {
                let highlighted =
                    hover_slot == Some(s) || (hover_slot.is_none() && s == belt.selected);
                if highlighted {
                    (HudFill::Cyan, HudColor::Cyan)
                } else {
                    (HudFill::Card, HudColor::Cyan)
                }
            }
        };
        paint.fills.push((card, fill));
        paint.borders.push(HudBorder::frame(card, border_color));
        if let Some(i) = belt.slots[s]
            .map(|item| tile_of(m, item))
            .filter(|&t| walkers.icons.ready(t))
        {
            paint.tiles.push(HudTile {
                col: (x0 + s * SLOT_COLS + 2) as u32,
                row: (card_top + 1) as u32,
                index: i as u32,
            });
        }
    }
}

/// Appends the nine-slot pixel-card belt in `mode` (`SculptHolstered`, `WorldPlacing`, or
/// `PaletteAssign`) with optional hovered slot `hover_slot` (0-based) for drag/click targets:
/// row 0 is the persistent semantic action pill (`Slate` / `Amber` / `Red` / `Cyan`), row 1 is
/// a 1-row visual gap, and rows 2..7 are nine pixel-bordered cards (`8 x 5` cells each) with
/// top-left slot digit `1..9`, top-right kind badge (`E`/`S`/`L`/`P`), and a centred `4 x 4`
/// 3D voxel icon (or fallback name until ready). Uses zero ASCII `+`/`-`/`|` borders.
#[allow(
    clippy::too_many_arguments,
    reason = "shared HUD belt painter for free-fly, placement and palette assign modes"
)]
pub fn append_belt_mode(
    text: &mut String,
    colors: &mut Vec<HudColor>,
    grid: (usize, usize),
    m: &Modes,
    mode: BeltVisualMode,
    hover_slot: Option<usize>,
    _now_ms: f64,
    _banner_ms: f64,
    paint: &mut Paint,
) -> HudBox {
    let (walkers, belt) = (&m.walkers, &m.walkers.belt);
    let (cols, rows) = grid;
    let first = rows.saturating_sub(BELT_ROWS);
    if first == 0 {
        text.clear();
    } else if let Some((at, _)) = text.match_indices('\n').nth(first - 1) {
        text.truncate(at);
    }
    let n = if text.is_empty() {
        0
    } else {
        text.split('\n').count()
    };
    colors.resize(n, HudColor::White);
    let push_row = |text: &mut String, colors: &mut Vec<HudColor>, row: &str, c| {
        if !colors.is_empty() {
            text.push('\n');
        }
        text.push_str(row.trim_end());
        colors.push(c);
    };
    while colors.len() < first {
        push_row(text, colors, "", HudColor::White);
    }
    let x0 = cols.saturating_sub(BELT_COLS) / 2;
    let card_top = first + 2;

    let (pill_words, pill_color, pill_fill, refused) = belt_pill_style(m, mode);
    let pill_cut = cut_to(&pill_words, cols);
    let pill_chars = pill_cut.chars().count();
    let pill_col = cols.saturating_sub(pill_chars) / 2;
    let mut row = String::with_capacity(cols);
    row.extend(std::iter::repeat_n(' ', pill_col));
    row.push_str(&pill_cut);
    push_row(text, colors, &cut_to(&row, cols), pill_color);
    if !pill_cut.is_empty() && first < rows {
        let pill_box = HudBox {
            col: pill_col as u32,
            row: first as u32,
            cols: pill_chars.min(cols.saturating_sub(pill_col)) as u32,
            rows: 1,
        };
        paint.fills.push((pill_box, pill_fill));
        paint.borders.push(HudBorder {
            box_: pill_box,
            color: pill_color,
            edges: BORDER_LEFT | BORDER_RIGHT,
        });
    }

    push_row(text, colors, "", HudColor::White);

    let icon_ready = |s: usize| {
        belt.slots[s]
            .map(|i| tile_of(m, i))
            .is_some_and(|t| walkers.icons.ready(t))
    };
    let mut free_col = None;
    for r in 0..5 {
        row.clear();
        row.extend(std::iter::repeat_n(' ', x0));
        let mut cell_col = x0;
        for s in 0..SLOTS {
            let start = cell_col;
            match r {
                1 => {
                    row.push(' ');
                    row.push(char::from(b'1' + s as u8));
                    cell_col += 2;
                    if let Some(item) = belt.slots[s] {
                        row.push_str("    ");
                        row.push(slot_badge(item));
                        cell_col += 5;
                    }
                }
                2 if !icon_ready(s) => {
                    row.push(' ');
                    cell_col += 1;
                    if let Some(i) = belt.slots[s] {
                        let w = slot_words(m, i);
                        row.push_str(w);
                        cell_col += w.chars().count();
                    }
                }
                _ => {}
            }
            while cell_col < start + SLOT_COLS {
                row.push(' ');
                cell_col += 1;
            }
        }
        if r == 0 && mode == BeltVisualMode::WorldPlacing && m.snap == Snap::Free {
            row.push(' ');
            free_col = Some(cell_col + 1);
            row.push_str(Snap::Free.name());
        }
        push_row(text, colors, &cut_to(&row, cols), HudColor::White);
    }

    paint_belt_cards(m, mode, hover_slot, refused, x0, card_top, paint);
    if let Some(col) = free_col.filter(|&c| c < cols) {
        let n = Snap::Free.name().len().min(cols - col);
        paint.spans.push((
            HudBox {
                col: col as u32,
                row: card_top as u32,
                cols: n as u32,
                rows: 1,
            },
            HudColor::Amber,
        ));
    }

    HudBox {
        col: x0 as u32,
        row: card_top as u32,
        cols: BELT_COLS.min(cols.saturating_sub(x0)) as u32,
        rows: rows.saturating_sub(card_top).min(5) as u32,
    }
}

/// `row` cut to at most `cols` characters on a UTF-8 char boundary.
fn cut_to(row: &str, cols: usize) -> String {
    match row.char_indices().nth(cols) {
        Some((idx, _)) => row[..idx].to_owned(),
        None => row.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_belt_steps_wraps_and_assigns() {
        let mut b = Belt::default();
        let e = Item::Entity;
        b.fill(&[1, 0], &[0]);
        b.fill(&[5], &[]);
        assert_eq!(
            b.slots[..4],
            [Some(e(1)), Some(e(0)), Some(Item::Structure(0)), None]
        );
        b.step(-1, 0.0);
        assert_eq!((b.selected, b.on), (8, true));
        b.step(1, 0.0);
        assert_eq!(b.selected, 0);
        b.assign(4, e(1));
        let s = Some(Item::Structure(0));
        assert_eq!(b.slots[..5], [None, Some(e(0)), s, None, Some(e(1))]);
        assert_eq!(b.slot_of(e(1)), Some(4));
        for _ in 0..17 {
            b.turn_step();
        }
        assert_eq!(b.turn, 1);
        b.end();
        assert_eq!((b.on, b.turn), (false, 0));
    }

    /// The stand rules against a floor at z = 0 and a wall at x = 100, the eye at z = 17.
    #[test]
    fn the_stand_rule_over_a_floor_and_a_wall() {
        let cast = |o: [f32; 3], d: [f32; 3], max: f32| -> Option<(f32, [f32; 3])> {
            if o[2] < 0.0 || o[0] > 100.0 {
                return Some((0.0, [0.0; 3]));
            }
            let mut best: Option<(f32, [f32; 3])> = None;
            if d[2] < 0.0 {
                let t = o[2] / -d[2];
                best = Some((t, [0.0, 0.0, 1.0]));
            }
            if d[0] > 0.0 {
                let t = (100.0 - o[0]) / d[0];
                if best.is_none_or(|(b, _)| t < b) {
                    best = Some((t, [-1.0, 0.0, 0.0]));
                }
            }
            best.filter(|(t, _)| *t <= max)
        };
        let eye = [0.0, 0.0, 17.0];
        let a = 40f32.to_radians();
        let fwd = [a.cos(), 0.0, -a.sin()];
        let walker = [6.0, 3.0, 15.0];
        let (feet, up) = stand(eye, fwd, walker, Stand::Floor, cast);
        assert_eq!(up, [0.0, 0.0, 1.0]);
        assert!((feet[0] - 30.0 * a.cos()).abs() < 1e-3, "{feet:?}");
        assert!(feet[2].abs() < 1e-3, "{feet:?}");
        let level = [1.0, 0.0, 0.0];
        let (feet, up) = stand(eye, level, walker, Stand::Floor, cast);
        assert!(
            (feet[0] - 97.0).abs() < 1e-3 && feet[2].abs() < 1e-3,
            "{feet:?}"
        );
        assert_eq!(up, [0.0, 0.0, 1.0]);
        let z = [0.0, 0.0, 1.0];
        assert_eq!(stand(eye, z, walker, Stand::Floor, cast), ([0.0; 3], z));
        // A surface body stands on the wall's face itself, its up the face's normal; on the
        // floor's face as the floor rule does; with no hit it falls back to the floor rule.
        assert_eq!(
            stand(eye, level, walker, Stand::Surface, cast),
            ([100.0, 0.0, 17.0], [-1.0, 0.0, 0.0])
        );
        let (feet, up) = stand(eye, fwd, walker, Stand::Surface, cast);
        assert!(
            (feet[0] - 30.0 * a.cos()).abs() < 1e-3 && up == z,
            "{feet:?}"
        );
        assert_eq!(stand(eye, z, walker, Stand::Surface, cast), ([0.0; 3], z));
    }

    /// A cast over a step terrain, the ground's top at z = 100 for x < `step` and at `far`
    /// from it on (any y), counting the downward casts in `downs`: a downward ray's hit is
    /// its column's top (distance 0 inside solid); any other ray hits the near top's plane
    /// before `step`.
    fn step_cast(step: f32, far: f32, downs: &std::cell::Cell<usize>) -> Cast<'_> {
        Box::new(move |o, d, max| {
            let top = |x: f32| if x < step { 100.0 } else { far };
            if d == [0.0, 0.0, -1.0] {
                downs.set(downs.get() + 1);
                let t = (o[2] - top(o[0])).max(0.0);
                return (t <= max).then_some((t, [0.0, 0.0, 1.0]));
            }
            if d[2] >= 0.0 {
                return None;
            }
            let t = (o[2] - 100.0) / -d[2];
            (t <= max && o[0] + d[0] * t < step).then_some((t, [0.0, 0.0, 1.0]))
        })
    }

    /// A boxed world cast, as [`stand_box`] takes one.
    type Cast<'a> = Box<dyn Fn([f32; 3], [f32; 3], f32) -> Option<(f32, [f32; 3])> + 'a>;

    fn unit(v: [f32; 3]) -> [f32; 3] {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        v.map(|c| c / l)
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3)
    }

    /// Done-when 1 of Plan 0083 Phase 7d: the eye at (0, 0, 110) looking at (50, 0, 100) on a
    /// step terrain (z 100 below x 300, z 70 from it on): the castle's box (600 x 600 x 500)
    /// takes its base from the lowest of its 8 x 8 columns; the step past the footprint
    /// leaves it at the hit; a valley past `FLOOR_DROP` caps it; the chapel's box (48 x 32)
    /// casts 7 x 5 columns; a wall inside the footprint (up to z 250) counts as the casts'
    /// start, so the lowest column, at 100, wins.
    #[test]
    fn a_snapped_box_sinks_to_its_lowest_column() {
        let eye = [0.0, 0.0, 110.0];
        let fwd = unit([50.0, 0.0, -10.0]);
        let castle = [600.0, 600.0, 500.0];
        let chapel = [48.0, 32.0, 40.0];
        let downs = std::cell::Cell::new(0);
        let corner = |step: f32, far: f32, size: [f32; 3]| {
            downs.set(0);
            let c = stand_box(eye, fwd, size, Snap::Ground, step_cast(step, far, &downs));
            (c, downs.get())
        };
        let (c, n) = corner(300.0, 70.0, castle);
        assert!(near(c, [50.0, -300.0, 70.0]), "{c:?}");
        assert_eq!(n, 64);
        let (c, _) = corner(700.0, 70.0, castle);
        assert!(near(c, [50.0, -300.0, 100.0]), "{c:?}");
        let (c, _) = corner(300.0, -200.0, castle);
        assert!(near(c, [50.0, -300.0, 0.0]), "{c:?}");
        let (c, n) = corner(80.0, 70.0, chapel);
        assert!(near(c, [50.0, -16.0, 70.0]), "{c:?}");
        assert_eq!(n, 35);
        let (c, _) = corner(80.0, 250.0, chapel);
        assert!(near(c, [50.0, -16.0, 100.0]), "{c:?}");
        // A box under 8 a side casts its four corners.
        let (_, n) = corner(300.0, 70.0, [6.0, 6.0, 6.0]);
        assert_eq!(n, 4);
    }

    /// Done-when 2 of Plan 0083 Phase 7d: with the snap free the box stands at the aim: no hit
    /// along +x puts its near side at `PLACE_REACH` at the eye's height in one cast; a hit on
    /// a ceiling 30 degrees up at t 100 is taken as it is (base 160); on the step terrain of
    /// [`a_snapped_box_sinks_to_its_lowest_column`] the base is the hit's 100, not 70.
    #[test]
    fn a_free_box_stands_where_the_aim_points() {
        let eye = [0.0, 0.0, 110.0];
        let chapel = [48.0, 32.0, 40.0];
        let calls = std::cell::Cell::new(0);
        let none = |_: [f32; 3], _: [f32; 3], _: f32| {
            calls.set(calls.get() + 1);
            None
        };
        let c = stand_box(eye, [1.0, 0.0, 0.0], chapel, Snap::Free, none);
        assert!(near(c, [PLACE_REACH, -16.0, 110.0]), "{c:?}");
        assert_eq!(PLACE_REACH, 300.0);
        assert_eq!(calls.get(), 1);
        let a = 30f32.to_radians();
        let up = [a.cos(), 0.0, a.sin()];
        let ceiling =
            |_: [f32; 3], d: [f32; 3], _: f32| (d[2] > 0.0).then_some((100.0, [0.0, 0.0, -1.0]));
        let c = stand_box(eye, up, chapel, Snap::Free, ceiling);
        assert!(near(c, [100.0 * a.cos(), -16.0, 160.0]), "{c:?}");
        let downs = std::cell::Cell::new(0);
        let fwd = unit([50.0, 0.0, -10.0]);
        let step = step_cast(300.0, 70.0, &downs);
        let c = stand_box(eye, fwd, [600.0, 600.0, 500.0], Snap::Free, step);
        assert!(near(c, [50.0, -300.0, 100.0]), "{c:?}");
        assert_eq!(downs.get(), 0);
    }

    /// Done-when 4 of Plan 0083 Phase 7d: a digit on an occupied slot swaps, and the same
    /// press undoes it; an item from no slot moves the holder to the next empty slot, or off
    /// a full belt; the item's own slot changes nothing.
    #[test]
    fn a_digit_on_an_occupied_slot_swaps() {
        let it = |c: char| Item::Entity(c as usize - 'A' as usize);
        let mut b = Belt::default();
        b.fill(&[0, 1, 2, 3], &[]);
        let row = |b: &Belt| b.slots[..5].to_vec();
        let abcd = |rest: Option<Item>| {
            let mut v: Vec<_> = "ABCD".chars().map(|c| Some(it(c))).collect();
            v.push(rest);
            v
        };
        assert_eq!(b.assign(3, it('A')), Some((it('D'), Some(0))));
        let mut want = abcd(None);
        want.swap(0, 3);
        assert_eq!(row(&b), want);
        assert_eq!(b.assign(0, it('A')), Some((it('D'), Some(3))));
        assert_eq!(row(&b), abcd(None));
        assert_eq!(b.assign(0, it('E')), Some((it('A'), Some(4))));
        let mut want = abcd(Some(it('A')));
        want[0] = Some(it('E'));
        assert_eq!(row(&b), want);
        let mut full = Belt::default();
        full.fill(&(0..9).collect::<Vec<_>>(), &[]);
        assert_eq!(full.assign(0, it('J')), Some((it('A'), None)));
        assert_eq!(full.slots[0], Some(it('J')));
        assert_eq!(full.slot_of(it('A')), None);
        let before = full.clone();
        assert_eq!(full.assign(1, it('B')), None);
        assert_eq!(full, before);
    }
}
