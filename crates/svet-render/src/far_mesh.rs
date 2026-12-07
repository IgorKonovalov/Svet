//! The far field's meshes (ADR-0095): each clip chunk's exposed cell faces as quads, merged
//! greedily per slice, and the pool that holds them on the GPU for the raster pass.
//!
//! A cell is solid when its material is opaque; a translucent cell is air, as it is to the
//! march. A face is exposed when the cell across it is not solid, read across the chunk's faces
//! from the neighbouring clip chunk of the same level (absent is air). A quad merges the
//! exposed faces of one slice and one material over a rectangle of cells; its two words are
//! the layout `far_raster.wgsl` reads. The mesh is a pure function of the chunk and its six
//! neighbours.

use std::sync::Arc;

use svet_world::layout::Brick;
use svet_world::lod::{ClipChunk, ClipCoord};
use svet_world::{MaterialId, World};

/// Cells along a clip chunk's edge.
const N: usize = 64;

/// One clip chunk's solid cells: one word per row (index `z * 64 + y`), bit `x`.
type Rows = Vec<u64>;

/// A meshed clip chunk: its place and its range of the pool's quads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MeshedChunk {
    /// The clip chunk.
    pub at: ClipCoord,
    /// Its first quad in the pool.
    pub first: u32,
    /// Its quads.
    pub quads: u32,
}

/// The far field's quads, chunk by chunk in [`ClipCoord`] order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FarMesh {
    /// Two words a quad (`far_raster.wgsl`'s layout).
    pub quads: Vec<[u32; 2]>,
    /// The chunks with at least one quad, in order.
    pub chunks: Vec<MeshedChunk>,
}

impl FarMesh {
    /// Quads per level, levels 1 to 3.
    pub(crate) fn quads_per_level(&self) -> [u64; 3] {
        let mut n = [0u64; 3];
        for c in &self.chunks {
            n[usize::from(c.at.level) - 1] += u64::from(c.quads);
        }
        n
    }

    /// The pool's bytes: the quads and one 16-byte chunk entry per meshed chunk.
    pub(crate) fn bytes(&self) -> u64 {
        (self.quads.len() * 8 + self.chunks.len() * 16) as u64
    }
}

/// The solid rows of `chunk`, `opaque` telling a solid material from air and translucency.
fn solid_rows(chunk: &ClipChunk, opaque: &impl Fn(MaterialId) -> bool) -> Rows {
    match chunk {
        ClipChunk::Uniform(m) => vec![if opaque(*m) { u64::MAX } else { 0 }; N * N],
        ClipChunk::Cells(ch) => {
            let mut rows = vec![0u64; N * N];
            for slot in 0..512 {
                let b = svet_world::layout::brick_of_slot(slot).map(|v| v as usize);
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
/// toward minus (`dir` 0) or plus (1) on `axis`, `None` for absent (air).
pub(crate) fn mesh_chunk(
    chunk: &ClipChunk,
    beside: impl Fn(usize, usize) -> Option<Arc<ClipChunk>>,
    opaque: impl Fn(MaterialId) -> bool,
    out: &mut Vec<[u32; 2]>,
) {
    if let ClipChunk::Uniform(m) = chunk
        && !opaque(*m)
    {
        return;
    }
    let rows = solid_rows(chunk, &opaque);
    // Each direction's exposed faces, slice by slice: `faces[s][v]` bit `u`.
    let mut faces = vec![[0u64; N]; N];
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for dir in 0..2 {
            let nb = beside(axis, dir).map(|c| solid_rows(&c, &opaque));
            for f in faces.iter_mut() {
                *f = [0; N];
            }
            let mut any = false;
            for z in 0..N {
                for y in 0..N {
                    let mut bits = rows[z * N + y];
                    if bits == 0 {
                        continue;
                    }
                    let p0 = [0, y, z];
                    // Bits whose neighbour along `axis` toward `dir` is solid.
                    let covered = match (axis, dir) {
                        (0, 0) => (bits << 1) | nb.as_ref().map_or(0, |r| r[z * N + y] >> 63),
                        (0, _) => (bits >> 1) | nb.as_ref().map_or(0, |r| (r[z * N + y] & 1) << 63),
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

/// Meshes every resident clip chunk of `world` in `coords` (ascending) on `threads` threads,
/// in order.
pub(crate) fn mesh_clips(
    world: &World,
    coords: &[ClipCoord],
    opaque: impl Fn(MaterialId) -> bool + Sync,
    threads: usize,
) -> FarMesh {
    let threads = threads.clamp(1, coords.len().max(1));
    let per = coords.len().div_ceil(threads).max(1);
    let parts: Vec<Vec<(ClipCoord, Vec<[u32; 2]>)>> = std::thread::scope(|s| {
        let handles: Vec<_> = coords
            .chunks(per)
            .map(|part| {
                let opaque = &opaque;
                // svet-render is not a deterministic crate: the parts join in order.
                s.spawn(move || {
                    part.iter()
                        .filter_map(|&at| {
                            let chunk = world.clip(at)?;
                            let mut quads = Vec::new();
                            mesh_chunk(
                                &chunk,
                                |axis, dir| {
                                    let mut c = at.chunk.0;
                                    c[axis] += if dir == 0 { -1 } else { 1 };
                                    world.clip(ClipCoord::new(at.level, c))
                                },
                                opaque,
                                &mut quads,
                            );
                            (!quads.is_empty()).then_some((at, quads))
                        })
                        .collect()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("a mesher thread panicked"))
            .collect()
    });
    let mut mesh = FarMesh::default();
    for (at, quads) in parts.into_iter().flatten() {
        mesh.chunks.push(MeshedChunk {
            at,
            first: mesh.quads.len() as u32,
            quads: quads.len() as u32,
        });
        mesh.quads.extend(quads);
    }
    mesh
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
        mesh_chunk(&rock, |_, _| None, |m| m != 0, &mut out);
        assert_eq!(out.len(), 6);
        for q in &out {
            assert_eq!((q[0] >> 21) & 63, 63, "a whole face wide");
            assert_eq!((q[1] >> 16) & 63, 63, "a whole face high");
            assert_eq!(q[1] & 0xFFFF, 3);
        }
        out.clear();
        mesh_chunk(&rock, |_, _| Some(Arc::clone(&rock)), |m| m != 0, &mut out);
        assert!(out.is_empty());
    }

    /// The plane with a box, level 1 generated over 6 x 4 x 4 clip chunks: the mesh is the same
    /// on one thread and on four, and stepped 5 chunks at a time; the box's slopes make `Cells`
    /// chunks with quads.
    #[test]
    fn the_mesh_does_not_depend_on_the_thread_count() {
        use svet_world::lod::{MipRule, PlaneBoxSource};
        use svet_world::{ChunkExtent, Material, MaterialTable};
        let mut table = MaterialTable::new();
        table.push(Material::named("stone"));
        let source = PlaneBoxSource::new(1).with_box([100, -30, -5], [300, 60, 77], 1);
        let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &source, &table);
        world.generate_clip(
            1,
            ChunkExtent::new([-1, -2, -2], [5, 2, 2]),
            MipRule::Half,
            &source,
            2,
        );
        let coords = world.clip_coords();
        let one = mesh_clips(&world, &coords, |m| m != 0, 1);
        let four = mesh_clips(&world, &coords, |m| m != 0, 4);
        assert_eq!(one.quads, four.quads);
        assert_eq!(one.chunks.len(), four.chunks.len());
        let mut stepped = crate::FarMeshing::over(coords.clone());
        while stepped.meshed() < stepped.len() {
            assert!(stepped.step(&world, 5, 2) <= 5);
        }
        assert_eq!(stepped.mesh(), &one);
        assert!(
            one.chunks.len() > 4 && one.quads.len() > 24,
            "{} quads",
            one.quads.len()
        );
    }
}
