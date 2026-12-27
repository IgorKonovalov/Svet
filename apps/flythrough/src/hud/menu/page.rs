//! The menu's state: a stack of pages with a selection each, the palette's filter, and the
//! edit mode of a number (`Enter` on it; the arrows step it, `Enter` or `Esc` leave). A page
//! is a list of rows built from the key tables when it is shown, so its values are live.

use super::filter::{palette, palette_items};
use super::palette::{
    DOUBLE_CLICK_MS, DRAG_THRESHOLD_PX, DragSource, DragState, GRID_CARD_COLS, GRID_CARD_ROWS,
    PLACE_BTN_BOX, PaletteState, PaletteTab, SEARCH_BOX, cell_of_px, hit_belt_slot, hit_card,
    option_activation, option_buttons,
};
use super::write::Panel;
use super::{Entry, EntryKind, FIXED_ROWS, Group, RunView, entries, group_entries};
use crate::entities::belt::Item;
use crate::hud::Modes;
use crate::toggles::{Act, Toggle};
use svet_app::{Input, MouseButton};

/// A page of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageId {
    /// The groups, one row each.
    Root,
    /// One group's entries.
    Group(Group),
    /// Every entry of every group with its binds, under the fixed keys (`F1`).
    Keys,
    /// Pointer-driven Unified Asset Palette (`B` or `` ` ``, ADR-0140): category tabs
    /// (`All`, `Entities`, `Structures`, `Lights & Props`), 3D-icon card grid, asset-scoped
    /// search, contextual inspector options and drag-and-drop onto the 9-slot Cyan belt.
    Palette,
}

/// One row of a page.
#[derive(Clone, Copy, Debug)]
pub enum Row {
    /// A group on the root page: `Enter` opens it.
    Group(Group),
    /// An entry: `Enter` flips or runs it.
    Entry(Entry),
    /// A row that only shows: the Keys page's fixed keys (binds, what they do) and its group
    /// headers (a group, no binds).
    Fixed(&'static str, &'static str),
    Header(Group),
    /// A chooser's entry, an entity or a structure, drawn on [`ITEM_LINES`] lines: `Enter`
    /// hands it to placement mode, a digit puts it in that belt slot.
    Item(Item),
}

/// The lines an entry of the chooser takes: its words and its clips beside a 4 x 4 cell tile.
pub const ITEM_LINES: usize = 4;

impl Row {
    /// Whether the selection can rest on the row.
    pub fn selectable(&self) -> bool {
        matches!(self, Self::Group(_) | Self::Entry(_) | Self::Item(_))
    }
}

/// What the menu hands the run to do: a toggle's flip, an action (a number's step of an
/// action is its [`Act::signed`]), a toggle's number stepped up (`1`) or down (`-1`), or the
/// reason an unavailable entry did nothing.
#[derive(Clone, Copy)]
pub enum Activated {
    Toggle(&'static Toggle),
    Action(Act),
    Step(&'static Toggle, i32),
    Refused(&'static str),
    /// A chooser's `Enter` on `item`: into the belt's selected slot (or the slot that holds
    /// it selected), the menu closed, placement mode on.
    Choose {
        item: Item,
    },
    /// A digit on a chooser's `item`: into belt slot `slot` (0-based), the menu staying open.
    Assign {
        item: Item,
        slot: usize,
    },
    /// Swaps belt slots `a` and `b` (0-based) from a slot-to-slot drag while keeping the
    /// palette open.
    SwapSlots {
        a: usize,
        b: usize,
    },
    /// Clears belt slot `slot` (0-based) when dragged outside the belt.
    ClearSlot {
        slot: usize,
    },
}

impl std::fmt::Debug for Activated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Toggle(t) => write!(f, "Toggle({})", t.name),
            Self::Action(a) => write!(f, "Action({a:?})"),
            Self::Step(t, d) => write!(f, "Step({}, {d})", t.name),
            Self::Refused(why) => write!(f, "Refused({why})"),
            Self::Choose { item } => write!(f, "Choose({item:?})"),
            Self::Assign { item, slot } => write!(f, "Assign({item:?}, slot {slot})"),
            Self::SwapSlots { a, b } => write!(f, "SwapSlots({a}, {b})"),
            Self::ClearSlot { slot } => write!(f, "ClearSlot({slot})"),
        }
    }
}

/// One step of the menu's input, as `route` reads it from the keys, the wheel, the clicks and
/// the pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuInput {
    Up,
    Down,
    Left,
    Right,
    /// `Enter`, the left click, the pad's `South`.
    Activate,
    /// `Esc`, the right click, the pad's `East`: the filter, then the page, then the menu.
    Back,
    /// `Tab` (and the pad's `Start`): opens the root, or from the Keys page shows the root, or
    /// closes.
    Menu,
    /// `F1`: opens the Keys page, or closes it.
    Keys,
    /// A typed letter, digit, space or `-`.
    Type(char),
    /// `Backspace`: the filter's last letter.
    Erase,
    /// `/` while on the Asset Palette: focuses the search input so digits filter names.
    FocusSearch,
    /// `` ` `` while open: toggles the Unified Asset Palette.
    Entities,
    /// Wheel lines, positive away from the user (up the list).
    Scroll(i32),
}

/// The menu: closed, or a stack of open pages with a selection each, and the filter typed on
/// top of them (with its own selection).
#[derive(Clone, Debug, Default)]
pub struct Menu {
    stack: Vec<(PageId, usize)>,
    filter: String,
    found: usize,
    /// Whether the selected number is being edited.
    edit: bool,
    /// The arrow held in the edit mode: its direction, when it was pressed (the run's clock,
    /// ms) and the repeats it has given (`route::step_at`).
    pub(crate) hold: Option<(i32, f64, u32)>,
    /// Unified Asset Palette category tab, hover, search focus and pointer drag state.
    pub palette: PaletteState,
    /// Left-docked `Tab` settings drawer hover, Diagnostics collapse and numeric-bar scrub state.
    pub drawer: super::drawer::DrawerState,
}

impl Menu {
    pub fn is_open(&self) -> bool {
        !self.stack.is_empty()
    }

    /// Whether the left-docked `Tab` settings drawer (`Root` or `Group`) is open.
    pub fn is_drawer(&self) -> bool {
        matches!(self.page(), Some(PageId::Root | PageId::Group(_)))
    }

    /// Switches the left-docked drawer directly to `group`'s controls column (clearing any
    /// search filter and keeping `Root` underneath so `Esc` steps back cleanly).
    pub fn select_group(&mut self, group: Group) {
        self.filter.clear();
        self.found = 0;
        self.edit = false;
        self.hold = None;
        self.drawer.scrub = None;
        let at = Group::ALL.iter().position(|&x| x == group).unwrap_or(0);
        self.stack.clear();
        self.stack.push((PageId::Root, at));
        self.stack.push((PageId::Group(group), 0));
    }

    /// Focuses entry `idx` inside the right controls column of the settings drawer.
    pub fn focus_drawer_entry(&mut self, group: Group, idx: usize) {
        if !self.filter.is_empty() {
            self.found = idx;
            return;
        }
        if self.page() != Some(PageId::Group(group)) {
            let at = Group::ALL.iter().position(|&x| x == group).unwrap_or(0);
            self.stack.clear();
            self.stack.push((PageId::Root, at));
            self.stack.push((PageId::Group(group), idx));
        } else if let Some(top) = self.stack.last_mut() {
            top.1 = idx;
        }
    }

    /// The page shown, under the filter when one is typed.
    pub fn page(&self) -> Option<PageId> {
        self.stack.last().map(|&(p, _)| p)
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Whether a number is being edited: the arrows step it.
    pub fn editing(&self) -> bool {
        self.edit
    }

    /// Opens the Unified Asset Palette on category `tab` with `selected` highlighted.
    pub fn open_palette(&mut self, tab: PaletteTab, selected: usize) {
        self.close();
        self.palette.reset(tab);
        self.stack.push((PageId::Palette, selected));
    }

    /// Opens the Unified Asset Palette on `PaletteTab::Entities` with `selected` highlighted.
    pub fn open_entities(&mut self, selected: usize) {
        self.open_palette(PaletteTab::Entities, selected);
    }

    /// Opens the Unified Asset Palette on `PaletteTab::Structures` with `selected` highlighted.
    pub fn open_structures(&mut self, selected: usize) {
        self.open_palette(PaletteTab::Structures, selected);
    }

    /// Whether the Unified Asset Palette is currently open.
    pub fn choosing(&self) -> bool {
        self.page() == Some(PageId::Palette)
    }

    /// Floating `DragSprite` while dragging an asset card or belt slot inside the palette.
    pub fn drag_sprite(&self, m: &Modes, scale: u32) -> Option<svet_render::hud::DragSprite> {
        if self.page() != Some(PageId::Palette) {
            return None;
        }
        self.palette.drag_sprite(m, scale)
    }

    /// The selected row shown at `m` and `v`, when one is.
    pub fn selected_row(&self, m: &Modes, v: &RunView) -> Option<Row> {
        let picks: Vec<Row> = self
            .rows(m, v)
            .into_iter()
            .filter(Row::selectable)
            .collect();
        let s = self.selected().min(picks.len().saturating_sub(1));
        picks.get(s).copied()
    }

    /// Opens the menu on `page`, with no filter: a group's page over the root, so `Esc` goes
    /// back to it; the root, Keys or Palette alone.
    pub fn open_at(&mut self, page: PageId) {
        self.close();
        if page == PageId::Palette {
            self.palette.reset(PaletteTab::All);
        }
        if matches!(page, PageId::Root | PageId::Group(_)) {
            self.drawer.diag_open = matches!(
                page,
                PageId::Group(g) if super::drawer::is_diag_group(g)
            );
        }
        if let PageId::Group(g) = page {
            let at = Group::ALL.iter().position(|&x| x == g).unwrap_or(0);
            self.stack.push((PageId::Root, at));
        }
        self.stack.push((page, 0));
    }

    pub fn close(&mut self) {
        self.stack.clear();
        self.filter.clear();
        self.found = 0;
        self.edit = false;
        self.hold = None;
        self.palette.drag = None;
        self.palette.hover_card = None;
        self.palette.hover_slot = None;
        self.palette.search_focused = false;
        self.drawer.hover_group = None;
        self.drawer.hover_entry = None;
        self.drawer.scrub = None;
    }

    /// The rows shown at `m` and `v`: on [`PageId::Palette`] always the asset-scoped filtered
    /// items (never settings); elsewhere the settings palette when a filter is typed, else the
    /// page's rows; none while closed.
    pub fn rows(&self, m: &Modes, v: &RunView) -> Vec<Row> {
        if self.page() == Some(PageId::Palette) {
            return palette_items(self.palette.tab, &self.filter, m)
                .into_iter()
                .map(Row::Item)
                .collect();
        }
        if !self.filter.is_empty() {
            return palette(&self.filter, m, v)
                .into_iter()
                .map(Row::Entry)
                .collect();
        }
        match self.page() {
            None => Vec::new(),
            Some(PageId::Root) => Group::ALL.into_iter().map(Row::Group).collect(),
            Some(PageId::Group(g)) => group_entries(g).map(Row::Entry).collect(),
            Some(PageId::Palette) => unreachable!("handled above"),
            Some(PageId::Keys) => {
                let mut rows: Vec<Row> = FIXED_ROWS
                    .iter()
                    .map(|&(keys, does)| Row::Fixed(keys, does))
                    .collect();
                for g in Group::ALL {
                    rows.push(Row::Header(g));
                    rows.extend(entries().filter(|e| e.group == g).map(Row::Entry));
                }
                rows
            }
        }
    }

    /// The selection among the selectable rows shown.
    pub fn selected(&self) -> usize {
        if self.page() == Some(PageId::Palette) || self.filter.is_empty() {
            self.stack.last().map_or(0, |&(_, s)| s)
        } else {
            self.found
        }
    }

    fn select(&mut self, s: usize) {
        if self.page() == Some(PageId::Palette) {
            if let Some(top) = self.stack.last_mut() {
                top.1 = s;
            }
            let row = s / GRID_CARD_COLS;
            if row < self.palette.scroll_row {
                self.palette.scroll_row = row;
            } else if row >= self.palette.scroll_row + GRID_CARD_ROWS {
                self.palette.scroll_row = row + 1 - GRID_CARD_ROWS;
            }
        } else if !self.filter.is_empty() {
            self.found = s;
        } else if let Some(top) = self.stack.last_mut() {
            top.1 = s;
        }
    }

    /// Processes pointer hover, click, double-click and drag-and-drop on `PageId::Palette`.
    pub fn pointer_step(
        &mut self,
        input: &Input,
        m: &Modes,
        size: [u32; 2],
        now_ms: f64,
    ) -> Vec<Activated> {
        let mut acts = Vec::new();
        if self.page() != Some(PageId::Palette) {
            return acts;
        }
        let panel = Panel::of(size[0], size[1]);
        let items = palette_items(self.palette.tab, &self.filter, m);
        let sel_item = items
            .get(self.selected().min(items.len().saturating_sub(1)))
            .copied();

        let pos = input.cursor_pos();
        let (hover_card, hover_slot, local_cell) = match pos {
            Some(p) => {
                let (wx, wy) = cell_of_px(p, panel);
                let slot = hit_belt_slot(panel, wx, wy);
                let local = if wx >= panel.col as u32 && wy >= panel.row as u32 {
                    Some((wx - panel.col as u32, wy - panel.row as u32))
                } else {
                    None
                };
                let card = local
                    .and_then(|(px, py)| hit_card(self.palette.scroll_row, items.len(), px, py));
                (card, slot, local)
            }
            None => (None, None, None),
        };
        self.palette.hover_card = hover_card;
        self.palette.hover_slot = hover_slot;

        if input.clicked(MouseButton::Left)
            && let Some(p) = pos
        {
            if let Some((px, py)) = local_cell {
                if SEARCH_BOX.contains(px, py) {
                    self.palette.search_focused = true;
                    self.palette.last_click = None;
                    return acts;
                }
                self.palette.search_focused = false;
                if let Some(tab) = PaletteTab::ALL
                    .into_iter()
                    .find(|t| t.box_().contains(px, py))
                {
                    self.palette.tab = tab;
                    self.palette.scroll_row = 0;
                    self.palette.last_click = None;
                    self.select(0);
                    return acts;
                }
                if PLACE_BTN_BOX.contains(px, py) {
                    self.palette.last_click = None;
                    if let Some(item) = sel_item {
                        acts.push(Activated::Choose { item });
                    }
                    return acts;
                }
                if let Some(item) = sel_item
                    && let Some((opt, _)) = option_buttons(item)
                        .into_iter()
                        .find(|(_, bx)| bx.contains(px, py))
                {
                    self.palette.last_click = None;
                    if let Some(act) = option_activation(opt) {
                        acts.push(act);
                    }
                    return acts;
                }
            } else {
                self.palette.search_focused = false;
            }
            if let Some(idx) = hover_card
                && let Some(&item) = items.get(idx)
            {
                let double = self
                    .palette
                    .last_click
                    .is_some_and(|(prev, at)| prev == item && now_ms - at <= DOUBLE_CLICK_MS);
                self.select(idx);
                if double {
                    self.palette.last_click = None;
                    self.palette.drag = None;
                    acts.push(Activated::Choose { item });
                } else {
                    self.palette.last_click = Some((item, now_ms));
                    self.palette.drag = Some(DragState {
                        source: DragSource::Card(item),
                        start_px: p,
                        current_px: p,
                        active: false,
                    });
                }
                return acts;
            }
            self.palette.last_click = None;
            if let Some(slot) = hover_slot {
                if let Some(slot_item) = m.walkers.belt.slots[slot] {
                    self.palette.drag = Some(DragState {
                        source: DragSource::BeltSlot(slot, slot_item),
                        start_px: p,
                        current_px: p,
                        active: false,
                    });
                } else if let Some(item) = sel_item {
                    acts.push(Activated::Assign { item, slot });
                }
                return acts;
            }
        }

        if input.button_held(MouseButton::Left) {
            if let (Some(d), Some(p)) = (self.palette.drag.as_mut(), pos) {
                d.current_px = p;
                let dist = (p[0] - d.start_px[0]).hypot(p[1] - d.start_px[1]);
                if dist >= DRAG_THRESHOLD_PX {
                    d.active = true;
                }
            }
        } else if let Some(d) = self.palette.drag.take() {
            if d.active {
                match d.source {
                    DragSource::Card(item) => {
                        if let Some(slot) = hover_slot {
                            acts.push(Activated::Assign { item, slot });
                        }
                    }
                    DragSource::BeltSlot(from, _) => match hover_slot {
                        Some(to) if to != from => {
                            acts.push(Activated::SwapSlots { a: from, b: to });
                        }
                        Some(_) => {}
                        None => acts.push(Activated::ClearSlot { slot: from }),
                    },
                }
            } else if let DragSource::BeltSlot(slot, _) = d.source
                && hover_slot == Some(slot)
                && let Some(item) = sel_item
            {
                acts.push(Activated::Assign { item, slot });
            }
        }
        acts
    }

    /// Takes one input at `m` and `v`; gives what the run does, if anything.
    pub fn input(&mut self, i: MenuInput, m: &Modes, v: &RunView) -> Option<Activated> {
        match i {
            MenuInput::Menu => {
                match self.page() {
                    None | Some(PageId::Keys) => self.open_at(PageId::Root),
                    Some(_) => self.close(),
                }
                return None;
            }
            MenuInput::Keys => {
                match self.page() {
                    Some(PageId::Keys) => self.close(),
                    _ => self.open_at(PageId::Keys),
                }
                return None;
            }
            _ if !self.is_open() => return None,
            MenuInput::FocusSearch => {
                if self.page() == Some(PageId::Palette) {
                    self.palette.search_focused = true;
                }
                return None;
            }
            MenuInput::Entities => {
                if self.page() == Some(PageId::Palette) {
                    self.close();
                } else {
                    self.open_palette(PaletteTab::All, 0);
                }
                return None;
            }
            MenuInput::Type('b')
                if self.page() == Some(PageId::Palette)
                    && !self.palette.search_focused
                    && self.filter.is_empty() =>
            {
                self.close();
                return None;
            }
            MenuInput::Type(c)
                if self.page() == Some(PageId::Palette)
                    && !self.palette.search_focused
                    && ('1'..='9').contains(&c) =>
            {
                let slot = usize::from(c as u8 - b'1');
                let items = palette_items(self.palette.tab, &self.filter, m);
                let idx = self
                    .palette
                    .hover_card
                    .filter(|&i| i < items.len())
                    .unwrap_or_else(|| self.selected().min(items.len().saturating_sub(1)));
                return items.get(idx).map(|&item| Activated::Assign { item, slot });
            }
            _ => {}
        }
        let rows = self.rows(m, v);
        let picks: Vec<Row> = rows.into_iter().filter(Row::selectable).collect();
        let n = picks.len();
        let s = self.selected().min(n.saturating_sub(1));
        if self.edit {
            let number = match picks.get(s) {
                Some(Row::Entry(e)) if e.is_number() => Some(*e),
                _ => None,
            };
            match (i, number) {
                (MenuInput::Up | MenuInput::Down, Some(e)) => {
                    let d = if i == MenuInput::Up { 1 } else { -1 };
                    return Some(match e.kind {
                        EntryKind::Toggle(t) => Activated::Step(t, d),
                        EntryKind::Action(a) => Activated::Action(a.act.signed(d)),
                    });
                }
                (MenuInput::Activate | MenuInput::Back, _) => {
                    self.edit = false;
                    self.hold = None;
                    return None;
                }
                _ => {
                    // Anything else leaves the mode and then does what it does on the page.
                    self.edit = false;
                    self.hold = None;
                }
            }
        }
        match i {
            MenuInput::Up => self.select(s.saturating_sub(1)),
            MenuInput::Down => self.select((s + 1).min(n.saturating_sub(1))),
            MenuInput::Scroll(lines) => {
                let to = s as i64 - i64::from(lines);
                self.select(to.clamp(0, n.saturating_sub(1) as i64) as usize);
            }
            MenuInput::Activate | MenuInput::Right => match picks.get(s) {
                Some(Row::Group(g)) => self.stack.push((PageId::Group(*g), 0)),
                Some(Row::Item(item)) if i == MenuInput::Activate => {
                    return Some(Activated::Choose { item: *item });
                }
                Some(Row::Item(_)) if i == MenuInput::Right => {
                    self.select((s + 1).min(n.saturating_sub(1)));
                }
                Some(Row::Entry(e)) if i == MenuInput::Activate => {
                    if let Err(why) = e.available(m, v) {
                        return Some(Activated::Refused(why));
                    }
                    if e.is_number() {
                        self.edit = true;
                        return None;
                    }
                    return Some(match e.kind {
                        EntryKind::Toggle(t) => Activated::Toggle(t),
                        EntryKind::Action(a) => Activated::Action(a.act),
                    });
                }
                _ => {}
            },
            MenuInput::Back => self.back(),
            MenuInput::Left => {
                if self.page() == Some(PageId::Palette) {
                    self.select(s.saturating_sub(1));
                } else if self.filter.is_empty() && self.stack.len() > 1 {
                    self.stack.pop();
                }
            }
            MenuInput::Type(c) => {
                self.filter.push(c);
                self.found = 0;
                if self.page() == Some(PageId::Palette) {
                    self.palette.scroll_row = 0;
                    self.select(0);
                }
            }
            MenuInput::Erase => {
                self.filter.pop();
                self.found = 0;
                if self.page() == Some(PageId::Palette) {
                    self.palette.scroll_row = 0;
                    self.select(0);
                }
            }
            MenuInput::Menu | MenuInput::Keys | MenuInput::Entities | MenuInput::FocusSearch => {}
        }
        None
    }

    /// `Esc`: cancels active drag or search focus, else clears the filter, else goes back a
    /// page, else closes.
    fn back(&mut self) {
        if self.palette.drag.take().is_some() {
            return;
        }
        if self.palette.search_focused {
            self.palette.search_focused = false;
            return;
        }
        if !self.filter.is_empty() {
            self.filter.clear();
            self.found = 0;
            self.palette.scroll_row = 0;
        } else {
            self.stack.pop();
        }
    }
}
