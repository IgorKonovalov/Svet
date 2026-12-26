//! Stamping prefabs: at runtime into a resident world, and at generation time through a
//! source wrapper.
//!
//! A stamp writes every masked voxel of the rotated prefab whatever the material flags on
//! either side: it is an authoring operation, so an indestructible shell can replace
//! anything and anything can replace it. It reports what it changed exactly as an edit does
//! (see `edit.rs`): counts by old material for voxels whose material changed, the touched
//! chunks ascending, and the inclusive bounds of the changed voxels. Chunks are written one
//! write lock at a time in ascending order under the store map's read lock (ADR-0002,
//! ADR-0003). A chunk the box meets that is not resident, and that the prefab writes into, is
//! left to a placement the store keeps: the streamer writes it into the chunk when it inserts
//! it, generated or restored from persistence, and drops the placement once every such chunk
//! has been written (ADR-0066).

use std::collections::BTreeSet;
use std::sync::{Arc, RwLock};

use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::coords::{
    BRICK_EDGE, CHUNK_EDGE, ChunkCoord, VoxelCoord, brick_slot, clip_at, clip_box, index_in_brick,
};
use crate::edit::{EditError, EditResult};
use crate::fixed::{FIXED_ONE, Fixed3};
use crate::limits::Field;
use crate::log::Op;
use crate::material::{AIR, MaterialId};
use crate::prefab::{BrickRef, PREFAB_BRICK_EDGE, Prefab, Rot, Turned};
use crate::store::{World, read, write};
use crate::tally::Tally;

/// How a stamp's masked voxels interact with existing world voxels (ADR-0067).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StampPolicy {
    /// Writes every masked voxel regardless of what currently stands in the world.
    #[default]
    Overwrite,
    /// Writes a masked voxel only where the world holds [`AIR`]; non-air voxels are preserved
    /// and counted in [`EditResult::skipped`].
    IntoAir,
    /// Sets a masked voxel to [`AIR`] only where the world holds the prefab's material there;
    /// non-matching voxels are preserved and counted in [`EditResult::skipped`].
    Erase,
}

/// Slab progression axis for [`reveal`] and [`demolish`] (ADR-0067).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Step slabs along world +X.
    X,
    /// Step slabs along world +Y.
    Y,
    /// Step slabs along world +Z.
    Z,
}

impl Axis {
    #[inline]
    fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

/// Pure slab planner (ADR-0067): splits `placements` into ordered [`Op::Stamp`] ops whose
/// rotated-local `region` boxes advance by `slab` voxels along `axis` (from the stage's
/// minimum world coordinate along `axis` to its maximum), using `policy`.
///
/// Within each slab, ops follow `placements` order so overlapping placements resolve
/// identically to stamping the whole stage at once. `slab == 0` is clamped to `1`.
pub fn reveal(
    placements: &[(Arc<Prefab>, VoxelCoord, Rot)],
    slab: u32,
    axis: Axis,
    policy: StampPolicy,
) -> Vec<Op> {
    let a = axis.index();
    let step = i64::from(slab.max(1));
    let mut stage_lo = i64::MAX;
    let mut stage_hi = i64::MIN;
    for (prefab, origin, rot) in placements {
        let ts = rot.apply_size(prefab.size());
        if ts.contains(&0) {
            continue;
        }
        let p_lo = i64::from(origin.0[a]);
        let p_hi = p_lo + i64::from(ts[a]) - 1;
        stage_lo = stage_lo.min(p_lo);
        stage_hi = stage_hi.max(p_hi);
    }
    if stage_lo > stage_hi {
        return Vec::new();
    }
    let mut ops = Vec::new();
    let mut w = stage_lo;
    while w <= stage_hi {
        let s_lo = w;
        let s_hi = (w + step - 1).min(stage_hi);
        for (prefab, origin, rot) in placements {
            let ts = rot.apply_size(prefab.size());
            if ts.contains(&0) {
                continue;
            }
            let p_lo = i64::from(origin.0[a]);
            let p_hi = p_lo + i64::from(ts[a]) - 1;
            let i_lo = p_lo.max(s_lo);
            let i_hi = p_hi.min(s_hi);
            if i_lo > i_hi {
                continue;
            }
            let mut rlo = [0i32; 3];
            let mut rhi = [0, 1, 2].map(|k| (ts[k] - 1) as i32);
            rlo[a] = (i_lo - p_lo) as i32;
            rhi[a] = (i_hi - p_lo) as i32;
            ops.push(Op::Stamp {
                prefab: prefab.id(),
                origin: *origin,
                rot: *rot,
                policy,
                region: Some((rlo, rhi)),
            });
        }
        w += step;
    }
    ops
}

/// Pure demolition planner (ADR-0067): the reverse of [`reveal`] with [`StampPolicy::Erase`],
/// erasing from the far end of `axis` back to the base in reverse placement order.
pub fn demolish(placements: &[(Arc<Prefab>, VoxelCoord, Rot)], slab: u32, axis: Axis) -> Vec<Op> {
    let mut ops = reveal(placements, slab, axis, StampPolicy::Erase);
    ops.reverse();
    ops
}

/// The inclusive voxel box `lo..=hi` a prefab of `size` covers with its minimum corner at
/// `origin`, in `i64` so the far corner cannot overflow; `None` for an empty prefab.
pub(crate) fn voxel_box(origin: VoxelCoord, size: [u32; 3]) -> Option<([i64; 3], [i64; 3])> {
    if size.contains(&0) {
        return None;
    }
    let lo = origin.0.map(i64::from);
    let hi = [0, 1, 2].map(|k| lo[k] + i64::from(size[k]) - 1);
    Some((lo, hi))
}

/// The chunks a voxel box meets, ascending.
pub(crate) fn chunks_of(lo: [i64; 3], hi: [i64; 3]) -> impl Iterator<Item = [i64; 3]> {
    let edge = i64::from(CHUNK_EDGE);
    let clo = lo.map(|v| v.div_euclid(edge));
    let chi = hi.map(|v| v.div_euclid(edge));
    (clo[0]..=chi[0]).flat_map(move |x| {
        (clo[1]..=chi[1]).flat_map(move |y| (clo[2]..=chi[2]).map(move |z| [x, y, z]))
    })
}

/// The prefab bricks the voxel box `lo..=hi` (inside the prefab's box, minimum corner at
/// `origin`) meets, as an inclusive range of brick coordinates, with the box in local voxels.
fn prefab_span(
    origin: [i64; 3],
    lo: [i64; 3],
    hi: [i64; 3],
) -> ([u32; 3], [u32; 3], [u32; 3], [u32; 3]) {
    let e = PREFAB_BRICK_EDGE;
    let plo = [0, 1, 2].map(|k| (lo[k] - origin[k]) as u32);
    let phi = [0, 1, 2].map(|k| (hi[k] - origin[k]) as u32);
    (plo.map(|v| v / e), phi.map(|v| v / e), plo, phi)
}

/// The one `(material, written)` every voxel of `prefab` in the voxel box `lo..=hi` holds,
/// when the prefab bricks the box meets are all uniform alike.
fn uniform_over(
    prefab: &Prefab,
    origin: [i64; 3],
    lo: [i64; 3],
    hi: [i64; 3],
) -> Option<(MaterialId, bool)> {
    let (blo, bhi, _, _) = prefab_span(origin, lo, hi);
    let mut seen = None;
    for z in blo[2]..=bhi[2] {
        for y in blo[1]..=bhi[1] {
            for x in blo[0]..=bhi[0] {
                match prefab.brick([x, y, z]) {
                    BrickRef::Uniform(m, w) if seen.is_none_or(|s| s == (m, w)) => {
                        seen = Some((m, w));
                    }
                    _ => return None,
                }
            }
        }
    }
    seen
}

/// Calls `f` with the world coordinate and material of every voxel `prefab` (minimum corner at
/// `origin`) writes inside `lo..=hi`, a sub-box of its own box, prefab brick by prefab brick:
/// each brick is looked up once, a uniform brick that writes nothing is passed over whole, and
/// a stored brick is read by row. Stops at the first call that returns `true` and returns
/// whether one did. The order is not the dense order; callers only count, bound and write
/// disjoint voxels.
#[inline]
pub(crate) fn each_written(
    prefab: &Prefab,
    origin: [i64; 3],
    lo: [i64; 3],
    hi: [i64; 3],
    mut f: impl FnMut([i64; 3], MaterialId) -> bool,
) -> bool {
    let (blo, bhi, plo, phi) = prefab_span(origin, lo, hi);
    let e = PREFAB_BRICK_EDGE;
    for bz in blo[2]..=bhi[2] {
        for by in blo[1]..=bhi[1] {
            for bx in blo[0]..=bhi[0] {
                let b = [bx, by, bz];
                let bmin = b.map(|v| v * e);
                let clo = [0, 1, 2].map(|k| plo[k].max(bmin[k]));
                let chi = [0, 1, 2].map(|k| phi[k].min(bmin[k] + e - 1));
                match prefab.brick(b) {
                    BrickRef::Uniform(_, false) => {}
                    BrickRef::Uniform(m, true) => {
                        for z in clo[2]..=chi[2] {
                            for y in clo[1]..=chi[1] {
                                for x in clo[0]..=chi[0] {
                                    let w = [x, y, z];
                                    if f([0, 1, 2].map(|k| origin[k] + i64::from(w[k])), m) {
                                        return true;
                                    }
                                }
                            }
                        }
                    }
                    BrickRef::Full(full) => {
                        let x_lo = clo[0] - bmin[0];
                        let x_hi = chi[0] - bmin[0];
                        let row_clip = (((1u16 << (x_hi - x_lo + 1)) - 1) << x_lo) as u8;
                        for z in clo[2]..=chi[2] {
                            let lz = (z - bmin[2]) as usize;
                            let mask = full.mask_word(lz);
                            if mask == 0 {
                                continue;
                            }
                            let wz = origin[2] + i64::from(z);
                            for y in clo[1]..=chi[1] {
                                let ly = y - bmin[1];
                                let mut bits = ((mask >> (ly * e)) as u8) & row_clip;
                                if bits == 0 {
                                    continue;
                                }
                                let wy = origin[1] + i64::from(y);
                                while bits != 0 {
                                    let lx = bits.trailing_zeros();
                                    bits &= bits - 1;
                                    let m = full.material_at(lz, (ly * e + lx) as usize);
                                    if f([origin[0] + i64::from(bmin[0] + lx), wy, wz], m) {
                                        return true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

/// Whether `voxels`, with its minimum corner at `origin`, writes any voxel in `lo..=hi` (a
/// sub-box of its own box). A brick that writes nothing is passed over whole.
fn writes_any<V: Voxels>(voxels: &V, origin: [i64; 3], lo: [i64; 3], hi: [i64; 3]) -> bool {
    voxels.each_written(origin, lo, hi, |_, _| true)
}

/// What [`blit`] reads: a prefab's voxels with its minimum corner at a world origin, stored
/// or through a turn.
pub(crate) trait Voxels {
    /// [`uniform_over`] of the voxel box `lo..=hi`.
    fn uniform_over(
        &self,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
    ) -> Option<(MaterialId, bool)>;
    /// [`each_written`] of the voxel box `lo..=hi`.
    fn each_written(
        &self,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
        f: impl FnMut([i64; 3], MaterialId) -> bool,
    ) -> bool;
}

impl Voxels for Prefab {
    fn uniform_over(
        &self,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
    ) -> Option<(MaterialId, bool)> {
        uniform_over(self, origin, lo, hi)
    }

    fn each_written(
        &self,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
        f: impl FnMut([i64; 3], MaterialId) -> bool,
    ) -> bool {
        each_written(self, origin, lo, hi, f)
    }
}

/// Borrowed view of `&Prefab` read through `rot` without cloning or materialising a rotated
/// copy.
struct TurnedRef<'a> {
    prefab: &'a Prefab,
    rot: Rot,
}

impl TurnedRef<'_> {
    #[inline]
    fn source(&self, d: [u32; 3]) -> [u32; 3] {
        let size = self.prefab.size();
        let mut s = [0u32; 3];
        for (k, &dk) in d.iter().enumerate() {
            let (a, neg) = self.rot.row(k);
            let a = usize::from(a);
            s[a] = if neg { size[a] - 1 - dk } else { dk };
        }
        s
    }

    #[inline]
    fn dest(&self, s: [u32; 3]) -> [u32; 3] {
        let size = self.prefab.size();
        [0, 1, 2].map(|k| {
            let (a, neg) = self.rot.row(k);
            let a = usize::from(a);
            if neg { size[a] - 1 - s[a] } else { s[a] }
        })
    }

    fn source_box(&self, lo: [u32; 3], hi: [u32; 3]) -> ([i64; 3], [i64; 3]) {
        let (a, b) = (self.source(lo), self.source(hi));
        (
            [0, 1, 2].map(|k| i64::from(a[k].min(b[k]))),
            [0, 1, 2].map(|k| i64::from(a[k].max(b[k]))),
        )
    }
}

impl Voxels for TurnedRef<'_> {
    fn uniform_over(
        &self,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
    ) -> Option<(MaterialId, bool)> {
        if self.rot == Rot::IDENTITY {
            return uniform_over(self.prefab, origin, lo, hi);
        }
        let local = |v: [i64; 3]| [0, 1, 2].map(|k| (v[k] - origin[k]) as u32);
        let (slo, shi) = self.source_box(local(lo), local(hi));
        uniform_over(self.prefab, [0; 3], slo, shi)
    }

    fn each_written(
        &self,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
        mut f: impl FnMut([i64; 3], MaterialId) -> bool,
    ) -> bool {
        if self.rot == Rot::IDENTITY {
            return each_written(self.prefab, origin, lo, hi, f);
        }
        let local = |v: [i64; 3]| [0, 1, 2].map(|k| (v[k] - origin[k]) as u32);
        let (slo, shi) = self.source_box(local(lo), local(hi));
        each_written(self.prefab, [0; 3], slo, shi, |s, m| {
            let d = self.dest(s.map(|v| v as u32));
            f([0, 1, 2].map(|k| origin[k] + i64::from(d[k])), m)
        })
    }
}

impl Turned {
    /// The stored prefab's local box the turned local box `lo..=hi` reads.
    fn source_box(&self, lo: [u32; 3], hi: [u32; 3]) -> ([i64; 3], [i64; 3]) {
        let (a, b) = (self.source(lo), self.source(hi));
        (
            [0, 1, 2].map(|k| i64::from(a[k].min(b[k]))),
            [0, 1, 2].map(|k| i64::from(a[k].max(b[k]))),
        )
    }
}

/// A turn is read in the stored prefab's frame: the turned box maps to one box of it (a
/// rotation maps boxes to boxes), its bricks are read as stored, and each written voxel is
/// moved to its turned place.
impl Voxels for Turned {
    fn uniform_over(
        &self,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
    ) -> Option<(MaterialId, bool)> {
        if self.rot == Rot::IDENTITY {
            return uniform_over(&self.prefab, origin, lo, hi);
        }
        let local = |v: [i64; 3]| [0, 1, 2].map(|k| (v[k] - origin[k]) as u32);
        let (slo, shi) = self.source_box(local(lo), local(hi));
        uniform_over(&self.prefab, [0; 3], slo, shi)
    }

    fn each_written(
        &self,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
        mut f: impl FnMut([i64; 3], MaterialId) -> bool,
    ) -> bool {
        if self.rot == Rot::IDENTITY {
            return each_written(&self.prefab, origin, lo, hi, f);
        }
        let local = |v: [i64; 3]| [0, 1, 2].map(|k| (v[k] - origin[k]) as u32);
        let (slo, shi) = self.source_box(local(lo), local(hi));
        each_written(&self.prefab, [0; 3], slo, shi, |s, m| {
            let d = self.dest(s.map(|v| v as u32));
            f([0, 1, 2].map(|k| origin[k] + i64::from(d[k])), m)
        })
    }
}

/// Volume of inclusive voxel box `lo..=hi`.
#[inline]
fn box_volume(lo: [i64; 3], hi: [i64; 3]) -> u32 {
    let dx = (hi[0] - lo[0] + 1) as u32;
    let dy = (hi[1] - lo[1] + 1) as u32;
    let dz = (hi[2] - lo[2] + 1) as u32;
    dx * dy * dz
}

/// Per-brick parameters for [`blit_uniform_brick`].
struct UniformBrick {
    slot: usize,
    old: MaterialId,
    origin: [i64; 3],
    elo: [i64; 3],
    ehi: [i64; 3],
    whole: bool,
    one: Option<(MaterialId, bool)>,
    policy: StampPolicy,
}

/// Fast path for a `Brick::Uniform(old)` world brick under `policy`. Returns `Some(changed)`
/// when the brick is completely handled without expanding it; `None` when the caller must
/// expand and visit each written voxel.
fn blit_uniform_brick<V: Voxels>(
    chunk: &mut Chunk,
    prefab: &V,
    b: &UniformBrick,
    tally: Option<&mut Tally>,
) -> Option<bool> {
    let &UniformBrick {
        slot,
        old,
        origin,
        elo,
        ehi,
        whole,
        one,
        policy,
    } = b;
    match policy {
        StampPolicy::Overwrite => match one {
            Some((m, true)) => {
                if old == m {
                    return Some(false);
                }
                if whole {
                    if let Some(t) = tally {
                        t.count(old, BRICK_EDGE.pow(3) as u32);
                        t.bound(elo, ehi);
                    }
                    chunk.set_brick(slot, Brick::Uniform(m));
                    return Some(true);
                }
                None
            }
            None => {
                let differs = prefab.each_written(origin, elo, ehi, |_, p| p != old);
                if !differs { Some(false) } else { None }
            }
            Some((_, false)) => Some(false),
        },
        StampPolicy::IntoAir => {
            if old != AIR {
                if let Some(t) = tally {
                    let n = match one {
                        Some((_, true)) => box_volume(elo, ehi),
                        Some((_, false)) => 0,
                        None => {
                            let mut c = 0u32;
                            prefab.each_written(origin, elo, ehi, |_, _| {
                                c += 1;
                                false
                            });
                            c
                        }
                    };
                    t.skip(n);
                }
                return Some(false);
            }
            match one {
                Some((m, true)) => {
                    if m == AIR {
                        return Some(false);
                    }
                    if whole {
                        if let Some(t) = tally {
                            t.count(AIR, BRICK_EDGE.pow(3) as u32);
                            t.bound(elo, ehi);
                        }
                        chunk.set_brick(slot, Brick::Uniform(m));
                        return Some(true);
                    }
                    None
                }
                None => {
                    let differs = prefab.each_written(origin, elo, ehi, |_, p| p != AIR);
                    if !differs { Some(false) } else { None }
                }
                Some((_, false)) => Some(false),
            }
        }
        StampPolicy::Erase => match one {
            Some((m, true)) => {
                if old != m {
                    if let Some(t) = tally {
                        t.skip(box_volume(elo, ehi));
                    }
                    return Some(false);
                }
                if m == AIR {
                    return Some(false);
                }
                if whole {
                    if let Some(t) = tally {
                        t.count(old, BRICK_EDGE.pow(3) as u32);
                        t.bound(elo, ehi);
                    }
                    chunk.set_brick(slot, Brick::Uniform(AIR));
                    return Some(true);
                }
                None
            }
            None => {
                if old == AIR {
                    if let Some(t) = tally {
                        let mut skipped = 0u32;
                        prefab.each_written(origin, elo, ehi, |_, p| {
                            if p != AIR {
                                skipped += 1;
                            }
                            false
                        });
                        t.skip(skipped);
                    }
                    return Some(false);
                }
                let mut total = 0u32;
                let matches_any = prefab.each_written(origin, elo, ehi, |_, p| {
                    if p == old {
                        return true;
                    }
                    total += 1;
                    false
                });
                if !matches_any {
                    if let Some(t) = tally {
                        t.skip(total);
                    }
                    return Some(false);
                }
                None
            }
            Some((_, false)) => Some(false),
        },
    }
}

/// Applies `policy` to one voxel `cell` at world coordinate `v` for masked prefab material `new`.
#[inline]
fn apply_policy_voxel(
    cell: &mut MaterialId,
    v: [i64; 3],
    new: MaterialId,
    policy: StampPolicy,
    tally: &mut Option<&mut Tally>,
) -> bool {
    let old = *cell;
    match policy {
        StampPolicy::Overwrite => {
            if old != new {
                *cell = new;
                if let Some(t) = tally.as_deref_mut() {
                    let v = v.map(|c| i64::from(c as i32));
                    t.count(old, 1);
                    t.bound(v, v);
                }
                return true;
            }
            false
        }
        StampPolicy::IntoAir => {
            if old == AIR {
                if new != AIR {
                    *cell = new;
                    if let Some(t) = tally.as_deref_mut() {
                        let v = v.map(|c| i64::from(c as i32));
                        t.count(AIR, 1);
                        t.bound(v, v);
                    }
                    return true;
                }
            } else if let Some(t) = tally.as_deref_mut() {
                t.skip(1);
            }
            false
        }
        StampPolicy::Erase => {
            if old == new {
                if old != AIR {
                    *cell = AIR;
                    if let Some(t) = tally.as_deref_mut() {
                        let v = v.map(|c| i64::from(c as i32));
                        t.count(old, 1);
                        t.bound(v, v);
                    }
                    return true;
                }
            } else if let Some(t) = tally.as_deref_mut() {
                t.skip(1);
            }
            false
        }
    }
}

/// Writes the masked voxels of `prefab` (already rotated, minimum corner at `origin`) that
/// fall inside `lo..=hi`, a box within chunk `coord` and within the prefab's box, under
/// `policy`. A brick is written through `Brick::modify`, so one that became uniform is stored
/// `Uniform`. Per world brick, the prefab bricks it meets decide the path: all writing
/// nothing, the brick is passed over; uniform world bricks take the fast path in
/// [`blit_uniform_brick`]; otherwise each masked voxel is evaluated under `policy`. Returns
/// the slots it changed (bit `s` of word `s / 64` is slot `s`).
#[expect(
    clippy::too_many_arguments,
    reason = "internal blit entry shared by runtime stamps, pending placements and sources"
)]
fn blit<V: Voxels>(
    chunk: &mut Chunk,
    coord: ChunkCoord,
    prefab: &V,
    origin: [i64; 3],
    lo: [i64; 3],
    hi: [i64; 3],
    policy: StampPolicy,
    mut tally: Option<&mut Tally>,
) -> [u64; 8] {
    let be = i64::from(BRICK_EDGE);
    let base = coord.min_voxel().0.map(i64::from);
    let blo = [0, 1, 2].map(|k| (lo[k] - base[k]) / be);
    let bhi = [0, 1, 2].map(|k| (hi[k] - base[k]) / be);
    let mut changed_any = [0u64; 8];
    for bz in blo[2]..=bhi[2] {
        for by in blo[1]..=bhi[1] {
            for bx in blo[0]..=bhi[0] {
                let b = [bx, by, bz];
                let bmin = [0, 1, 2].map(|k| base[k] + b[k] * be);
                let (elo, ehi) = clip_at(bmin, be, lo, hi);
                let slot = brick_slot(b.map(|v| v as i32));
                let one = prefab.uniform_over(origin, elo, ehi);
                if matches!(one, Some((_, false))) {
                    continue;
                }
                let whole = (0..3).all(|k| elo[k] == bmin[k] && ehi[k] == bmin[k] + be - 1);
                if let Brick::Uniform(old) = *chunk.brick(slot) {
                    let ub = UniformBrick {
                        slot,
                        old,
                        origin,
                        elo,
                        ehi,
                        whole,
                        one,
                        policy,
                    };
                    if let Some(changed) =
                        blit_uniform_brick(chunk, prefab, &ub, tally.as_deref_mut())
                    {
                        if changed {
                            changed_any[slot / 64] |= 1 << (slot % 64);
                        }
                        continue;
                    }
                }
                let changed = chunk.brick_mut(slot).modify(|voxels| {
                    let mut changed = false;
                    prefab.each_written(origin, elo, ehi, |v, new| {
                        let local = [0, 1, 2].map(|k| (v[k] - bmin[k]) as i32);
                        let cell = &mut voxels[index_in_brick(local)];
                        changed |= apply_policy_voxel(cell, v, new, policy, &mut tally);
                        false
                    });
                    changed
                });
                if changed {
                    changed_any[slot / 64] |= 1 << (slot % 64);
                }
            }
        }
    }
    changed_any
}

/// Writes the masked voxels of `prefab` (already rotated, covering the voxel box `lo..=hi`
/// with its minimum corner at `lo`) that fall inside chunk `coord`. For sources: counts
/// nothing and leaves the chunk's edited flag alone. Returns whether any voxel changed.
pub(crate) fn blit_into(
    chunk: &mut Chunk,
    coord: ChunkCoord,
    prefab: &Prefab,
    lo: [i64; 3],
    hi: [i64; 3],
) -> bool {
    let c = coord.0.map(i64::from);
    let (clo, chi) = clip_box(c, i64::from(CHUNK_EDGE), lo, hi);
    if (0..3).any(|k| clo[k] > chi[k]) {
        return false;
    }
    blit(
        chunk,
        coord,
        prefab,
        lo,
        clo,
        chi,
        StampPolicy::Overwrite,
        None,
    ) != [0; 8]
}

/// [`blit_into`] of `turned` read through its turn: the same voxels as its materialised copy
/// ([`Turned::materialize`]) written by [`blit_into`], with no copy made.
pub(crate) fn blit_turned_into(
    chunk: &mut Chunk,
    coord: ChunkCoord,
    turned: &Turned,
    lo: [i64; 3],
    hi: [i64; 3],
) -> bool {
    blit_turned_with(chunk, coord, turned, lo, lo, hi, StampPolicy::Overwrite)
}

/// Writes the masked voxels of `turned` (rotated minimum corner at `origin`) inside clipped
/// world voxel box `lo..=hi` that fall in chunk `coord` under `policy`.
pub(crate) fn blit_turned_with(
    chunk: &mut Chunk,
    coord: ChunkCoord,
    turned: &Turned,
    origin: [i64; 3],
    lo: [i64; 3],
    hi: [i64; 3],
    policy: StampPolicy,
) -> bool {
    let c = coord.0.map(i64::from);
    let (clo, chi) = clip_box(c, i64::from(CHUNK_EDGE), lo, hi);
    if (0..3).any(|k| clo[k] > chi[k]) {
        return false;
    }
    if turned.rot == Rot::IDENTITY {
        blit(
            chunk,
            coord,
            turned.prefab.as_ref(),
            origin,
            clo,
            chi,
            policy,
            None,
        ) != [0; 8]
    } else {
        blit(chunk, coord, turned, origin, clo, chi, policy, None) != [0; 8]
    }
}

/// [`blit_into`] of any [`Voxels`] covering the voxel box `lo..=hi` with its minimum corner at
/// `lo`: a turned prefab read through a material remap, say.
pub(crate) fn blit_voxels_into<V: Voxels>(
    chunk: &mut Chunk,
    coord: ChunkCoord,
    voxels: &V,
    lo: [i64; 3],
    hi: [i64; 3],
) -> bool {
    let c = coord.0.map(i64::from);
    let (clo, chi) = clip_box(c, i64::from(CHUNK_EDGE), lo, hi);
    if (0..3).any(|k| clo[k] > chi[k]) {
        return false;
    }
    blit(
        chunk,
        coord,
        voxels,
        lo,
        clo,
        chi,
        StampPolicy::Overwrite,
        None,
    ) != [0; 8]
}

/// Lightweight clonable view of a pending placement for pre-lock chunk blitting in
/// `Streamer::commit_residency` (Plan 0084 Phase 1).
#[derive(Clone, Debug)]
pub(crate) struct PlacementJob {
    turned: Turned,
    origin: [i64; 3],
    lo: [i64; 3],
    hi: [i64; 3],
    policy: StampPolicy,
}

impl PlacementJob {
    /// Applies this placement job to `chunk` at `coord`. Returns whether any voxel changed.
    pub(crate) fn blit(&self, coord: ChunkCoord, chunk: &mut Chunk) -> bool {
        blit_turned_with(
            chunk,
            coord,
            &self.turned,
            self.origin,
            self.lo,
            self.hi,
            self.policy,
        )
    }
}

/// A stamp's part the world has not written: its monotonic placement id, the shared
/// `(Arc<Prefab>, Rot)` view, its rotated origin, its clipped inclusive voxel box, its write
/// policy, and the chunks it still has to write.
#[derive(Debug)]
pub(crate) struct Placement {
    id: u64,
    turned: Turned,
    origin: [i64; 3],
    lo: [i64; 3],
    hi: [i64; 3],
    policy: StampPolicy,
    remaining: BTreeSet<ChunkCoord>,
}

/// The store's pending placements in stamp order (a later one wins where two overlap, as at
/// the stamp), and the chunk writes made from them.
#[derive(Debug, Default)]
pub(crate) struct Pending {
    pub(crate) list: Vec<Placement>,
    pub(crate) writes: u64,
    next_id: u64,
}

impl Pending {
    /// Current monotonic placement watermark (`next_id`).
    pub(crate) fn watermark(&self) -> u64 {
        self.next_id
    }

    /// Appends a pending placement with a fresh monotonic id.
    pub(crate) fn push(
        &mut self,
        turned: Turned,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
        policy: StampPolicy,
        remaining: BTreeSet<ChunkCoord>,
    ) {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.list.push(Placement {
            id,
            turned,
            origin,
            lo,
            hi,
            policy,
            remaining,
        });
    }

    /// Whether any pending placement still has to write `coord`.
    pub(crate) fn has(&self, coord: ChunkCoord) -> bool {
        self.list.iter().any(|p| p.remaining.contains(&coord))
    }

    /// Writes every pending placement that still has to write `coord` into `chunk`, in stamp
    /// order, without removing `coord` from `remaining`, counting a write, or marking `chunk`
    /// edited. Used when building LOD-only mips before `coord` loads full.
    pub(crate) fn peek(&self, coord: ChunkCoord, chunk: &mut Chunk) -> bool {
        let mut changed = false;
        for p in &self.list {
            if !p.remaining.contains(&coord) {
                continue;
            }
            changed |= blit_turned_with(chunk, coord, &p.turned, p.origin, p.lo, p.hi, p.policy);
        }
        changed
    }

    /// Snapshots `(watermark, jobs_per_coord)` for pre-lock chunk blitting outside
    /// `world.store.write_lock()` (Plan 0084 Phase 1).
    pub(crate) fn snapshot_for(&self, coords: &[ChunkCoord]) -> (u64, Vec<Vec<PlacementJob>>) {
        let mut out = Vec::with_capacity(coords.len());
        for &coord in coords {
            let mut jobs = Vec::new();
            for p in &self.list {
                if p.remaining.contains(&coord) {
                    jobs.push(PlacementJob {
                        turned: p.turned.clone(),
                        origin: p.origin,
                        lo: p.lo,
                        hi: p.hi,
                        policy: p.policy,
                    });
                }
            }
            out.push(jobs);
        }
        (self.next_id, out)
    }

    /// Consumes `coord` from every pending placement that still targets it, counting each write
    /// and blitting only straggler placements with `id >= watermark` that arrived after the
    /// pre-lock snapshot. Returns whether a straggler placement changed `chunk`.
    pub(crate) fn consume_and_apply_since(
        &mut self,
        watermark: u64,
        coord: ChunkCoord,
        chunk: &RwLock<Chunk>,
    ) -> bool {
        let mut changed = false;
        let mut guard = None;
        for p in self.list.iter_mut() {
            if !p.remaining.remove(&coord) {
                continue;
            }
            self.writes += 1;
            if p.id >= watermark {
                let g = guard.get_or_insert_with(|| write(chunk));
                changed |= blit_turned_with(g, coord, &p.turned, p.origin, p.lo, p.hi, p.policy);
            }
        }
        self.list.retain(|p| !p.remaining.is_empty());
        if changed && let Some(g) = guard.as_mut() {
            g.mark_edited();
        }
        changed
    }
}

impl World {
    /// The body of [`WorldWriter::stamp`](crate::WorldWriter::stamp).
    pub(crate) fn stamp(
        &self,
        prefab: &Prefab,
        origin: impl Into<VoxelCoord>,
        rot: Rot,
    ) -> Result<EditResult, EditError> {
        self.stamp_inner(
            prefab,
            None,
            origin.into(),
            rot,
            StampPolicy::Overwrite,
            None,
        )
    }

    /// The body of [`WorldWriter::stamp_with`](crate::WorldWriter::stamp_with).
    pub(crate) fn stamp_with(
        &self,
        prefab: &Prefab,
        origin: impl Into<VoxelCoord>,
        rot: Rot,
        policy: StampPolicy,
        region: Option<([i32; 3], [i32; 3])>,
    ) -> Result<EditResult, EditError> {
        self.stamp_inner(prefab, None, origin.into(), rot, policy, region)
    }

    /// [`World::stamp_with`] for a caller that already holds an `Arc<Prefab>` (such as
    /// `Op::Stamp` resolved from [`PrefabRegistry`](crate::PrefabRegistry)), reusing that
    /// `Arc` in any pending placement.
    pub(crate) fn stamp_shared_with(
        &self,
        prefab: &Arc<Prefab>,
        origin: impl Into<VoxelCoord>,
        rot: Rot,
        policy: StampPolicy,
        region: Option<([i32; 3], [i32; 3])>,
    ) -> Result<EditResult, EditError> {
        self.stamp_inner(prefab, Some(prefab), origin.into(), rot, policy, region)
    }

    fn stamp_inner(
        &self,
        prefab: &Prefab,
        shared: Option<&Arc<Prefab>>,
        origin: VoxelCoord,
        rot: Rot,
        policy: StampPolicy,
        region: Option<([i32; 3], [i32; 3])>,
    ) -> Result<EditResult, EditError> {
        let limits = self.limits();
        if prefab.size().iter().any(|&n| n > limits.edit_axis_max) {
            return Err(EditError::OutOfRange {
                what: Field::EditExtent,
            });
        }
        let turned_size = rot.apply_size(prefab.size());
        let Some((full_lo, full_hi)) = voxel_box(origin, turned_size) else {
            return Ok(EditResult::default());
        };
        for corner in [full_lo, full_hi] {
            limits.coord(Fixed3(corner.map(|v| v * FIXED_ONE)))?;
        }
        let (lo, hi) = match region {
            None => (full_lo, full_hi),
            Some((rlo, rhi)) => {
                let mut clo = [0i64; 3];
                let mut chi = [0i64; 3];
                for k in 0..3 {
                    let a = i64::from(rlo[k]).max(0);
                    let b = i64::from(rhi[k]).min(i64::from(turned_size[k]) - 1);
                    if a > b {
                        return Ok(EditResult::default());
                    }
                    clo[k] = full_lo[k] + a;
                    chi[k] = full_lo[k] + b;
                }
                (clo, chi)
            }
        };
        let o = origin.0.map(i64::from);
        let view = TurnedRef { prefab, rot };
        let extent = self.extent();
        let finite_extent = (!extent.is_empty()).then_some(extent);

        // Resident chunks and the missing ones the prefab writes into, ascending; the map guard
        // lives to the end so no chunk can be inserted or evicted before its write or before the
        // placement that will write it is kept. Out-of-extent chunks in a finite generated world
        // will never stream in and are dropped rather than retained in `pending`.
        let map = read(&self.store.chunks);
        let mut chunks = Vec::new();
        let mut missing = BTreeSet::new();
        for c in chunks_of(lo, hi) {
            let (clo, chi) = clip_box(c, i64::from(CHUNK_EDGE), lo, hi);
            let coord = ChunkCoord(c.map(|v| v as i32));
            match map.get(&coord) {
                Some(chunk) => chunks.push((coord, clo, chi, chunk)),
                None if finite_extent.is_none_or(|e| e.contains(coord))
                    && writes_any(&view, o, clo, chi) =>
                {
                    missing.insert(coord);
                }
                None => {}
            }
        }

        let mut tally = Tally::new(read(&self.materials).len());
        let mut touched = Vec::new();
        for (coord, clo, chi, chunk) in chunks {
            let mut chunk = write(chunk);
            let changed = blit(
                &mut chunk,
                coord,
                &view,
                o,
                clo,
                chi,
                policy,
                Some(&mut tally),
            );
            if changed != [0; 8] {
                chunk.mark_edited();
                self.store.note_edit(coord, changed);
                touched.push(coord);
            }
        }
        if !missing.is_empty() {
            let arc = match shared {
                Some(p) => Arc::clone(p),
                None => Arc::new(prefab.clone()),
            };
            crate::store::lock(&self.store.pending).push(
                Turned::new(arc, rot),
                o,
                lo,
                hi,
                policy,
                missing,
            );
            self.store.note_pending_write();
        }
        drop(map);
        let aabb = tally.aabb();
        let skipped = tally.skipped();
        Ok(EditResult {
            changed_from: tally.changed_from(),
            touched,
            aabb,
            skipped,
        })
    }

    /// Pending placements as `(Arc<Prefab>, Rot)` pairs in stamp order, for sharing tests.
    #[cfg(feature = "bench-internals")]
    #[doc(hidden)]
    pub fn pending_placement_views(&self) -> Vec<(Arc<Prefab>, Rot)> {
        crate::store::lock(&self.store.pending)
            .list
            .iter()
            .map(|p| (Arc::clone(&p.turned.prefab), p.turned.rot))
            .collect()
    }
}
