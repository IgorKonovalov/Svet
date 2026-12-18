//! The castle box's tiles, each a `.vox` model of at most 256 voxels an axis, and the writer
//! that builds them on any number of threads into one scene.

use std::sync::atomic::{AtomicUsize, Ordering};

use svet_assets::{
    VoxFile, VoxModel,
    vox::{Node, VoxLayer},
};
use svet_world::Rot;

use crate::parts::{Part, Stage, declared_by, index_at, parts};
use crate::{Fortress, PALETTE_COLORS};

/// One tile of the castle box: its castle-local minimum corner and its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub lo: [i32; 3],
    pub size: [u32; 3],
}

impl Tile {
    /// Whether this is a dungeon tile (below the floor).
    pub fn dungeon(&self) -> bool {
        self.lo[2] < 0
    }

    /// Voxels in the tile.
    pub fn len(&self) -> usize {
        self.size.iter().map(|&s| s as usize).product()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The hall's 27 tiles ([`tiles_of`] the hall's fortress).
pub fn tiles() -> Vec<Tile> {
    tiles_of(Fortress::Hall)
}

/// `fortress`'s tiles: its box's `u` and `v` split every 256 from its minimum (the hall's
/// 600 at 256, 256, 88; the crusader's 1200 at four 256s and 176), `w` at the 100 below the
/// floor, then every 256 above it to the box's top (the hall's 256 and 194, the crusader's
/// 256, 256 and 128). Ordered by layer (below the floor, then upward), then `v`, then `u`.
pub fn tiles_of(fortress: Fortress) -> Vec<Tile> {
    let (lo, hi) = (fortress.box_lo(), fortress.box_hi());
    let split = |a: i32, b: i32| -> Vec<(i32, u32)> {
        (a..b)
            .step_by(256)
            .map(|c| (c, (b - c).min(256) as u32))
            .collect()
    };
    let uv = split(lo[0], hi[0]);
    let mut layers = split(lo[2], 0);
    layers.extend(split(0, hi[2]));
    let mut out = Vec::with_capacity(layers.len() * uv.len() * uv.len());
    for (w, sw) in layers {
        for &(v, sv) in &uv {
            for &(u, su) in &uv {
                out.push(Tile {
                    lo: [u, v, w],
                    size: [su, sv, sw],
                });
            }
        }
    }
    out
}

/// The tile's voxels with a non-zero index, `x` fastest, then `y`, then `z`, each with the
/// stage of the part that claimed it.
fn tile_voxels(all: &[Part], tile: Tile) -> Vec<([u8; 4], Stage)> {
    let hi = [0, 1, 2].map(|k| tile.lo[k] + tile.size[k] as i32);
    let parts: Vec<&Part> = all.iter().filter(|p| p.meets(tile.lo, hi)).collect();
    let [sx, sy, _] = tile.size.map(|s| s as usize);
    // The parts whose box covers each column, in evaluation order, flattened into one CSR
    // buffer to avoid one Vec allocation per column.
    let mut col_parts: Vec<&Part> = Vec::with_capacity(sx * sy);
    let mut col_offsets: Vec<u32> = Vec::with_capacity(sx * sy + 1);
    col_offsets.push(0);
    let mut row_parts: Vec<&Part> = Vec::with_capacity(parts.len());
    for y in 0..sy as i32 {
        let v = tile.lo[1] + y;
        row_parts.clear();
        row_parts.extend(
            parts
                .iter()
                .copied()
                .filter(|p| (p.lo[1]..p.hi[1]).contains(&v)),
        );
        for x in 0..sx as i32 {
            let u = tile.lo[0] + x;
            for &p in &row_parts {
                if (p.lo[0]..p.hi[0]).contains(&u) {
                    col_parts.push(p);
                }
            }
            col_offsets.push(u32::try_from(col_parts.len()).expect("column parts fit in u32"));
        }
    }
    let mut voxels = Vec::new();
    for z in 0..tile.size[2] {
        let w = tile.lo[2] + z as i32;
        for y in 0..tile.size[1] {
            let row_base = sx * y as usize;
            let v = tile.lo[1] + y as i32;
            for x in 0..tile.size[0] {
                let idx = x as usize + row_base;
                let start = col_offsets[idx] as usize;
                let end = col_offsets[idx + 1] as usize;
                if start == end {
                    continue;
                }
                let (i, stage) = index_at(&col_parts[start..end], tile.lo[0] + x as i32, v, w);
                if let (1.., Some(stage)) = (i, stage) {
                    voxels.push(([x as u8, y as u8, z as u8, i], stage));
                }
            }
        }
    }
    voxels
}

/// A built model: its castle-local minimum corner, its stage's layer (`None` in a file of
/// whole tiles) and its voxels.
struct Built {
    lo: [i32; 3],
    stage: Option<Stage>,
    model: VoxModel,
}

/// The tile's models. Staged: one per stage that holds a voxel, in [`Stage::ALL`] order, each
/// cropped to its voxels' box; else one model of the tile's size holding every voxel.
fn tile_models(all: &[Part], tile: Tile, staged: bool) -> Vec<Built> {
    let voxels = tile_voxels(all, tile);
    if !staged {
        return vec![Built {
            lo: tile.lo,
            stage: None,
            model: VoxModel {
                size: tile.size,
                voxels: voxels.into_iter().map(|(v, _)| v).collect(),
            },
        }];
    }
    let mut out = Vec::new();
    for stage in Stage::ALL {
        let mine: Vec<[u8; 4]> = voxels
            .iter()
            .filter(|(_, s)| *s == stage)
            .map(|(v, _)| *v)
            .collect();
        if mine.is_empty() {
            continue;
        }
        let min = [0, 1, 2].map(|k| mine.iter().map(|v| v[k]).min().unwrap_or(0));
        let max = [0, 1, 2].map(|k| mine.iter().map(|v| v[k]).max().unwrap_or(0));
        out.push(Built {
            lo: [0, 1, 2].map(|k| tile.lo[k] + i32::from(min[k])),
            stage: Some(stage),
            model: VoxModel {
                size: [0, 1, 2].map(|k| u32::from(max[k] - min[k]) + 1),
                voxels: mine
                    .iter()
                    .map(|v| [v[0] - min[0], v[1] - min[1], v[2] - min[2], v[3]])
                    .collect(),
            },
        });
    }
    out
}

/// The castle as a `.vox` scene: for each tile in [`tiles`] order, one model per [`Stage`]
/// that holds a voxel there, cropped to that stage's voxels, on the stage's layer (one `LAYR`
/// per stage, named [`Stage::name`], in [`Stage::ALL`] order), under a root transform and a
/// group, each model behind its own transform whose `_t` puts the model's centre (`lo + size /
/// 2`) at its castle-local place. Tiles are built on up to `threads` threads; the result does
/// not depend on the count.
pub fn castle_vox_on(threads: usize) -> VoxFile {
    castle_vox_where(threads, |_| true)
}

/// [`castle_vox_on`] built from only the tiles `keep` accepts: a view that needs part of the
/// castle builds and holds only that part.
pub fn castle_vox_where(threads: usize, keep: impl Fn(&Tile) -> bool) -> VoxFile {
    fortress_vox_where(Fortress::Hall, threads, keep)
}

/// [`castle_vox_where`] for `fortress`: its parts over its tiles ([`tiles_of`]).
pub fn fortress_vox_where(
    fortress: Fortress,
    threads: usize,
    keep: impl Fn(&Tile) -> bool,
) -> VoxFile {
    build(fortress, threads, keep, true)
}

/// The castle as one model of the tile's size per tile that lists any voxel, unstaged and on
/// no layer: [`castle_vox_where`]'s voxels as whole tiles, the reference its stages partition.
pub fn castle_vox_tiles_where(threads: usize, keep: impl Fn(&Tile) -> bool) -> VoxFile {
    fortress_vox_tiles_where(Fortress::Hall, threads, keep)
}

/// [`castle_vox_tiles_where`] for `fortress`.
pub fn fortress_vox_tiles_where(
    fortress: Fortress,
    threads: usize,
    keep: impl Fn(&Tile) -> bool,
) -> VoxFile {
    build(fortress, threads, keep, false)
}

fn build(
    fortress: Fortress,
    threads: usize,
    keep: impl Fn(&Tile) -> bool,
    staged: bool,
) -> VoxFile {
    let parts = parts(fortress);
    let tiles: Vec<Tile> = tiles_of(fortress).into_iter().filter(|t| keep(t)).collect();
    let next = AtomicUsize::new(0);
    let mut built: Vec<Option<Vec<Built>>> = (0..tiles.len()).map(|_| None).collect();
    std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads.clamp(1, tiles.len().max(1)))
            .map(|k| {
                std::thread::Builder::new()
                    .name(format!("castle build {k}"))
                    .spawn_scoped(s, || {
                        profiling::register_thread!();
                        let mut out = Vec::new();
                        loop {
                            let k = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&t) = tiles.get(k) else { break };
                            out.push((k, tile_models(&parts, t, staged)));
                        }
                        out
                    })
                    .expect("the OS starts a thread")
            })
            .collect();
        for h in workers {
            for (k, m) in h.join().expect("a castle tile worker panicked") {
                built[k] = Some(m);
            }
        }
    });
    let placed: Vec<Built> = built
        .into_iter()
        .flat_map(|m| m.expect("every tile is built"))
        .filter(|b| !b.model.voxels.is_empty())
        .collect();
    let mut nodes = std::collections::BTreeMap::new();
    let mut node_layers = std::collections::BTreeMap::new();
    nodes.insert(
        0,
        Node::Transform {
            child: 1,
            translation: [0; 3],
            rot: Rot::IDENTITY,
        },
    );
    nodes.insert(
        1,
        Node::Group {
            children: (0..placed.len() as u32).map(|k| 2 + 2 * k).collect(),
        },
    );
    for (k, b) in placed.iter().enumerate() {
        let id = 2 + 2 * k as u32;
        let size = b.model.size;
        nodes.insert(
            id,
            Node::Transform {
                child: id + 1,
                translation: [0, 1, 2].map(|a| b.lo[a] + (size[a] / 2) as i32),
                rot: Rot::IDENTITY,
            },
        );
        // A transform's layer is 0 unless the file says otherwise.
        if let Some(l) = b.stage.map(Stage::layer).filter(|&l| l != 0) {
            node_layers.insert(id, l);
        }
        nodes.insert(
            id + 1,
            Node::Shape {
                models: vec![k as u32],
            },
        );
    }
    let layers = if staged {
        Stage::ALL
            .into_iter()
            .map(|s| {
                (
                    s.layer(),
                    VoxLayer {
                        name: s.name().to_owned(),
                        hidden: false,
                    },
                )
            })
            .collect()
    } else {
        std::collections::BTreeMap::new()
    };
    // The castle's colours up to the list's highest index, so a list's file does not change
    // with rows only another list writes.
    let n = usize::from(declared_by(&parts).last().copied().unwrap_or(0));
    let mut palette = svet_assets::vox::DEFAULT_PALETTE;
    palette[1..=n].copy_from_slice(&PALETTE_COLORS[..n]);
    VoxFile {
        version: 200,
        models: placed.into_iter().map(|b| b.model).collect(),
        palette,
        nodes,
        node_layers,
        layers,
        ..VoxFile::default()
    }
}

/// The stage of each of `file`'s models, by its transform's layer: the castle's writer puts
/// model `k` behind transform `2 + 2 k`. `None` for a layer that is no stage.
pub fn model_stages(file: &VoxFile) -> Vec<Option<Stage>> {
    (0..file.models.len() as u32)
        .map(|k| {
            let l = file.layer_of(2 + 2 * k);
            Stage::ALL.into_iter().find(|s| s.layer() == l)
        })
        .collect()
}

/// [`castle_vox_on`] on the machine's available threads.
pub fn castle_vox() -> VoxFile {
    castle_vox_on(std::thread::available_parallelism().map_or(1, usize::from))
}

/// How many voxels of each palette index the file's models list.
pub fn index_counts(file: &VoxFile) -> [u64; 256] {
    let mut n = [0u64; 256];
    for m in &file.models {
        for v in &m.voxels {
            n[usize::from(v[3])] += 1;
        }
    }
    n
}

/// `fortress`'s index at every castle-local voxel of the box `lo..hi` (maximum exclusive),
/// `u` fastest, then `v`, then `w`: its parts evaluated over the box directly, the last claim
/// winning as in the tiles, for a query that needs a slab of the castle and not its file.
pub fn indices_in(fortress: Fortress, lo: [i32; 3], hi: [i32; 3]) -> Vec<u8> {
    let size = [0, 1, 2].map(|k| (hi[k] - lo[k]).max(0) as usize);
    let mut out = vec![0u8; size.iter().product()];
    for p in parts(fortress).iter().filter(|p| p.meets(lo, hi)) {
        let a = [0, 1, 2].map(|k| p.lo[k].max(lo[k]));
        let b = [0, 1, 2].map(|k| p.hi[k].min(hi[k]));
        for w in a[2]..b[2] {
            for v in a[1]..b[1] {
                for u in a[0]..b[0] {
                    if let Some((i, _)) = (p.rule)(u, v, w) {
                        let [x, y, z] = [u - lo[0], v - lo[1], w - lo[2]].map(|c| c as usize);
                        out[x + size[0] * (y + size[1] * z)] = i;
                    }
                }
            }
        }
    }
    out
}
