//! A `.vox` scene as prefabs and placements for the world: the scene graph walked with its
//! hidden nodes and layers left out, reflected frames loaded as mirrored models under a proper
//! rotation, and every model scaled by a whole factor.
//!
//! A frame's `_r` byte is a signed permutation; MagicaVoxel writes a reflection (determinant
//! -1) when a group is mirrored. The composed frame of a placement is a reflection when an odd
//! number of reflections lie on its path: the model is then mirrored along its x axis and
//! placed under the composed frame times that mirror, a proper rotation. A model's box maps
//! onto the placed box the same way for a reflection as for a rotation: destination axis `k`
//! reads source axis `axis[k]`, counted from the far side when the row is negative. Everything
//! here is integer arithmetic.

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_world::grow::SparseBricks;
use svet_world::{AIR, MaterialId, Prefab, Rot, VoxelCoord};

use crate::map::{Slot, VoxMap};
use crate::vox::{MAX_PLACEMENTS, Node, VoxError, VoxFile, VoxModel};

/// The largest whole scale a scene loads at: a 256-voxel model at 4 spans 1024 voxels, the
/// world's default `edit_axis_max`.
pub const MAX_SCALE: u32 = 4;

/// Maximum scaled non-skip voxels across all unique prefabs loaded in one [`VoxScene::load`]
/// (room for large multi-tile scenes like the castle while blocking `256^3 * 4^3` bombs).
const MAX_TOTAL_VOXELS: u64 = 128 * 1024 * 1024;

/// Why a scene did not load.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SceneError {
    /// The scene graph is broken or a composed translation leaves `i32`.
    Vox(VoxError),
    /// A scale outside `1..=MAX_SCALE`.
    Scale(u32),
    /// A placed model uses palette indices the map leaves [`Slot::Unset`], ascending.
    Unmapped {
        /// The model's id.
        model: usize,
        /// The unmapped palette indices, ascending.
        indices: Vec<u8>,
    },
}

impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Vox(e) => e.fmt(f),
            Self::Scale(k) => write!(f, "scale {k} is outside 1..={MAX_SCALE}"),
            Self::Unmapped { model, indices } => {
                write!(
                    f,
                    "model {model} uses palette indices with no mapping: {indices:?}"
                )
            }
        }
    }
}

impl std::error::Error for SceneError {}

impl From<VoxError> for SceneError {
    fn from(e: VoxError) -> Self {
        Self::Vox(e)
    }
}

/// How a scene loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SceneOptions {
    /// Each `.vox` voxel becomes `scale³` world voxels; `1..=MAX_SCALE`.
    pub scale: u32,
    /// Leave out nodes whose `_hidden` is 1 and transforms on a hidden layer.
    pub honor_hidden: bool,
}

impl Default for SceneOptions {
    /// Scale 1, hidden nodes and layers left out.
    fn default() -> Self {
        Self {
            scale: 1,
            honor_hidden: true,
        }
    }
}

/// A signed permutation matrix, a rotation or a reflection: row `k` is `±e[axis[k]]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Frame {
    axis: [u8; 3],
    neg: [bool; 3],
}

impl Frame {
    const IDENTITY: Self = Self {
        axis: [0, 1, 2],
        neg: [false; 3],
    };

    fn of_rot(r: Rot) -> Self {
        let rows = [0, 1, 2].map(|k| r.row(k));
        Self {
            axis: rows.map(|(a, _)| a),
            neg: rows.map(|(_, n)| n),
        }
    }

    /// A transform's frame: its rotation, or for a reflected `_r` byte its full matrix.
    fn of_node(file: &VoxFile, id: u32, rot: Rot) -> Self {
        match file.reflected.get(&id) {
            Some(&b) => Self {
                axis: [b & 3, (b >> 2) & 3, 3 - (b & 3) - ((b >> 2) & 3)],
                neg: [b >> 4 & 1 != 0, b >> 5 & 1 != 0, b >> 6 & 1 != 0],
            },
            None => Self::of_rot(rot),
        }
    }

    /// This frame followed by `other`, as [`Rot::then`].
    fn then(self, other: Self) -> Self {
        let mut axis = [0; 3];
        let mut neg = [false; 3];
        for k in 0..3 {
            let a = usize::from(other.axis[k]);
            axis[k] = self.axis[a];
            neg[k] = other.neg[k] ^ self.neg[a];
        }
        Self { axis, neg }
    }

    fn apply_i64(self, v: [i32; 3]) -> [i64; 3] {
        [0, 1, 2].map(|k| {
            let c = i64::from(v[usize::from(self.axis[k])]);
            if self.neg[k] { -c } else { c }
        })
    }

    /// The proper rotation and whether the model is mirrored along x first: the frame itself,
    /// or the frame times `diag(-1, 1, 1)`.
    fn split(self) -> (Rot, bool) {
        if let Some(r) = Rot::from_rows(self.axis, self.neg) {
            return (r, false);
        }
        let mut neg = self.neg;
        let k = self
            .axis
            .iter()
            .position(|&a| a == 0)
            .expect("a permutation");
        neg[k] = !neg[k];
        let r = Rot::from_rows(self.axis, neg).expect("one sign flipped makes it proper");
        (r, true)
    }
}

/// One ordered construction stage of a [`VoxScene`] (ADR-0067): its display name (from a
/// `LAYR` chunk, a `stage <n>` group node, or `"stage 0"` for a single-stage fallback) and the
/// indices into [`VoxScene::placements`] belonging to it, in walk order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    /// Display name of this stage.
    pub name: String,
    /// Indices into [`VoxScene::placements`] belonging to this stage.
    pub placements: Vec<usize>,
}

/// A `.vox` scene for the world: one prefab per placed model (and per mirrored model), and the
/// placements, each the prefab's index, the minimum corner of its turned box and the turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxScene {
    /// One prefab per placed model, and one per mirrored model.
    pub prefabs: Vec<Arc<Prefab>>,
    /// Each placement: its prefab's index, the minimum corner of its turned box and the turn.
    pub placements: Vec<(usize, VoxelCoord, Rot)>,
    /// Each layer that holds a placement, by ascending layer id: its name (`layer <id>` when
    /// it has none) and the indices into `placements` of the placements under it.
    pub layers: Vec<(String, Vec<usize>)>,
    /// Ordered construction stages (ADR-0067): visible `LAYR` layers in ascending layer-id
    /// order when placements span multiple visible layers, else `stage <n>` groups in
    /// ascending numeric order, else a single stage containing all placements.
    pub stages: Vec<Stage>,
    /// The inclusive voxel box every placement fits in; `([0; 3], [-1; 3])` with none.
    pub bounds: ([i32; 3], [i32; 3]),
}

/// One placement found by the walk.
struct Found {
    model: usize,
    translation: [i32; 3],
    frame: Frame,
    layer: Option<i32>,
    stage_group: Option<(u32, String)>,
}

/// Parses a node `_name` of the form `stage <n>` or `stage <n> ...` (case-insensitive prefix,
/// unsigned decimal stage number).
fn parse_stage_group(name: &str) -> Option<(u32, String)> {
    let trimmed = name.trim();
    let prefix = trimmed.get(..5)?;
    if !prefix.eq_ignore_ascii_case("stage") {
        return None;
    }
    let after = trimmed.get(5..)?;
    if !after.starts_with(char::is_whitespace) {
        return None;
    }
    let num: u32 = after.split_whitespace().next()?.parse().ok()?;
    Some((num, trimmed.to_owned()))
}

impl VoxScene {
    /// Loads `file`'s scene with `map` deciding each palette index (index 0, the empty cells,
    /// included). Fails on a scale outside `1..=MAX_SCALE`, a placed model with an undecided
    /// index, or a scene graph the walk refuses.
    pub fn load(file: &VoxFile, map: &VoxMap, opts: SceneOptions) -> Result<Self, SceneError> {
        if !(1..=MAX_SCALE).contains(&opts.scale) {
            return Err(SceneError::Scale(opts.scale));
        }
        let found = walk(file, opts.honor_hidden)?;
        let k = opts.scale;
        let mut prefabs: Vec<Arc<Prefab>> = Vec::new();
        let mut by_model: BTreeMap<(usize, bool), usize> = BTreeMap::new();
        let mut placements = Vec::with_capacity(found.len());
        let mut layers: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
        let mut unlayered: Vec<usize> = Vec::new();
        let mut stage_groups: BTreeMap<u32, (String, Vec<usize>)> = BTreeMap::new();
        let mut ungrouped: Vec<usize> = Vec::new();
        let mut bounds: Option<([i32; 3], [i32; 3])> = None;
        let mut total_non_skip = 0u64;
        for f in found {
            let (rot, mirror) = f.frame.split();
            let index = match by_model.get(&(f.model, mirror)) {
                Some(&i) => i,
                None => {
                    let p = model_prefab(
                        &file.models[f.model],
                        f.model,
                        map,
                        mirror,
                        k,
                        &mut total_non_skip,
                    )?;
                    prefabs.push(Arc::new(p));
                    by_model.insert((f.model, mirror), prefabs.len() - 1);
                    prefabs.len() - 1
                }
            };
            let size = prefabs[index].size();
            let turned = rot.apply_size(size);
            let mut origin = [0i32; 3];
            let mut hi = [0i32; 3];
            for c in 0..3 {
                let t = i64::from(f.translation[c]) * i64::from(k);
                let lo64 = t - i64::from(turned[c] / 2);
                origin[c] = i32::try_from(lo64).map_err(|_| {
                    SceneError::Vox(VoxError::Malformed {
                        chunk: *b"nTRN",
                        what: "a scaled _t overflows i32",
                    })
                })?;
                if turned[c] > 0 {
                    let hi64 = lo64 + i64::from(turned[c]) - 1;
                    hi[c] = i32::try_from(hi64).map_err(|_| {
                        SceneError::Vox(VoxError::Malformed {
                            chunk: *b"nTRN",
                            what: "placement bounds overflow i32",
                        })
                    })?;
                }
            }
            if let Some(l) = f.layer {
                layers.entry(l).or_default().push(placements.len());
            } else {
                unlayered.push(placements.len());
            }
            if let Some((n, name)) = f.stage_group {
                stage_groups
                    .entry(n)
                    .or_insert_with(|| (name, Vec::new()))
                    .1
                    .push(placements.len());
            } else {
                ungrouped.push(placements.len());
            }
            if !turned.contains(&0) {
                bounds = Some(match bounds {
                    None => (origin, hi),
                    Some((a, b)) => (
                        [0, 1, 2].map(|c| a[c].min(origin[c])),
                        [0, 1, 2].map(|c| b[c].max(hi[c])),
                    ),
                });
            }
            placements.push((index, VoxelCoord(origin), rot));
        }
        if let Some((a, b)) = bounds
            && (0..3).any(|c| i64::from(b[c]) - i64::from(a[c]) > i64::from(i32::MAX))
        {
            return Err(SceneError::Vox(VoxError::Malformed {
                chunk: *b"nTRN",
                what: "scene bounds span overflows i32",
            }));
        }
        let layers: Vec<(String, Vec<usize>)> = layers
            .into_iter()
            .map(|(l, v)| {
                let name = file
                    .layers
                    .get(&l)
                    .map(|x| x.name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| format!("layer {l}"));
                (name, v)
            })
            .collect();
        let stages = if layers.len() > 1 {
            let mut out: Vec<Stage> = layers
                .iter()
                .map(|(name, idxs)| Stage {
                    name: name.clone(),
                    placements: idxs.clone(),
                })
                .collect();
            if !unlayered.is_empty() {
                out.push(Stage {
                    name: "other".to_owned(),
                    placements: unlayered,
                });
            }
            out
        } else if !stage_groups.is_empty() {
            let mut out: Vec<Stage> = stage_groups
                .into_values()
                .map(|(name, idxs)| Stage {
                    name,
                    placements: idxs,
                })
                .collect();
            if !ungrouped.is_empty() {
                out.push(Stage {
                    name: "other".to_owned(),
                    placements: ungrouped,
                });
            }
            out
        } else if !placements.is_empty() {
            let name = layers
                .first()
                .map(|(n, _)| n.clone())
                .unwrap_or_else(|| "stage 0".to_owned());
            vec![Stage {
                name,
                placements: (0..placements.len()).collect(),
            }]
        } else {
            Vec::new()
        };
        Ok(Self {
            prefabs,
            placements,
            layers,
            stages,
            bounds: bounds.unwrap_or(([0; 3], [-1; 3])),
        })
    }

    /// The box's size in voxels: zero with no placement.
    pub fn size(&self) -> [u32; 3] {
        let (a, b) = self.bounds;
        [0, 1, 2].map(|k| (i64::from(b[k]) - i64::from(a[k]) + 1).max(0) as u32)
    }

    /// The placements turned `quarters` quarter turns about +z ([`Rot::Z90`] to that power)
    /// about the box's minimum corner, which stays where it is, then moved by `by` voxels, as
    /// `svet_world::StampedSource` and `WorldWriter::stamp` take them. Each placement's rotation is
    /// its own then the turn; its origin is the minimum corner of its turned box. Integer
    /// arithmetic throughout; four quarter turns are none.
    pub fn placed_at(&self, by: [i32; 3], quarters: u8) -> Vec<(Arc<Prefab>, VoxelCoord, Rot)> {
        self.placed_indices(0..self.placements.len(), by, quarters)
    }

    /// The placements of stage `stage_idx` turned `quarters` quarter turns about +z about
    /// the whole scene's minimum corner and moved by `by` voxels, aligning with
    /// [`VoxScene::placed_at`]. Returns an empty list if `stage_idx` is out of range.
    pub fn stage_placed_at(
        &self,
        stage_idx: usize,
        by: [i32; 3],
        quarters: u8,
    ) -> Vec<(Arc<Prefab>, VoxelCoord, Rot)> {
        let Some(stage) = self.stages.get(stage_idx) else {
            return Vec::new();
        };
        self.placed_indices(stage.placements.iter().copied(), by, quarters)
    }

    fn placed_indices(
        &self,
        indices: impl IntoIterator<Item = usize>,
        by: [i32; 3],
        quarters: u8,
    ) -> Vec<(Arc<Prefab>, VoxelCoord, Rot)> {
        let mut turn = Rot::IDENTITY;
        for _ in 0..quarters % 4 {
            turn = turn.then(Rot::Z90);
        }
        let (lo, hi) = (self.bounds.0.map(i64::from), self.bounds.1.map(i64::from));
        // The turned box's minimum relative to the minimum corner, so it comes back to it.
        let back = turn_min_i64(turn, [0; 3], [0, 1, 2].map(|k| hi[k] - lo[k]));
        indices
            .into_iter()
            .map(|idx| {
                let (i, o, r) = self.placements[idx];
                let size = r.apply_size(self.prefabs[i].size());
                let a = [0, 1, 2].map(|k| i64::from(o.0[k]) - lo[k]);
                let b = [0, 1, 2].map(|k| a[k] + i64::from(size[k]) - 1);
                let m = turn_min_i64(turn, a, b);
                let o = VoxelCoord(
                    [0, 1, 2].map(|k| (lo[k] + m[k] - back[k] + i64::from(by[k])) as i32),
                );
                (self.prefabs[i].clone(), o, r.then(turn))
            })
            .collect()
    }

    /// The inclusive box the placements fit in after `quarters` quarter turns
    /// ([`VoxScene::placed_at`]): the same minimum corner, x and y swapped at an odd turn.
    pub fn turned_bounds(&self, quarters: u8) -> ([i32; 3], [i32; 3]) {
        let (lo, hi) = self.bounds;
        if quarters.is_multiple_of(2) {
            return (lo, hi);
        }
        let d = [
            i64::from(hi[1]) - i64::from(lo[1]),
            i64::from(hi[0]) - i64::from(lo[0]),
            i64::from(hi[2]) - i64::from(lo[2]),
        ];
        (
            lo,
            [0, 1, 2].map(|k| {
                (i64::from(lo[k]) + d[k]).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
            }),
        )
    }
}

/// The minimum corner of the box `a..=b` turned by `turn`, in `i64`.
fn turn_min_i64(turn: Rot, a: [i64; 3], b: [i64; 3]) -> [i64; 3] {
    let apply = |v: [i64; 3]| {
        [0, 1, 2].map(|k| {
            let (axis, neg) = turn.row(k);
            let c = v[usize::from(axis)];
            if neg { -c } else { c }
        })
    };
    let (p, q) = (apply(a), apply(b));
    [0, 1, 2].map(|k| p[k].min(q[k]))
}

/// `model` as a prefab through `map`, mirrored along x when `mirror`, each voxel repeated
/// `k` times per axis. Builds sparsely from `model.voxels` without dense `size^3` allocation
/// on empty/skip models, and enforces `MAX_TOTAL_VOXELS` on scaled non-skip voxels.
fn model_prefab(
    model: &VoxModel,
    model_idx: usize,
    map: &VoxMap,
    mirror: bool,
    k: u32,
    total_non_skip: &mut u64,
) -> Result<Prefab, SceneError> {
    let total_cells: u64 = model.size.iter().map(|&v| u64::from(v)).product();
    // Deduplicate in-bounds voxels with last-write-wins, keeping O(model.voxels.len()) memory.
    let mut entries: Vec<(u32, u32, u8)> = Vec::with_capacity(model.voxels.len());
    for (seq, &[x, y, z, i]) in model.voxels.iter().enumerate() {
        if u32::from(x) >= model.size[0]
            || u32::from(y) >= model.size[1]
            || u32::from(z) >= model.size[2]
        {
            continue;
        }
        let mx = if mirror {
            model.size[0] - 1 - u32::from(x)
        } else {
            u32::from(x)
        };
        let key = (u32::from(z) << 16) | (u32::from(y) << 8) | mx;
        entries.push((key, seq as u32, i));
    }
    entries.sort_unstable_by_key(|&(key, seq, _)| (key, seq));
    let mut populated: Vec<(u32, u8)> = Vec::with_capacity(entries.len());
    for (key, _, i) in entries {
        if let Some(last) = populated.last_mut()
            && last.0 == key
        {
            last.1 = i;
        } else {
            populated.push((key, i));
        }
    }

    let mut used = [false; 256];
    if (populated.len() as u64) < total_cells {
        used[0] = true;
    }
    for &(_, i) in &populated {
        used[usize::from(i)] = true;
    }
    let unset: Vec<u8> = (0..=255u8)
        .filter(|&i| used[usize::from(i)] && map.get(i) == Slot::Unset)
        .collect();
    if !unset.is_empty() {
        return Err(SceneError::Unmapped {
            model: model_idx,
            indices: unset,
        });
    }
    // Each index's slot looked up once, not per voxel.
    let slot: [Option<MaterialId>; 256] = std::array::from_fn(|i| match map.get(i as u8) {
        Slot::Air => Some(AIR),
        Slot::Material(m) => Some(m),
        Slot::Skip | Slot::Unset => None,
    });

    let k3 = u64::from(k) * u64::from(k) * u64::from(k);
    let pop_non_skip = populated
        .iter()
        .filter(|&&(_, i)| slot[usize::from(i)].is_some())
        .count() as u64;
    let empty_non_skip = if slot[0].is_some() {
        total_cells.saturating_sub(populated.len() as u64)
    } else {
        0
    };
    let scaled_non_skip = pop_non_skip
        .saturating_add(empty_non_skip)
        .saturating_mul(k3);
    if total_non_skip.saturating_add(scaled_non_skip) > MAX_TOTAL_VOXELS {
        return Err(SceneError::Vox(VoxError::Malformed {
            chunk: *b"XYZI",
            what: "scaled non-skip voxel count exceeds MAX_TOTAL_VOXELS",
        }));
    }
    *total_non_skip += scaled_non_skip;

    let size = model.size.map(|v| v * k);
    if scaled_non_skip == 0 {
        let bricks: u64 = size.iter().map(|&s| u64::from(s.div_ceil(8))).product();
        if bricks > 65_536 {
            return Ok(Prefab::uniform([0, 0, 0], AIR));
        }
        return Ok(SparseBricks::new([0; 3], size).prefab([0; 3], size));
    }
    if populated.is_empty()
        && let Some(bg) = slot[0]
    {
        return Ok(Prefab::uniform(size, bg));
    }
    if slot[0].is_none() {
        let mut sparse = SparseBricks::new([0; 3], size);
        let ki = k as i32;
        for &(key, i) in &populated {
            let Some(m) = slot[usize::from(i)] else {
                continue;
            };
            let x = (key & 0xff) as i32 * ki;
            let y = ((key >> 8) & 0xff) as i32 * ki;
            let z = ((key >> 16) & 0xff) as i32 * ki;
            for dz in 0..ki {
                for dy in 0..ki {
                    for dx in 0..ki {
                        sparse.set([x + dx, y + dy, z + dz], m);
                    }
                }
            }
        }
        return Ok(sparse.prefab([0; 3], size));
    }

    // Background (index 0) is non-skip, so `total_cells * k^3 <= MAX_TOTAL_VOXELS` bounds the
    // dense grid.
    let s = model.size.map(|v| v as usize);
    let mut index = vec![0u8; total_cells as usize];
    for &(key, i) in &populated {
        let x = (key & 0xff) as usize;
        let y = ((key >> 8) & 0xff) as usize;
        let z = ((key >> 16) & 0xff) as usize;
        index[x + s[0] * (y + s[1] * z)] = i;
    }
    if k == 1 {
        let mut voxels = vec![AIR; index.len()];
        let mut mask = vec![0u64; index.len().div_ceil(64)];
        for (at, &i) in index.iter().enumerate() {
            if let Some(m) = slot[usize::from(i)] {
                voxels[at] = m;
                mask[at / 64] |= 1 << (at % 64);
            }
        }
        return Ok(Prefab::new(size, voxels, Some(mask)));
    }
    Ok(Prefab::from_fn(size, |l| {
        let [x, y, z] = l.map(|v| (v / k) as usize);
        slot[usize::from(index[x + s[0] * (y + s[1] * z)])]
    }))
}

/// Every placement of `file`'s scene graph with its composed frame, depth first in child
/// order as [`VoxFile::placements`], reflections allowed, leaving out (when `honor_hidden`)
/// every node whose `_hidden` is 1 and every transform on a hidden layer, at any depth of the
/// path. A placement's layer is that of the first transform on its path, from the root, with a
/// layer id of 0 or more.
fn walk(file: &VoxFile, honor_hidden: bool) -> Result<Vec<Found>, SceneError> {
    let mut out = Vec::new();
    if file.nodes.is_empty() {
        if file.models.len() > MAX_PLACEMENTS {
            return Err(VoxError::Malformed {
                chunk: *b"nSHP",
                what: "places more models than MAX_PLACEMENTS",
            }
            .into());
        }
        for model in 0..file.models.len() {
            out.push(Found {
                model,
                translation: [0; 3],
                frame: Frame::IDENTITY,
                layer: None,
                stage_group: None,
            });
        }
        return Ok(out);
    }
    // Subtrees that place nothing are not entered, so the walk is bounded by the placements
    // times the graph's depth, as `VoxFile::placements`'s.
    let counts = file.check_graph()?;
    let places = |c: &u32| counts.get(c).is_some_and(|&n| n > 0);
    let hidden_layer = |l: i32| file.layers.get(&l).is_some_and(|x| x.hidden);
    let mut stack = vec![(
        0u32,
        [0i64; 3],
        Frame::IDENTITY,
        None::<i32>,
        None::<(u32, String)>,
    )];
    while let Some((id, t, frame, layer, stage_group)) = stack.pop() {
        if honor_hidden && file.hidden.contains(&id) {
            continue;
        }
        let stage_group =
            stage_group.or_else(|| file.names.get(&id).and_then(|n| parse_stage_group(n)));
        match &file.nodes[&id] {
            Node::Transform {
                child,
                translation,
                rot,
            } => {
                if !places(child) {
                    continue;
                }
                // Every layered transform on the path can hide it; the outermost names it.
                let l = file.layer_of(id);
                if l >= 0 && honor_hidden && hidden_layer(l) {
                    continue;
                }
                let layer = layer.or((l >= 0).then_some(l));
                let d = frame.apply_i64(*translation);
                let mut sum = [0i64; 3];
                for k in 0..3 {
                    sum[k] = t[k].checked_add(d[k]).ok_or(VoxError::Malformed {
                        chunk: *b"nTRN",
                        what: "composed _t overflows i32",
                    })?;
                    if i32::try_from(sum[k]).is_err() {
                        return Err(VoxError::Malformed {
                            chunk: *b"nTRN",
                            what: "composed _t overflows i32",
                        }
                        .into());
                    }
                }
                let own = Frame::of_node(file, id, *rot);
                stack.push((*child, sum, own.then(frame), layer, stage_group));
            }
            Node::Group { children } => {
                stack.extend(
                    children
                        .iter()
                        .rev()
                        .filter(|c| places(c))
                        .map(|&c| (c, t, frame, layer, stage_group.clone())),
                );
            }
            Node::Shape { models } => {
                let translation = t.map(|v| v as i32);
                for &m in models {
                    if out.len() == MAX_PLACEMENTS {
                        return Err(VoxError::Malformed {
                            chunk: *b"nSHP",
                            what: "places more models than MAX_PLACEMENTS",
                        }
                        .into());
                    }
                    out.push(Found {
                        model: m as usize,
                        translation,
                        frame,
                        layer,
                        stage_group: stage_group.clone(),
                    });
                }
            }
        }
    }
    Ok(out)
}
