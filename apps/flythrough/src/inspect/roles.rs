//! What the editor's toolbar and main menu hold (Plan 0138 Phase 4), by the entries' labels and
//! groups, so the editor's own source names none (ADR-0115 part 4). A test checks each label is
//! an entry of the tree.

use crate::hud::menu::Group;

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
