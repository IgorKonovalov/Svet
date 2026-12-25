//! Pure geometry and batched triangle-mesh helpers for the floating Timing HUD (Plan 0186).

use super::{
    BUDGET_60_MS, CARD_INNER_PAD, CARD_PAD, COL_HDR_H, HEADER_H, ROW_H, TIMING_HUD_CAPACITY,
};
use egui::{
    Color32, Rect,
    epaint::{Mesh, Vertex},
    pos2,
};

pub(super) fn sanitize_ms(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

pub(super) fn soften_color(c: Color32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgb(
        ((u16::from(r) * 3 + 180) / 4) as u8,
        ((u16::from(g) * 3 + 180) / 4) as u8,
        ((u16::from(b) * 3 + 180) / 4) as u8,
    )
}

pub(super) fn card_height(rows: usize, empty: bool) -> f32 {
    if empty {
        CARD_INNER_PAD * 2.0 + HEADER_H + 24.0
    } else {
        CARD_INNER_PAD * 2.0 + HEADER_H + COL_HDR_H + 4.0 + rows as f32 * ROW_H
    }
}

/// Clamps a custom dragged card top-left position so the card stays inside `viewport`.
pub(super) fn clamp_card_pos(pos: egui::Pos2, card_size: egui::Vec2, viewport: Rect) -> egui::Pos2 {
    let min_x = viewport.min.x + CARD_PAD;
    let max_x = (viewport.max.x - CARD_PAD - card_size.x).max(min_x);
    let min_y = viewport.min.y + 4.0;
    let max_y = (viewport.max.y - CARD_PAD - card_size.y).max(min_y);
    pos2(pos.x.clamp(min_x, max_x), pos.y.clamp(min_y, max_y))
}

/// Computes the card bottom Y coordinate, lifting both corner cards above the centered contextual
/// placement bar when viewport width is narrow enough that they would overlap.
pub(super) fn compute_card_bottom_y(r: Rect, card_w: f32, placement_bar_rect: Option<Rect>) -> f32 {
    let default_bottom = r.max.y - CARD_PAD;
    let Some(pbar) = placement_bar_rect else {
        return default_bottom;
    };
    let left_card_max_x = r.min.x + CARD_PAD + card_w;
    let right_card_min_x = r.max.x - CARD_PAD - card_w;
    let overlaps_x = left_card_max_x + 6.0 > pbar.min.x || right_card_min_x - 6.0 < pbar.max.x;
    if overlaps_x {
        (pbar.min.y - 6.0).min(default_bottom)
    } else {
        default_bottom
    }
}

/// Appends one axis-aligned solid quad into `mesh` (zero path tessellation).
pub(super) fn push_rect(mesh: &mut Mesh, rect: Rect, color: Color32) {
    let base = mesh.vertices.len() as u32;
    let uv = egui::epaint::WHITE_UV;
    mesh.vertices.extend_from_slice(&[
        Vertex {
            pos: rect.left_top(),
            uv,
            color,
        },
        Vertex {
            pos: rect.right_top(),
            uv,
            color,
        },
        Vertex {
            pos: rect.right_bottom(),
            uv,
            color,
        },
        Vertex {
            pos: rect.left_bottom(),
            uv,
            color,
        },
    ]);
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Appends a color-coded filled area sparkline and top stroke ribbon directly into the shared card
/// `mesh` (zero `Tessellator::tessellate_path` calls, bounded to `<= 60` columns across `SPARK_W`).
pub(super) fn push_sparkline(
    mesh: &mut Mesh,
    rect: Rect,
    values: &[f32],
    color: Color32,
    show_budget_line: bool,
) {
    push_rect(mesh, rect, Color32::from_rgba_unmultiplied(8, 10, 15, 185));
    if values.is_empty() || rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let peak = values.iter().copied().fold(0.0f32, f32::max);
    let floor = if show_budget_line { 4.0 } else { 0.5 };
    let y_max = (peak * 1.15).max(floor);

    if show_budget_line && y_max >= BUDGET_60_MS {
        let by = rect.max.y - (BUDGET_60_MS / y_max).clamp(0.0, 1.0) * rect.height();
        push_rect(
            mesh,
            Rect::from_min_max(pos2(rect.min.x, by - 0.4), pos2(rect.max.x, by + 0.4)),
            Color32::from_rgba_unmultiplied(235, 198, 96, 95),
        );
    }

    let n = values.len();
    let slots = TIMING_HUD_CAPACITY.max(n);
    let step_x = rect.width() / (slots.saturating_sub(1).max(1)) as f32;
    let start_slot = slots - n;

    if n == 1 {
        let v = (values[0] / y_max).clamp(0.0, 1.0);
        let y = rect.max.y - v * rect.height();
        let x0 = (rect.max.x - 2.0).max(rect.min.x);
        push_rect(
            mesh,
            Rect::from_min_max(pos2(x0, y), pos2(rect.max.x, rect.max.y)),
            color,
        );
        return;
    }

    let [cr, cg, cb, _] = color.to_array();
    let fill = Color32::from_rgba_unmultiplied(cr, cg, cb, 72);
    let uv = egui::epaint::WHITE_UV;
    let stride = if n > 60 { 2 } else { 1 };
    let fill_base = mesh.vertices.len() as u32;
    let mut emitted = 0u32;

    let mut idx = 0usize;
    while idx < n {
        let val = values[idx];
        let x = rect.min.x + (start_slot + idx) as f32 * step_x;
        let frac = (val / y_max).clamp(0.0, 1.0);
        let y = rect.max.y - frac * rect.height();
        let base = fill_base + emitted * 2;
        mesh.vertices.push(Vertex {
            pos: pos2(x, y),
            uv,
            color: fill,
        });
        mesh.vertices.push(Vertex {
            pos: pos2(x, rect.max.y),
            uv,
            color: fill,
        });
        if emitted > 0 {
            let prev = base - 2;
            mesh.indices
                .extend_from_slice(&[prev, prev + 1, base, base, prev + 1, base + 1]);
        }
        emitted += 1;
        if idx + 1 == n {
            break;
        }
        idx = (idx + stride).min(n - 1);
    }

    // Top 1.2 px ribbon emitted straight into the same mesh (no miter path tessellation).
    let line_base = mesh.vertices.len() as u32;
    for k in 0..emitted {
        let p = mesh.vertices[(fill_base + k * 2) as usize].pos;
        let y_hi = (p.y - 0.6).max(rect.min.y);
        let y_lo = (p.y + 0.6).min(rect.max.y);
        let base = line_base + k * 2;
        mesh.vertices.push(Vertex {
            pos: pos2(p.x, y_hi),
            uv,
            color,
        });
        mesh.vertices.push(Vertex {
            pos: pos2(p.x, y_lo),
            uv,
            color,
        });
        if k > 0 {
            let prev = base - 2;
            mesh.indices
                .extend_from_slice(&[prev, prev + 1, base, base, prev + 1, base + 1]);
        }
    }
}
