//! The castle box's tiles, each a `.vox` model of at most 256 voxels an axis, and the writer
//! that builds them on any number of threads into one scene.

use std::sync::atomic::{AtomicUsize, Ordering};

use svet_assets::{VoxFile, VoxModel, vox::Node};
use svet_world::Rot;

use crate::PALETTE_COLORS;
use crate::parts::{Part, index_at, parts};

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

/// The 27 tiles: `u` and `v` split at 256, 256, 88; `w` at the dungeon's 100 below the floor,
/// then 256 and 144 above it. Ordered by layer (dungeon, lower, upper), then `v`, then `u`.
pub fn tiles() -> Vec<Tile> {
    const UV: [(i32, u32); 3] = [(0, 256), (256, 256), (512, 88)];
    const W: [(i32, u32); 3] = [(-100, 100), (0, 256), (256, 144)];
    let mut out = Vec::with_capacity(27);
    for (w, sw) in W {
        for (v, sv) in UV {
            for (u, su) in UV {
                out.push(Tile {
                    lo: [u, v, w],
                    size: [su, sv, sw],
                });
            }
        }
    }
    out
}

/// The tile's model: its voxels with a non-zero index, `x` fastest, then `y`, then `z`.
pub(crate) fn tile_model(all: &[Part], tile: Tile) -> VoxModel {
    let hi = [0, 1, 2].map(|k| tile.lo[k] + tile.size[k] as i32);
    let parts: Vec<&Part> = all.iter().filter(|p| p.meets(tile.lo, hi)).collect();
    let [sx, sy, _] = tile.size.map(|s| s as usize);
    // The parts whose box covers each column, in evaluation order.
    let mut columns: Vec<Vec<&Part>> = Vec::with_capacity(sx * sy);
    for y in 0..sy as i32 {
        for x in 0..sx as i32 {
            let (u, v) = (tile.lo[0] + x, tile.lo[1] + y);
            columns.push(
                parts
                    .iter()
                    .copied()
                    .filter(|p| (p.lo[0]..p.hi[0]).contains(&u) && (p.lo[1]..p.hi[1]).contains(&v))
                    .collect(),
            );
        }
    }
    let mut voxels = Vec::new();
    for z in 0..tile.size[2] {
        let w = tile.lo[2] + z as i32;
        for y in 0..tile.size[1] {
            for x in 0..tile.size[0] {
                let col = &columns[x as usize + sx * y as usize];
                if col.is_empty() {
                    continue;
                }
                let i = index_at(col, tile.lo[0] + x as i32, tile.lo[1] + y as i32, w);
                if i != 0 {
                    voxels.push([x as u8, y as u8, z as u8, i]);
                }
            }
        }
    }
    VoxModel {
        size: tile.size,
        voxels,
    }
}

/// The castle as a `.vox` scene: one model per tile that lists any voxel, in [`tiles`] order,
/// under a root transform and a group, each model behind its own transform whose `_t` puts
/// the model's centre (`lo + size / 2`) at its castle-local place. Tiles are built on up to
/// `threads` threads; the result does not depend on the count.
pub fn castle_vox_on(threads: usize) -> VoxFile {
    castle_vox_where(threads, |_| true)
}

/// [`castle_vox_on`] built from only the tiles `keep` accepts: a view that needs part of the
/// castle builds and holds only that part.
pub fn castle_vox_where(threads: usize, keep: impl Fn(&Tile) -> bool) -> VoxFile {
    let parts = parts();
    let tiles: Vec<Tile> = tiles().into_iter().filter(|t| keep(t)).collect();
    let next = AtomicUsize::new(0);
    let mut built: Vec<Option<VoxModel>> = vec![None; tiles.len()];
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
                            out.push((k, tile_model(&parts, t)));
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
    let mut models = Vec::new();
    let mut placed = Vec::new();
    for (t, m) in tiles.iter().zip(built) {
        let m = m.expect("every tile is built");
        if !m.voxels.is_empty() {
            placed.push(*t);
            models.push(m);
        }
    }
    let mut nodes = std::collections::BTreeMap::new();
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
            children: (0..models.len() as u32).map(|k| 2 + 2 * k).collect(),
        },
    );
    for (k, t) in placed.iter().enumerate() {
        let id = 2 + 2 * k as u32;
        nodes.insert(
            id,
            Node::Transform {
                child: id + 1,
                translation: [0, 1, 2].map(|a| t.lo[a] + (t.size[a] / 2) as i32),
                rot: Rot::IDENTITY,
            },
        );
        nodes.insert(
            id + 1,
            Node::Shape {
                models: vec![k as u32],
            },
        );
    }
    let mut palette = svet_assets::vox::DEFAULT_PALETTE;
    palette[1..=PALETTE_COLORS.len()].copy_from_slice(&PALETTE_COLORS);
    VoxFile {
        version: 200,
        models,
        palette,
        nodes,
        ..VoxFile::default()
    }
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
