//! Deterministic host-import fuel accounting ([`WorkRates`]).

use svet_world::{CellCoord, EditError, Fixed3, MaterialId, Op, OpResult, VoxelCoord};

/// Maximum physics ticks accepted by a single `Op::BodyStep` call (matching `svet-physics`).
pub(crate) const MAX_BODY_STEP_TICKS: u16 = 64;
/// Upper-bound voxel work pre-charged for `Stamp`, `SpawnBody`, `Settle` and `CarveBody`
/// (covers up to `128^3` stamps and sparse `720`-axis bodies up to `svet-physics`'s
/// `MAX_BODY_SOLID_VOXELS`).
pub(crate) const BODY_OP_PRECHARGE_VOXELS: u64 = 128 * 128 * 128;
/// Voxel-equivalent fuel pre-charged per tick of `Op::BodyStep`.
pub(crate) const BODY_STEP_VOXELS_PER_TICK: u64 = 4096;
/// Maximum `changed` list length accepted by `unsupported` and `overstressed` at
/// [`svet_world::WorldLimits::DEFAULT`] (`(edit_axis_max / BRICK_EDGE + 1)^3 = 129^3`).
pub(crate) const DEFAULT_MAX_CHANGED_CELLS: usize = {
    let per_axis = (svet_world::WorldLimits::DEFAULT.edit_axis_max
        / svet_world::BRICK_EDGE.unsigned_abs()) as usize
        + 1;
    per_axis * per_axis * per_axis
};

/// Inclusive voxel count of `[lo..=hi]`, or `0` when reversed on any axis.
fn box_volume_i32(lo: [i32; 3], hi: [i32; 3]) -> u64 {
    if (0..3).any(|k| hi[k] < lo[k]) {
        return 0;
    }
    (0..3)
        .map(|k| (i64::from(hi[k]) - i64::from(lo[k]) + 1).cast_unsigned())
        .fold(1u64, u64::saturating_mul)
}

/// The fuel a host import is charged, on top of the guest's own instructions.
///
/// Before any host work, the imports that take a list are charged `per_byte` for each byte
/// of it: `apply` its op bytes, `unsupported` 12 per changed cell. The charge for the work
/// itself: every call `per_call`; `apply` also `per_voxel` for each voxel in the op's bounds
/// (an edit's shape bounds, a stamp's or a region op's changed bounds) and `64 x per_voxel`
/// for each chunk it touched; `raycast` `per_step` for each step of its walk; `count_in_box`
/// `per_voxel` for each voxel it counted; `unsupported` `per_step` for each cell the support
/// query looked at. A refused or undecodable call is charged its bytes and `per_call` only.
/// The steps come from the lent host's stats (`Host::raycast_with_steps`,
/// `Host::unsupported_with_steps`); a host that does not report them is charged none.
///
/// The four imports that touch or walk the world (`apply`, `raycast`, `count-in-box`,
/// `unsupported`) are charged an upper bound of that work **before** the host call
/// ([`WorkRates::apply_bound`], [`WorkRates::ray_bound`], [`WorkRates::count_bound`],
/// [`WorkRates::support_bound`]) and settle after it: the difference is refunded, or, past a
/// bound a host exceeded, charged. A call that completes is so charged exactly what the work
/// cost; a bound past the fuel left ends the call before any host mutation or walk.
/// `material-at` is charged after the host returns. A charge past the fuel left ends the call
/// as [`svet_net::LogicError::Fuel`], as an instruction overrun does. Every charge comes from
/// integer counts the world produces, so it is the same on every machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkRates {
    /// Fuel per voxel an import's work covers.
    pub per_voxel: u64,
    /// Fuel per step of a ray walk or cell of a support query.
    pub per_step: u64,
    /// Fuel per import call.
    pub per_call: u64,
    /// Fuel per byte of an import's list argument.
    pub per_byte: u64,
}

impl WorkRates {
    /// 10 per voxel, 10 per step, 100 per call, 1 per argument byte.
    pub const DEFAULT: Self = Self {
        per_voxel: 10,
        per_step: 10,
        per_call: 100,
        per_byte: 1,
    };

    /// No charge: the guest's instructions alone use fuel.
    pub const ZERO: Self = Self {
        per_voxel: 0,
        per_step: 0,
        per_call: 0,
        per_byte: 0,
    };

    /// The upper bound charged for an `apply` of `op` **before** `host.apply` mutates the
    /// world: shapes and region lists outside [`svet_world::WorldLimits::DEFAULT`] are refused
    /// in O(1) by the world so their bound is `per_call`; in-range edits pre-charge their
    /// voxel bounds and region ops pre-charge `512` voxels per cell.
    pub fn apply_bound(&self, op: &Op) -> u64 {
        let limits = svet_world::WorldLimits::DEFAULT;
        let voxels = match op {
            Op::Edit(e) => {
                if e.shape.check(&limits).is_err() {
                    0
                } else {
                    e.shape.voxel_bounds().map_or(0, |(lo, hi)| {
                        (0..3)
                            .map(|k| hi[k].abs_diff(lo[k]).saturating_add(1))
                            .fold(1u64, u64::saturating_mul)
                    })
                }
            }
            Op::Drop { cells, .. }
            | Op::Remove { cells, .. }
            | Op::Pile { cells, .. }
            | Op::Detach { cells, .. } => {
                let max_cell = (limits.coord_max.unsigned_abs()
                    / (svet_world::FIXED_ONE as u64 * svet_world::BRICK_EDGE as u64))
                    .min((i32::MAX / svet_world::BRICK_EDGE - 1) as u64);
                let out_of_range = limits.check_region(cells.len()).is_err()
                    || cells
                        .iter()
                        .any(|c| c.0.iter().any(|v| u64::from(v.unsigned_abs()) > max_cell));
                if out_of_range {
                    0
                } else {
                    (cells.len() as u64).saturating_mul(512)
                }
            }
            Op::Stamp { region, .. } => region
                .map_or(0, |(lo, hi)| box_volume_i32(lo, hi))
                .max(BODY_OP_PRECHARGE_VOXELS),
            Op::SpawnBody { .. } | Op::Settle { .. } => BODY_OP_PRECHARGE_VOXELS,
            Op::BodyStep { ticks } => {
                if *ticks > MAX_BODY_STEP_TICKS {
                    0
                } else {
                    u64::from((*ticks).max(1)).saturating_mul(BODY_STEP_VOXELS_PER_TICK)
                }
            }
            Op::CarveBody { shape, .. } => {
                if shape.check(&limits).is_err() {
                    0
                } else {
                    shape
                        .voxel_bounds()
                        .map_or(0, |(lo, hi)| {
                            (0..3)
                                .map(|k| hi[k].abs_diff(lo[k]).saturating_add(1))
                                .fold(1u64, u64::saturating_mul)
                        })
                        .max(BODY_OP_PRECHARGE_VOXELS)
                }
            }
        };
        self.per_call
            .saturating_add(self.per_voxel.saturating_mul(voxels))
    }

    /// The charge for an `apply` of `op` that gave `result`.
    pub fn apply_cost(&self, op: &Op, result: &Result<OpResult, EditError>) -> u64 {
        let Ok(r) = result else {
            return self.per_call;
        };
        if let (Op::BodyStep { ticks }, OpResult::BodyStep(bs)) = (op, r) {
            let steps = u64::from((*ticks).max(1)).saturating_mul(
                u64::from(bs.active_bodies)
                    .max(1)
                    .saturating_mul(64)
                    .saturating_add(u64::from(bs.contacts_solved).saturating_mul(8)),
            );
            let crushed_voxels = bs
                .crushed
                .iter()
                .fold(0u64, |acc, &(_, n)| acc.saturating_add(u64::from(n)));
            let chunks = bs.touched.len() as u64;
            return self
                .per_call
                .saturating_add(self.per_step.saturating_mul(steps))
                .saturating_add(
                    self.per_voxel
                        .saturating_mul(crushed_voxels.saturating_add(chunks.saturating_mul(64))),
                );
        }
        if let OpResult::SpawnBody(sb) = r {
            let voxels = sb
                .voxels
                .iter()
                .fold(0u64, |acc, &(_, n)| acc.saturating_add(u64::from(n)))
                .max(u64::from(sb.body_id != 0));
            return self
                .per_call
                .saturating_add(self.per_voxel.saturating_mul(voxels));
        }
        if let OpResult::CarveBody(cb) = r {
            let removed = cb
                .removed
                .iter()
                .fold(0u64, |acc, &(_, n)| acc.saturating_add(u64::from(n)));
            let body_voxels = if cb.removed.is_empty() && cb.spawned.is_empty() {
                0
            } else {
                box_volume_i32(cb.world_aabb.0, cb.world_aabb.1)
            };
            let shape_voxels = match op {
                Op::CarveBody { shape, .. } => shape.voxel_bounds().map_or(0, |(lo, hi)| {
                    (0..3)
                        .map(|k| hi[k].abs_diff(lo[k]).saturating_add(1))
                        .fold(1u64, u64::saturating_mul)
                }),
                _ => 0,
            };
            let spawned_cost = (cb.spawned.len() as u64).saturating_mul(64);
            let voxels = removed
                .max(shape_voxels)
                .max(body_voxels)
                .saturating_add(spawned_cost);
            return self
                .per_call
                .saturating_add(self.per_voxel.saturating_mul(voxels));
        }
        if let (Op::Detach { cells, .. }, OpResult::Detach(d)) = (op, r) {
            let voxels = (cells.len() as u64).saturating_mul(512);
            let chunks = d.touched.len() as u64;
            return self.per_call.saturating_add(
                self.per_voxel
                    .saturating_mul(voxels.saturating_add(chunks.saturating_mul(64))),
            );
        }
        if let OpResult::Settle(s) = r {
            let placed = s
                .placed
                .iter()
                .fold(0u64, |acc, &(_, n)| acc.saturating_add(u64::from(n)));
            let chunks = s.touched.len() as u64;
            return self.per_call.saturating_add(
                self.per_voxel
                    .saturating_mul(placed.saturating_add(chunks.saturating_mul(64))),
            );
        }
        let bounds = match op {
            Op::Edit(e) => e.shape.voxel_bounds(),
            _ => r
                .aabb()
                .map(|(lo, hi)| (lo.0.map(i64::from), hi.0.map(i64::from))),
        };
        let mut voxels = bounds.map_or(0, |(lo, hi)| {
            (0..3)
                .map(|k| hi[k].abs_diff(lo[k]).saturating_add(1))
                .fold(1u64, u64::saturating_mul)
        });
        if let (Op::Stamp { region, .. }, OpResult::Edit(er)) = (op, r) {
            let evaluated = er
                .changed_from
                .iter()
                .fold(0u64, |acc, &(_, n)| acc.saturating_add(u64::from(n)))
                .saturating_add(u64::from(er.skipped));
            let reg_voxels = region.map_or(0, |(lo, hi)| box_volume_i32(lo, hi));
            voxels = voxels.max(evaluated).max(reg_voxels);
        }
        if let Op::Drop { cells, .. } | Op::Remove { cells, .. } | Op::Pile { cells, .. } = op {
            voxels = voxels.max((cells.len() as u64).saturating_mul(512));
        }
        let chunks = r.edit_result().touched.len() as u64;
        self.per_call.saturating_add(
            self.per_voxel
                .saturating_mul(voxels.saturating_add(chunks.saturating_mul(64))),
        )
    }

    /// The charge, before any host work, for an argument list of `bytes` bytes.
    pub fn bytes_cost(&self, bytes: usize) -> u64 {
        self.per_byte
            .saturating_mul(u64::try_from(bytes).unwrap_or(u64::MAX))
    }

    /// The charge for a `raycast` or an `unsupported` whose work took `steps`.
    pub fn steps_cost(&self, steps: u64) -> u64 {
        self.per_call
            .saturating_add(self.per_step.saturating_mul(steps))
    }

    /// The charge for a `count_in_box` that returned `counts`.
    pub fn count_cost(&self, counts: &[(MaterialId, u64)]) -> u64 {
        let voxels = counts.iter().fold(0u64, |n, &(_, c)| n.saturating_add(c));
        self.per_call
            .saturating_add(self.per_voxel.saturating_mul(voxels))
    }

    /// The most a `count_in_box` over the inclusive box `lo..=hi` can be charged: every voxel
    /// of the box counted. A box reversed on an axis counts nothing.
    pub fn count_bound(&self, lo: VoxelCoord, hi: VoxelCoord) -> u64 {
        let voxels = (0..3)
            .map(|k| {
                let (l, h) = (i64::from(lo.0[k]), i64::from(hi.0[k]));
                if h < l {
                    0
                } else {
                    (h - l + 1).cast_unsigned()
                }
            })
            .fold(1u64, u64::saturating_mul);
        self.per_call
            .saturating_add(self.per_voxel.saturating_mul(voxels))
    }

    /// The most a `raycast` along `origin + dir * t / 256`, `0 <= t <= max`, can be charged.
    /// Each step of the world's walk leaves a cell of one or more whole voxels, so it crosses
    /// at least one voxel plane; the ray crosses at most `ceil(|dir[k]| x max / 2^16) + 1`
    /// planes on axis `k`, and the hit's cell is one step more.
    pub fn ray_bound(&self, dir: Fixed3, max: i64) -> u64 {
        let t = u128::from(max.max(0).cast_unsigned());
        let steps = dir.0.iter().fold(1u128, |n, &d| {
            let reach = u128::from(d.unsigned_abs()) * t;
            n.saturating_add(reach.div_ceil(1 << 16)).saturating_add(1)
        });
        self.steps_cost(u64::try_from(steps).unwrap_or(u64::MAX))
    }

    /// The most an `unsupported` over `changed` can be charged by a host flooding under
    /// `max_region` (`svet_world::find_unsupported_with_stats`): each of the `d` distinct
    /// cells and its six neighbours is a candidate, and each candidate starts at most one
    /// flood of at most `max_region + 1` cells, so `7 d (max_region + 2)` steps.
    pub fn support_bound(&self, changed: &[CellCoord], max_region: u32) -> u64 {
        let mut cells = changed.to_vec();
        cells.sort_unstable();
        cells.dedup();
        self.support_bound_distinct(cells.len(), max_region)
    }

    pub(crate) fn support_bound_distinct(&self, distinct_cells: usize, max_region: u32) -> u64 {
        let steps = (distinct_cells as u64)
            .saturating_mul(7)
            .saturating_mul(u64::from(max_region) + 2);
        self.steps_cost(steps)
    }
}

impl Default for WorkRates {
    fn default() -> Self {
        Self::DEFAULT
    }
}
