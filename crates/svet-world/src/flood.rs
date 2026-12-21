//! Deterministic bounded hydrostatic flooding after a `Mode::Carve` in a liquid world
//! (Plan 0034): inspects resident lateral and `+z` neighbours of every carved voxel for
//! `LIQUID`, finds each liquid column's surface height, and BFS-floods connected resident
//! `AIR` at or below that height up to [`MAX_HYDROSTATIC_FLOOD`] voxels.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};

use crate::brick::Brick;
use crate::coarse::CellCoord;
use crate::coords::{BRICK_EDGE, ChunkCoord, VoxelCoord, local_of_index};
use crate::material::{AIR, MaterialId, MaterialTable};
use crate::packed::{KernelMode, PackedStats};
use crate::store::{ChunkMap, ChunkReader, World, write};
use crate::tally::Tally;

/// Maximum voxels a single [`crate::Mode::Carve`] hydrostatic flood fills across resident
/// chunks (Plan 0034). Keeps shoreline and underwater cavity flooding bounded and
/// deterministic.
pub const MAX_HYDROSTATIC_FLOOD: usize = 32_768;

/// Maximum upward `+z` voxel walk when resolving an adjacent liquid voxel's hydrostatic
/// surface height.
const MAX_SURFACE_WALK: i32 = 256;

/// Probed-only multiplicative hash for voxel coordinates during hydrostatic flooding.
#[derive(Default)]
struct VoxelHasher(u64);

impl VoxelHasher {
    fn mix(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for VoxelHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.mix(u64::from(b));
        }
    }

    fn write_i32(&mut self, i: i32) {
        self.mix(u64::from(i as u32));
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

fn checked_offset(v: [i32; 3], d: [i32; 3]) -> Option<[i32; 3]> {
    Some([
        v[0].checked_add(d[0])?,
        v[1].checked_add(d[1])?,
        v[2].checked_add(d[2])?,
    ])
}

fn voxel_material(reader: &mut ChunkReader<'_>, v: [i32; 3]) -> Option<MaterialId> {
    let vc = VoxelCoord(v);
    let chunk = reader.chunk(vc.chunk())?;
    Some(chunk.brick(vc.brick_slot()).get(vc.index_in_brick()))
}

/// Walks `+z` from `u` while resident voxels match `liquid` (up to [`MAX_SURFACE_WALK`]
/// voxels, skipping uniform bricks) to find the local hydrostatic surface height.
fn liquid_surface_z(reader: &mut ChunkReader<'_>, u: [i32; 3], liquid: MaterialId) -> i32 {
    let be = BRICK_EDGE;
    let mut top = u[2];
    let limit = u[2].saturating_add(MAX_SURFACE_WALK);
    while top < limit {
        let Some(next_z) = top.checked_add(1) else {
            break;
        };
        let vc = VoxelCoord([u[0], u[1], next_z]);
        let Some(chunk) = reader.chunk(vc.chunk()) else {
            break;
        };
        let brick = chunk.brick(vc.brick_slot());
        match brick {
            Brick::Uniform(m) if *m == liquid => {
                let brick_top = next_z - next_z.rem_euclid(be) + (be - 1);
                top = brick_top.min(limit);
            }
            Brick::Uniform(_) => break,
            Brick::Full(_) => {
                let brick_top = (next_z - next_z.rem_euclid(be) + (be - 1)).min(limit);
                let mut stopped = false;
                for z in next_z..=brick_top {
                    let vz = VoxelCoord([u[0], u[1], z]);
                    if brick.get(vz.index_in_brick()) == liquid {
                        top = z;
                    } else {
                        stopped = true;
                        break;
                    }
                }
                if stopped {
                    break;
                }
            }
        }
    }
    top
}

/// Runs bounded deterministic hydrostatic flooding after a `Mode::Carve` in a liquid world.
pub(crate) fn hydrostatic_flood(
    world: &World,
    map: &ChunkMap,
    mats: &MaterialTable,
    carved: &BTreeMap<CellCoord, [u64; 8]>,
    tally: &mut Tally,
    stats: &mut PackedStats,
    touched: &mut Vec<ChunkCoord>,
) {
    const FLOOD_DIRS: [[i32; 3]; 6] = [
        [-1, 0, 0],
        [1, 0, 0],
        [0, -1, 0],
        [0, 1, 0],
        [0, 0, -1],
        [0, 0, 1],
    ];

    let mut reader = ChunkReader::new(map);
    let seeds = collect_flood_seeds(&mut reader, mats, carved);
    if seeds.is_empty() {
        return;
    }

    let mut visited: HashMap<[i32; 3], (i32, MaterialId), BuildHasherDefault<VoxelHasher>> =
        HashMap::default();
    let mut queue: VecDeque<([i32; 3], MaterialId, i32)> = VecDeque::new();
    let mut flooded: Vec<[i32; 3]> = Vec::new();

    for (v, mat, sz) in seeds {
        if let Some((prev_sz, prev_mat)) = visited.get_mut(&v) {
            if sz > *prev_sz || (sz == *prev_sz && mat < *prev_mat) {
                *prev_sz = sz;
                *prev_mat = mat;
                queue.push_back((v, mat, sz));
            }
            continue;
        }
        if flooded.len() >= MAX_HYDROSTATIC_FLOOD {
            break;
        }
        if voxel_material(&mut reader, v) != Some(AIR) {
            continue;
        }
        visited.insert(v, (sz, mat));
        flooded.push(v);
        queue.push_back((v, mat, sz));
    }

    while let Some((v, mat, sz)) = queue.pop_front() {
        if visited
            .get(&v)
            .is_some_and(|&(best_sz, best_m)| best_sz > sz || (best_sz == sz && best_m < mat))
        {
            continue;
        }
        for dir in FLOOD_DIRS {
            let Some(w) = checked_offset(v, dir) else {
                continue;
            };
            if w[2] > sz {
                continue;
            }
            if let Some((prev_sz, prev_mat)) = visited.get_mut(&w) {
                if sz > *prev_sz || (sz == *prev_sz && mat < *prev_mat) {
                    *prev_sz = sz;
                    *prev_mat = mat;
                    queue.push_back((w, mat, sz));
                }
                continue;
            }
            if flooded.len() >= MAX_HYDROSTATIC_FLOOD {
                continue;
            }
            if voxel_material(&mut reader, w) != Some(AIR) {
                continue;
            }
            visited.insert(w, (sz, mat));
            flooded.push(w);
            queue.push_back((w, mat, sz));
        }
    }
    drop(reader);

    if !flooded.is_empty() {
        let filled: Vec<([i32; 3], MaterialId)> =
            flooded.into_iter().map(|v| (v, visited[&v].1)).collect();
        apply_flood_writes(world, map, carved, &filled, tally, stats, touched);
    }
}

/// Collects hydrostatic flood seeds from carved voxels in deterministic ascending `(z, y, x)`
/// order, recording the highest adjacent liquid column's surface height and material id.
fn collect_flood_seeds(
    reader: &mut ChunkReader<'_>,
    mats: &MaterialTable,
    carved: &BTreeMap<CellCoord, [u64; 8]>,
) -> Vec<([i32; 3], MaterialId, i32)> {
    const SEED_DIRS: [[i32; 3]; 5] = [[-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0], [0, 0, 1]];

    let mut carved_voxels = Vec::new();
    for (&cell, bits) in carved {
        let base = cell.min_voxel().0;
        for (z, &word) in bits.iter().enumerate() {
            let mut rem = word;
            while rem != 0 {
                let b = rem.trailing_zeros() as usize;
                rem &= rem - 1;
                let l = local_of_index(64 * z + b);
                carved_voxels.push([
                    base[0] + l[0] as i32,
                    base[1] + l[1] as i32,
                    base[2] + l[2] as i32,
                ]);
            }
        }
    }
    carved_voxels.sort_unstable_by_key(|v| (v[2], v[1], v[0]));

    let mut seeds = Vec::new();
    for v in carved_voxels {
        let mut best: Option<(i32, MaterialId)> = None;
        for dir in SEED_DIRS {
            let Some(u) = checked_offset(v, dir) else {
                continue;
            };
            let Some(m) = voxel_material(reader, u) else {
                continue;
            };
            if !mats.is_liquid(m) {
                continue;
            }
            let sz = liquid_surface_z(reader, u, m);
            if best.is_none_or(|(bsz, bm)| sz > bsz || (sz == bsz && m < bm)) {
                best = Some((sz, m));
            }
        }
        if let Some((sz, m)) = best {
            seeds.push((v, m, sz));
        }
    }
    seeds
}

/// Writes the flooded voxels per chunk/brick, updating `tally` for pre-existing air voxels
/// outside the carved set and recording every modified chunk in `touched`.
fn apply_flood_writes(
    world: &World,
    map: &ChunkMap,
    carved: &BTreeMap<CellCoord, [u64; 8]>,
    filled: &[([i32; 3], MaterialId)],
    tally: &mut Tally,
    stats: &mut PackedStats,
    touched: &mut Vec<ChunkCoord>,
) {
    let mut by_chunk: BTreeMap<ChunkCoord, BTreeMap<(usize, MaterialId), [u64; 8]>> =
        BTreeMap::new();
    for &(v, mat) in filled {
        let vc = VoxelCoord(v);
        let chunk_coord = vc.chunk();
        let slot = vc.brick_slot();
        let idx = vc.index_in_brick();
        by_chunk
            .entry(chunk_coord)
            .or_default()
            .entry((slot, mat))
            .or_insert([0u64; 8])[idx / 64] |= 1u64 << (idx % 64);
        let cell = CellCoord::from(chunk_coord, slot);
        let was_carved = carved
            .get(&cell)
            .is_some_and(|bits| (bits[idx / 64] >> (idx % 64)) & 1 != 0);
        if !was_carved {
            tally.count(AIR, 1);
            let v64 = v.map(i64::from);
            tally.bound(v64, v64);
        }
    }

    for (coord, fills) in by_chunk {
        let mut chunk = write(&map[&coord]);
        let mut mask = [0u64; 8];
        for ((slot, mat), shape) in fills {
            let brick = chunk.brick_mut(slot);
            if brick
                .edit_planar(
                    KernelMode::Fill {
                        to: mat,
                        displace: &[],
                    },
                    &shape,
                    &mut |_, _| {},
                    stats,
                )
                .is_some()
            {
                mask[slot / 64] |= 1 << (slot % 64);
            }
        }
        if mask != [0u64; 8] {
            chunk.mark_edited();
            world.store.note_edit(coord, mask);
            touched.push(coord);
        }
    }
    touched.sort_unstable();
    touched.dedup();
}
