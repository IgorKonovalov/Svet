//! Live water foam and caustics `Tab`/Inspector sliders (`ADR-0146`, `Plan 0207`).

use crate::hud::menu::Group;
use crate::hud::{HudRow, Modes};
use crate::toggles::{Number, Press, Toggle};

fn step_foam(m: &mut Modes, d: i32) {
    m.water_foam = (((m.water_foam + 0.10 * d as f32) * 10.0).round() / 10.0).clamp(0.0, 2.0);
}

fn step_caustics(m: &mut Modes, d: i32) {
    m.water_caustics =
        (((m.water_caustics + 0.10 * d as f32) * 10.0).round() / 10.0).clamp(0.0, 2.0);
}

/// Coastal surf foam, storm whitecap and wet-sand swash multiplier (`0.00..2.00`, `0.10` step).
pub const WATER_FOAM: Toggle = Toggle {
    press: Press::Menu,
    name: "water foam",
    group: Group::Water,
    needs: None,
    number: Some(Number {
        step: step_foam,
        range: |_, _| "0.00..2.00, 0.10 a step".to_owned(),
    }),
    row: HudRow::Look,
    get: |m| format!("water foam {:.2}", m.water_foam),
    flip: |m, _| step_foam(m, 1),
};

/// Seabed wave-Jacobian caustics and submerged sun-shaft multiplier (`0.00..2.00`, `0.10` step).
pub const WATER_CAUSTICS: Toggle = Toggle {
    press: Press::Menu,
    name: "water caustics",
    group: Group::Water,
    needs: None,
    number: Some(Number {
        step: step_caustics,
        range: |_, _| "0.00..2.00, 0.10 a step".to_owned(),
    }),
    row: HudRow::Look,
    get: |m| format!("water caustics {:.2}", m.water_caustics),
    flip: |m, _| step_caustics(m, 1),
};
