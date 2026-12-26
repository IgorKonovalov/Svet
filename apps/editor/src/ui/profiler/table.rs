//! Collapsible, sortable hierarchical scope table for the selected profiler frame
//! (Plan 0171 Phase 3, ADR-0126): `Scope`, `Total ms`, `Self ms`, `% Frame`, `Calls`, `Allocs`,
//! with bidirectional highlight/scroll sync against the mini-timeline, cached scope tree
//! construction, and `ScrollArea::show_rows` viewport virtualization.

use egui::{Color32, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2, vec2};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use svet_runtime::profiler::{ProfilerFrame, ScopeCategory};

/// Height of one virtualized scope table row in logical points.
const ROW_H: f32 = 17.0;
/// Width of the inline per-row copy-scope-name button in logical points.
const COPY_BTN_W: f32 = 22.0;
/// Horizontal spacing between scope table columns in logical points.
const COL_SPACING: f32 = 2.0;

/// Formats the five right-aligned fixed-width numeric cells (`Total ms`, `Self ms`, `% Frame`,
/// `Calls`, `Allocs`) for one scope row so digits stay tabular across `0.00..999.99` ms
/// (Plan 0186).
pub fn format_scope_numbers(
    total_ms: f32,
    self_ms: f32,
    pct_frame: f32,
    calls: u32,
    allocs: Option<u64>,
) -> [String; 5] {
    [
        format!("{total_ms:>6.2}"),
        format!("{self_ms:>6.2}"),
        format!("{pct_frame:>5.1}%"),
        format!("{calls:>5}"),
        allocs.map_or_else(|| "     -".to_owned(), |c| format!("{c:>6}")),
    ]
}

/// Stable scope identifier shared between the mini-timeline and hierarchical scope table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ScopeKey {
    /// Thread or GPU lane index (`PuffinScope::tid`).
    pub tid: u32,
    /// Full call path from the thread's outermost scope to this scope.
    pub path: Vec<String>,
}

impl ScopeKey {
    /// Leaf scope name (last element of [`Self::path`]).
    pub fn leaf(&self) -> &str {
        self.path.last().map_or("", String::as_str)
    }

    /// Breadcrumb path (`a / b / c`).
    pub fn breadcrumb(&self) -> String {
        self.path.join(" / ")
    }
}

/// Normalizes thread and GPU lane names for consistent display (`Main`, `svet bake`, `gpu`,
/// `gpu bake`).
pub fn display_thread_name(raw: &str) -> &str {
    match raw {
        "main" | "Main" | "Main thread" => "Main",
        other => other,
    }
}

/// Sortable columns of the scope table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortColumn {
    Scope,
    #[default]
    TotalMs,
    SelfMs,
    PctFrame,
    Calls,
    Allocs,
}

impl SortColumn {
    /// All columns in left-to-right header order.
    pub const ALL: [Self; 6] = [
        Self::Scope,
        Self::TotalMs,
        Self::SelfMs,
        Self::PctFrame,
        Self::Calls,
        Self::Allocs,
    ];

    /// Column header text.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Scope => "Scope",
            Self::TotalMs => "Total ms",
            Self::SelfMs => "Self ms",
            Self::PctFrame => "% Frame",
            Self::Calls => "Calls",
            Self::Allocs => "Allocs",
        }
    }

    /// Default sort direction when first clicking this column (`true` = descending).
    pub const fn default_desc(self) -> bool {
        !matches!(self, Self::Scope)
    }
}

/// Display layout for the scope table: collapsible call hierarchy or flat hot list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableMode {
    /// Collapsible parent->child call tree; roots and siblings sorted by [`SortColumn`].
    #[default]
    Hierarchy,
    /// Flat hot list across all depths sorted globally by [`SortColumn`].
    FlatList,
}

/// One aggregated scope node for a single frame.
#[derive(Clone, Debug)]
pub struct ScopeNode {
    pub key: ScopeKey,
    pub thread: String,
    pub location: Option<String>,
    pub cat: ScopeCategory,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub calls: u32,
    pub total_ns: i64,
    pub self_ns: i64,
    pub total_ms: f32,
    pub self_ms: f32,
    pub pct_frame: f32,
    pub pct_parent: Option<f32>,
    pub allocs: Option<u64>,
}

/// Visible row snapshot recorded on each draw pass (for selection tests and click hit-testing).
#[derive(Clone, Debug)]
pub struct ScopeRowSummary {
    pub key: ScopeKey,
    pub name: String,
    pub location: Option<String>,
    pub depth: usize,
    pub total_ms: f32,
    pub self_ms: f32,
    pub pct_frame: f32,
    pub pct_parent: Option<f32>,
    pub calls: u32,
    pub allocs: Option<u64>,
    pub highlighted: bool,
    pub rect: Rect,
    pub copy_rect: Rect,
}

/// Persistent UI state for the sortable hierarchical scope table.
#[derive(Debug)]
pub struct ScopeTableState {
    pub sort_col: SortColumn,
    pub sort_desc: bool,
    pub mode: TableMode,
    pub collapsed: HashSet<ScopeKey>,
    pub last_header_rects: Vec<(SortColumn, Rect)>,
    pub last_visible_rows: Vec<ScopeRowSummary>,
    cache_key: Option<(u64, usize)>,
    cached_nodes: Vec<ScopeNode>,
}

impl Default for ScopeTableState {
    fn default() -> Self {
        Self {
            sort_col: SortColumn::TotalMs,
            sort_desc: true,
            mode: TableMode::Hierarchy,
            collapsed: HashSet::new(),
            last_header_rects: Vec::new(),
            last_visible_rows: Vec::new(),
            cache_key: None,
            cached_nodes: Vec::new(),
        }
    }
}

impl ScopeTableState {
    /// Selects a sort column (flipping direction if already active).
    pub fn toggle_sort(&mut self, col: SortColumn) {
        if self.sort_col == col {
            self.sort_desc = !self.sort_desc;
        } else {
            self.sort_col = col;
            self.sort_desc = col.default_desc();
        }
    }

    /// Expands every ancestor of `key` so it is guaranteed visible in [`TableMode::Hierarchy`].
    pub fn expand_ancestors(&mut self, key: &ScopeKey) {
        if key.path.len() <= 1 {
            return;
        }
        for len in 1..key.path.len() {
            self.collapsed.remove(&ScopeKey {
                tid: key.tid,
                path: key.path[..len].to_vec(),
            });
        }
    }

    /// Screen rect of the column header for `col` from the last draw pass.
    pub fn header_rect(&self, col: SortColumn) -> Option<Rect> {
        self.last_header_rects
            .iter()
            .find(|(c, _)| *c == col)
            .map(|(_, r)| *r)
    }

    fn ensure_nodes(&mut self, frame: &ProfilerFrame, threads: &[String]) {
        let key = (frame.index, frame.scopes.len());
        if self.cache_key != Some(key) {
            self.cached_nodes = build_scope_tree(frame, threads);
            self.cache_key = Some(key);
        }
    }
}

/// Builds the aggregated single-frame scope hierarchy from `frame.scopes` with zero string
/// allocations on repeated calls to the same `(tid, parent, name)` path.
pub fn build_scope_tree(frame: &ProfilerFrame, threads: &[String]) -> Vec<ScopeNode> {
    let mut nodes: Vec<ScopeNode> = Vec::new();
    let mut index: HashMap<(u32, Option<usize>, &str), usize> = HashMap::new();
    let mut stack: Vec<(u32, usize)> = Vec::new();
    let mut current_tid: Option<u32> = None;

    for s in &frame.scopes {
        if current_tid != Some(s.tid) {
            stack.clear();
            current_tid = Some(s.tid);
        }
        while stack.last().is_some_and(|&(d, _)| d >= s.depth) {
            stack.pop();
        }
        let parent = stack.last().map(|&(_, idx)| idx);
        let idx = match index.get(&(s.tid, parent, s.name.as_ref())) {
            Some(&existing) => existing,
            None => {
                let mut path = parent.map_or_else(Vec::new, |p| nodes[p].key.path.clone());
                path.push(s.name.to_string());
                let raw_thread = threads.get(s.tid as usize).map_or("Thread", String::as_str);
                let new_idx = nodes.len();
                nodes.push(ScopeNode {
                    key: ScopeKey { tid: s.tid, path },
                    thread: display_thread_name(raw_thread).to_owned(),
                    location: s.location.as_deref().map(str::to_owned),
                    cat: s.cat,
                    parent,
                    children: Vec::new(),
                    calls: 0,
                    total_ns: 0,
                    self_ns: 0,
                    total_ms: 0.0,
                    self_ms: 0.0,
                    pct_frame: 0.0,
                    pct_parent: None,
                    allocs: None,
                });
                if let Some(p) = parent {
                    nodes[p].children.push(new_idx);
                }
                index.insert((s.tid, parent, s.name.as_ref()), new_idx);
                new_idx
            }
        };
        if nodes[idx].location.is_none()
            && let Some(loc) = s.location.as_deref()
        {
            nodes[idx].location = Some(loc.to_owned());
        }
        let dur = (s.end_ns - s.start_ns).max(0);
        nodes[idx].calls += 1;
        nodes[idx].total_ns += dur;
        nodes[idx].self_ns += dur;
        if let Some(p) = parent {
            nodes[p].self_ns -= dur;
        }
        stack.push((s.depth, idx));
    }

    let frame_ms = if super::graph::is_idle_sleep_frame(frame) {
        super::graph::effective_frame_ms(frame)
    } else {
        frame
            .wall_ms
            .max(((frame.end_ns - frame.start_ns).max(0) as f64 / 1e6) as f32)
    }
    .max(1e-4);
    let main_root = nodes
        .iter()
        .position(|n| n.parent.is_none() && n.thread == "Main")
        .or_else(|| nodes.iter().position(|n| n.parent.is_none()));

    let parent_totals: Vec<i64> = nodes.iter().map(|n| n.total_ns).collect();
    for (i, n) in nodes.iter_mut().enumerate() {
        n.total_ms = (n.total_ns.max(0) as f64 / 1e6) as f32;
        n.self_ms = (n.self_ns.max(0) as f64 / 1e6) as f32;
        n.pct_frame = (n.total_ms / frame_ms) * 100.0;
        n.pct_parent = n.parent.and_then(|p| {
            let pt = parent_totals[p];
            (pt > 0).then(|| ((n.total_ns.max(0) as f64 / pt as f64) * 100.0) as f32)
        });
        if main_root == Some(i) {
            n.allocs = frame.allocs.map(|a| a.count);
        }
    }
    nodes
}

/// Orders `indices` in-place by `(sort_col, sort_desc)` with deterministic tie-breaking.
fn sort_indices(nodes: &[ScopeNode], indices: &mut [usize], col: SortColumn, desc: bool) {
    indices.sort_by(|&a, &b| {
        let (na, nb) = (&nodes[a], &nodes[b]);
        let primary = match col {
            SortColumn::Scope => na.key.leaf().cmp(nb.key.leaf()),
            SortColumn::TotalMs => na.total_ms.total_cmp(&nb.total_ms),
            SortColumn::SelfMs => na.self_ms.total_cmp(&nb.self_ms),
            SortColumn::PctFrame => na.pct_frame.total_cmp(&nb.pct_frame),
            SortColumn::Calls => na.calls.cmp(&nb.calls),
            SortColumn::Allocs => na.allocs.unwrap_or(0).cmp(&nb.allocs.unwrap_or(0)),
        };
        let ordered = if desc { primary.reverse() } else { primary };
        ordered
            .then_with(|| na.key.tid.cmp(&nb.key.tid))
            .then_with(|| na.key.path.cmp(&nb.key.path))
    });
}

/// Produces the flattened display order `(node_idx, indent_depth)` for `nodes` given `state`.
pub fn ordered_rows(nodes: &[ScopeNode], state: &ScopeTableState) -> Vec<(usize, usize)> {
    if nodes.is_empty() {
        return Vec::new();
    }
    match state.mode {
        TableMode::FlatList => {
            let mut all: Vec<usize> = (0..nodes.len()).collect();
            sort_indices(nodes, &mut all, state.sort_col, state.sort_desc);
            all.into_iter().map(|i| (i, 0)).collect()
        }
        TableMode::Hierarchy => {
            let mut roots: Vec<usize> = (0..nodes.len())
                .filter(|&i| nodes[i].parent.is_none())
                .collect();
            sort_indices(nodes, &mut roots, state.sort_col, state.sort_desc);
            let mut out = Vec::with_capacity(nodes.len());
            for r in roots {
                emit_subtree(nodes, r, 0, state, &mut out);
            }
            out
        }
    }
}

fn emit_subtree(
    nodes: &[ScopeNode],
    idx: usize,
    depth: usize,
    state: &ScopeTableState,
    out: &mut Vec<(usize, usize)>,
) {
    out.push((idx, depth));
    if state.collapsed.contains(&nodes[idx].key) || nodes[idx].children.is_empty() {
        return;
    }
    let mut kids = nodes[idx].children.clone();
    sort_indices(nodes, &mut kids, state.sort_col, state.sort_desc);
    for child in kids {
        emit_subtree(nodes, child, depth + 1, state, out);
    }
}

/// Formats a compact human-readable `tree.txt` from a single frame's scope hierarchy.
pub fn format_tree_text(frame: &ProfilerFrame, threads: &[String]) -> String {
    let nodes = build_scope_tree(frame, threads);
    let mut state = ScopeTableState {
        sort_col: SortColumn::SelfMs,
        sort_desc: true,
        mode: TableMode::Hierarchy,
        ..ScopeTableState::default()
    };
    let rows = ordered_rows(&nodes, &state);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "profiler tree: frame #{}, {} scopes, wall {:.3} ms",
        frame.index,
        nodes.len(),
        frame.wall_ms
    );
    out.push_str("   calls   total_ms    self_ms   %frame   allocs  scope\n");
    for (idx, depth) in rows {
        let n = &nodes[idx];
        let allocs = n.allocs.map_or_else(|| "-".to_owned(), |c| c.to_string());
        let _ = writeln!(
            out,
            "{:>8} {:>10.3} {:>10.3} {:>7.1}% {:>8}  [{}] {}{}",
            n.calls,
            n.total_ms,
            n.self_ms,
            n.pct_frame,
            allocs,
            n.thread,
            "  ".repeat(depth),
            n.key.leaf()
        );
    }
    state.mode = TableMode::FlatList;
    out.push_str("\nhot list by self_ms:\n");
    for (idx, _) in ordered_rows(&nodes, &state).into_iter().take(15) {
        let n = &nodes[idx];
        let _ = writeln!(
            out,
            "  {:>9.3} ms  [{:>9}] {}",
            n.self_ms,
            n.thread,
            n.key.breadcrumb()
        );
    }
    out
}

/// Output of one [`draw_scope_table`] pass.
#[derive(Clone, Debug, Default)]
pub struct TableOutput {
    pub clicked_key: Option<ScopeKey>,
    /// Text copied to clipboard and a concise status confirmation (`Copied "<name>"`).
    pub copied: Option<(String, String)>,
}

/// Draws the collapsible, sortable scope hierarchy table on the right side of the split view.
pub fn draw_scope_table(
    ui: &mut Ui,
    frame: Option<&ProfilerFrame>,
    threads: &[String],
    cpu_scopes_built: bool,
    state: &mut ScopeTableState,
    selected: Option<&ScopeKey>,
    scroll_to_selected: &mut bool,
) -> TableOutput {
    state.last_header_rects.clear();
    state.last_visible_rows.clear();
    let mut out = TableOutput::default();

    let Some(frame) = frame else {
        ui.weak("Select or capture a frame to inspect scopes");
        return out;
    };

    if *scroll_to_selected && let Some(sel) = selected {
        state.expand_ancestors(sel);
    }

    state.ensure_nodes(frame, threads);
    draw_table_controls(ui, frame, state);

    if state.cached_nodes.is_empty() {
        if cpu_scopes_built {
            ui.weak(format!(
                "CPU scopes rolled out for older frame #{} (kept for recent frames; clocks & GPU passes preserved)",
                frame.index
            ));
        } else {
            ui.weak("No CPU/GPU scopes recorded on this frame");
        }
        *scroll_to_selected = false;
        return out;
    }

    let total_w = ui.available_width().max(260.0);
    let col_widths = compute_col_widths(total_w);
    draw_header_row(ui, &col_widths, state);
    ui.separator();

    let ordered = ordered_rows(&state.cached_nodes, state);
    let mut toggle_collapse: Option<ScopeKey> = None;

    let scroll_h = ui.available_height().max(16.0);
    let mut area = egui::ScrollArea::vertical()
        .id_salt("profiler_scope_table")
        .max_height(scroll_h)
        .min_scrolled_height(0.0)
        .auto_shrink([false, false]);
    if *scroll_to_selected
        && let Some(sel) = selected
        && let Some(pos) = ordered
            .iter()
            .position(|&(idx, _)| &state.cached_nodes[idx].key == sel)
    {
        let target_y = (pos as f32 * ROW_H - scroll_h * 0.4).max(0.0);
        area = area.vertical_scroll_offset(target_y);
    }

    area.show_rows(ui, ROW_H, ordered.len(), |ui, row_range| {
        for &(idx, depth) in &ordered[row_range] {
            let node = &state.cached_nodes[idx];
            let highlighted = selected == Some(&node.key);
            let has_children = state.mode == TableMode::Hierarchy && !node.children.is_empty();
            let is_collapsed = state.collapsed.contains(&node.key);

            let (row_rect, row_resp) = ui.allocate_exact_size(vec2(total_w, ROW_H), Sense::click());
            if highlighted {
                ui.painter().rect_filled(
                    row_rect,
                    2.0,
                    Color32::from_rgba_unmultiplied(64, 128, 224, 90),
                );
                ui.painter().rect_stroke(
                    row_rect,
                    2.0,
                    Stroke::new(1.0, Color32::from_rgb(138, 196, 255)),
                    egui::StrokeKind::Inside,
                );
            } else if row_resp.hovered() {
                ui.painter().rect_filled(
                    row_rect,
                    2.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                );
            }

            let mut chevron_clicked = false;
            let mut copy_clicked = false;
            let copy_rect = paint_scope_row(
                ui,
                row_rect,
                &col_widths,
                node,
                depth,
                has_children,
                is_collapsed,
                state.mode,
                highlighted,
                &mut chevron_clicked,
                &mut copy_clicked,
            );

            if copy_clicked {
                let leaf = node.key.leaf().to_owned();
                ui.ctx().copy_text(leaf.clone());
                out.copied = Some((leaf.clone(), format!("Copied \"{leaf}\"")));
            } else if chevron_clicked {
                toggle_collapse = Some(node.key.clone());
            } else if row_resp.clicked() {
                out.clicked_key = Some(node.key.clone());
            }

            row_resp.clone().on_hover_ui(|ui| {
                ui.label(format_scope_tooltip(node));
            });
            row_resp.context_menu(|ui| {
                let leaf = node.key.leaf();
                if ui.button(format!("Copy scope name ({leaf})")).clicked() {
                    ui.ctx().copy_text(leaf.to_owned());
                    out.copied = Some((leaf.to_owned(), format!("Copied \"{leaf}\"")));
                    ui.close();
                }
                let path = node.key.breadcrumb();
                if ui.button("Copy full path").clicked() {
                    ui.ctx().copy_text(path.clone());
                    out.copied = Some((path.clone(), format!("Copied \"{path}\"")));
                    ui.close();
                }
                if let Some(loc) = &node.location {
                    if ui.button(format!("Copy location ({loc})")).clicked() {
                        ui.ctx().copy_text(loc.clone());
                        out.copied = Some((loc.clone(), format!("Copied \"{loc}\"")));
                        ui.close();
                    }
                } else {
                    ui.add_enabled(false, egui::Button::new("Copy location (unavailable)"));
                }
            });

            state.last_visible_rows.push(ScopeRowSummary {
                key: node.key.clone(),
                name: node.key.leaf().to_owned(),
                location: node.location.clone(),
                depth,
                total_ms: node.total_ms,
                self_ms: node.self_ms,
                pct_frame: node.pct_frame,
                pct_parent: node.pct_parent,
                calls: node.calls,
                allocs: node.allocs,
                highlighted,
                rect: row_rect,
                copy_rect,
            });
        }
    });

    if let Some(k) = toggle_collapse
        && !state.collapsed.remove(&k)
    {
        state.collapsed.insert(k);
    }
    *scroll_to_selected = false;
    out
}

fn draw_table_controls(ui: &mut Ui, frame: &ProfilerFrame, state: &mut ScopeTableState) {
    ui.horizontal(|ui| {
        ui.strong(format!("Scope Table (#{})", frame.index));
        ui.separator();
        ui.selectable_value(&mut state.mode, TableMode::Hierarchy, "Hierarchy");
        ui.selectable_value(&mut state.mode, TableMode::FlatList, "Hot List");
        if state.mode == TableMode::Hierarchy && !state.cached_nodes.is_empty() {
            ui.separator();
            if ui.small_button("Expand").clicked() {
                state.collapsed.clear();
            }
            if ui.small_button("Collapse").clicked() {
                for n in &state.cached_nodes {
                    if !n.children.is_empty() {
                        state.collapsed.insert(n.key.clone());
                    }
                }
            }
        }
    });
}

fn compute_col_widths(total_w: f32) -> [f32; 6] {
    let fixed = [58.0, 56.0, 52.0, 40.0, 48.0];
    let fixed_sum: f32 = fixed.iter().sum();
    let scope_w = (total_w - fixed_sum - 10.0).max(96.0);
    [scope_w, fixed[0], fixed[1], fixed[2], fixed[3], fixed[4]]
}

fn draw_header_row(ui: &mut Ui, widths: &[f32; 6], state: &mut ScopeTableState) {
    let mut clicked: Option<SortColumn> = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = COL_SPACING;
        for (col, &w) in SortColumn::ALL.iter().zip(widths) {
            let arrow = if state.sort_col == *col {
                if state.sort_desc { " v" } else { " ^" }
            } else {
                ""
            };
            let label = format!("{}{arrow}", col.label());
            let resp = ui.add_sized(
                Vec2::new(w, 18.0),
                egui::Button::new(RichText::new(label).monospace().size(10.5))
                    .frame(state.sort_col == *col),
            );
            state.last_header_rects.push((*col, resp.rect));
            if resp.clicked() {
                clicked = Some(*col);
            }
        }
    });
    if let Some(col) = clicked {
        state.toggle_sort(col);
    }
}

fn format_scope_tooltip(node: &ScopeNode) -> String {
    let parent_pct = node
        .pct_parent
        .map(|p| format!(", {p:.1}% parent"))
        .unwrap_or_default();
    let loc = node
        .location
        .as_deref()
        .map(|l| format!("\nSource: {l}"))
        .unwrap_or_default();
    let allocs = node
        .allocs
        .map_or_else(|| "-".to_owned(), |c| c.to_string());
    format!(
        "{}\nThread: {} ({}){loc}\nTotal: {:.3} ms ({:.1}% frame{parent_pct})\nSelf: {:.3} ms\nCalls: {} | Allocs: {allocs}\nRight-click or click [cp] to copy for code search",
        node.key.breadcrumb(),
        node.thread,
        node.cat.name(),
        node.total_ms,
        node.pct_frame,
        node.self_ms,
        node.calls,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one virtualized scope table row with explicit column geometry, chevron and copy hit-test"
)]
fn paint_scope_row(
    ui: &mut Ui,
    row_rect: Rect,
    widths: &[f32; 6],
    node: &ScopeNode,
    depth: usize,
    has_children: bool,
    is_collapsed: bool,
    mode: TableMode,
    highlighted: bool,
    chevron_clicked: &mut bool,
    copy_clicked: &mut bool,
) -> Rect {
    let painter = ui.painter_at(row_rect);
    let font = FontId::monospace(10.5);
    let text_color = if highlighted {
        Color32::WHITE
    } else {
        Color32::from_rgb(218, 222, 232)
    };

    let x = row_rect.min.x + 2.0;
    let cy = row_rect.center().y;

    // Reserve a compact inline [cp] button at the right edge of column 0.
    let copy_rect = Rect::from_min_size(
        egui::pos2(
            (x + widths[0] - COPY_BTN_W - 2.0).max(x + 24.0),
            row_rect.min.y + 1.0,
        ),
        vec2(COPY_BTN_W, (row_rect.height() - 2.0).max(12.0)),
    );
    let copy_resp = ui
        .interact(
            copy_rect,
            ui.make_persistent_id(("scope_copy", node.key.tid, &node.key.path)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_ui(|ui| {
            ui.label(format!("Copy scope name \"{}\"", node.key.leaf()));
        });
    if copy_resp.clicked() {
        *copy_clicked = true;
    }
    let copy_bg = if copy_resp.hovered() {
        Color32::from_rgb(66, 96, 146)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 16)
    };
    painter.rect_filled(copy_rect, 2.0, copy_bg);
    painter.text(
        copy_rect.center(),
        egui::Align2::CENTER_CENTER,
        "cp",
        FontId::monospace(9.0),
        if copy_resp.hovered() {
            Color32::WHITE
        } else {
            Color32::from_rgb(168, 178, 198)
        },
    );

    // Column 0: Scope name (with optional tree indentation + collapse chevron).
    let scope_clip = Rect::from_min_max(
        egui::pos2(x, row_rect.min.y),
        egui::pos2((copy_rect.min.x - 2.0).max(x), row_rect.max.y),
    );
    let indent = (depth as f32 * 10.0).min(widths[0] * 0.45);
    let mut name_x = x + indent;
    if has_children {
        let chev_rect = Rect::from_min_size(
            egui::pos2(name_x, row_rect.min.y),
            vec2(12.0, row_rect.height()),
        );
        let chev_resp = ui.interact(
            chev_rect,
            ui.make_persistent_id(("scope_chev", node.key.tid, &node.key.path)),
            Sense::click(),
        );
        if chev_resp.clicked() {
            *chevron_clicked = true;
        }
        painter.text(
            chev_rect.center(),
            egui::Align2::CENTER_CENTER,
            if is_collapsed { ">" } else { "v" },
            font.clone(),
            Color32::from_rgb(168, 178, 198),
        );
        name_x += 13.0;
    } else if mode == TableMode::Hierarchy {
        name_x += 13.0;
    }

    let badge_color = match node.cat {
        ScopeCategory::Gpu => Color32::from_rgb(230, 162, 60),
        ScopeCategory::Engine => Color32::from_rgb(98, 198, 152),
        ScopeCategory::App => Color32::from_rgb(112, 168, 245),
        ScopeCategory::Wgpu => Color32::from_rgb(176, 152, 224),
    };
    let label = match mode {
        TableMode::Hierarchy if depth == 0 => format!("[{}] {}", node.thread, node.key.leaf()),
        TableMode::Hierarchy => node.key.leaf().to_owned(),
        TableMode::FlatList => format!("[{}] {}", node.thread, node.key.breadcrumb()),
    };
    painter.with_clip_rect(scope_clip).text(
        egui::pos2(name_x, cy),
        egui::Align2::LEFT_CENTER,
        label,
        font.clone(),
        if depth == 0 && !highlighted {
            badge_color
        } else {
            text_color
        },
    );

    // Paint each fixed-width right-aligned numeric cell against its matching column right edge.
    let cells = format_scope_numbers(
        node.total_ms,
        node.self_ms,
        node.pct_frame,
        node.calls,
        node.allocs,
    );
    let mut col_x = row_rect.min.x + widths[0] + COL_SPACING;
    for (cell, &w) in cells.iter().zip(&widths[1..]) {
        painter.text(
            egui::pos2(col_x + w - 3.0, cy),
            egui::Align2::RIGHT_CENTER,
            cell,
            font.clone(),
            text_color,
        );
        col_x += w + COL_SPACING;
    }
    copy_rect
}
