//! Left-docked `Cursor::Free` two-column `Tab` settings drawer (ADR-0140, Plan 0198 Phase 3).
//!
//! Renders every entry from [`crate::toggles::TOGGLES`] and [`crate::toggles::ACTIONS`] in a
//! `<= 56`-column panel docked to the left edge so the live 3D viewport remains visible on the
//! right at `>= 1280x720`. Left rail holds clickable category tabs and a collapsed-by-default
//! `Diagnostics` section; right column holds `[ON]`/`[OFF]` pill switches, cycle pills and
//! clickable/draggable numeric bars with full keyboard, gamepad and type-to-search parity.

use super::page::{Activated, Menu, PageId, Row};
use super::write::{MENU_ROWS, Panel};
use super::{Entry, EntryKind, Group, RunView, group_entries};
use crate::entities::belt::Paint;
use crate::hud::Modes;
use std::fmt::Write as _;
use svet_render::hud::{
    BORDER_BOTTOM, BORDER_LEFT, BORDER_RIGHT, BORDER_TOP, HudBorder, HudBox, HudColor, HudFill,
};

/// Maximum drawer width in cells (`<= 56` cols leaves >= 30% of the 3D viewport visible on
/// the right at `1280x720` / `80x45` cells).
pub const DRAWER_COLS: usize = 56;
/// Maximum drawer height in cells.
pub const DRAWER_ROWS: usize = MENU_ROWS;
/// Left category rail columns (`1..17`), leaving col 0 as left margin and col 17 blank before
/// the vertical divider at col 18.
pub const RAIL_COL: u32 = 1;
pub const RAIL_W: u32 = 16;
/// Vertical separator column between the left rail and the right controls pane.
const DIVIDER_COL: u32 = RAIL_COL + RAIL_W + 1;
/// Right controls column start and width (`19..55`, leaving col 55 blank inside the right border).
pub const CTRL_COL: usize = 19;
pub const CTRL_W: usize = 36;
/// Label column width (`2`-char selection marker + up to `17`-char label), followed by a
/// mandatory 2-space gutter (`cols 38..40`) before the right-aligned value/control column.
const LABEL_W: usize = 19;
/// Start and width of the right-aligned value/control column (`cols 40..55`, flush at col 54).
const VAL_COL: usize = 40;
const VAL_W: usize = 15;
/// Numeric bar cell start (`col 40..48`, 8 cells) inside a control row.
pub const BAR_COL: u32 = 40;
pub const BAR_COLS: u32 = 8;
/// Row where the body starts (under header, search bar, divider and 1-row breathing gap).
pub const BODY_ROW: usize = 4;
/// First control entry row (row 4 is the section header, row 5 is a 1-row breathing gap).
pub const LIST_START_ROW: usize = 6;
/// Visible control rows in the right column before scrolling.
pub const DRAWER_LIST_ROWS: usize = 34;
/// Search bar box (drawer-relative, left edge aligned with `RAIL_COL`).
pub const SEARCH_BOX: HudBox = HudBox {
    col: 1,
    row: 1,
    cols: 47,
    rows: 1,
};
/// `[X]` close button box (drawer-relative).
pub const CLOSE_BTN_BOX: HudBox = HudBox {
    col: 49,
    row: 1,
    cols: 5,
    rows: 1,
};

/// Primary groups shown directly in the left rail.
pub const PRIMARY_GROUPS: [Group; 12] = [
    Group::Moving,
    Group::Camera,
    Group::World,
    Group::Look,
    Group::Upscaler,
    Group::Lighting,
    Group::Lights,
    Group::Entities,
    Group::Structures,
    Group::Audio,
    Group::Weather,
    Group::Water,
];

/// Diagnostic groups nested under the collapsible `Diagnostics` header (collapsed by default).
pub const DIAG_GROUPS: [Group; 3] = [Group::Queue, Group::Readings, Group::Debug];

/// Row of the `[+] Diagnostics` / `[-] Diagnostics` toggle button on the left rail.
pub const DIAG_TOGGLE_ROW: u32 = BODY_ROW as u32 + PRIMARY_GROUPS.len() as u32 + 1;
/// Clickable box of the collapsible `Diagnostics` header.
pub const DIAG_TOGGLE_BOX: HudBox = HudBox {
    col: RAIL_COL,
    row: DIAG_TOGGLE_ROW,
    cols: RAIL_W,
    rows: 1,
};

/// Interactive state for the left-docked `Tab` settings drawer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawerState {
    /// Whether `Diagnostics` (`Queue`, `Readings`, `Debug`) is expanded in the left rail.
    pub diag_open: bool,
    /// Left-rail group currently under the mouse cursor.
    pub hover_group: Option<Group>,
    /// Right-column visible entry index currently under the mouse cursor.
    pub hover_entry: Option<usize>,
    /// Visible entry index currently being scrubbed horizontally by dragging its numeric bar.
    pub scrub: Option<usize>,
}

/// Short left-rail label for each [`Group`].
pub const fn rail_label(g: Group) -> &'static str {
    match g {
        Group::Moving => "Moving",
        Group::Camera => "Camera",
        Group::World => "World & Sky",
        Group::Weather => "Weather",
        Group::Water => "Water",
        Group::Look => "Look",
        Group::Upscaler => "Upscaler",
        Group::Lighting => "Lighting",
        Group::Lights => "Lights",
        Group::Queue => "Light queue",
        Group::Entities => "Entities",
        Group::Structures => "Structures",
        Group::Audio => "Audio",
        Group::Readings => "Readings",
        Group::Debug => "Debug",
    }
}

/// Whether `g` belongs to the collapsible `Diagnostics` section.
pub fn is_diag_group(g: Group) -> bool {
    DIAG_GROUPS.contains(&g)
}

/// The active group whose controls are shown on the right when not searching.
pub fn active_group(menu: &Menu) -> Group {
    match menu.page() {
        Some(PageId::Group(g)) => g,
        _ => Group::ALL
            .get(menu.selected())
            .copied()
            .unwrap_or(Group::Moving),
    }
}

/// Whether the diagnostic tabs should be drawn expanded (explicitly toggled or currently active).
pub fn diag_expanded(menu: &Menu) -> bool {
    menu.drawer.diag_open || is_diag_group(active_group(menu))
}

/// Visible left-rail group tabs and their drawer-relative boxes.
pub fn rail_tabs(menu: &Menu) -> Vec<(Group, HudBox)> {
    let mut tabs = Vec::with_capacity(Group::ALL.len());
    for (i, &g) in PRIMARY_GROUPS.iter().enumerate() {
        tabs.push((
            g,
            HudBox {
                col: RAIL_COL,
                row: BODY_ROW as u32 + i as u32,
                cols: RAIL_W,
                rows: 1,
            },
        ));
    }
    if diag_expanded(menu) {
        for (i, &g) in DIAG_GROUPS.iter().enumerate() {
            tabs.push((
                g,
                HudBox {
                    col: RAIL_COL,
                    row: DIAG_TOGGLE_ROW + 1 + i as u32,
                    cols: RAIL_W,
                    rows: 1,
                },
            ));
        }
    }
    tabs
}

/// Entries currently displayed in the right controls column: search hits when a filter is
/// typed, otherwise the entries of [`active_group`].
pub fn right_entries(menu: &Menu, m: &Modes, v: &RunView) -> Vec<Entry> {
    if !menu.filter().is_empty() {
        menu.rows(m, v)
            .into_iter()
            .filter_map(|r| match r {
                Row::Entry(e) => Some(e),
                _ => None,
            })
            .collect()
    } else {
        group_entries(active_group(menu)).collect()
    }
}

/// First visible entry index in the right controls column (scrolling to keep selection in view).
pub fn list_top(menu: &Menu, total: usize) -> usize {
    if menu.page() == Some(PageId::Root) && menu.filter().is_empty() {
        return 0;
    }
    let sel = menu.selected().min(total.saturating_sub(1));
    (sel + 1).saturating_sub(DRAWER_LIST_ROWS)
}

/// Drawer-relative box of visible right-column entry row `vis` (`0..DRAWER_LIST_ROWS`).
pub const fn entry_row_box(vis: usize) -> HudBox {
    HudBox {
        col: CTRL_COL as u32,
        row: LIST_START_ROW as u32 + vis as u32,
        cols: CTRL_W as u32,
        rows: 1,
    }
}

/// Drawer-relative box of the numeric bar on visible entry row `vis`.
pub const fn numeric_bar_box(vis: usize) -> HudBox {
    HudBox {
        col: BAR_COL,
        row: LIST_START_ROW as u32 + vis as u32,
        cols: BAR_COLS,
        rows: 1,
    }
}

/// Parses a leading signed decimal or `HH:MM` value from `s`.
fn parse_num(s: &str) -> Option<f32> {
    let s = s.trim_start();
    if let Some((hh, mm)) = s.split_once(':')
        && hh.len() <= 2
        && mm.len() >= 2
        && let (Ok(h), Ok(m)) = (hh.parse::<f32>(), mm[..2].parse::<f32>())
    {
        return Some(h + m / 60.0);
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && !bytes[i].is_ascii_digit() && bytes[i] != b'+' && bytes[i] != b'-' {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    let start = i;
    if bytes[i] == b'+' || bytes[i] == b'-' {
        i += 1;
    }
    let mut dot = false;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            i += 1;
        } else if bytes[i] == b'.' && !dot && bytes.get(i + 1) != Some(&b'.') {
            dot = true;
            i += 1;
        } else {
            break;
        }
    }
    s[start..i].parse::<f32>().ok()
}

/// Parses `lo..hi` bounds from an entry's range description string.
fn parse_range(range: &str) -> Option<(f32, f32)> {
    let (lhs, rhs) = range.split_once("..")?;
    let lo = parse_num(lhs)?;
    let hi = parse_num(rhs)?;
    (hi > lo).then_some((lo, hi))
}

/// Normalized `0.0..=1.0` fill fraction for a numeric entry from its live words and range.
pub fn number_fraction(e: &Entry, m: &Modes, v: &RunView) -> f32 {
    let Some(range) = e.range(m, v) else {
        return 0.0;
    };
    let Some((lo, hi)) = parse_range(&range) else {
        return 0.0;
    };
    let cur = parse_num(&e.number_words(m, v)).unwrap_or(lo);
    ((cur - lo) / (hi - lo)).clamp(0.0, 1.0)
}

/// Steps needed to move numeric entry `e` toward normalized `target` in `0.0..=1.0`.
pub fn scrub_activations(e: &Entry, m: &Modes, v: &RunView, target: f32) -> Vec<Activated> {
    let target = target.clamp(0.0, 1.0);
    let mut out = Vec::new();
    match e.kind {
        EntryKind::Toggle(t) => {
            let Some(num) = t.number else { return out };
            let mut probe = m.clone();
            let mut cur = number_fraction(e, &probe, v);
            let dir = if target >= cur { 1 } else { -1 };
            for _ in 0..32 {
                let mut next = probe.clone();
                (num.step)(&mut next, dir);
                let nf = number_fraction(e, &next, v);
                if (nf - cur).abs() < 1e-5 {
                    break;
                }
                if (nf - target).abs() < (cur - target).abs() {
                    probe = next;
                    cur = nf;
                    out.push(Activated::Step(t, dir));
                } else {
                    break;
                }
            }
        }
        EntryKind::Action(a) => {
            let cur = number_fraction(e, m, v);
            let diff = target - cur;
            if diff.abs() >= 0.05 {
                let dir = if diff > 0.0 { 1 } else { -1 };
                out.push(Activated::Action(a.act.signed(dir)));
            }
        }
    }
    out
}

/// Whether `group`'s entries are all unavailable for one common reason.
fn group_unavailable(g: Group, m: &Modes, v: &RunView) -> Option<&'static str> {
    let mut why = None;
    for e in group_entries(g) {
        match (e.available(m, v), why) {
            (Ok(()), _) => return None,
            (Err(w), None) => why = Some(w),
            (Err(w), Some(x)) if w != x => return None,
            (Err(_), Some(_)) => {}
        }
    }
    why
}

/// Classifies a non-numeric, available entry's right-hand control widget.
enum Widget {
    Bool(bool),
    Cycle(String),
    Action,
}

fn classify_widget(e: &Entry, m: &Modes, v: &RunView) -> Widget {
    let Some(val) = e.value(m, v) else {
        return Widget::Action;
    };
    let trimmed = val.trim();
    if trimmed == "on" || trimmed.ends_with(" on") {
        return Widget::Bool(true);
    }
    if trimmed == "off" || trimmed.ends_with(" off") {
        return Widget::Bool(false);
    }
    let short = trimmed
        .strip_prefix(e.label)
        .map(str::trim_start)
        .map(|s| s.strip_prefix(':').map_or(s, str::trim_start))
        .unwrap_or(trimmed);
    Widget::Cycle(if short.is_empty() {
        trimmed.to_owned()
    } else {
        short.to_owned()
    })
}

/// Cuts `s` to at most `max_w` ASCII bytes, placing `~` in the last cell when cut.
fn cut_str(s: &str, max_w: usize) -> String {
    if max_w == 0 {
        return String::new();
    }
    let bytes = s.as_bytes();
    let clean = |b: u8| if (32..=126).contains(&b) { b } else { b' ' } as char;
    if bytes.len() <= max_w {
        bytes.iter().copied().map(clean).collect()
    } else {
        let mut out: String = bytes
            .iter()
            .take(max_w.saturating_sub(1))
            .copied()
            .map(clean)
            .collect();
        out.push('~');
        out
    }
}

/// Sets a character at `(col, row)` inside a `DRAWER_COLS`-wide ASCII canvas.
fn put_str(grid: &mut [[u8; DRAWER_COLS]], row: usize, col: usize, s: &str, max_w: usize) {
    let Some(line) = grid.get_mut(row) else {
        return;
    };
    let limit = (col + max_w).min(DRAWER_COLS);
    let room = limit.saturating_sub(col);
    if room == 0 {
        return;
    }
    let cut = cut_str(s, room);
    for (i, b) in cut.bytes().enumerate() {
        line[col + i] = b;
    }
}

/// Right-aligns `s` (cut to `width`) inside `[col, col + width)`, returning its starting column
/// and written length.
fn put_str_right(
    grid: &mut [[u8; DRAWER_COLS]],
    row: usize,
    col: usize,
    width: usize,
    s: &str,
) -> (usize, usize) {
    let cut = cut_str(s, width);
    let start = col + width.saturating_sub(cut.len());
    put_str(grid, row, start, &cut, cut.len());
    (start, cut.len())
}

/// Renders the left-docked `Tab` settings drawer into `text`, `colors` and `paint`.
pub fn write_drawer(
    menu: &Menu,
    m: &Modes,
    v: &RunView,
    notice: Option<&str>,
    text: &mut String,
    colors: &mut Vec<HudColor>,
    paint: &mut Paint,
) {
    text.clear();
    colors.clear();
    paint.clear();

    let searching = !menu.filter().is_empty();
    let entries = right_entries(menu, m, v);
    let rail = rail_tabs(menu);
    let top = list_top(menu, entries.len());
    let visible = entries.len().saturating_sub(top).min(DRAWER_LIST_ROWS);
    let rail_rows = if diag_expanded(menu) {
        DIAG_TOGGLE_ROW as usize + 1 + DIAG_GROUPS.len()
    } else {
        DIAG_TOGGLE_ROW as usize + 1
    };
    let content_bottom = (LIST_START_ROW + visible.max(1)).max(rail_rows) + 1;
    let total_rows = (content_bottom + 3).clamp(24, DRAWER_ROWS);
    // Keep the bottom row (`total_rows - 1`) text-free as inner padding above `BORDER_BOTTOM`;
    // `HudOverlay::write_rows` extends the grid to `paint.rows() == total_rows` while `text`
    // ends cleanly on `footer_row` (`total_rows - 2`).
    let mut grid = vec![[b' '; DRAWER_COLS]; total_rows - 1];
    paint.fills.push((
        HudBox {
            col: 0,
            row: 0,
            cols: DRAWER_COLS as u32,
            rows: total_rows as u32,
        },
        HudFill::Panel,
    ));
    paint.borders.push(HudBorder {
        box_: HudBox {
            col: 0,
            row: 0,
            cols: DRAWER_COLS as u32,
            rows: total_rows as u32,
        },
        edges: BORDER_RIGHT | BORDER_BOTTOM,
        color: HudColor::Slate,
    });

    let active = active_group(menu);
    let mut ctx = DrawerCtx {
        menu,
        m,
        v,
        grid: &mut grid,
        paint,
    };
    ctx.write_header(active, searching, total_rows);
    ctx.write_rail(&rail, active, searching);
    ctx.write_controls(&entries, active, searching, top, visible);
    ctx.write_footer(&entries, searching, notice, total_rows);

    for (i, row) in grid.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        let s = std::str::from_utf8(row).unwrap_or("").trim_end_matches(' ');
        text.push_str(s);
        colors.push(HudColor::White);
    }
}

struct DrawerCtx<'a> {
    menu: &'a Menu,
    m: &'a Modes,
    v: &'a RunView,
    grid: &'a mut [[u8; DRAWER_COLS]],
    paint: &'a mut Paint,
}

impl DrawerCtx<'_> {
    fn write_header(&mut self, active: Group, searching: bool, total_rows: usize) {
        let mut title = String::from("SETTINGS");
        if searching {
            let _ = write!(title, "  search: {}", self.menu.filter());
        } else if let Some(PageId::Group(g)) = self.menu.page() {
            let _ = write!(title, "  >  {}", g.name());
        } else {
            let _ = write!(title, "  |  {}", active.name());
        }
        put_str(self.grid, 0, 2, &title, DRAWER_COLS - 3);
        self.paint.spans.push((
            HudBox {
                col: 2,
                row: 0,
                cols: 8,
                rows: 1,
            },
            HudColor::Cyan,
        ));

        self.paint.fills.push((SEARCH_BOX, HudFill::Card));
        self.paint.borders.push(HudBorder {
            box_: SEARCH_BOX,
            edges: BORDER_LEFT,
            color: if searching {
                HudColor::Cyan
            } else {
                HudColor::Slate
            },
        });
        if searching {
            let q = format!("  / {}", self.menu.filter());
            put_str(
                self.grid,
                1,
                SEARCH_BOX.col as usize,
                &q,
                SEARCH_BOX.cols as usize,
            );
            self.paint.spans.push((SEARCH_BOX, HudColor::White));
        } else {
            put_str(
                self.grid,
                1,
                SEARCH_BOX.col as usize,
                "  / type to search settings...",
                SEARCH_BOX.cols as usize,
            );
            self.paint.spans.push((SEARCH_BOX, HudColor::Gray));
        }
        self.paint.fills.push((CLOSE_BTN_BOX, HudFill::Red));
        put_str(self.grid, 1, CLOSE_BTN_BOX.col as usize, " [X] ", 5);
        self.paint.spans.push((CLOSE_BTN_BOX, HudColor::White));

        self.paint.borders.push(HudBorder {
            box_: HudBox {
                col: 0,
                row: 2,
                cols: DRAWER_COLS as u32,
                rows: 1,
            },
            edges: BORDER_BOTTOM,
            color: HudColor::Slate,
        });
        self.paint.borders.push(HudBorder {
            box_: HudBox {
                col: DIVIDER_COL,
                row: 3,
                cols: 1,
                rows: total_rows.saturating_sub(6) as u32,
            },
            edges: BORDER_LEFT,
            color: HudColor::Slate,
        });
    }

    fn write_footer(
        &mut self,
        entries: &[Entry],
        searching: bool,
        notice: Option<&str>,
        total_rows: usize,
    ) {
        let notice_row = total_rows - 3;
        let footer_row = total_rows - 2;
        if let Some(line) = notice {
            put_str(self.grid, notice_row, 2, line, DRAWER_COLS - 4);
            self.paint.spans.push((
                HudBox {
                    col: 2,
                    row: notice_row as u32,
                    cols: (DRAWER_COLS - 4) as u32,
                    rows: 1,
                },
                HudColor::Amber,
            ));
        } else if self.menu.editing()
            && let Some(e) = entries.get(self.menu.selected())
            && let Some(r) = e.range(self.m, self.v)
        {
            let hint = format!("Range: {r}");
            put_str(self.grid, notice_row, 2, &hint, DRAWER_COLS - 4);
            self.paint.spans.push((
                HudBox {
                    col: 2,
                    row: notice_row as u32,
                    cols: (DRAWER_COLS - 4) as u32,
                    rows: 1,
                },
                HudColor::Gray,
            ));
        }
        let foot = if self.menu.editing() {
            "Up Down change  Enter Esc done"
        } else if searching {
            "Enter acts  Backspace erases  Esc clears"
        } else {
            "Click tab/pill/bar | Type search | Tab close"
        };
        put_str(self.grid, footer_row, 2, foot, DRAWER_COLS - 4);
        self.paint.spans.push((
            HudBox {
                col: 2,
                row: footer_row as u32,
                cols: (DRAWER_COLS - 4) as u32,
                rows: 1,
            },
            HudColor::Gray,
        ));
    }
    fn write_rail(&mut self, rail: &[(Group, HudBox)], active: Group, searching: bool) {
        let root_focus = self.menu.page() == Some(PageId::Root) && !searching;
        for &(g, bx) in rail {
            let is_active = !searching && g == active;
            let is_hover = self.menu.drawer.hover_group == Some(g);
            let unavail = group_unavailable(g, self.m, self.v).is_some();
            if is_active {
                self.paint.fills.push((bx, HudFill::Cyan));
                self.paint.borders.push(HudBorder {
                    box_: bx,
                    edges: BORDER_LEFT,
                    color: if root_focus {
                        HudColor::Amber
                    } else {
                        HudColor::Cyan
                    },
                });
            } else if is_hover {
                self.paint.fills.push((bx, HudFill::Card));
            }
            let prefix = if is_active && root_focus {
                " > "
            } else if is_diag_group(g) {
                "   "
            } else {
                "  "
            };
            let label = format!("{prefix}{}", rail_label(g));
            put_str(
                self.grid,
                bx.row as usize,
                bx.col as usize,
                &label,
                RAIL_W as usize,
            );
            let color = if unavail {
                HudColor::Gray
            } else if is_active && root_focus {
                HudColor::Amber
            } else if is_active {
                HudColor::Cyan
            } else {
                HudColor::White
            };
            self.paint.spans.push((bx, color));
        }

        // Collapsible `Diagnostics` toggle header.
        let expanded = diag_expanded(self.menu);
        let diag_label = if expanded {
            " [-] Diagnostics"
        } else {
            " [+] Diagnostics"
        };
        self.paint.fills.push((DIAG_TOGGLE_BOX, HudFill::Card));
        put_str(
            self.grid,
            DIAG_TOGGLE_BOX.row as usize,
            DIAG_TOGGLE_BOX.col as usize,
            diag_label,
            RAIL_W as usize,
        );
        self.paint.spans.push((
            DIAG_TOGGLE_BOX,
            if expanded {
                HudColor::Cyan
            } else {
                HudColor::Gray
            },
        ));
    }

    fn write_controls(
        &mut self,
        entries: &[Entry],
        active: Group,
        searching: bool,
        top: usize,
        visible: usize,
    ) {
        let mut hdr = if searching {
            format!("MATCHES ({})", entries.len())
        } else {
            active.name().to_ascii_uppercase()
        };
        if entries.len() > DRAWER_LIST_ROWS {
            let sel = self.menu.selected().min(entries.len().saturating_sub(1));
            let _ = write!(hdr, "  {}/{}", sel + 1, entries.len());
        }
        put_str(self.grid, BODY_ROW, CTRL_COL + 2, &hdr, CTRL_W - 2);
        self.paint.spans.push((
            HudBox {
                col: CTRL_COL as u32,
                row: BODY_ROW as u32,
                cols: CTRL_W as u32,
                rows: 1,
            },
            HudColor::Cyan,
        ));

        if searching && entries.is_empty() {
            put_str(
                self.grid,
                LIST_START_ROW,
                CTRL_COL + 2,
                "no match",
                CTRL_W - 2,
            );
            self.paint.spans.push((entry_row_box(0), HudColor::Gray));
            return;
        }

        let ctrl_focus = searching || self.menu.page() != Some(PageId::Root);
        let sel = self.menu.selected().min(entries.len().saturating_sub(1));
        for vis in 0..visible {
            let idx = top + vis;
            let e = &entries[idx];
            let row = LIST_START_ROW + vis;
            let selected = ctrl_focus && idx == sel;
            let hovered = self.menu.drawer.hover_entry == Some(idx);
            let row_bx = entry_row_box(vis);
            if selected {
                self.paint.fills.push((row_bx, HudFill::Card));
            } else if hovered {
                self.paint.fills.push((row_bx, HudFill::Slate));
            }

            let unavail = e.available(self.m, self.v).err();
            let mark = if selected { "> " } else { "  " };
            let label = format!("{mark}{}", e.label);
            put_str(self.grid, row, CTRL_COL, &label, LABEL_W);
            let label_color = if unavail.is_some() {
                HudColor::Gray
            } else if selected {
                HudColor::Amber
            } else {
                HudColor::White
            };
            self.paint.spans.push((
                HudBox {
                    col: CTRL_COL as u32,
                    row: row as u32,
                    cols: LABEL_W as u32,
                    rows: 1,
                },
                label_color,
            ));

            self.write_widget(e, row, vis, selected, unavail);
        }
    }

    fn write_widget(
        &mut self,
        e: &Entry,
        row: usize,
        vis: usize,
        selected: bool,
        unavail: Option<&'static str>,
    ) {
        let widget_bx = HudBox {
            col: VAL_COL as u32,
            row: row as u32,
            cols: VAL_W as u32,
            rows: 1,
        };
        if let Some(why) = unavail {
            put_str_right(self.grid, row, VAL_COL, VAL_W, why);
            self.paint.spans.push((widget_bx, HudColor::Gray));
            return;
        }
        if e.is_number() {
            if selected && self.menu.editing() {
                let val = format!("< {} >", e.number_words(self.m, self.v));
                put_str_right(self.grid, row, VAL_COL, VAL_W, &val);
                self.paint.spans.push((widget_bx, HudColor::Amber));
                return;
            }
            let bar = numeric_bar_box(vis);
            let frac = number_fraction(e, self.m, self.v);
            let filled = ((frac * BAR_COLS as f32).round() as u32).min(BAR_COLS);
            self.paint.fills.push((bar, HudFill::Slate));
            if filled > 0 {
                self.paint.fills.push((
                    HudBox {
                        col: bar.col,
                        row: bar.row,
                        cols: filled,
                        rows: 1,
                    },
                    HudFill::Cyan,
                ));
            }
            self.paint.borders.push(HudBorder {
                box_: bar,
                edges: BORDER_TOP | BORDER_RIGHT | BORDER_BOTTOM | BORDER_LEFT,
                color: if selected {
                    HudColor::Amber
                } else {
                    HudColor::Slate
                },
            });
            let val = e.number_words(self.m, self.v);
            put_str_right(self.grid, row, (BAR_COL + BAR_COLS + 1) as usize, 6, &val);
            self.paint.spans.push((
                HudBox {
                    col: BAR_COL + BAR_COLS + 1,
                    row: row as u32,
                    cols: 6,
                    rows: 1,
                },
                if selected {
                    HudColor::Amber
                } else {
                    HudColor::Cyan
                },
            ));
            return;
        }
        match classify_widget(e, self.m, self.v) {
            Widget::Bool(on) => {
                let label = if on { "[ ON ]" } else { "[ OFF ]" };
                let pill_w = label.len();
                let pill_col = VAL_COL + VAL_W - pill_w;
                let keys = e.keys();
                let key_room = pill_col.saturating_sub(VAL_COL + 1);
                if !keys.is_empty() && keys.len() <= key_room {
                    let (kcol, klen) = put_str_right(self.grid, row, VAL_COL, key_room, &keys);
                    self.paint.spans.push((
                        HudBox {
                            col: kcol as u32,
                            row: row as u32,
                            cols: klen as u32,
                            rows: 1,
                        },
                        HudColor::Gray,
                    ));
                }
                let pill = HudBox {
                    col: pill_col as u32,
                    row: row as u32,
                    cols: pill_w as u32,
                    rows: 1,
                };
                self.paint
                    .fills
                    .push((pill, if on { HudFill::Green } else { HudFill::Slate }));
                put_str(self.grid, row, pill_col, label, pill_w);
                self.paint
                    .spans
                    .push((pill, if on { HudColor::White } else { HudColor::Gray }));
            }
            Widget::Cycle(val) => {
                let cut = cut_str(&val, VAL_W);
                let (txt_col, txt_len) = put_str_right(self.grid, row, VAL_COL, VAL_W, &cut);
                let pill_col = txt_col.saturating_sub(1).max(VAL_COL);
                let pill_w = (txt_col + txt_len) - pill_col;
                let pill = HudBox {
                    col: pill_col as u32,
                    row: row as u32,
                    cols: pill_w as u32,
                    rows: 1,
                };
                self.paint.fills.push((pill, HudFill::Card));
                self.paint.spans.push((
                    pill,
                    if selected {
                        HudColor::Amber
                    } else {
                        HudColor::Cyan
                    },
                ));
            }
            Widget::Action => {
                const LABEL: &str = "[ Run ]";
                let pill_w = LABEL.len();
                let pill_col = VAL_COL + VAL_W - pill_w;
                let keys = e.keys();
                let key_room = pill_col.saturating_sub(VAL_COL + 1);
                if !keys.is_empty() && keys.len() <= key_room {
                    let (kcol, klen) = put_str_right(self.grid, row, VAL_COL, key_room, &keys);
                    self.paint.spans.push((
                        HudBox {
                            col: kcol as u32,
                            row: row as u32,
                            cols: klen as u32,
                            rows: 1,
                        },
                        HudColor::Gray,
                    ));
                }
                let pill = HudBox {
                    col: pill_col as u32,
                    row: row as u32,
                    cols: pill_w as u32,
                    rows: 1,
                };
                self.paint.fills.push((pill, HudFill::Card));
                put_str(self.grid, row, pill_col, LABEL, pill_w);
                self.paint.spans.push((
                    pill,
                    if selected {
                        HudColor::Amber
                    } else {
                        HudColor::White
                    },
                ));
            }
        }
    }
}

/// Processes pointer hover, clicks and numeric-bar dragging inside the left-docked settings
/// drawer.
pub fn pointer_step(
    menu: &mut Menu,
    input: &svet_app::Input,
    m: &Modes,
    v: &RunView,
    size: [u32; 2],
) -> Vec<Activated> {
    let mut acts = Vec::new();
    if !menu.is_drawer() {
        return acts;
    }
    let panel = Panel::drawer(size[0], size[1]);
    let cell_px = (8 * panel.scale).max(1) as f32;
    let rail = rail_tabs(menu);
    let entries = right_entries(menu, m, v);
    let top = list_top(menu, entries.len());
    let visible = entries.len().saturating_sub(top).min(DRAWER_LIST_ROWS);

    let pos = input.cursor_pos();
    let cell = pos.map(|p| {
        (
            (p[0].max(0.0) / cell_px) as u32,
            (p[1].max(0.0) / cell_px) as u32,
        )
    });
    menu.drawer.hover_group = cell.and_then(|(cx, cy)| {
        rail.iter()
            .find(|(_, bx)| bx.contains(cx, cy))
            .map(|(g, _)| *g)
    });
    menu.drawer.hover_entry = cell.and_then(|(cx, cy)| {
        (0..visible)
            .find(|&vis| entry_row_box(vis).contains(cx, cy))
            .map(|vis| top + vis)
    });

    if input.clicked(svet_app::MouseButton::Left)
        && let (Some(p), Some((cx, cy))) = (pos, cell)
    {
        if CLOSE_BTN_BOX.contains(cx, cy) {
            menu.close();
            return acts;
        }
        if DIAG_TOGGLE_BOX.contains(cx, cy) {
            menu.drawer.diag_open = !menu.drawer.diag_open;
            return acts;
        }
        if let Some(g) = menu.drawer.hover_group {
            menu.select_group(g);
            return acts;
        }
        if let Some(idx) = menu.drawer.hover_entry
            && let Some(e) = entries.get(idx)
        {
            let vis = idx - top;
            menu.focus_drawer_entry(active_group(menu), idx);
            if let Err(why) = e.available(m, v) {
                acts.push(Activated::Refused(why));
                return acts;
            }
            if e.is_number() {
                let bar = numeric_bar_box(vis);
                if bar.contains(cx, cy) {
                    menu.drawer.scrub = Some(idx);
                    let frac = (p[0] - bar.col as f32 * cell_px) / (bar.cols as f32 * cell_px);
                    acts.extend(scrub_activations(e, m, v, frac));
                } else {
                    match e.kind {
                        EntryKind::Toggle(t) => acts.push(Activated::Step(t, 1)),
                        EntryKind::Action(a) => acts.push(Activated::Action(a.act.signed(1))),
                    }
                }
                return acts;
            }
            match e.kind {
                EntryKind::Toggle(t) => acts.push(Activated::Toggle(t)),
                EntryKind::Action(a) => acts.push(Activated::Action(a.act)),
            }
            return acts;
        }
    }

    if input.button_held(svet_app::MouseButton::Left) {
        if let (Some(idx), Some(p)) = (menu.drawer.scrub, pos)
            && let Some(e) = entries.get(idx)
            && e.is_number()
        {
            let bar = numeric_bar_box(idx.saturating_sub(top));
            let frac = (p[0] - bar.col as f32 * cell_px) / (bar.cols as f32 * cell_px);
            acts.extend(scrub_activations(e, m, v, frac));
        }
    } else {
        menu.drawer.scrub = None;
    }

    acts
}
