//! What the editor's toolbar and main menu hold (Plan 0138 Phase 4), by the entries' labels and
//! groups, so the editor's own source names none (ADR-0115 part 4). A test checks each label is
//! an entry of the tree.

use crate::hud::menu::{FIXED_ROWS, Group};
use svet_runtime::inspect::Roles;

/// The toolbar's entries, each shown with its words and taken with one click: the world's
/// source, the render profile and the view mode.
pub const TOOLBAR: &[&str] = &["source", "profile", "view"];

/// The moves the wheel makes in a window (`FIXED_ROWS`' wheel row), each an action a button
/// takes without one: the belt's next slot and the one before.
pub const WHEEL: &[&str] = &["belt next", "belt before"];

/// The main menu's menus past File and before Help, each the actions of its groups.
pub const MENUS: &[(&str, &[Group])] = &[
    ("Edit", &[Group::Lights, Group::Entities, Group::Structures]),
    ("View", &[Group::Readings]),
    ("Run", &[Group::Moving, Group::World]),
];

const MENU_NAMES: &[(&str, &[&str])] = &[
    (
        "Edit",
        &[
            Group::Lights.name(),
            Group::Entities.name(),
            Group::Structures.name(),
        ],
    ),
    ("View", &[Group::Readings.name()]),
    ("Run", &[Group::Moving.name(), Group::World.name()]),
];

/// Contextual placement pickers and the controls shown in the editor's bottom placement bar
/// while that picker is active (Plan 0170 Phase 3).
pub const PLACEMENT: &[(&str, &[&str])] = &[
    (
        "choose a structure",
        &[
            "place as",
            "turn the ghost",
            "structure scale",
            "snap",
            "clear box",
            "build in stages",
            "foundation",
            "next stage",
            "reveal",
            "demolish",
        ],
    ),
    ("choose an entity", &["turn the ghost"]),
    ("place a light", &[]),
    ("place media", &[]),
];

/// Editor UI role hints for the fly-through (`svet_runtime::inspect::Roles`).
pub const ROLES: Roles = Roles {
    toolbar: TOOLBAR,
    wheel: WHEEL,
    menus: MENU_NAMES,
    placement: PLACEMENT,
    fixed_keys: FIXED_ROWS,
    sim_group: Some(Group::Entities.name()),
    belt_toggle: Some(crate::toggles::SHOW_BELT),
    time_entry: Some("time"),
};
