//! Unified Asset Palette (`PageId::Palette`, ADR-0140): category tabs, 3D-icon card grid
//! geometry, contextual inspector options, and pointer click / double-click / drag-and-drop
//! hit-testing onto the nine-slot Cyan belt.

use crate::entities::belt::{self, BELT_ROWS, Item, Paint, SLOTS};
use crate::hud::Modes;
use svet_render::hud::{DragSprite, HudBorder, HudBox, HudColor, HudFill, HudTile};

use super::page::Activated;
use super::write::Panel;

/// Minimum pointer travel in physical pixels before a press becomes a drag-and-drop gesture.
pub const DRAG_THRESHOLD_PX: f32 = 6.0;
/// Maximum interval between two clicks on the same card to trigger double-click placement.
pub const DOUBLE_CLICK_MS: f64 = 400.0;

/// Grid columns and rows of cards displayed simultaneously in the palette's left grid.
pub const GRID_CARD_COLS: usize = 3;
pub const GRID_CARD_ROWS: usize = 3;
pub const CARD_W: u32 = 17;
pub const CARD_H: u32 = 8;
pub const CARD_GAP_X: u32 = 1;
pub const CARD_GAP_Y: u32 = 1;
pub const GRID_ORIGIN_COL: u32 = 3;
pub const GRID_ORIGIN_ROW: u32 = 6;

/// Category filter tabs of the Unified Asset Palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaletteTab {
    #[default]
    All,
    Entities,
    Structures,
    LightsProps,
}

impl PaletteTab {
    pub const ALL: [Self; 4] = [
        Self::All,
        Self::Entities,
        Self::Structures,
        Self::LightsProps,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Entities => "Entities",
            Self::Structures => "Structures",
            Self::LightsProps => "Lights & Props",
        }
    }

    /// Cell box of this tab pill inside the 80-col palette panel (relative to panel origin).
    /// Three rows tall so the label sits on the middle row with a full empty cell above and
    /// below the pixel border.
    pub const fn box_(self) -> HudBox {
        match self {
            Self::All => HudBox {
                col: 3,
                row: 2,
                cols: 7,
                rows: 3,
            },
            Self::Entities => HudBox {
                col: 11,
                row: 2,
                cols: 12,
                rows: 3,
            },
            Self::Structures => HudBox {
                col: 24,
                row: 2,
                cols: 14,
                rows: 3,
            },
            Self::LightsProps => HudBox {
                col: 39,
                row: 2,
                cols: 18,
                rows: 3,
            },
        }
    }
}

/// Clickable contextual preview option inside the palette's right-hand inspector pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteOption {
    Clip,
    Variant,
    PlaceAs,
    Scale,
    Snap,
    ClearBox,
    LightColor,
}

/// What a pointer drag gesture started on inside the Asset Palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragSource {
    Card(Item),
    BeltSlot(usize, Item),
}

impl DragSource {
    pub const fn item(self) -> Item {
        match self {
            Self::Card(i) | Self::BeltSlot(_, i) => i,
        }
    }
}

/// Active or pending mouse drag gesture inside the Asset Palette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragState {
    pub source: DragSource,
    pub start_px: [f32; 2],
    pub current_px: [f32; 2],
    /// `true` once pointer travel reaches [`DRAG_THRESHOLD_PX`].
    pub active: bool,
}

/// Pointer/grid state kept on [`super::Menu`] while `PageId::Palette` is open.
#[derive(Clone, Debug, Default)]
pub struct PaletteState {
    pub tab: PaletteTab,
    pub search_focused: bool,
    pub scroll_row: usize,
    pub hover_card: Option<usize>,
    pub hover_slot: Option<usize>,
    pub drag: Option<DragState>,
    pub last_click: Option<(Item, f64)>,
}

impl PaletteState {
    pub fn reset(&mut self, tab: PaletteTab) {
        self.tab = tab;
        self.search_focused = false;
        self.scroll_row = 0;
        self.hover_card = None;
        self.hover_slot = None;
        self.drag = None;
        self.last_click = None;
    }

    /// Floating `DragSprite` while an asset drag is active (`>= 6 px` travel).
    pub fn drag_sprite(&self, m: &Modes, scale: u32) -> Option<DragSprite> {
        let d = self.drag.filter(|d| d.active)?;
        let tile = belt::tile_of(m, d.source.item());
        if !m.walkers.icons.ready(tile) {
            return None;
        }
        let half = (16 * scale) as f32;
        let ox = (d.current_px[0] - half).max(0.0).round() as u32;
        let oy = (d.current_px[1] - half).max(0.0).round() as u32;
        Some(DragSprite {
            tile: tile as u32,
            origin_px: [ox, oy],
        })
    }
}

/// Cell box of the palette search field (panel-relative, 3 rows tall for clean border padding).
pub const SEARCH_BOX: HudBox = HudBox {
    col: 58,
    row: 2,
    cols: 19,
    rows: 3,
};

/// Cell box of the inspector's `[ Place ]` primary button (panel-relative).
pub const PLACE_BTN_BOX: HudBox = HudBox {
    col: 58,
    row: 29,
    cols: 18,
    rows: 3,
};

/// Cell box of the card at visible slot `(grid_col, grid_row)` (panel-relative).
pub const fn card_box(grid_col: usize, grid_row: usize) -> HudBox {
    HudBox {
        col: GRID_ORIGIN_COL + grid_col as u32 * (CARD_W + CARD_GAP_X),
        row: GRID_ORIGIN_ROW + grid_row as u32 * (CARD_H + CARD_GAP_Y),
        cols: CARD_W,
        rows: CARD_H,
    }
}

/// Contextual option buttons shown in the inspector pane for `item` (panel-relative boxes,
/// 3 rows tall so labels never touch top or bottom borders).
pub fn option_buttons(item: Item) -> Vec<(PaletteOption, HudBox)> {
    let row = |r: u32| HudBox {
        col: 58,
        row: r,
        cols: 18,
        rows: 3,
    };
    match item {
        Item::Entity(_) => vec![
            (PaletteOption::Clip, row(16)),
            (PaletteOption::Variant, row(20)),
        ],
        Item::Structure(_) => vec![
            (PaletteOption::PlaceAs, row(16)),
            (PaletteOption::Scale, row(19)),
            (PaletteOption::Snap, row(22)),
            (PaletteOption::ClearBox, row(25)),
        ],
        Item::Light(_) => vec![(PaletteOption::LightColor, row(16))],
        Item::Prop(_) | Item::Media(_) => Vec::new(),
    }
}

/// Converts a window pixel position to panel-relative and window-grid cell coordinates.
pub fn cell_of_px(pos: [f32; 2], panel: Panel) -> (u32, u32) {
    let cell_px = (8 * panel.scale).max(1) as f32;
    (
        (pos[0].max(0.0) / cell_px) as u32,
        (pos[1].max(0.0) / cell_px) as u32,
    )
}

/// Resolves which belt slot (`0..SLOTS`) contains window-grid cell `(wx, wy)`.
pub fn hit_belt_slot(panel: Panel, wx: u32, wy: u32) -> Option<usize> {
    let grid = (panel.cols, panel.rows);
    (0..SLOTS).find(|&s| belt::slot_box(grid, s).contains(wx, wy))
}

/// Resolves which visible asset card index (into `items`) contains panel-relative cell `(px, py)`.
pub fn hit_card(scroll_row: usize, item_count: usize, px: u32, py: u32) -> Option<usize> {
    for gr in 0..GRID_CARD_ROWS {
        for gc in 0..GRID_CARD_COLS {
            let idx = (scroll_row + gr) * GRID_CARD_COLS + gc;
            if idx >= item_count {
                return None;
            }
            if card_box(gc, gr).contains(px, py) {
                return Some(idx);
            }
        }
    }
    None
}

/// Activation emitted when clicking a contextual inspector option button.
pub fn option_activation(opt: PaletteOption) -> Option<Activated> {
    use crate::toggles::{Act, TOGGLES};
    let toggle = |name: &str| {
        TOGGLES
            .iter()
            .find(|t| t.name == name)
            .map(Activated::Toggle)
    };
    match opt {
        PaletteOption::Clip => Some(Activated::Action(Act::ClipOn)),
        PaletteOption::Variant => Some(Activated::Action(Act::VariantSelect)),
        PaletteOption::PlaceAs => toggle("place as"),
        PaletteOption::Scale => toggle("structure scale"),
        PaletteOption::Snap => toggle("snap"),
        PaletteOption::ClearBox => toggle("clear box"),
        PaletteOption::LightColor => toggle("color"),
    }
}

fn ascii_cell(ch: char) -> u8 {
    if ch.is_ascii() && (32..=126).contains(&(ch as u8)) {
        ch as u8
    } else if ch.is_ascii_control() {
        b' '
    } else {
        b'?'
    }
}

/// Truncates `s` to at most `max_chars` Unicode scalar values on a UTF-8 char boundary.
fn cut_head(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

/// Keeps the trailing `max_chars` Unicode scalar values of `s` on a UTF-8 char boundary.
fn cut_tail(s: &str, max_chars: usize) -> &str {
    let count = s.chars().count();
    if count <= max_chars {
        return s;
    }
    match s.char_indices().nth(count - max_chars) {
        Some((idx, _)) => &s[idx..],
        None => s,
    }
}

fn put_str(grid: &mut [Vec<u8>], r: usize, c: usize, s: &str) {
    if r >= grid.len() {
        return;
    }
    for (i, ch) in s.chars().enumerate() {
        if c + i < grid[r].len() {
            grid[r][c + i] = ascii_cell(ch);
        }
    }
}

/// Renders category tabs and the search field on row 2 of the palette.
fn write_palette_header(
    grid: &mut [Vec<u8>],
    state: &PaletteState,
    filter: &str,
    paint: &mut Paint,
) {
    for tab in PaletteTab::ALL {
        let b = tab.box_();
        let active = state.tab == tab;
        paint
            .fills
            .push((b, if active { HudFill::Cyan } else { HudFill::Card }));
        paint.borders.push(HudBorder::frame(
            b,
            if active {
                HudColor::Cyan
            } else {
                HudColor::Slate
            },
        ));
        let name = tab.name();
        let pad = (b.cols as usize).saturating_sub(name.len()) / 2;
        put_str(grid, (b.row + 1) as usize, b.col as usize + pad, name);
    }
    paint.fills.push((
        SEARCH_BOX,
        if state.search_focused {
            HudFill::Cyan
        } else {
            HudFill::Card
        },
    ));
    paint.borders.push(HudBorder::frame(
        SEARCH_BOX,
        if state.search_focused || !filter.is_empty() {
            HudColor::Cyan
        } else {
            HudColor::Slate
        },
    ));
    let search_text = if filter.is_empty() {
        if state.search_focused {
            "/ _".to_owned()
        } else {
            "/ Search...".to_owned()
        }
    } else {
        let max_len = (SEARCH_BOX.cols as usize).saturating_sub(6);
        let tail = cut_tail(filter, max_len);
        format!("/ {tail}")
    };
    put_str(
        grid,
        (SEARCH_BOX.row + 1) as usize,
        SEARCH_BOX.col as usize + 2,
        &search_text,
    );
}

/// Renders the 3 x 4 card grid of asset items with 4x4 3D voxel icons and slot badges.
fn write_palette_cards(
    grid: &mut [Vec<u8>],
    state: &PaletteState,
    sel: usize,
    items: &[Item],
    m: &Modes,
    paint: &mut Paint,
) {
    if items.is_empty() {
        put_str(grid, 8, 12, "No matching assets");
        return;
    }
    for gr in 0..GRID_CARD_ROWS {
        for gc in 0..GRID_CARD_COLS {
            let idx = (state.scroll_row + gr) * GRID_CARD_COLS + gc;
            if idx >= items.len() {
                return;
            }
            let item = items[idx];
            let cb = card_box(gc, gr);
            let is_err = item_error_msg(m, item).is_some();
            let (fill, border_col) = if is_err {
                (HudFill::Red, HudColor::Red)
            } else if idx == sel {
                (HudFill::Amber, HudColor::Amber)
            } else if state.hover_card == Some(idx) {
                (HudFill::Cyan, HudColor::Cyan)
            } else {
                (HudFill::Card, HudColor::Slate)
            };
            paint.fills.push((cb, fill));
            paint.borders.push(HudBorder::frame(cb, border_col));
            let kind = match item {
                Item::Entity(_) => "E",
                Item::Structure(_) => "S",
                Item::Light(_) => "L",
                Item::Prop(_) => "P",
                Item::Media(_) => "M",
            };
            put_str(grid, (cb.row + 1) as usize, cb.col as usize + 2, kind);
            if let Some(slot) = m.walkers.belt.slot_of(item) {
                let badge = format!("[{}]", slot + 1);
                put_str(
                    grid,
                    (cb.row + 1) as usize,
                    (cb.col + cb.cols) as usize - 5,
                    &badge,
                );
            }
            let tile = belt::tile_of(m, item);
            if m.walkers.icons.ready(tile) {
                paint.tiles.push(HudTile {
                    col: cb.col + 6,
                    row: cb.row + 2,
                    index: tile as u32,
                });
            }
            let name = item_display_name(m, item);
            let max_n = (cb.cols as usize).saturating_sub(2);
            let cut = cut_head(&name, max_n);
            let pad = (cb.cols as usize).saturating_sub(cut.chars().count()) / 2;
            put_str(
                grid,
                (cb.row + cb.rows - 2) as usize,
                cb.col as usize + pad,
                cut,
            );
        }
    }
}

/// Renders the Unified Asset Palette into `text`, `colors` and `paint` (38 rows above the belt).
pub fn write_palette(
    menu: &super::Menu,
    items: &[Item],
    m: &Modes,
    notice: Option<&str>,
    text: &mut String,
    colors: &mut Vec<HudColor>,
    paint: &mut Paint,
) {
    let palette_rows = super::write::MENU_ROWS.saturating_sub(BELT_ROWS);
    let cols = super::write::MENU_COLS;
    let mut grid = vec![vec![b' '; cols]; palette_rows];
    let mut row_colors = vec![HudColor::White; palette_rows];

    let frame = HudBox {
        col: 1,
        row: 1,
        cols: (cols - 2) as u32,
        rows: (palette_rows - 2) as u32,
    };
    paint.fills.push((frame, HudFill::Panel));
    paint.borders.push(HudBorder::frame(frame, HudColor::Cyan));
    put_str(&mut grid, 0, 2, "ASSET PALETTE");
    row_colors[0] = HudColor::Cyan;

    write_palette_header(&mut grid, &menu.palette, menu.filter(), paint);
    let sel = menu.selected().min(items.len().saturating_sub(1));
    write_palette_cards(&mut grid, &menu.palette, sel, items, m, paint);

    let insp = HudBox {
        col: 57,
        row: 6,
        cols: 20,
        rows: 27,
    };
    paint.fills.push((insp, HudFill::Card));
    paint.borders.push(HudBorder::frame(insp, HudColor::Slate));
    if let Some(&item) = items.get(sel) {
        write_inspector(&mut grid, item, m, paint);
    }

    if let Some(line) = notice {
        let cut = cut_head(line, cols.saturating_sub(6));
        put_str(&mut grid, 33, 3, cut);
        paint.spans.push((
            HudBox {
                col: 3,
                row: 33,
                cols: cut.chars().count() as u32,
                rows: 1,
            },
            HudColor::Amber,
        ));
    }
    put_str(
        &mut grid,
        34,
        3,
        "Drag card -> slot 1-9 | Click slot | Hover + 1-9 | Dbl-click / Enter Place",
    );
    paint.spans.push((
        HudBox {
            col: 3,
            row: 34,
            cols: 74,
            rows: 1,
        },
        HudColor::Gray,
    ));

    text.clear();
    colors.clear();
    for (r, bytes) in grid.iter().enumerate() {
        if r > 0 {
            text.push('\n');
        }
        let s = std::str::from_utf8(bytes).unwrap_or("");
        text.push_str(s.trim_end());
        colors.push(row_colors[r]);
    }
}

/// Writes the selected asset's inspector details, contextual options and `[ Place ]` button.
fn write_inspector(grid: &mut [Vec<u8>], item: Item, m: &Modes, paint: &mut Paint) {
    let name = item_display_name(m, item);
    put_str(grid, 7, 59, cut_head(&name, 16));
    let kind_label = match item {
        Item::Entity(_) => "Entity",
        Item::Structure(_) => "Structure",
        Item::Light(_) => "Light",
        Item::Prop(_) => "Rigid Prop",
        Item::Media(_) => "Media Volume",
    };
    put_str(grid, 8, 59, kind_label);
    paint.spans.push((
        HudBox {
            col: 59,
            row: 8,
            cols: kind_label.len() as u32,
            rows: 1,
        },
        HudColor::Gray,
    ));
    let tile = belt::tile_of(m, item);
    if m.walkers.icons.ready(tile) {
        paint.tiles.push(HudTile {
            col: 65,
            row: 9,
            index: tile as u32,
        });
    }
    let slot_str = match m.walkers.belt.slot_of(item) {
        Some(s) => format!("Belt: Slot {}", s + 1),
        None => "Belt: unassigned".to_owned(),
    };
    put_str(grid, 14, 59, &slot_str);

    if let Some(err) = item_error_msg(m, item) {
        let cut = cut_head(&err, 16);
        put_str(grid, 15, 59, cut);
        paint.spans.push((
            HudBox {
                col: 59,
                row: 15,
                cols: cut.chars().count() as u32,
                rows: 1,
            },
            HudColor::Red,
        ));
    }

    for (opt, bx) in option_buttons(item) {
        let label = option_label(opt, item, m);
        paint.fills.push((bx, HudFill::Slate));
        paint.borders.push(HudBorder::frame(bx, HudColor::Slate));
        let cut = cut_head(&label, (bx.cols as usize).saturating_sub(4));
        put_str(grid, (bx.row + 1) as usize, bx.col as usize + 2, cut);
    }

    // Primary [ Place ] CTA button.
    paint.fills.push((PLACE_BTN_BOX, HudFill::Amber));
    paint
        .borders
        .push(HudBorder::frame(PLACE_BTN_BOX, HudColor::Amber));
    put_str(
        grid,
        (PLACE_BTN_BOX.row + 1) as usize,
        PLACE_BTN_BOX.col as usize + 2,
        "[ Place ] Enter",
    );
}

/// Display label for one contextual option button in the inspector pane.
fn option_label(opt: PaletteOption, item: Item, m: &Modes) -> String {
    match opt {
        PaletteOption::Clip => {
            let clip = match item {
                Item::Entity(i) => m
                    .walkers
                    .library
                    .entries
                    .get(i)
                    .and_then(|e| e.viewer())
                    .and_then(|v| v.loaded.as_ref().and_then(|l| v.play.clip_name(l)))
                    .unwrap_or("none"),
                _ => "none",
            };
            format!("Clip: {clip}")
        }
        PaletteOption::Variant => {
            let var = m.walkers.active_variant_name().unwrap_or("base");
            format!("Variant: {var}")
        }
        PaletteOption::PlaceAs => format!("Mode: {}", m.place_as.name()),
        PaletteOption::Scale => format!("Scale: x{}", m.structure_scale),
        PaletteOption::Snap => format!("Snap: {}", m.snap.name()),
        PaletteOption::ClearBox => {
            format!("Clear box: {}", if m.clear_box { "ON" } else { "OFF" })
        }
        PaletteOption::LightColor => format!("Color: {}", m.lights.picked().0),
    }
}

/// Human-readable display name for any [`Item`].
pub fn item_display_name(m: &Modes, item: Item) -> String {
    match item {
        Item::Entity(i) => m
            .walkers
            .library
            .entries
            .get(i)
            .map_or_else(|| "walker".to_owned(), |e| e.name.clone()),
        Item::Structure(j) => m
            .structures
            .entries
            .get(j)
            .map_or_else(|| "structure".to_owned(), |e| e.name.clone()),
        Item::Light(k) => k.name().to_owned(),
        Item::Prop(p) => belt::prop_name(p).to_owned(),
        Item::Media(k) => k.name().to_owned(),
    }
}

/// Error / refusal string for `item`, if it cannot currently be placed.
pub fn item_error_msg(m: &Modes, item: Item) -> Option<String> {
    match item {
        Item::Entity(i) => crate::entities::picker::item_error(m, i).map(str::to_owned),
        Item::Structure(j) => crate::structures::words::item_error(m, j)
            .map(str::to_owned)
            .or_else(|| crate::structures::words::refusal(m, j)),
        Item::Light(_) | Item::Prop(_) | Item::Media(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::belt::{BeltVisualMode, append_belt_mode};
    use crate::entities::library::Entry;
    use crate::hud::menu::{Menu, MenuInput, PageId, RunView};
    use svet_render::settings::Lighting;

    #[test]
    fn utf8_asset_name_and_notice_never_panic_or_blank_rows() {
        let mut m = Modes::new(Lighting::default(), 0.0);
        m.walkers.library.entries.push(Entry {
            name: "château_étoile".to_owned(),
            source: Err("échec_château_très_long".to_owned()),
            flagged: false,
        });
        let item = Item::Entity(0);
        m.walkers.belt.slots[0] = Some(item);
        m.walkers.belt.selected = 0;
        m.walkers.belt.on = true;

        let mut menu = Menu::default();
        menu.open_at(PageId::Palette);
        let view = RunView::default();
        for ch in "château_étoile_filtre_très_long".chars() {
            menu.input(MenuInput::Type(ch), &m, &view);
        }

        let mut text = String::new();
        let mut colors = Vec::new();
        let mut paint = Paint::default();
        write_palette(
            &menu,
            &[item],
            &m,
            Some("château_étoile — notice très longue"),
            &mut text,
            &mut colors,
            &mut paint,
        );
        let lines: Vec<&str> = text.lines().collect();
        // Inspector name row (7), card name row (12), inspector error row (15), notice row (33).
        assert!(
            lines.get(7).is_some_and(|l| l.contains("ch?teau_?toile")),
            "inspector row should contain sanitized name, got: {:?}",
            lines.get(7)
        );
        assert!(
            lines.get(12).is_some_and(|l| l.contains("ch?teau_?toile")),
            "card row should contain sanitized name, got: {:?}",
            lines.get(12)
        );
        assert!(
            lines.get(15).is_some_and(|l| l.contains("?chec_ch?teau")),
            "error row should be non-blank, got: {:?}",
            lines.get(15)
        );
        assert!(
            lines.get(33).is_some_and(|l| l.contains("ch?teau_?toile")),
            "notice row should be non-blank, got: {:?}",
            lines.get(33)
        );

        let mut belt_text = String::new();
        let mut belt_colors = Vec::new();
        let mut belt_paint = Paint::default();
        append_belt_mode(
            &mut belt_text,
            &mut belt_colors,
            (80, 45),
            &m,
            BeltVisualMode::WorldPlacing,
            None,
            0.0,
            crate::hud::BANNER_MS,
            &mut belt_paint,
        );
        assert!(
            belt_text.contains("château") || belt_text.contains("châtea"),
            "belt should include UTF-8 asset name without panic: {belt_text}"
        );
    }
}
