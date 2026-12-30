//! Live sub-voxel meadow grass and wind toggles (`ADR-0129`, `Plan 0127`).

use std::fmt::Write as _;

use svet_render::settings::{FoliageDetail, Grass, Wind};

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

/// Cycles near-camera `2.5 cm` hanging vines, opt-in still canopy leaf fringes and `Rich` shadow
/// dapple (`off -> vines -> rich-vines -> fringes -> rich-dapple -> off`, `ADR-0129`, `Plan 0174`).
pub const FOLIAGE_DETAIL: Toggle = Toggle {
    press: Press::Menu,
    name: "foliage detail",
    group: Group::Look,
    needs: None,
    number: None,
    row: HudRow::Look,
    get: |m| format!("foliage detail {}", m.foliage_detail.name()),
    flip: |m, now| {
        m.foliage_detail = m.foliage_detail.next();
        m.banner_at = now;
    },
};

/// Cycles meadow gust wind strength (`off -> 3 -> 6 -> 8 -> off`) live in the Look menu.
pub const GRASS_WIND: Toggle = Toggle {
    press: Press::Menu,
    name: "grass wind",
    group: Group::Look,
    needs: None,
    number: None,
    row: HudRow::Look,
    get: |m| format_wind_label(m.wind),
    flip: |m, now| {
        m.wind.strength = next_wind_strength(m.wind.strength);
        m.banner_at = now;
    },
};

const fn next_wind_strength(cur: f32) -> f32 {
    if cur < 0.5 {
        3.0
    } else if cur < 4.5 {
        6.0
    } else if cur < 7.0 {
        8.0
    } else {
        0.0
    }
}

/// Short HUD/menu label for `wind` (`"grass wind off"` at `0.0`, else `"grass wind <strength>"`).
pub fn format_wind_label(wind: Wind) -> String {
    if wind.strength <= 0.0 {
        "grass wind off".to_owned()
    } else {
        format!("grass wind {:.1}", wind.strength)
    }
}

/// Appends non-default grass, foliage detail and wind status words onto `HudRow::Look`.
pub fn write_look_words(out: &mut String, grass: Grass, foliage: FoliageDetail, wind: Wind) {
    if grass != Grass::default() {
        let _ = write!(out, ", grass {}", grass.name());
    }
    if foliage != FoliageDetail::default() {
        let _ = write!(out, ", foliage detail {}", foliage.name());
    }
    if wind != Wind::default() {
        let _ = write!(out, ", {}", format_wind_label(wind));
    }
}
