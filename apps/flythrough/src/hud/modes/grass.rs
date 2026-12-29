//! Live sub-voxel meadow grass toggle (`ADR-0129`, `Plan 0127`).

use std::fmt::Write as _;

use svet_render::settings::Grass;

use crate::hud::HudRow;
use crate::hud::menu::Group;
use crate::toggles::{Press, Toggle};

/// Toggles cosmetic near-camera `2.5 cm` sub-voxel meadow grass and wildflowers (`on`/`off`).
pub const GRASS: Toggle = Toggle {
    press: Press::Menu,
    name: "grass",
    group: Group::Look,
    needs: None,
    number: None,
    row: HudRow::Look,
    get: |m| format!("grass {}", m.grass.name()),
    flip: |m, now| {
        m.grass = m.grass.next();
        m.banner_at = now;
    },
};

/// Appends `, grass <state>` to the look HUD row whenever sub-voxel grass differs from default.
pub fn write_look_words(out: &mut String, grass: Grass) {
    if grass != Grass::default() {
        let _ = write!(out, ", grass {}", grass.name());
    }
}
