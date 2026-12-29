//! The `scene` verb's tree (ADR-0115): the run's things, each node naming the groups of `tree`
//! that are its settings, so a client that selects a node shows those groups. Every group is
//! named by some node, so every entry of `tree` is under one. Built from the modes and the
//! run's view alone, as `tree` is.

use super::tree::field;
use crate::hud::Modes;
use crate::hud::menu::{Group, RunView};

/// One node of the scene: its id, its parent's (`None` for the root), its kind, its label and
/// the groups of `tree` that are its settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub parent: Option<String>,
    pub kind: &'static str,
    pub label: String,
    pub groups: Vec<Group>,
}

fn node(
    id: impl Into<String>,
    parent: Option<&str>,
    kind: &'static str,
    label: impl Into<String>,
    groups: &[Group],
) -> Node {
    Node {
        id: id.into(),
        parent: parent.map(str::to_owned),
        kind,
        label: label.into(),
        groups: groups.to_vec(),
    }
}

fn push_media_nodes(m: &Modes, out: &mut Vec<Node>) {
    out.push(node(
        "media",
        Some("run"),
        "media",
        "media",
        &[Group::Lights],
    ));
    for vol in &m.lights.media.items {
        let p = vol.center_m;
        out.push(node(
            format!("media-{}", vol.id),
            Some("media"),
            "media",
            format!(
                "{} #{} ({:.1}, {:.1}, {:.1})",
                vol.kind.name(),
                vol.id,
                p[0],
                p[1],
                p[2]
            ),
            &[Group::Lights],
        ));
    }
}

/// The run's nodes at `m` and `v`, parents before their children: the run (its readings and
/// debug views); the world (its source) and, under an open sky, the sky and sun; the render
/// (look, upscaler, lighting, the light queue); the lights (plus live analytic light children);
/// the entities (plus live placed entity children); the structures (plus the castle and stamped
/// structure children); the camera and, while one plays, its path; the audio.
pub fn nodes(m: &Modes, v: &RunView) -> Vec<Node> {
    let mut out = vec![
        node("run", None, "run", "run", &[Group::Readings, Group::Debug]),
        node(
            "world",
            Some("run"),
            "world",
            format!("world: {}", m.source.unwrap_or("cave")),
            &[Group::World, Group::Weather],
        ),
    ];
    if m.sky {
        out.push(node(
            "sky",
            Some("world"),
            "sky",
            "sky and sun",
            &[Group::World, Group::Weather, Group::Lighting],
        ));
    }
    out.push(node(
        "render",
        Some("run"),
        "render",
        "render",
        &[
            Group::Look,
            Group::Water,
            Group::Upscaler,
            Group::Lighting,
            Group::Queue,
        ],
    ));
    out.push(node(
        "lights",
        Some("run"),
        "lights",
        "lights",
        &[Group::Lights],
    ));
    for (idx, l) in m.lights.lights.iter().enumerate() {
        let p = l.light.pos;
        out.push(node(
            format!("light-{}", idx + 1),
            Some("lights"),
            "light",
            format!("light #{} ({:.0}, {:.0}, {:.0})", idx + 1, p[0], p[1], p[2]),
            &[Group::Lights],
        ));
    }
    push_media_nodes(m, &mut out);
    out.push(node(
        "entities",
        Some("run"),
        "entities",
        "entities",
        &[Group::Entities],
    ));
    for (idx, placed) in m.walkers.placed.iter().enumerate() {
        let name = m
            .walkers
            .library
            .entries
            .get(placed.entry)
            .map_or("entity", |e| e.name.as_str());
        let p = placed.feet;
        out.push(node(
            format!("entity-{}", placed.id.0),
            Some("entities"),
            "entity",
            format!(
                "{name} #{} ({:.0}, {:.0}, {:.0})",
                idx + 1,
                p[0],
                p[1],
                p[2]
            ),
            &[Group::Entities],
        ));
    }
    out.push(node(
        "structures",
        Some("run"),
        "structures",
        "structures",
        &[Group::Structures],
    ));
    if v.castle {
        out.push(node(
            "castle",
            Some("structures"),
            "structure",
            "castle",
            &[Group::Structures],
        ));
    }
    for (idx, (name, c)) in m.stamped_structures.iter().enumerate() {
        out.push(node(
            format!("structure-{}", idx + 1),
            Some("structures"),
            "structure",
            format!("{name} #{} ({}, {}, {})", idx + 1, c[0], c[1], c[2]),
            &[Group::Structures],
        ));
    }
    out.push(node(
        "camera",
        Some("run"),
        "camera",
        "camera",
        &[Group::Moving, Group::Camera],
    ));
    if v.path {
        out.push(node(
            "path",
            Some("camera"),
            "path",
            "camera path",
            &[Group::Camera],
        ));
    }
    out.push(node(
        "audio",
        Some("run"),
        "audio",
        "audio",
        &[Group::Audio],
    ));
    out
}

/// `node ID PARENT KIND LABEL GROUPS`, tab-separated, `-` for the root's parent and for no
/// group, the groups comma-separated by their names.
pub fn node_row(n: &Node) -> String {
    let groups: Vec<&str> = n.groups.iter().map(|g| g.name()).collect();
    [
        "node",
        n.id.as_str(),
        n.parent.as_deref().unwrap_or("-"),
        n.kind,
        &field(&n.label),
        &field(&groups.join(",")),
    ]
    .join("\t")
}
