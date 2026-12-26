//! Whole small crowns at a scaffold's tips ([`Tips::Crowns`]): a set of cluster variants grown
//! once, each stamped with its root voxel on a tip, one variant and one z turn per tip by the
//! tip's hash. The tip's radius is its cluster's root radius before the pipe model runs, so
//! a limb thickens through the joint as if the cluster had grown from it.

use std::sync::Arc;

use super::{Grown, NeedlePads, PineTufts, Skeleton, TipBlobs, voxel_of};
use crate::hash::{hash3, mix64};
use crate::plant::{rotate_local, z_turn};
use crate::prefab::{Prefab, Turned};

/// A cluster: a small grown crown and its root node's radius (fixed point).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cluster {
    /// The grown crown.
    pub grown: Grown,
    /// Its root node's radius, in fixed point.
    pub radius: i64,
}

/// One cluster variant: its shared base prefab and its root voxel in the unrotated frame.
type Variant = (Arc<Prefab>, [i32; 3]);

/// Cluster variants for a scaffold's tips (module docs).
#[derive(Clone, Debug)]
pub struct Crowns {
    /// The seed a tip's hash picks its variant and z turn from.
    pub seed: u64,
    variants: Arc<[Variant]>,
    radii: Arc<[i64]>,
}

/// Where [`Crowns`] put a cluster: the tip's node, the variant, the z turn and the turned
/// prefab's minimum corner in the skeleton's voxels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrownStamp {
    /// The tip's node index.
    pub node: u32,
    /// The cluster variant stamped.
    pub variant: u32,
    /// Quarter turns about z, `0..=3`.
    pub turn: u8,
    /// The turned prefab's minimum corner, in the skeleton's voxels.
    pub at: [i32; 3],
}

const CROWN_SALT: u64 = 0xC209_0000_0000_0001;

impl Crowns {
    /// The variants `clusters`, held once and read through [`Turned`] views for each z turn.
    ///
    /// # Panics
    ///
    /// When `clusters` is empty.
    pub fn new(seed: u64, clusters: Vec<Cluster>) -> Self {
        assert!(!clusters.is_empty(), "crowns need a cluster");
        let radii = clusters.iter().map(|c| c.radius).collect();
        let variants = clusters
            .into_iter()
            .map(|c| (Arc::new(c.grown.prefab), c.grown.root))
            .collect();
        Self {
            seed,
            variants,
            radii,
        }
    }

    /// The variants held.
    pub fn len(&self) -> usize {
        self.radii.len()
    }

    /// Whether no variant is held.
    pub fn is_empty(&self) -> bool {
        self.radii.is_empty()
    }

    /// The variant and the z turn of node `i`'s cluster.
    pub fn pick(&self, i: u32) -> (u32, u8) {
        let h = hash3(mix64(self.seed ^ CROWN_SALT), [i as i32, 0, 0]);
        ((h % self.radii.len() as u64) as u32, ((h >> 32) & 3) as u8)
    }

    /// Node `i`'s tip radius: its cluster's root radius.
    pub fn radius(&self, i: u32) -> i64 {
        self.radii[self.pick(i).0 as usize]
    }

    /// Variant `v` under `turn`: a zero-copy [`Turned`] view and its root voxel.
    pub fn turned(&self, v: u32, turn: u8) -> (Turned, [i32; 3]) {
        let (base, root) = &self.variants[v as usize];
        let r = z_turn(turn & 3);
        (
            Turned::new(Arc::clone(base), r),
            rotate_local(r, base.size(), *root),
        )
    }

    /// Every tip of `skel` (a node with no child, other than the root) with its cluster
    /// placed root on the tip's voxel, by node index.
    pub fn stamps(&self, skel: &Skeleton) -> Vec<CrownStamp> {
        let kids = skel.children();
        (0..skel.nodes.len())
            .filter(|&i| kids[i] == 0 && skel.nodes[i].parent.is_some())
            .map(|i| {
                let (variant, turn) = self.pick(i as u32);
                let (_, root) = self.turned(variant, turn);
                let c = voxel_of(skel.nodes[i].pos);
                CrownStamp {
                    node: i as u32,
                    variant,
                    turn,
                    at: [0, 1, 2].map(|k| c[k] - root[k]),
                }
            })
            .collect()
    }
}

/// What [`super::rasterize_tips`] and [`super::rasterize_with`] put at a skeleton's tips.
#[derive(Clone, Debug, Default)]
pub enum Tips {
    /// Nothing at the tips.
    #[default]
    None,
    /// A seeded blob on every tip.
    Blobs(TipBlobs),
    /// A whole small crown on every tip.
    Crowns(Crowns),
    /// A directional feathery conifer needle spray on every tip and bough segment.
    Pads(NeedlePads),
    /// A billowing upturned pine-needle tuft cloud on every live scaffold tip.
    Tufts(PineTufts),
}

impl Tips {
    /// The radius the pipe model gives tip node `i`: its cluster's under [`Tips::Crowns`],
    /// else `pipe`.
    pub fn tip_radius(&self, i: u32, pipe: i64) -> i64 {
        match self {
            Self::Crowns(c) => c.radius(i),
            _ => pipe,
        }
    }
}
