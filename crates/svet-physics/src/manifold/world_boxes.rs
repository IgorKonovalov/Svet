//! Static world brick-box extraction, greedy cross-brick surface merging, and OBB-vs-world
//! contact manifold generation backed by reusable [`NarrowphaseScratch`] storage
//! (ADR-0127, Plan 0219 Phase 1).

use svet_world::layout::{Brick, ChunkStore, brick_slot};
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, FIXED_ONE, MaterialId, MaterialTable, World,
};

use crate::manifold::{
    ContactPoint, Manifold, Obb, combine_friction, combine_restitution, combine_yield,
    effective_hardness, reduce_contacts_with_scratch, sat_obb_obb,
};
use crate::shape::{Mat3Q30, Q30_ONE, Q30_SHIFT, dot64, greedy_merge_mask_8};
use crate::solver::{RigidBody, shr_round_fast};

/// Surface material properties carried by merged static world boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SurfaceProps {
    pub friction: u8,
    pub restitution: u8,
    pub hardness: u16,
    pub yield_strength: u16,
}

/// World solid box merged from `svet-world` bricks with its physics surface properties.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WorldBox {
    /// Minimum corner in `Fixed3`.
    pub min: [i64; 3],
    /// Maximum corner in `Fixed3`.
    pub max: [i64; 3],
    /// Combined surface mechanics of the merged world box.
    pub surface: SurfaceProps,
}

pub(crate) type RawWorldBox = ([i32; 3], [i32; 3], SurfaceProps);

/// Metadata of one coplanar contact normal group before 4-point support reduction.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GroupMeta {
    pub normal: [i64; 3],
    pub friction: u8,
    pub restitution: u8,
    pub eff_hardness: u16,
    pub yield_strength: u16,
}

/// Reusable narrowphase working buffers held inside `PhysicsScratch` so OBB-vs-world and
/// OBB-vs-OBB manifold generation perform `0` heap allocations after warm-up.
#[derive(Debug, Default)]
pub(crate) struct NarrowphaseScratch {
    pub(crate) world_boxes: Vec<WorldBox>,
    pub(crate) raw_world: Vec<RawWorldBox>,
    pub(crate) local_boxes: Vec<[[u32; 3]; 2]>,
    pub(crate) obbs_a: Vec<(Obb, [i64; 3], [i64; 3])>,
    pub(crate) obbs_b: Vec<(Obb, [i64; 3], [i64; 3])>,
    pub(crate) groups: Vec<GroupMeta>,
    pub(crate) tagged_pts: Vec<(u32, ContactPoint)>,
    pub(crate) group_pts: Vec<ContactPoint>,
    pub(crate) unique_pts: Vec<ContactPoint>,
    pub(crate) force_compound_path: bool,
}

impl Clone for NarrowphaseScratch {
    fn clone(&self) -> Self {
        Self {
            world_boxes: Vec::with_capacity(self.world_boxes.capacity()),
            raw_world: Vec::with_capacity(self.raw_world.capacity()),
            local_boxes: Vec::with_capacity(self.local_boxes.capacity()),
            obbs_a: Vec::with_capacity(self.obbs_a.capacity()),
            obbs_b: Vec::with_capacity(self.obbs_b.capacity()),
            groups: Vec::with_capacity(self.groups.capacity()),
            tagged_pts: Vec::with_capacity(self.tagged_pts.capacity()),
            group_pts: Vec::with_capacity(self.group_pts.capacity()),
            unique_pts: Vec::with_capacity(self.unique_pts.capacity()),
            force_compound_path: self.force_compound_path,
        }
    }
}

impl NarrowphaseScratch {
    /// Capacities of all 9 narrowphase scratch vectors, for `0`-growth tests.
    pub(crate) fn capacities(&self) -> [usize; 9] {
        [
            self.world_boxes.capacity(),
            self.raw_world.capacity(),
            self.local_boxes.capacity(),
            self.obbs_a.capacity(),
            self.obbs_b.capacity(),
            self.groups.capacity(),
            self.tagged_pts.capacity(),
            self.group_pts.capacity(),
            self.unique_pts.capacity(),
        ]
    }

    /// Total heap capacity in bytes held across all narrowphase scratch vectors.
    pub(crate) fn allocated_bytes(&self) -> usize {
        self.world_boxes.capacity() * size_of::<WorldBox>()
            + self.raw_world.capacity() * size_of::<RawWorldBox>()
            + self.local_boxes.capacity() * size_of::<[[u32; 3]; 2]>()
            + (self.obbs_a.capacity() + self.obbs_b.capacity())
                * size_of::<(Obb, [i64; 3], [i64; 3])>()
            + self.groups.capacity() * size_of::<GroupMeta>()
            + self.tagged_pts.capacity() * size_of::<(u32, ContactPoint)>()
            + (self.group_pts.capacity() + self.unique_pts.capacity()) * size_of::<ContactPoint>()
    }
}

/// Extracts greedy-merged solid boxes from `store` overlapping `[lo, hi]` (`Fixed3`), merged
/// across brick boundaries for smooth face sliding, into `scratch.world_boxes`.
pub(crate) fn collect_world_boxes_in_store(
    store: &ChunkStore,
    materials: &MaterialTable,
    lo: [i64; 3],
    hi: [i64; 3],
    scratch: &mut NarrowphaseScratch,
) {
    scratch.world_boxes.clear();
    scratch.raw_world.clear();
    if (0..3).any(|k| lo[k] >= hi[k]) {
        return;
    }
    let resident = store.len();
    if resident == 0 {
        return;
    }
    let one = FIXED_ONE;
    let vlo = lo.map(|v| v.div_euclid(one).saturating_sub(1));
    let vhi = hi.map(|v| v.saturating_sub(1).div_euclid(one).saturating_add(1));
    let ce = i64::from(CHUNK_EDGE);
    let be = i64::from(BRICK_EDGE);
    let clo = vlo.map(|v| v.div_euclid(ce).max(i64::from(i32::MIN)));
    let chi = vhi.map(|v| v.div_euclid(ce).min(i64::from(i32::MAX)));
    if (0..3).any(|k| clo[k] > chi[k]) {
        return;
    }

    let mat_props = |m: MaterialId| -> SurfaceProps {
        let yield_strength = if materials.is_indestructible(m) {
            0
        } else {
            materials
                .get(m)
                .map_or(1000, |r| r.compressive_strength)
                .max(1)
        };
        let (friction, restitution, hardness) = materials.get(m).map_or((128, 12, 200), |r| {
            (r.friction, r.restitution, r.hardness.max(1))
        });
        SurfaceProps {
            friction,
            restitution,
            hardness,
            yield_strength,
        }
    };

    let raw = &mut scratch.raw_world;
    let local_boxes = &mut scratch.local_boxes;
    let mut visit_chunk = |cc: ChunkCoord| {
        let Some(chunk_arc) = store.get(cc) else {
            return;
        };
        let chunk = chunk_arc.read().unwrap_or_else(|e| e.into_inner());
        let cv = cc.0.map(|v| i64::from(v) * ce);
        let blo = [0, 1, 2].map(|k| ((vlo[k] - cv[k]).div_euclid(be)).clamp(0, 7));
        let bhi = [0, 1, 2].map(|k| ((vhi[k] - cv[k]).div_euclid(be)).clamp(0, 7));
        for bz in blo[2]..=bhi[2] {
            for by in blo[1]..=bhi[1] {
                for bx in blo[0]..=bhi[0] {
                    let slot = brick_slot([bx as i32, by as i32, bz as i32]);
                    let bv = [cv[0] + bx * be, cv[1] + by * be, cv[2] + bz * be];
                    match chunk.brick(slot) {
                        Brick::Uniform(AIR) => {}
                        Brick::Uniform(m) if materials.is_liquid(*m) => {}
                        Brick::Uniform(m) => {
                            let bmin = [0, 1, 2].map(|k| bv[k].max(vlo[k]) as i32);
                            let bmax = [0, 1, 2].map(|k| (bv[k] + be).min(vhi[k] + 1) as i32);
                            if (0..3).all(|k| bmin[k] < bmax[k]) {
                                raw.push((bmin, bmax, mat_props(*m)));
                            }
                        }
                        full @ Brick::Full(_) => {
                            extract_full_brick(
                                full,
                                bv,
                                vlo,
                                vhi,
                                materials,
                                &mat_props,
                                local_boxes,
                                raw,
                            );
                        }
                    }
                }
            }
        }
    };

    let volume = (0..3).fold(1u128, |acc, k| {
        acc.saturating_mul((i128::from(chi[k]) - i128::from(clo[k]) + 1) as u128)
    });
    if volume > 256 && volume > resident as u128 {
        for cc in store.coords() {
            let c = cc.0.map(i64::from);
            if (0..3).any(|k| c[k] < clo[k] || c[k] > chi[k]) {
                continue;
            }
            visit_chunk(cc);
        }
    } else {
        for cx in clo[0]..=chi[0] {
            for cy in clo[1]..=chi[1] {
                for cz in clo[2]..=chi[2] {
                    visit_chunk(ChunkCoord([cx as i32, cy as i32, cz as i32]));
                }
            }
        }
    }

    merge_world_boxes_i32(&mut scratch.raw_world);
    for &(bmin, bmax, surface) in &scratch.raw_world {
        scratch.world_boxes.push(WorldBox {
            min: bmin.map(|v| i64::from(v) * one),
            max: bmax.map(|v| i64::from(v) * one),
            surface,
        });
    }
}

/// Extracts greedy-merged solid sub-boxes from one `Brick::Full` inside `[vlo, vhi]`.
#[allow(
    clippy::too_many_arguments,
    reason = "brick extractor borrows brick, voxel bounds, material table, surface closure and two scratch Vecs"
)]
fn extract_full_brick(
    full: &Brick,
    bv: [i64; 3],
    vlo: [i64; 3],
    vhi: [i64; 3],
    materials: &MaterialTable,
    mat_props: &impl Fn(MaterialId) -> SurfaceProps,
    local_boxes: &mut Vec<[[u32; 3]; 2]>,
    raw: &mut Vec<RawWorldBox>,
) {
    let be = i64::from(BRICK_EDGE);
    let elo = [0, 1, 2].map(|k| (vlo[k].max(bv[k]) - bv[k]) as u8);
    let ehi = [0, 1, 2].map(|k| (vhi[k].min(bv[k] + be - 1) - bv[k]) as u8);
    let mut mask = [0u8; 64];
    let (mut fric_sum, mut rest_sum, mut hard_sum, mut ys_sum, mut ys_cnt, mut count) =
        (0u32, 0u32, 0u64, 0u64, 0u32, 0u32);
    full.for_each_solid_in(elo, ehi, |i, m| {
        if materials.is_liquid(m) {
            return;
        }
        let (lx, ly, lz) = (i % 8, (i / 8) % 8, i / 64);
        mask[lz * 8 + ly] |= 1u8 << lx;
        let sp = mat_props(m);
        fric_sum += u32::from(sp.friction);
        rest_sum += u32::from(sp.restitution);
        hard_sum += u64::from(sp.hardness);
        if sp.yield_strength > 0 {
            ys_sum += u64::from(sp.yield_strength);
            ys_cnt += 1;
        }
        count += 1;
    });
    if count == 0 {
        return;
    }
    let surface = SurfaceProps {
        friction: (fric_sum / count) as u8,
        restitution: (rest_sum / count) as u8,
        hardness: (hard_sum / u64::from(count)).clamp(1, u64::from(u16::MAX)) as u16,
        yield_strength: if ys_cnt > 0 {
            (ys_sum / u64::from(ys_cnt)).clamp(1, u64::from(u16::MAX)) as u16
        } else {
            0
        },
    };
    local_boxes.clear();
    greedy_merge_mask_8(&mut mask, [0, 0, 0], local_boxes);
    for &[lo, hi] in local_boxes.iter() {
        raw.push((
            [0, 1, 2].map(|k| (bv[k] + i64::from(lo[k])) as i32),
            [0, 1, 2].map(|k| (bv[k] + i64::from(hi[k])) as i32),
            surface,
        ));
    }
}

/// Merges adjacent world boxes with matching surface properties along X, Y, Z.
fn merge_world_boxes_i32(boxes: &mut Vec<RawWorldBox>) {
    if boxes.len() <= 1 {
        return;
    }
    // Exact O(N) uniform-slab fast path: disjoint integer boxes with identical SurfaceProps
    // whose summed volume equals their union bounding box's volume form a single solid cuboid.
    let s0 = boxes[0].2;
    let mut umin = boxes[0].0;
    let mut umax = boxes[0].1;
    let mut vol_sum = 0i64;
    let mut same_surface = true;
    for &(lo, hi, sp) in boxes.iter() {
        if sp != s0 {
            same_surface = false;
            break;
        }
        for k in 0..3 {
            umin[k] = umin[k].min(lo[k]);
            umax[k] = umax[k].max(hi[k]);
        }
        vol_sum += i64::from(hi[0] - lo[0]) * i64::from(hi[1] - lo[1]) * i64::from(hi[2] - lo[2]);
    }
    if same_surface {
        let uvol = i64::from(umax[0] - umin[0])
            * i64::from(umax[1] - umin[1])
            * i64::from(umax[2] - umin[2]);
        if vol_sum == uvol {
            boxes[0] = (umin, umax, s0);
            boxes.truncate(1);
            return;
        }
    }

    let mut changed = true;
    while changed && boxes.len() > 1 {
        changed = false;
        for axis in 0..3usize {
            if boxes.len() <= 1 {
                break;
            }
            let (a1, a2) = ((axis + 1) % 3, (axis + 2) % 3);
            boxes.sort_unstable_by_key(|b| (b.2, b.0[a1], b.1[a1], b.0[a2], b.1[a2], b.0[axis]));
            let mut write = 0usize;
            for read in 0..boxes.len() {
                let cur = boxes[read];
                if write > 0 {
                    let prev = &mut boxes[write - 1];
                    if prev.2 == cur.2
                        && prev.0[a1] == cur.0[a1]
                        && prev.1[a1] == cur.1[a1]
                        && prev.0[a2] == cur.0[a2]
                        && prev.1[a2] == cur.1[a2]
                        && prev.1[axis] == cur.0[axis]
                    {
                        prev.1[axis] = cur.1[axis];
                        changed = true;
                        continue;
                    }
                }
                boxes[write] = cur;
                write += 1;
            }
            boxes.truncate(write);
        }
    }
}

/// Generates world-vs-body manifolds for one dynamic body, merging coplanar world-box hits
/// into at most 4 points per distinct contact normal direction with `0` steady-state allocations.
pub(crate) fn generate_world_manifolds(
    world: &World,
    materials: &MaterialTable,
    body: &RigidBody,
    rot: &Mat3Q30,
    cached_aabb: Option<([i64; 3], [i64; 3])>,
    scratch: &mut NarrowphaseScratch,
    out: &mut Vec<Manifold>,
) {
    let store = world.store();
    generate_world_manifolds_in_store(store, materials, body, rot, cached_aabb, scratch, out);
}

/// Same as [`generate_world_manifolds`] using a caller-hoisted [`ChunkStore`] read guard.
pub(crate) fn generate_world_manifolds_in_store(
    store: &ChunkStore,
    materials: &MaterialTable,
    body: &RigidBody,
    rot: &Mat3Q30,
    cached_aabb: Option<([i64; 3], [i64; 3])>,
    scratch: &mut NarrowphaseScratch,
    out: &mut Vec<Manifold>,
) {
    if body.boxes.is_empty() {
        return;
    }
    let single_box = body.boxes.len() == 1 && !scratch.force_compound_path;
    if single_box {
        let (olo, ohi) = cached_aabb
            .unwrap_or_else(|| Obb::from_local(body.pos, rot, body.boxes[0]).world_aabb());
        collect_world_boxes_in_store(store, materials, olo, ohi, scratch);
        if scratch.world_boxes.is_empty() {
            return;
        }
        let obb = Obb::from_local(body.pos, rot, body.boxes[0]);
        if scratch.world_boxes.len() == 1 {
            let wb = scratch.world_boxes[0];
            if (0..3).any(|k| ohi[k] < wb.min[k] || olo[k] > wb.max[k]) {
                return;
            }
            let wobb = Obb::from_aabb(wb.min, wb.max);
            let Some(raw) = sat_obb_obb(&wobb, &obb, 1) else {
                return;
            };
            let (points, len) = reduce_contacts_with_scratch(
                &raw.points[..raw.len],
                raw.normal,
                &mut scratch.unique_pts,
            );
            if len > 0 {
                let sp = wb.surface;
                out.push(Manifold {
                    body_a: None,
                    body_b: body.id,
                    normal: raw.normal,
                    friction: combine_friction(sp.friction, body.friction),
                    restitution: combine_restitution(
                        sp.restitution,
                        sp.hardness,
                        body.restitution,
                        body.hardness,
                    ),
                    eff_hardness: effective_hardness(sp.hardness, body.hardness),
                    yield_strength: combine_yield(sp.yield_strength, body.fracture_strength),
                    points,
                    len,
                });
            }
            return;
        }
        let stack_obb = [(obb, olo, ohi)];
        emit_grouped_world_manifolds(body, &stack_obb, scratch, out);
        return;
    }

    let mut total_min = [i64::MAX; 3];
    let mut total_max = [i64::MIN; 3];
    scratch.obbs_a.clear();
    for &lb in &body.boxes {
        let obb = Obb::from_local(body.pos, rot, lb);
        let (lo, hi) = obb.world_aabb();
        for k in 0..3 {
            total_min[k] = total_min[k].min(lo[k]);
            total_max[k] = total_max[k].max(hi[k]);
        }
        scratch.obbs_a.push((obb, lo, hi));
    }
    collect_world_boxes_in_store(store, materials, total_min, total_max, scratch);
    if scratch.world_boxes.is_empty() {
        return;
    }
    let obbs_len = scratch.obbs_a.len();
    scratch.groups.clear();
    scratch.tagged_pts.clear();
    let cos_thresh = i128::from(Q30_ONE) * 252 / 256;
    for bi in 0..obbs_len {
        let (obb, olo, ohi) = scratch.obbs_a[bi];
        accumulate_world_box_hits(body, bi, &obb, olo, ohi, cos_thresh, scratch);
    }
    flush_world_groups(body.id, scratch, out);
}

fn emit_grouped_world_manifolds(
    body: &RigidBody,
    obbs: &[(Obb, [i64; 3], [i64; 3])],
    scratch: &mut NarrowphaseScratch,
    out: &mut Vec<Manifold>,
) {
    scratch.groups.clear();
    scratch.tagged_pts.clear();
    let cos_thresh = i128::from(Q30_ONE) * 252 / 256;
    for (bi, &(ref obb, olo, ohi)) in obbs.iter().enumerate() {
        accumulate_world_box_hits(body, bi, obb, olo, ohi, cos_thresh, scratch);
    }
    flush_world_groups(body.id, scratch, out);
}

fn accumulate_world_box_hits(
    body: &RigidBody,
    bi: usize,
    obb: &Obb,
    olo: [i64; 3],
    ohi: [i64; 3],
    cos_thresh: i128,
    scratch: &mut NarrowphaseScratch,
) {
    for (wi, wb) in scratch.world_boxes.iter().enumerate() {
        if (0..3).any(|k| ohi[k] < wb.min[k] || olo[k] > wb.max[k]) {
            continue;
        }
        let wobb = Obb::from_aabb(wb.min, wb.max);
        let tag = ((bi as u64) << 12) ^ (wi as u64 + 1);
        let Some(raw) = sat_obb_obb(&wobb, obb, tag) else {
            continue;
        };
        let gi =
            if let Some(pos) = scratch.groups.iter().position(|g| {
                shr_round_fast::<Q30_SHIFT>(dot64(g.normal, raw.normal)) >= cos_thresh
            }) {
                pos
            } else {
                let sp = wb.surface;
                let idx = scratch.groups.len();
                scratch.groups.push(GroupMeta {
                    normal: raw.normal,
                    friction: combine_friction(sp.friction, body.friction),
                    restitution: combine_restitution(
                        sp.restitution,
                        sp.hardness,
                        body.restitution,
                        body.hardness,
                    ),
                    eff_hardness: effective_hardness(sp.hardness, body.hardness),
                    yield_strength: combine_yield(sp.yield_strength, body.fracture_strength),
                });
                idx
            };
        for &pt in &raw.points[..raw.len] {
            scratch.tagged_pts.push((gi as u32, pt));
        }
    }
}

fn flush_world_groups(
    body_b: crate::BodyId,
    scratch: &mut NarrowphaseScratch,
    out: &mut Vec<Manifold>,
) {
    for gi in 0..scratch.groups.len() {
        let g = scratch.groups[gi];
        scratch.group_pts.clear();
        for &(tag_gi, pt) in &scratch.tagged_pts {
            if tag_gi as usize == gi {
                scratch.group_pts.push(pt);
            }
        }
        let (points, len) =
            reduce_contacts_with_scratch(&scratch.group_pts, g.normal, &mut scratch.unique_pts);
        if len > 0 {
            out.push(Manifold {
                body_a: None,
                body_b,
                normal: g.normal,
                friction: g.friction,
                restitution: g.restitution,
                eff_hardness: g.eff_hardness,
                yield_strength: g.yield_strength,
                points,
                len,
            });
        }
    }
}
