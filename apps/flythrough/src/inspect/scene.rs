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
    pub id: &'static str,
    pub parent: Option<&'static str>,
    pub kind: &'static str,
    pub label: String,
    pub groups: Vec<Group>,
}

fn node(
    id: &'static str,
    parent: Option<&'static str>,
    kind: &'static str,
    label: impl Into<String>,
    groups: &[Group],
) -> Node {
    Node {
        id,
        parent,
        kind,
        label: label.into(),
        groups: groups.to_vec(),
    }
}

/// The run's nodes at `m` and `v`, parents before their children: the run (its readings and
/// debug views); the world (its source) and, under an open sky, the sky and sun; the render
/// (look, upscaler, lighting, the light queue); the lights; the entities; the structures and,
/// while it stands, the castle; the camera and, while one plays, its path; the audio.
pub fn nodes(m: &Modes, v: &RunView) -> Vec<Node> {
    let mut out = vec![
        node("run", None, "run", "run", &[Group::Readings, Group::Debug]),
        node(
            "world",
            Some("run"),
            "world",
            format!("world: {}", m.source.unwrap_or("cave")),
            &[Group::World],
        ),
    ];
    if m.sky {
        out.push(node(
            "sky",
            Some("world"),
            "sky",
            "sky and sun",
            &[Group::World, Group::Lighting],
        ));
    }
    out.extend([
        node(
            "render",
            Some("run"),
            "render",
            "render",
            &[Group::Look, Group::Upscaler, Group::Lighting, Group::Queue],
        ),
        node("lights", Some("run"), "lights", "lights", &[Group::Lights]),
        node(
            "entities",
            Some("run"),
            "entities",
            "entities",
            &[Group::Entities],
        ),
        node(
            "structures",
            Some("run"),
            "structures",
            "structures",
            &[Group::Structures],
        ),
    ]);
    if v.castle {
        out.push(node(
            "castle",
            Some("structures"),
            "structure",
            "castle",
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
        n.id,
        n.parent.unwrap_or("-"),
        n.kind,
        &field(&n.label),
        &field(&groups.join(",")),
    ]
    .join("\t")
}
