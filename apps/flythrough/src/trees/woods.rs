//! `--woods`: which layers the grown form plants (ADR-0091's scatter, one layer per size
//! class).
//!
//! - **`first`**: Plan 0116's three layers exactly ([`super::grown::layers`]): trees, shrubs
//!   and logs, byte for byte.
//! - **`sizes`**: five layers, one per size class, each kept off the earlier ones by a cross
//!   radius: 0 the giants, 1 the tall trees, 2 Plan 0116's trees, 3 the shrubs (and the
//!   growth items), 4 the logs. A giant's layer has its own wide cell, so a small tree's chunk
//!   pays a small tree's reach, not a giant's.
//!
//! Every cell, radius and density here is a first guess the owner's window picks among.

use svet_world::plant::Layer;
use svet_world::{Item, ScatterLayer};

use super::TreeDensity;
use super::grown::Built;

/// `--woods`: the layers the grown form plants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Woods {
    /// Plan 0116's three layers.
    #[default]
    First,
    /// One layer per size class, every class everywhere.
    Sizes,
}

impl Woods {
    pub const ALL: [Self; 2] = [Self::First, Self::Sizes];

    pub fn name(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Sizes => "sizes",
        }
    }

    /// Whether the build grows the tall and giant classes.
    pub fn has_classes(self) -> bool {
        self != Self::First
    }

    /// The layer the logs are planted in.
    pub fn log_layer(self) -> u8 {
        match self {
            Self::First => 2,
            Self::Sizes => 4,
        }
    }

    /// The layer Plan 0116's trees are planted in.
    pub fn tree_layer(self) -> u8 {
        match self {
            Self::First => 0,
            Self::Sizes => 2,
        }
    }

    /// Per layer, the voxels the mouth's, the path's and the spawn's clearances widen by: a
    /// giant's and a tall tree's trunk radius and a margin, so no foot stands on them.
    pub fn clearances(self) -> [i64; 5] {
        match self {
            Self::First => [0; 5],
            Self::Sizes => [GIANT_CLEAR, TALL_CLEAR, 0, 0, 0],
        }
    }

    /// The layers' cells, radii and cross radii, by layer.
    pub fn geometry(self) -> Vec<ScatterLayer> {
        let l = |cell_log2: u8, radius: u16, cross: Vec<(u8, u16)>| ScatterLayer {
            cell_log2,
            radius,
            cross,
        };
        match self {
            Self::First => vec![
                l(super::TREE_CELL_LOG2, super::TREE_RADIUS, vec![]),
                l(4, 10, vec![(0, 14)]),
                l(6, 48, vec![(0, 28), (1, 10)]),
            ],
            Self::Sizes => vec![
                l(GIANT_CELL_LOG2, GIANT_RADIUS, vec![]),
                l(6, 90, vec![(0, 150)]),
                l(
                    super::TREE_CELL_LOG2,
                    super::TREE_RADIUS,
                    vec![(0, 60), (1, 30)],
                ),
                l(4, 10, vec![(0, 30), (1, 20), (2, 14)]),
                l(6, 48, vec![(0, 60), (1, 40), (2, 28), (3, 10)]),
            ],
        }
    }

    /// The layers' densities (of 65535) at `density`, by layer; five values, a layer past
    /// [`Woods::geometry`]'s list unused.
    pub fn densities(self, density: TreeDensity) -> [u16; 5] {
        let [t, s, l] = density.grown_densities();
        match (self, density) {
            (Self::First, _) => [t, s, l, 0, 0],
            (Self::Sizes, TreeDensity::None) => [0; 5],
            (Self::Sizes, TreeDensity::Sparse) => [16384, 8192, t, s, l],
            (Self::Sizes, TreeDensity::Forest) => [u16::MAX, u16::MAX, t, s, l],
        }
    }

    /// The layers over `built`, `extra` joining the shrubs (the clump and the patch).
    pub fn layers(self, built: Built, extra: Vec<Item>) -> Vec<Layer> {
        let Built {
            trees,
            mut shrubs,
            logs,
            tall,
            giants,
        } = built;
        if self == Self::First {
            return super::grown::layers(trees, shrubs, logs, extra);
        }
        shrubs.extend(extra);
        self.geometry()
            .into_iter()
            .zip([giants, tall, trees, shrubs, logs])
            .map(|(g, items)| Layer {
                cell_log2: g.cell_log2,
                radius: g.radius,
                cross: g.cross,
                items,
            })
            .collect()
    }
}

/// The giant layer's cell, `2^GIANT_CELL_LOG2` voxels.
pub const GIANT_CELL_LOG2: u8 = 8;

/// No two giants stand closer than this, in voxels.
pub const GIANT_RADIUS: u16 = 450;

/// How far a giant's and a tall tree's axes keep further from the mouth, the path and the
/// forest spawn than a small tree's: the trunk's radius and a margin, in voxels.
pub const GIANT_CLEAR: i64 = 40;
pub const TALL_CLEAR: i64 = 12;

#[cfg(test)]
mod tests {
    use super::*;

    /// `--woods sizes` parses, and the banner's source names it in place of `grown`; `first`
    /// keeps Plan 0116's words; an unknown mode is refused.
    #[test]
    fn the_woods_parse_and_show() {
        use crate::cli::parse_args_from;
        use crate::test_support::argv;
        let row = |woods: &str| {
            let a = [
                "--source",
                "outdoor",
                "--trees",
                "forest",
                "--tree-form",
                "grown",
                "--woods",
                woods,
            ];
            let g = parse_args_from(argv(&a)).expect("parses");
            let row = g
                .start_modes(Default::default())
                .banner(Default::default())
                .expect("at the start");
            (g.outdoor.woods(), row.replace('\n', ", "))
        };
        let (w, r) = row("sizes");
        assert_eq!(w, Woods::Sizes);
        assert!(r.contains("source outdoor, sizes forest,"), "{r}");
        let (w, r) = row("first");
        assert_eq!(w, Woods::First);
        assert!(r.contains("source outdoor, grown forest,"), "{r}");
        assert!(parse_args_from(argv(&["--woods", "jungle"])).is_err());
    }

    /// `first`'s layers are Plan 0116's three; `sizes` has five, each crossing every larger
    /// class, the logs last.
    #[test]
    fn the_layers_per_mode() {
        let first = Woods::First.geometry();
        assert_eq!(first.len(), 3);
        assert_eq!(
            (first[0].cell_log2, first[0].radius),
            (super::super::TREE_CELL_LOG2, super::super::TREE_RADIUS)
        );
        let sizes = Woods::Sizes.geometry();
        assert_eq!(sizes.len(), 5);
        for (l, g) in sizes.iter().enumerate().skip(1) {
            let crossed: Vec<u8> = g.cross.iter().map(|c| c.0).collect();
            assert_eq!(crossed, (0..l as u8).collect::<Vec<_>>(), "layer {l}");
        }
        assert_eq!(Woods::Sizes.log_layer(), 4);
        assert_eq!(
            Woods::First.densities(TreeDensity::Forest),
            [u16::MAX, 32768, 8192, 0, 0]
        );
    }
}
