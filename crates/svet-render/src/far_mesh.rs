//! The far field's meshes (ADR-0095): each clip chunk's exposed cell faces as quads, merged
//! greedily per slice; the mirror's pool holds them on the GPU for the raster pass.
//!
//! A cell is solid when its material is opaque; a translucent cell is air, as it is to the
//! march. A face is exposed when the cell across it is not solid, read across the chunk's faces
//! from the neighbouring clip chunk of the same level (absent is air). A quad merges the
//! exposed faces of one slice and one material over a rectangle of cells; its two words are
//! the layout `far_raster.wgsl` reads. The mesh is a pure function of the chunk and its six
//! neighbours as the caller hands them (the mirror meshes a `Cells` chunk alone).

use std::sync::Arc;

use svet_world::MaterialId;
use svet_world::layout::Brick;
use svet_world::lod::ClipChunk;

/// Cells along a clip chunk's edge.
const N: usize = 64;

/// One clip chunk's solid cells: one word per row (index `z * 64 + y`), bit `x`.
type Rows = Vec<u64>;

/// The solid rows of `chunk`, `opaque` telling a solid material from air and translucency.
fn solid_rows(chunk: &ClipChunk, opaque: &impl Fn(MaterialId) -> bool) -> Rows {
    solid_rows_of(chunk, opaque, None)
}

/// The solid rows of `chunk`'s bricks whose coordinate on `face.0` is `face.1` (every brick
/// for `None`); the other bricks' bits stay clear. A neighbour's face slice is all a mesh
/// reads of it: its 64 bricks of that side, not its 512.
fn solid_rows_of(
    chunk: &ClipChunk,
    opaque: &impl Fn(MaterialId) -> bool,
    face: Option<(usize, usize)>,
) -> Rows {
    match chunk {
        ClipChunk::Uniform(m) => vec![if opaque(*m) { u64::MAX } else { 0 }; N * N],
        ClipChunk::Uploaded { .. } => unreachable!("solid_rows_of requires materialized ClipChunk"),
        ClipChunk::Cells(ch) => {
            let mut rows = vec![0u64; N * N];
            for slot in 0..512 {
                let b = svet_world::layout::brick_of_slot(slot).map(|v| v as usize);
                if face.is_some_and(|(axis, at)| b[axis] != at) {
                    continue;
                }
                let brick = ch.brick(slot);
                let mut mask = svet_world::layout::solid_mask(brick);
                if let Brick::Full(_) = brick {
                    for (z, m) in mask.iter_mut().enumerate() {
                        let mut bits = *m;
                        while bits != 0 {
                            let i = bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            if !opaque(brick.get(i + 64 * z)) {
                                *m &= !(1 << i);
                            }
                        }
                    }
                } else if let Brick::Uniform(m) = brick
                    && !opaque(*m)
                {
                    mask = [0; 8];
                }
                for (z, m) in mask.iter().enumerate() {
                    for y in 0..8 {
                        let byte = (m >> (8 * y)) & 0xFF;
                        rows[(8 * b[2] + z) * N + 8 * b[1] + y] |= byte << (8 * b[0]);
                    }
                }
            }
            rows
        }
    }
}

/// Meshes `chunk` at `at` into `out`, `beside(axis, dir)` giving the neighbouring clip chunk
/// toward minus (`dir` 0) or plus (1) on `axis`, `None` for absent (air). `opaque` marks solid
/// opaque cells (all six faces); `liquid` marks `LIQUID` cells whose exposed `+z` top faces are
/// meshed as quads while clip shadow occupancy stays opaque-only (ADR-0029).
pub(crate) fn mesh_chunk(
    chunk: &ClipChunk,
    beside: impl Fn(usize, usize) -> Option<Arc<ClipChunk>>,
    opaque: impl Fn(MaterialId) -> bool,
    liquid: impl Fn(MaterialId) -> bool,
    out: &mut Vec<[u32; 2]>,
) {
    mesh_chunk_rows(chunk, beside, opaque, liquid, out, true);
}

/// [`mesh_chunk`], each neighbour's solid rows built over its facing slice of bricks alone
/// (`face_only`, the brick layer against `chunk`: the last along the axis toward minus, the
/// first toward plus) or over the whole neighbour.
fn mesh_chunk_rows(
    chunk: &ClipChunk,
    beside: impl Fn(usize, usize) -> Option<Arc<ClipChunk>>,
    opaque: impl Fn(MaterialId) -> bool,
    liquid: impl Fn(MaterialId) -> bool,
    out: &mut Vec<[u32; 2]>,
    face_only: bool,
) {
    if let ClipChunk::Uniform(m) = chunk
        && !opaque(*m)
        && !liquid(*m)
    {
        return;
    }
    let rows = solid_rows(chunk, &opaque);
    // Each direction's exposed faces, slice by slice: `faces[s][v]` bit `u`.
    let mut faces = vec![[0u64; N]; N];
    for dir in 0..2 {
        for axis in 0..3 {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let face = face_only.then_some((axis, if dir == 0 { 7 } else { 0 }));
            let nb_chunk = beside(axis, dir);
            let nb = nb_chunk.as_ref().map(|c| solid_rows_of(c, &opaque, face));
            let plus_z = axis == 2 && dir == 1;
            let liq_rows = plus_z.then(|| solid_rows(chunk, &liquid));
            let nb_liq = if plus_z {
                nb_chunk
                    .as_ref()
                    .map(|c| solid_rows_of(c, &|m| opaque(m) || liquid(m), face))
            } else {
                None
            };
            for f in faces.iter_mut() {
                *f = [0; N];
            }
            let mut any = false;
            for z in 0..N {
                for y in 0..N {
                    let mut bits = rows[z * N + y];
                    if bits != 0 {
                        // Bits whose neighbour along `axis` toward `dir` is solid.
                        let covered = match (axis, dir) {
                            (0, 0) => (bits << 1) | nb.as_ref().map_or(0, |r| r[z * N + y] >> 63),
                            (0, _) => {
                                (bits >> 1) | nb.as_ref().map_or(0, |r| (r[z * N + y] & 1) << 63)
                            }
                            (1, 0) if y > 0 => rows[z * N + y - 1],
                            (1, 0) => nb.as_ref().map_or(0, |r| r[z * N + N - 1]),
                            (1, _) if y < N - 1 => rows[z * N + y + 1],
                            (1, _) => nb.as_ref().map_or(0, |r| r[z * N]),
                            (_, 0) if z > 0 => rows[(z - 1) * N + y],
                            (_, 0) => nb.as_ref().map_or(0, |r| r[(N - 1) * N + y]),
                            (_, _) if z < N - 1 => rows[(z + 1) * N + y],
                            (_, _) => nb.as_ref().map_or(0, |r| r[y]),
                        };
                        bits &= !covered;
                    }
                    if let Some(lr) = &liq_rows {
                        let lbits = lr[z * N + y];
                        if lbits != 0 {
                            let lcovered = if z < N - 1 {
                                rows[(z + 1) * N + y] | lr[(z + 1) * N + y]
                            } else {
                                nb_liq.as_ref().map_or(0, |r| r[y])
                            };
                            bits |= lbits & !lcovered;
                        }
                    }
                    if bits == 0 {
                        continue;
                    }
                    let p0 = [0, y, z];
                    while bits != 0 {
                        let x = bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        let mut p = p0;
                        p[0] = x;
                        faces[p[axis]][p[v]] |= 1 << p[u];
                        any = true;
                    }
                }
            }
            if any {
                merge(chunk, &faces, axis, dir, out);
            }
        }
    }
}

/// Greedy merge of one direction's faces into quads: per slice, a run of one material along
/// `u` from the lowest set bit of each row, grown along `v` while the next row holds the same
/// run.
fn merge(chunk: &ClipChunk, faces: &[[u64; N]], axis: usize, dir: usize, out: &mut Vec<[u32; 2]>) {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let cell = |s: usize, uu: usize, vv: usize| {
        let mut p = [0i32; 3];
        p[axis] = s as i32;
        p[u] = uu as i32;
        p[v] = vv as i32;
        chunk.cell(p)
    };
    let face = (2 * axis + dir) as u32;
    for (s, slice) in faces.iter().enumerate() {
        let mut slice = *slice;
        for v0 in 0..N {
            while slice[v0] != 0 {
                let u0 = slice[v0].trailing_zeros() as usize;
                let m = cell(s, u0, v0);
                let mut w = 1;
                while u0 + w < N && (slice[v0] >> (u0 + w)) & 1 != 0 && cell(s, u0 + w, v0) == m {
                    w += 1;
                }
                let run = if w == 64 {
                    u64::MAX
                } else {
                    ((1u64 << w) - 1) << u0
                };
                let mut h = 1;
                while v0 + h < N
                    && slice[v0 + h] & run == run
                    && (u0..u0 + w).all(|uu| cell(s, uu, v0 + h) == m)
                {
                    h += 1;
                }
                for row in &mut slice[v0..v0 + h] {
                    *row &= !run;
                }
                let mut p = [0u32; 3];
                p[axis] = s as u32;
                p[u] = u0 as u32;
                p[v] = v0 as u32;
                out.push([
                    p[0] | p[1] << 6 | p[2] << 12 | face << 18 | (w as u32 - 1) << 21,
                    u32::from(m) | (h as u32 - 1) << 16,
                ]);
            }
        }
    }
}

/// Sign-major run slot of 3-bit quad face `face = 2 * axis + dir`: `[-X, -Y, -Z, +X, +Y, +Z]`,
/// i.e. `3 * dir + axis`. Keeping the three `-` directions contiguous and the three `+`
/// directions contiguous merges octant draws from 2.5 to 1.75 runs/chunk (Plan 0149 Phase 1).
pub(crate) const fn run_slot(face: usize) -> usize {
    3 * (face & 1) + face / 2
}

/// The six directions of `quads` in sign-major run order (`slot = 3 * dir + axis`,
/// `[-X, -Y, -Z, +X, +Y, +Z]`): the end of each direction's quads from the first, and its
/// plane in cells along its axis, a `+` direction's lowest face plane (64 with no quad) and a
/// `-` direction's highest (0 with none). The quads' run slots must not descend, as
/// [`mesh_chunk`] emits them.
pub(crate) fn directions(quads: &[[u32; 2]]) -> ([u32; 6], [u32; 6]) {
    let mut ends = [0u32; 6];
    let mut plane = [0, 0, 0, 64, 64, 64];
    let mut last = 0;
    for q in quads {
        let face = ((q[0] >> 18) & 7) as usize;
        let slot = run_slot(face);
        debug_assert!(last <= slot && face < 6, "slot {slot} after {last}");
        last = slot;
        ends[slot] += 1;
        let axis = face / 2;
        let dir = face & 1;
        let at = ((q[0] >> (6 * axis)) & 63) + dir as u32;
        plane[slot] = if dir == 1 {
            plane[slot].min(at)
        } else {
            plane[slot].max(at)
        };
    }
    for s in 1..6 {
        ends[s] += ends[s - 1];
    }
    (ends, plane)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A uniform solid clip chunk with air on every side shows six whole faces, one quad each;
    /// with solid neighbours on every side it shows none.
    #[test]
    fn a_uniform_chunk_meshes_to_its_six_faces() {
        let rock = Arc::new(ClipChunk::Uniform(3));
        let mut out = Vec::new();
        mesh_chunk(&rock, |_, _| None, |m| m != 0, |_| false, &mut out);
        assert_eq!(out.len(), 6);
        for q in &out {
            assert_eq!((q[0] >> 21) & 63, 63, "a whole face wide");
            assert_eq!((q[1] >> 16) & 63, 63, "a whole face high");
            assert_eq!(q[1] & 0xFFFF, 3);
        }
        out.clear();
        mesh_chunk(
            &rock,
            |_, _| Some(Arc::clone(&rock)),
            |m| m != 0,
            |_| false,
            &mut out,
        );
        assert!(out.is_empty());
    }

    /// A seeded `Cells` clip chunk: per brick uniform air, uniform stone or mixed cells of
    /// air, three opaque materials and a translucent one (4), from a 64-bit LCG.
    fn seeded_cells(seed: u64) -> Arc<ClipChunk> {
        let mut x = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let mut next = move || {
            x = x
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (x >> 33) as u32
        };
        let mut ch = svet_world::layout::Chunk::uniform(0);
        for slot in 0..512 {
            let brick = match next() % 4 {
                0 => Brick::Uniform(0),
                1 => Brick::Uniform(1 + (next() % 3) as MaterialId),
                _ => Brick::from_fn(|_| (next() % 5) as MaterialId),
            };
            ch.set_brick(slot, brick);
        }
        Arc::new(ClipChunk::Cells(Box::new(ch)))
    }

    /// The facing slice reads what the whole neighbour's rows read: a uniform stone chunk and a
    /// seeded `Cells` chunk, each between six seeded `Cells` neighbours (and with some sides
    /// absent, and uniform), mesh to the same quads, in the same order, either way.
    #[test]
    fn a_neighbors_facing_slice_meshes_as_its_whole_rows() {
        let opaque = |m: MaterialId| m != 0 && m != 4;
        let centers = [Arc::new(ClipChunk::Uniform(2)), seeded_cells(99)];
        let sides: Vec<Arc<ClipChunk>> = (0..6).map(|i| seeded_cells(7 + i)).collect();
        let rock = Arc::new(ClipChunk::Uniform(1));
        let arms: [&dyn Fn(usize, usize) -> Option<Arc<ClipChunk>>; 3] = [
            &|a, d| Some(Arc::clone(&sides[2 * a + d])),
            &|a, d| (a != 1).then(|| Arc::clone(&sides[2 * a + d])),
            &|a, d| {
                Some(if d == 0 {
                    Arc::clone(&rock)
                } else {
                    Arc::clone(&sides[2 * a + d])
                })
            },
        ];
        let mut total = 0;
        for (c, center) in centers.iter().enumerate() {
            for (k, beside) in arms.iter().enumerate() {
                let (mut whole, mut slice) = (Vec::new(), Vec::new());
                mesh_chunk_rows(center, beside, opaque, |m| m == 4, &mut whole, false);
                mesh_chunk_rows(center, beside, opaque, |m| m == 4, &mut slice, true);
                assert!(!whole.is_empty(), "centre {c}, arm {k}: no quad");
                assert_eq!(slice, whole, "centre {c}, arm {k}");
                total += whole.len();
            }
        }
        assert!(total > 6 * 6, "{total} quads");
    }

    /// The face of quad `q`.
    fn face(q: &[u32; 2]) -> u32 {
        (q[0] >> 18) & 7
    }

    /// A seeded `Cells` clip chunk's quads come in sign-major run order (`slot = 3 * dir + axis`):
    /// the run slots never descend, every direction holds quads, and [`directions`]' six ends
    /// partition the range, each part one face's quads (3-bit `face = 2 * axis + dir`), with
    /// each direction's plane its faces' lowest (`+`) or highest (`-`) in cells.
    #[test]
    fn a_meshs_quads_ascend_by_face() {
        let opaque = |m: MaterialId| m != 0 && m != 4;
        let mut quads = Vec::new();
        mesh_chunk(
            &seeded_cells(99),
            |_, _| None,
            opaque,
            |_| false,
            &mut quads,
        );
        assert!(
            quads
                .windows(2)
                .all(|w| run_slot(face(&w[0]) as usize) <= run_slot(face(&w[1]) as usize))
        );
        let (ends, plane) = directions(&quads);
        assert_eq!(ends[5] as usize, quads.len());
        let mut from = 0;
        for s in 0..6 {
            let (axis, dir) = (s % 3, s / 3);
            let want_face = (2 * axis + dir) as u32;
            let part = &quads[from as usize..ends[s] as usize];
            assert!(!part.is_empty(), "slot {s} (face {want_face}) has no quad");
            assert!(
                part.iter().all(|q| face(q) == want_face),
                "slot {s} (face {want_face})"
            );
            let along = part.iter().map(|q| (q[0] >> (6 * axis)) & 63);
            let want = if dir == 1 {
                along.min().expect("quads") + 1
            } else {
                along.max().expect("quads")
            };
            assert_eq!(plane[s], want, "slot {s}'s plane");
            from = ends[s];
        }
        assert_eq!(directions(&[]), ([0; 6], [0, 0, 0, 64, 64, 64]));
    }

    /// Plan 0034 Phase 2: `far_mesh` emits only `+z` surface quads for `LIQUID` cells (never
    /// side/bottom faces, internal stacked liquid faces, or non-liquid translucent glass), while
    /// clip shadow occupancy (`clip_brick_mask`) keeps every `TRANSLUCENT` cell clear.
    #[test]
    fn liquid_cells_emit_only_plus_z_surface_quads_and_keep_shadow_occupancy_clear() {
        let mut table = svet_world::MaterialTable::new();
        let sand = table.push(svet_world::Material::named("sand"));
        let glass = table.push(svet_world::Material {
            flags: svet_world::MaterialFlags::TRANSLUCENT,
            ..svet_world::Material::named("glass")
        });
        let water = table.push(svet_world::Material::liquid(
            "water",
            svet_world::LiquidOptics::default(),
        ));

        // 16 x 16 lake basin: sand at z = 0..4, water at z = 4..8, glass pane at z = 10.
        let mut ch = svet_world::layout::Chunk::uniform(svet_world::AIR);
        for slot in 0..512 {
            let b = svet_world::layout::brick_of_slot(slot);
            if b[0] < 2 && b[1] < 2 && b[2] < 2 {
                ch.set_brick(
                    slot,
                    Brick::from_fn(|l| {
                        let z = b[2] * 8 + l[2];
                        if z < 4 {
                            sand
                        } else if z < 8 {
                            water
                        } else if z == 10 {
                            glass
                        } else {
                            svet_world::AIR
                        }
                    }),
                );
            }
        }
        let clip = ClipChunk::Cells(Box::new(ch));
        let mut quads = Vec::new();
        mesh_chunk(
            &clip,
            |_, _| None,
            |m| m != svet_world::AIR && !table.is_translucent(m),
            |m| table.is_liquid(m),
            &mut quads,
        );

        let water_quads: Vec<[u32; 2]> = quads
            .iter()
            .copied()
            .filter(|q| (q[1] & 0xFFFF) as MaterialId == water)
            .collect();
        let glass_quads: Vec<[u32; 2]> = quads
            .iter()
            .copied()
            .filter(|q| (q[1] & 0xFFFF) as MaterialId == glass)
            .collect();
        assert!(
            glass_quads.is_empty(),
            "non-liquid glass must emit no quads"
        );
        assert_eq!(
            water_quads.len(),
            1,
            "16 x 16 top water surface merges into one +z quad: {water_quads:?}"
        );
        let q = water_quads[0];
        assert_eq!(face(&q), 5, "water quad must be +z (face 5)");
        assert_eq!((q[0] >> 12) & 63, 7, "top water cell z == 7");
        assert_eq!(((q[0] >> 21) & 63) + 1, 16, "merged width 16");
        assert_eq!(((q[1] >> 16) & 63) + 1, 16, "merged height 16");
        // All quads remain in ascending sign-major run_slot order.
        assert!(
            quads
                .windows(2)
                .all(|w| run_slot(face(&w[0]) as usize) <= run_slot(face(&w[1]) as usize))
        );

        // Clip shadow occupancy keeps both glass and liquid (`TRANSLUCENT`) clear.
        let mut flags = crate::gpu_world::MaterialFlags::new();
        flags.read(&table);
        let ClipChunk::Cells(ch) = &clip else {
            unreachable!()
        };
        // Brick (0, 0, 0) has sand in z=0..4 and water in z=4..8 -> only z=0..4 bits set.
        let crate::gpu_world::ClipBrickMask::Mask(words) = flags.clip_brick_mask(ch.brick(0))
        else {
            panic!("expected mixed mask for sand+water brick");
        };
        for z in 0..4 {
            assert_eq!((words[2 * z], words[2 * z + 1]), (u32::MAX, u32::MAX));
        }
        for z in 4..8 {
            assert_eq!(
                (words[2 * z], words[2 * z + 1]),
                (0, 0),
                "water layer z={z} must stay clear in clip shadow occupancy"
            );
        }
        // Brick (0, 0, 1) holds only air and glass -> AllEmpty in shadow occupancy.
        let b001 = svet_world::layout::brick_slot([0, 0, 1]);
        assert!(
            matches!(
                flags.clip_brick_mask(ch.brick(b001)),
                crate::gpu_world::ClipBrickMask::AllEmpty
            ),
            "glass brick must stay empty in clip shadow occupancy"
        );
    }
}
