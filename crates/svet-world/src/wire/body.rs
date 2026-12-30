//! Wire encoding and decoding for rigid-body physics ops and results (ADR-0127, ADR-0137).

use crate::log::{
    BodyStepResult, CarveBodyResult, DetachResult, Op, OpResult, SettleResult, SpawnBodyResult,
};
use crate::wire::{
    OP_BODY_STEP, OP_CARVE_BODY, OP_DETACH, OP_SETTLE, OP_SPAWN_BODY, Reader, WireError, Writer,
    decode_shape, encode_shape, put_cells, put_count, put_counts, put_extent, read_cells,
    read_counts, read_extent,
};

/// Encodes rigid-body physics ops (`SpawnBody`, `Detach`, `BodyStep`, `Settle`, `CarveBody`).
pub(super) fn encode_body_op(w: &mut Writer<'_>, op: &Op) {
    match op {
        Op::SpawnBody {
            prefab,
            kind,
            pos,
            rot_q30,
            lin_vel,
            ang_vel,
        } => {
            w.u8(OP_SPAWN_BODY);
            w.u64(*prefab);
            w.u8(*kind);
            w.fixed3(*pos);
            for &q in rot_q30 {
                w.i32(q);
            }
            w.fixed3(*lin_vel);
            w.i32x3(*ang_vel);
        }
        Op::Detach { cells, kind } => {
            w.u8(OP_DETACH);
            w.u8(*kind);
            put_cells(w, cells);
        }
        Op::BodyStep { ticks } => {
            w.u8(OP_BODY_STEP);
            w.u16(*ticks);
        }
        Op::Settle { body_id } => {
            w.u8(OP_SETTLE);
            w.u32(*body_id);
        }
        Op::CarveBody {
            body_id,
            shape,
            ragged_seed,
        } => {
            w.u8(OP_CARVE_BODY);
            w.u32(*body_id);
            encode_shape(w, *shape);
            w.u32(*ragged_seed);
        }
        _ => unreachable!("encode_body_op handles rigid-body ops only"),
    }
}

/// Decodes rigid-body physics op payloads after the kind tag `kind` has been read.
pub(super) fn decode_body_op(kind: u8, r: &mut Reader<'_>) -> Result<Op, WireError> {
    match kind {
        OP_SPAWN_BODY => {
            let prefab = r.u64()?;
            let kind = r.u8()?;
            if kind > 1 {
                return Err(WireError::UnknownKind(kind));
            }
            let pos = r.fixed3()?;
            let rot_q30 = [r.i32()?, r.i32()?, r.i32()?, r.i32()?];
            let lin_vel = r.fixed3()?;
            let ang_vel = r.i32x3()?;
            Ok(Op::SpawnBody {
                prefab,
                kind,
                pos,
                rot_q30,
                lin_vel,
                ang_vel,
            })
        }
        OP_DETACH => {
            let kind = r.u8()?;
            if kind > 1 {
                return Err(WireError::UnknownKind(kind));
            }
            Ok(Op::Detach {
                cells: read_cells(r)?,
                kind,
            })
        }
        OP_BODY_STEP => {
            let ticks = r.u16()?;
            if ticks == 0 {
                return Err(WireError::NonCanonical { at: r.entry() });
            }
            Ok(Op::BodyStep { ticks })
        }
        OP_SETTLE => Ok(Op::Settle { body_id: r.u32()? }),
        OP_CARVE_BODY => {
            let body_id = r.u32()?;
            let shape = decode_shape(r)?;
            let ragged_seed = r.u32()?;
            Ok(Op::CarveBody {
                body_id,
                shape,
                ragged_seed,
            })
        }
        k => Err(WireError::UnknownKind(k)),
    }
}

/// Encodes rigid-body physics op results.
pub(super) fn encode_body_op_result(w: &mut Writer<'_>, r: &OpResult) {
    match r {
        OpResult::SpawnBody(s) => {
            w.u8(OP_SPAWN_BODY);
            w.u32(s.body_id);
            put_counts(w, &s.voxels);
        }
        OpResult::Detach(d) => {
            w.u8(OP_DETACH);
            w.u32(d.body_id);
            put_counts(w, &d.detached);
            put_extent(w, &d.touched, d.aabb);
        }
        OpResult::BodyStep(b) => {
            w.u8(OP_BODY_STEP);
            w.u32(b.active_bodies);
            w.u32(b.active_islands);
            w.u32(b.contacts_solved);
            w.u64(b.state_hash);
            let len = put_count(w, b.pending_settle.len());
            for &id in &b.pending_settle[..len] {
                w.u32(id);
            }
            if b.crushed.is_empty() && b.touched.is_empty() && b.aabb.is_none() {
                w.u8(0);
            } else {
                w.u8(1);
                put_counts(w, &b.crushed);
                put_extent(w, &b.touched, b.aabb);
            }
        }
        OpResult::Settle(s) => {
            w.u8(OP_SETTLE);
            w.u32(s.body_id);
            put_counts(w, &s.placed);
            put_counts(w, &s.gained);
            put_counts(w, &s.lost);
            put_extent(w, &s.touched, s.aabb);
        }
        OpResult::CarveBody(c) => {
            w.u8(OP_CARVE_BODY);
            w.u32(c.body_id);
            put_counts(w, &c.removed);
            let len = put_count(w, c.spawned.len());
            for &id in &c.spawned[..len] {
                w.u32(id);
            }
            w.u8(u8::from(c.survived));
            w.i32x3(c.world_aabb.0);
            w.i32x3(c.world_aabb.1);
        }
        _ => unreachable!("encode_body_op_result handles rigid-body op results only"),
    }
}

/// Decodes rigid-body physics op result payloads after the kind tag `kind` has been read.
pub(super) fn decode_body_op_result(kind: u8, r: &mut Reader<'_>) -> Result<OpResult, WireError> {
    match kind {
        OP_SPAWN_BODY => {
            let body_id = r.u32()?;
            let voxels = read_counts(r)?;
            Ok(OpResult::SpawnBody(SpawnBodyResult { body_id, voxels }))
        }
        OP_DETACH => {
            let body_id = r.u32()?;
            let detached = read_counts(r)?;
            let (touched, aabb) = read_extent(r)?;
            Ok(OpResult::Detach(DetachResult {
                body_id,
                detached,
                touched,
                aabb,
            }))
        }
        OP_BODY_STEP => {
            let active_bodies = r.u32()?;
            let active_islands = r.u32()?;
            let contacts_solved = r.u32()?;
            let state_hash = r.u64()?;
            let n = r.u16()?;
            if usize::from(n).saturating_mul(4) > r.remaining() {
                return Err(WireError::Truncated { at: r.entry() });
            }
            let mut pending_settle = Vec::with_capacity(usize::from(n));
            for _ in 0..n {
                pending_settle.push(r.u32()?);
            }
            let (crushed, touched, aabb) = match r.u8()? {
                0 => (Vec::new(), Vec::new(), None),
                1 => {
                    let crushed = read_counts(r)?;
                    let (touched, aabb) = read_extent(r)?;
                    if crushed.is_empty() && touched.is_empty() && aabb.is_none() {
                        return Err(WireError::NonCanonical { at: r.entry() });
                    }
                    (crushed, touched, aabb)
                }
                k => return Err(WireError::UnknownKind(k)),
            };
            Ok(OpResult::BodyStep(BodyStepResult {
                active_bodies,
                active_islands,
                contacts_solved,
                state_hash,
                pending_settle,
                crushed,
                touched,
                aabb,
            }))
        }
        OP_SETTLE => {
            let body_id = r.u32()?;
            let placed = read_counts(r)?;
            let gained = read_counts(r)?;
            let lost = read_counts(r)?;
            let (touched, aabb) = read_extent(r)?;
            Ok(OpResult::Settle(SettleResult {
                body_id,
                placed,
                gained,
                lost,
                touched,
                aabb,
            }))
        }
        OP_CARVE_BODY => {
            let body_id = r.u32()?;
            let removed = read_counts(r)?;
            let n = r.u16()?;
            if usize::from(n).saturating_mul(4) > r.remaining() {
                return Err(WireError::Truncated { at: r.entry() });
            }
            let mut spawned = Vec::with_capacity(usize::from(n));
            for _ in 0..n {
                spawned.push(r.u32()?);
            }
            let survived = match r.u8()? {
                0 => false,
                1 => true,
                k => return Err(WireError::UnknownKind(k)),
            };
            let world_aabb = (r.i32x3()?, r.i32x3()?);
            Ok(OpResult::CarveBody(CarveBodyResult {
                body_id,
                removed,
                spawned,
                survived,
                world_aabb,
            }))
        }
        k => Err(WireError::UnknownKind(k)),
    }
}
