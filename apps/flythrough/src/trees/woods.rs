//! `--woods`: which layers the grown form plants (ADR-0091's scatter, one layer per size
//! class).
//!
//! - **`sizes`**: five layers, one per size class, each kept off the earlier ones by a cross
//!   radius: 0 the giants, 1 the tall trees, 2 the small trees, 3 the shrubs (and the
//!   growth items), 4 the logs. A giant's layer has its own wide cell, so a small tree's chunk
//!   pays a small tree's reach, not a giant's.
//! - **`biomes`**: `sizes`' five layers over the whole hills, each column's densities and
//!   species mix its region kind's ([`super::biomes`]), and the hills' top row the kind's.

use svet_world::plant::Layer;
use svet_world::{plant::Item, scatter::ScatterLayer};

use super::TreeDensity;
use super::grown::Built;

/// `--woods`: the layers the grown forest plants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Woods {
    /// One layer per size class, every class everywhere (default).
    #[default]
    Sizes,
    /// `Sizes`' layers by region kind over the whole hills.
    Biomes,
}

impl Woods {
    pub const ALL: [Self; 2] = [Self::Sizes, Self::Biomes];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sizes => "sizes",
            Self::Biomes => "biomes",
        }
    }

    /// Whether the build grows the tall and giant classes (always true).
    pub fn has_classes(self) -> bool {
        let _ = self;
        true
    }

    /// The layer the logs are planted in.
    pub fn log_layer(self) -> u8 {
        let _ = self;
        4
    }

    /// The layer the small trees are planted in.
    pub fn tree_layer(self) -> u8 {
        let _ = self;
        2
    }

    /// Per layer, the voxels the mouth's, the path's and the spawn's clearances widen by: a
    /// giant's and a tall tree's trunk radius and a margin, so no foot stands on them.
    pub fn clearances(self) -> [i64; 5] {
        let _ = self;
        [GIANT_CLEAR, TALL_CLEAR, 0, 0, 0]
    }

    /// The layers' cells, radii and cross radii, by layer.
    pub fn geometry(self) -> Vec<ScatterLayer> {
        let _ = self;
        let l = |cell_log2: u8, radius: u16, cross: Vec<(u8, u16)>| ScatterLayer {
            cell_log2,
            radius,
            cross,
        };
        vec![
            l(GIANT_CELL_LOG2, GIANT_RADIUS, vec![]),
            l(6, 90, vec![(0, 150)]),
            l(
                super::TREE_CELL_LOG2,
                super::TREE_RADIUS,
                vec![(0, 60), (1, 30)],
            ),
            l(4, 10, vec![(0, 30), (1, 20), (2, 14)]),
            l(6, 48, vec![(0, 60), (1, 40), (2, 28), (3, 10)]),
        ]
    }

    /// The layers' densities (of 65535) at `density`, by layer.
    pub fn densities(self, density: TreeDensity) -> [u16; 5] {
        let [t, s, l] = density.grown_densities();
        match (self, density) {
            (Self::Sizes, TreeDensity::None) => [0; 5],
            (Self::Sizes, TreeDensity::Sparse) => [16384, 8192, t, s, l],
            (Self::Sizes, TreeDensity::Forest) => [u16::MAX, u16::MAX, t, s, l],
            // Under biomes a density scales the kind's own (65535 keeps it).
            (Self::Biomes, TreeDensity::None) => [0; 5],
            (Self::Biomes, TreeDensity::Sparse) => [16384; 5],
            (Self::Biomes, TreeDensity::Forest) => [u16::MAX; 5],
        }
    }

    /// The layers over `built`, `extra` joining the shrubs (the clump and the patch); under
    /// `biomes` the giant, tall and small layers carry one mix per region kind
    /// ([`super::biomes::mixes`]).
    pub fn layers(self, built: Built, extra: Vec<Item>) -> Vec<Layer> {
        let Built {
            trees,
            mut shrubs,
            logs,
            tall,
            giants,
        } = built;
        shrubs.extend(extra);
        let mixes = if self == Self::Biomes {
            super::biomes::mixes()
        } else {
            Default::default()
        };
        self.geometry()
            .into_iter()
            .zip([giants, tall, trees, shrubs, logs])
            .zip(mixes)
            .map(|((g, items), mixes)| Layer {
                cell_log2: g.cell_log2,
                radius: g.radius,
                cross: g.cross,
                items,
                mixes,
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

    /// `--woods sizes` (default) and `biomes` parse, and the banner's source names non-default
    /// modes; `first` and unknown modes are refused.
    #[test]
    fn the_woods_parse_and_show() {
        use crate::cli::parse_args_from;
        use crate::test_support::argv;
        let row = |woods: &str| {
            let a = ["--source", "outdoor", "--trees", "forest", "--woods", woods];
            let g = parse_args_from(argv(&a)).expect("parses");
            let row = g
                .start_modes(Default::default())
                .banner(Default::default())
                .expect("at the start");
            (g.outdoor.woods(), row.replace('\n', ", "))
        };
        let def = parse_args_from(argv(&["--source", "outdoor", "--trees", "forest"])).unwrap();
        assert_eq!(def.outdoor.woods(), Woods::Sizes);
        let (w, r) = row("sizes");
        assert_eq!(w, Woods::Sizes);
        assert!(r.contains("source outdoor, trees forest,"), "{r}");
        let (w, r) = row("biomes");
        assert_eq!(w, Woods::Biomes);
        assert!(
            r.contains("source outdoor, trees forest, woods biomes,"),
            "{r}"
        );
        assert!(parse_args_from(argv(&["--woods", "first"])).is_err());
        assert!(parse_args_from(argv(&["--woods", "jungle"])).is_err());
        assert!(parse_args_from(argv(&["--tree-form", "grown"])).is_err());
        use crate::outdoor::Spawn;
        for (w, s) in [("grove", Spawn::Grove), ("edge", Spawn::Edge)] {
            let a = parse_args_from(argv(&["--source", "outdoor", "--spawn", w])).expect(w);
            assert_eq!(a.outdoor.spawn, s);
        }
    }

    /// `sizes` has five layers, each crossing every larger class, the logs last.
    #[test]
    fn the_layers_per_mode() {
        let sizes = Woods::Sizes.geometry();
        assert_eq!(sizes.len(), 5);
        for (l, g) in sizes.iter().enumerate().skip(1) {
            let crossed: Vec<u8> = g.cross.iter().map(|c| c.0).collect();
            assert_eq!(crossed, (0..l as u8).collect::<Vec<_>>(), "layer {l}");
        }
        assert_eq!(Woods::Sizes.log_layer(), 4);
    }
}
