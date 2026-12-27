//! Fixed-point sub-octant Archimedes buoyancy at Center of Buoyancy `C_b`, Morison linear +
//! quadratic hydrodynamic drag, rotational added-mass damping, hydrostatic sleep gating and
//! non-authoritative [`WaterImpulse`] emission (ADR-0135).
//!
//! Every authoritative calculation runs in integer/fixed-point arithmetic (`i64` / `i128`) over
//! resident [`MaterialFlags::LIQUID`](svet_world::MaterialFlags::LIQUID) columns, preserving
//! cross-platform replay determinism (`docs/nfr.md` §6).

use std::sync::{Arc, RwLock};

use svet_world::fixed::isqrt;
use svet_world::layout::{Brick, Chunk, brick_slot};
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, FIXED_ONE, Material, MaterialId, MaterialTable, World,
};

use crate::BodyId;
use crate::shape::{
    ANG_ONE, ANG_SHIFT, INERTIA_TO_MASS_SHIFT, INV_MASS_SHIFT, Q30_SHIFT, cross64, cross128,
    div_round, dot64, normalize_vec_q30, shr_round, tensor_mul_vec, world_inv_inertia,
};
use crate::solver::{RigidBody, SolverSettings, apply_gravity_and_damping};

/// Default fluid density (`1000 kg/m^3`, fresh water) used when a `LIQUID` material row leaves
/// `Material::density == 0` (ADR-0135).
pub const DEFAULT_LIQUID_DENSITY: u16 = 1000;

/// Maximum buffered [`WaterImpulse`] events kept in [`BodyWorld`](crate::BodyWorld) when a
/// headless caller steps physics without draining client visual events.
pub const MAX_BUFFERED_WATER_IMPULSES: usize = 256;

/// Fixed capacity of [`BodyWorld`](crate::BodyWorld)'s deterministic expanding radial wave-packet
/// ring (`0` GPU->CPU readback, `+0` wire bytes, ADR-0135).
pub(crate) const MAX_WAVE_PACKETS: usize = 32;

/// Sub-unit fractional velocity shift (`1/256` of `Fixed3/tick` and `1/256` of `Q16` rad/tick).
const SUB_SHIFT: u32 = 8;

/// Maximum net vertical buoyant-minus-gravity acceleration (`Q8` `Fixed3/tick^2`, `32 = 1/8`
/// `Fixed3/tick^2` ≈ `1.56 %` of default gravity) within which a free-floating body counts as
/// hydrostatically balanced for sleeping.
const HYDRO_CALM_LIN_ACCEL_Q8: i128 = 32;

/// Maximum net metacentric angular acceleration (`Q8` of `Q16` rad/tick^2, `512 = 2` `Q16`
/// rad/tick^2) within which a free-floating body counts as rotationally balanced for sleeping.
const HYDRO_CALM_ANG_ACCEL_Q24: i128 = 512;

/// Minimum single-tick submerged volume change (`1/32` voxel^3 in `fixed^3`) that emits a
/// splash/trough [`WaterImpulse`].
const MIN_SPLASH_DV_F3: i64 = (FIXED_ONE * FIXED_ONE * FIXED_ONE) / 32;

/// Minimum single-tick positive displaced volume (`8` voxel^3 in `fixed^3`) that seeds or feeds
/// an authoritative expanding radial [`WavePacket`] so gentle bobbing never spawns wave rings.
const MIN_WAVE_PACKET_DV_F3: i64 = 8 * FIXED_ONE * FIXED_ONE * FIXED_ONE;

/// One voxel^3 in `Fixed3` volume units (`256^3`).
const VOX_VOL_F3: i64 = FIXED_ONE * FIXED_ONE * FIXED_ONE;

/// Radial expansion speed of CPU shallow-water wave packets (`180` Fixed3/tick ≈ `4.22 m/s` at
/// `0.10 m` voxels and `60 Hz`, matching `water_wave.wgsl` canyon-lake phase speed).
const WAVE_SPEED_F_PER_TICK: i64 = 180;

/// Half-width of the expanding radial wavefront band (`14` voxels = `1.4 m`).
const WAVE_HALF_WIDTH_F: i64 = 14 * FIXED_ONE;

/// Maximum lifetime of an expanding radial wave packet (`220` ticks ≈ `3.67 s`, `~15.5 m` reach).
const WAVE_MAX_AGE_TICKS: u16 = 220;

/// Maximum coalesced splash strength (`800` displaced voxel^3 units) carried by one wave packet.
const MAX_WAVE_STRENGTH: i64 = 800;

/// Maximum age window (`12` ticks) within which consecutive plunge ticks from the same body
/// coalesce into one coherent expanding radial wave packet.
const WAVE_COALESCE_AGE_TICKS: u16 = 12;

/// Vertical surface-elevation match window (`10` voxels = `1.0 m`) for wave-to-body coupling.
const WAVE_Z_GATE_F: i64 = 10 * FIXED_ONE;

/// Minimum attenuated packet amplitude required to wake a hydrostatically sleeping floating body.
const WAVE_WAKE_AMP_MIN: i128 = 12;

/// Vertical heave, outward radial push and wave-slope pitch gains for CPU radial wave packets.
const WAVE_HEAVE_GAIN: i128 = 26;
const WAVE_PUSH_GAIN: i128 = 16;
const WAVE_PITCH_GAIN: i128 = 2600;
const WAVE_MAX_LIN_ACCEL_Q8: i128 = 2560;
const WAVE_MAX_ANG_ACCEL_Q24: i128 = 160_000;

/// Minimum horizontal speed L1 norm (`Fixed3/tick`) for a surface-straddling body to emit a
/// continuous bow-wake [`WaterImpulse`].
const MIN_WAKE_SPEED_L1: i64 = 4;

/// Submerged vertical viscous linear Stokes drag coefficient in `1/1024` per tick at `1000 kg/m^3`.
const STOKES_Z_DRAG_1024: i128 = 48;

/// Submerged horizontal viscous linear Stokes drag coefficient in `1/1024` per tick at full
/// submergence (`phi^2`-weighted on shallow entry so forward-tossed props arc naturally).
const STOKES_XY_DRAG_1024: i128 = 40;

/// Vertical Morison quadratic form-drag numerator (`C_d_z = 5/4 = 1.25` for plunging boxes/boulders).
const MORISON_CD_Z_NUM: i128 = 5;
/// Horizontal Morison quadratic form-drag numerator (`C_d_xy = 3/4 = 0.75`, `phi^2`-weighted).
const MORISON_CD_XY_NUM: i128 = 3;
/// Shift combining `0.5 * (1/4) * (1/2^16 area) * (1/2^16 speed^2)` -> `2^35`.
const MORISON_QUAD_SHIFT: u32 = 35;

/// Submerged linear rotational damping in `1/1024` per tick at full submergence.
const SUBMERGED_ANG_DAMP_1024: i128 = 112;

/// Effective fluid density (`kg/m^3`) of a `LIQUID` material row, falling back to
/// [`DEFAULT_LIQUID_DENSITY`] (`1000`) when `row.density == 0`.
#[inline]
pub fn liquid_density(row: &Material) -> i64 {
    if row.density == 0 {
        i64::from(DEFAULT_LIQUID_DENSITY)
    } else {
        i64::from(row.density)
    }
}

/// Non-authoritative surface splash or wake event emitted during
/// [`BodyWorld::step`](crate::BodyWorld::step) (ADR-0135).
///
/// Stored outside [`OpLog`](svet_world::OpLog) and [`BodyWorld::state_hash`](crate::BodyWorld::state_hash)
/// (`+0` wire bytes). Positions, elevations and radii are in `Fixed3` (`1/256` voxel), volume
/// deltas in `(1/256 voxel)^3` per tick, and lateral wake velocities in `1/256` voxel per tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaterImpulse {
    /// Body that disturbed the water surface.
    pub body_id: BodyId,
    /// World XY splash or wake center in `1/256` voxel (`Fixed3` units).
    pub pos_xy: [i64; 2],
    /// Local liquid surface elevation `Z` in `1/256` voxel (`Fixed3` units).
    pub z_surf: i64,
    /// Disturbed horizontal footprint radius in `1/256` voxel (`Fixed3` units).
    pub radius: i64,
    /// Signed submerged volume change this tick in `(1/256 voxel)^3` (`+` entry, `-` exit).
    pub dv_sub: i64,
    /// Lateral velocity `[vx, vy]` at the waterplane in `1/256` voxel per tick.
    pub vel_xy: [i64; 2],
}

/// One deterministic expanding radial surface wave packet held inside [`WavePacketRing`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct WavePacket {
    pub source_body: u32,
    pub origin_xy: [i64; 2],
    pub z_surf: i64,
    pub init_radius: i64,
    pub strength: i64,
    pub age_ticks: u16,
    pub active: bool,
}

/// Deterministic `32`-slot fixed-point ring of expanding radial wave packets inside `BodyWorld`.
///
/// Couples splash impacts to neighboring floating bodies (waking, heaving, pitching and pushing
/// them radially outward) in pure `i64`/`i128` arithmetic with zero GPU->CPU readback and zero
/// overhead when no wave packets are active (`active_count == 0`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WavePacketRing {
    packets: [WavePacket; MAX_WAVE_PACKETS],
    next_slot: usize,
    active_count: u8,
}

impl Default for WavePacketRing {
    fn default() -> Self {
        Self {
            packets: [WavePacket::default(); MAX_WAVE_PACKETS],
            next_slot: 0,
            active_count: 0,
        }
    }
}

impl WavePacketRing {
    #[inline]
    pub fn has_active(&self) -> bool {
        self.active_count > 0
    }

    /// Seeds or coalesces a radial wave packet from a splash `WaterImpulse`.
    pub fn record_splash(&mut self, imp: &WaterImpulse) {
        if imp.dv_sub < MIN_WAVE_PACKET_DV_F3 {
            return;
        }
        let dv_vox = (imp.dv_sub / VOX_VOL_F3).clamp(1, MAX_WAVE_STRENGTH);
        let coalesce_r = 16 * FIXED_ONE;
        for pkt in &mut self.packets {
            if pkt.active
                && pkt.source_body == imp.body_id.0
                && pkt.age_ticks <= WAVE_COALESCE_AGE_TICKS
                && (pkt.origin_xy[0] - imp.pos_xy[0]).abs() <= coalesce_r
                && (pkt.origin_xy[1] - imp.pos_xy[1]).abs() <= coalesce_r
                && (pkt.z_surf - imp.z_surf).abs() <= WAVE_Z_GATE_F
            {
                pkt.strength = pkt.strength.saturating_add(dv_vox).min(MAX_WAVE_STRENGTH);
                pkt.init_radius = pkt.init_radius.max(imp.radius);
                return;
            }
        }
        let slot = self.next_slot;
        let was_active = self.packets[slot].active;
        self.packets[slot] = WavePacket {
            source_body: imp.body_id.0,
            origin_xy: imp.pos_xy,
            z_surf: imp.z_surf,
            init_radius: imp.radius.max(FIXED_ONE),
            strength: dv_vox,
            age_ticks: 0,
            active: true,
        };
        self.next_slot = (slot + 1) % MAX_WAVE_PACKETS;
        if !was_active {
            self.active_count = self.active_count.saturating_add(1);
        }
    }

    /// Advances active wave packet ages by one tick and retires decayed packets.
    pub fn advance(&mut self) {
        if self.active_count == 0 {
            return;
        }
        let mut live = 0u8;
        for pkt in &mut self.packets {
            if !pkt.active {
                continue;
            }
            pkt.age_ticks = pkt.age_ticks.saturating_add(1);
            if pkt.age_ticks >= WAVE_MAX_AGE_TICKS {
                pkt.active = false;
            } else {
                live += 1;
            }
        }
        self.active_count = live;
    }

    /// Collects indices of hydrostatically sleeping floating bodies whose waterplane is crossed
    /// by an active expanding radial wave packet above [`WAVE_WAKE_AMP_MIN`].
    pub fn collect_wake_seeds(
        &self,
        bodies: &[RigidBody],
        hydro: &[HydroBodyState],
        aabbs: &[([i64; 3], [i64; 3])],
        out: &mut Vec<usize>,
    ) {
        if self.active_count == 0 {
            return;
        }
        for (i, b) in bodies.iter().enumerate() {
            if !b.sleeping || !hydro[i].in_liquid {
                continue;
            }
            let z_surf = hydro[i].last_z_surf;
            let (alo, ahi) = aabbs[i];
            // Only wake bodies near the free surface (skip deeply sunken lakebed boulders).
            if ahi[2] < z_surf - WAVE_Z_GATE_F || alo[2] > z_surf + WAVE_Z_GATE_F {
                continue;
            }
            for pkt in &self.packets {
                if !pkt.active || pkt.source_body == b.id.0 {
                    continue;
                }
                if let Some((_, _, _, env_q16, amp)) = eval_wave_sample(pkt, b.pos.0, z_surf)
                    && env_q16 >= 8192
                    && amp >= WAVE_WAKE_AMP_MIN
                {
                    out.push(i);
                    break;
                }
            }
        }
    }

    /// Writes active wave-packet ring state into `h` for deterministic replay hashing (`+0` bytes
    /// hashed when `active_count == 0`, preserving dry-world state hashes bit-identically).
    pub fn hash_into(&self, h: &mut svet_world::hash::Fnv1a) {
        if self.active_count == 0 {
            return;
        }
        h.write(&0x5741_5645_5031_u64.to_le_bytes());
        h.write(&(self.next_slot as u32).to_le_bytes());
        h.write(&[self.active_count]);
        for pkt in &self.packets {
            if !pkt.active {
                continue;
            }
            h.write(&pkt.source_body.to_le_bytes());
            h.write(&pkt.origin_xy[0].to_le_bytes());
            h.write(&pkt.origin_xy[1].to_le_bytes());
            h.write(&pkt.z_surf.to_le_bytes());
            h.write(&pkt.init_radius.to_le_bytes());
            h.write(&pkt.strength.to_le_bytes());
            h.write(&pkt.age_ticks.to_le_bytes());
        }
    }
}

/// Evaluates one active [`WavePacket`] at world position `pos` and waterplane `z_surf`.
/// Returns `Some((dx, dy, u_offset, env_q16, attenuated_amp))` when the body lies inside the
/// expanding radial wavefront band `|d_xy - r(t)| < WAVE_HALF_WIDTH_F`.
fn eval_wave_sample(
    pkt: &WavePacket,
    pos: [i64; 3],
    z_surf: i64,
) -> Option<(i64, i64, i64, i128, i128)> {
    if (z_surf - pkt.z_surf).abs() > WAVE_Z_GATE_F {
        return None;
    }
    let dx = pos[0].saturating_sub(pkt.origin_xy[0]);
    let dy = pos[1].saturating_sub(pkt.origin_xy[1]);
    let r_front = pkt
        .init_radius
        .saturating_add(WAVE_SPEED_F_PER_TICK * i64::from(pkt.age_ticks));
    let r_max = r_front.saturating_add(WAVE_HALF_WIDTH_F);
    if dx.abs() > r_max || dy.abs() > r_max {
        return None;
    }
    let d2 = i128::from(dx) * i128::from(dx) + i128::from(dy) * i128::from(dy);
    let d_xy = isqrt(d2.cast_unsigned()).cast_signed() as i64;
    if d_xy < FIXED_ONE {
        return None;
    }
    let u = d_xy - r_front;
    if u.abs() >= WAVE_HALF_WIDTH_F {
        return None;
    }
    let s_q16 = (i128::from(WAVE_HALF_WIDTH_F - u.abs()) << 16) / i128::from(WAVE_HALF_WIDTH_F);
    let env_q16 = (s_q16 * s_q16) >> 16;
    let r_vox = (d_xy / FIXED_ONE).max(4);
    let denom = isqrt((r_vox as u128) * 256).max(1).cast_signed();
    let inv_sqrt_r_q16 = (65_536 * 32) / denom;
    let rem = i128::from(WAVE_MAX_AGE_TICKS.saturating_sub(pkt.age_ticks));
    let time_q16 = (rem << 16) / i128::from(WAVE_MAX_AGE_TICKS);
    let amp = (((i128::from(pkt.strength) * inv_sqrt_r_q16) >> 16) * time_q16) >> 16;
    (amp > 0).then_some((dx, dy, u, env_q16, amp))
}

/// Applies deterministic radial heave, outward orbital push and wave-slope pitch torque from
/// active [`WavePacketRing`] entries to a surface-straddling body, returning `true` when any
/// packet applied forcing above wake threshold.
fn apply_wave_packets(
    waves: &WavePacketRing,
    body: &RigidBody,
    z_surf: i64,
    phi_q16: i128,
    v_q8: &mut [i128; 3],
    w_q24: &mut [i128; 3],
) -> bool {
    if !waves.has_active() || phi_q16 <= 0 {
        return false;
    }
    let mut forced = false;
    // Surface coupling weight peaks for floating/partially submerged bodies (`~0.6..1.0`).
    let surf_w_q16 = phi_q16.clamp(16_384, 65_536);
    for pkt in &waves.packets {
        if !pkt.active || pkt.source_body == body.id.0 {
            continue;
        }
        let Some((dx, dy, u, env_q16, amp)) = eval_wave_sample(pkt, body.pos.0, z_surf) else {
            continue;
        };
        let Some(u_rad) = normalize_vec_q30([i128::from(dx), i128::from(dy), 0]) else {
            continue;
        };
        let amp_eff = (amp * surf_w_q16) >> 16;
        if amp_eff <= 0 {
            continue;
        }
        if amp >= WAVE_WAKE_AMP_MIN && env_q16 >= 4096 {
            forced = true;
        }
        // Leading crest lifts upward (`u in [-W/4, +W]`), trailing trough dips gently (`u < -W/4`).
        let heave_shape_q16 = div_round(
            i128::from(u + WAVE_HALF_WIDTH_F / 4) * env_q16,
            i128::from(WAVE_HALF_WIDTH_F),
        );
        let dv_z = div_round(amp_eff * heave_shape_q16 * WAVE_HEAVE_GAIN, 65_536)
            .clamp(-WAVE_MAX_LIN_ACCEL_Q8, WAVE_MAX_LIN_ACCEL_Q8);
        v_q8[2] += dv_z;

        // Outward radial orbital/Stokes push away from splash epicenter.
        let push =
            div_round(amp_eff * env_q16 * WAVE_PUSH_GAIN, 65_536).clamp(0, WAVE_MAX_LIN_ACCEL_Q8);
        v_q8[0] += shr_round(push * i128::from(u_rad[0]), Q30_SHIFT);
        v_q8[1] += shr_round(push * i128::from(u_rad[1]), Q30_SHIFT);

        // Surface-slope pitch torque about horizontal tangent axis `(-u_rad.y, u_rad.x, 0)`.
        let slope_q16 = div_round(i128::from(u) * env_q16, i128::from(WAVE_HALF_WIDTH_F));
        let dw_mag = div_round(amp_eff * slope_q16 * WAVE_PITCH_GAIN, 65_536)
            .clamp(-WAVE_MAX_ANG_ACCEL_Q24, WAVE_MAX_ANG_ACCEL_Q24);
        w_q24[0] += shr_round(dw_mag * (-i128::from(u_rad[1])), Q30_SHIFT);
        w_q24[1] += shr_round(dw_mag * i128::from(u_rad[0]), Q30_SHIFT);
    }
    forced
}

/// Per-body fixed-point hydrodynamic state held alongside `RigidBody` inside `BodyWorld`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct HydroBodyState {
    /// Sub-unit linear velocity residual in `1/256` of `Fixed3/tick`.
    pub lin_rem_q8: [i16; 3],
    /// Sub-unit angular velocity residual in `1/256` of `Q16` rad/tick.
    pub ang_rem_q8: [i16; 3],
    /// Pre-solver integer linear velocity for clearing residuals on contact-clamped axes.
    pub pre_solve_lin: [i64; 3],
    /// Pre-solver integer angular velocity.
    pub pre_solve_ang: [i32; 3],
    /// Previous tick's submerged volume in `(1/256 voxel)^3` (client impulse delta only).
    pub prev_sub_vol: i64,
    /// Last observed local waterplane `Z` in `1/256` voxel (client exit impulse only).
    pub last_z_surf: i64,
    /// Last observed horizontal footprint radius in `1/256` voxel (client exit impulse only).
    pub last_radius: i64,
    /// Whether this body overlapped resident `LIQUID` on its latest active tick.
    pub in_liquid: bool,
    /// Whether net hydrostatic force and metacentric torque lie inside the sleep deadband.
    pub hydro_calm: bool,
}

impl HydroBodyState {
    /// Clears sub-unit velocity residuals when a body enters sleep, preserving `prev_sub_vol`
    /// so waking in place does not emit a spurious entry splash.
    #[inline]
    pub fn on_sleep(&mut self) {
        self.lin_rem_q8 = [0; 3];
        self.ang_rem_q8 = [0; 3];
    }

    /// Resets calm flag when a sleeping body wakes so equilibrium is re-evaluated on step.
    #[inline]
    pub fn on_wake(&mut self) {
        self.hydro_calm = false;
    }

    /// Clears sub-unit velocity residuals on any axis where contact impulses changed the
    /// integer velocity during `solve_manifolds_active`.
    #[inline]
    pub fn reconcile_post_solve(&mut self, body: &RigidBody) {
        if !self.in_liquid {
            return;
        }
        for k in 0..3 {
            if body.lin_vel.0[k] != self.pre_solve_lin[k] {
                self.lin_rem_q8[k] = 0;
            }
            if body.ang_vel[k] != self.pre_solve_ang[k] {
                self.ang_rem_q8[k] = 0;
            }
        }
    }
}

type CachedChunkSlot = Option<(ChunkCoord, Option<Arc<RwLock<Chunk>>>)>;

/// Tiny 4-slot stack cache of resident chunk handles avoiding repeated map lock lookups across
/// the 8 sub-octants of a body.
struct LocalChunkCache<'a> {
    world: &'a World,
    slots: [CachedChunkSlot; 4],
    next: usize,
}

impl<'a> LocalChunkCache<'a> {
    fn new(world: &'a World) -> Self {
        Self {
            world,
            slots: [None, None, None, None],
            next: 0,
        }
    }

    fn get(&mut self, cc: ChunkCoord) -> Option<Arc<RwLock<Chunk>>> {
        for slot in self.slots.iter().flatten() {
            if slot.0 == cc {
                return slot.1.clone();
            }
        }
        let found = self.world.store().get(cc);
        self.slots[self.next] = Some((cc, found.clone()));
        self.next = (self.next + 1) & 3;
        found
    }
}

/// Overlap summary of one vertical column `(vx, vy)` against `[z_lo, z_hi]` (`Fixed3`).
struct ColumnSlice {
    sum_dh: i64,
    sum_rho_dh: i128,
    sum_rho_dh_z: i128,
    z_surf: Option<i64>,
}

/// Slices the vertical interval `[z_lo, z_hi]` (`Fixed3`) at voxel column `(vx, vy)` against
/// resident `LIQUID` voxels.
fn slice_liquid_column(
    cache: &mut LocalChunkCache<'_>,
    materials: &MaterialTable,
    vx: i32,
    vy: i32,
    z_lo: i64,
    z_hi: i64,
) -> ColumnSlice {
    let mut out = ColumnSlice {
        sum_dh: 0,
        sum_rho_dh: 0,
        sum_rho_dh_z: 0,
        z_surf: None,
    };
    if z_hi <= z_lo {
        return out;
    }
    let vz_lo = z_lo.div_euclid(FIXED_ONE) as i32;
    let vz_hi = (z_hi - 1).div_euclid(FIXED_ONE) as i32;
    let cx = vx.div_euclid(CHUNK_EDGE);
    let cy = vy.div_euclid(CHUNK_EDGE);
    let lx = vx.rem_euclid(CHUNK_EDGE);
    let ly = vy.rem_euclid(CHUNK_EDGE);
    let bx = lx / BRICK_EDGE;
    let by = ly / BRICK_EDGE;
    let ix = (lx % BRICK_EDGE) as usize;
    let iy = (ly % BRICK_EDGE) as usize;

    let mat_at = |cache: &mut LocalChunkCache<'_>, vz: i32| -> MaterialId {
        let cz = vz.div_euclid(CHUNK_EDGE);
        let Some(arc) = cache.get(ChunkCoord([cx, cy, cz])) else {
            return AIR;
        };
        let chunk = arc.read().unwrap_or_else(|e| e.into_inner());
        let lz = vz.rem_euclid(CHUNK_EDGE);
        let bz = lz / BRICK_EDGE;
        let iz = (lz % BRICK_EDGE) as usize;
        let slot = brick_slot([bx, by, bz]);
        match chunk.brick(slot) {
            Brick::Uniform(m) => *m,
            full @ Brick::Full(_) => full.get(iz * 64 + iy * 8 + ix),
        }
    };

    // Fast path when `[vz_lo..=vz_hi]` lies in a single chunk and brick.
    let cz_lo = vz_lo.div_euclid(CHUNK_EDGE);
    let cz_hi = vz_hi.div_euclid(CHUNK_EDGE);
    if cz_lo == cz_hi {
        let lz_lo = vz_lo.rem_euclid(CHUNK_EDGE);
        let lz_hi = vz_hi.rem_euclid(CHUNK_EDGE);
        if lz_lo / BRICK_EDGE == lz_hi / BRICK_EDGE {
            let Some(arc) = cache.get(ChunkCoord([cx, cy, cz_lo])) else {
                return out;
            };
            let chunk = arc.read().unwrap_or_else(|e| e.into_inner());
            let slot = brick_slot([bx, by, lz_lo / BRICK_EDGE]);
            if let Brick::Uniform(m) = *chunk.brick(slot) {
                drop(chunk);
                if m == AIR || !materials.is_liquid(m) {
                    return out;
                }
                let rho = i128::from(materials.get(m).map_or(1000, liquid_density));
                let dh = z_hi - z_lo;
                out.sum_dh = dh;
                out.sum_rho_dh = rho * i128::from(dh);
                out.sum_rho_dh_z = out.sum_rho_dh * i128::from((z_lo + z_hi) / 2);
                // Probe just above `vz_hi` (up to 6 voxels) to catch a nearby free surface.
                for probe in (vz_hi + 1)..=(vz_hi + 6) {
                    if !materials.is_liquid(mat_at(cache, probe)) {
                        out.z_surf = Some(i64::from(probe) * FIXED_ONE);
                        break;
                    }
                }
                return out;
            }
        }
    }

    let mut top_liq_vz: Option<i32> = None;
    for vz in vz_lo..=vz_hi {
        let m = mat_at(cache, vz);
        if m == AIR || !materials.is_liquid(m) {
            if let Some(prev_vz) = top_liq_vz {
                out.z_surf = Some(i64::from(prev_vz + 1) * FIXED_ONE);
                top_liq_vz = None;
            }
            continue;
        }
        let rho = i128::from(materials.get(m).map_or(1000, liquid_density));
        let seg_lo = (i64::from(vz) * FIXED_ONE).max(z_lo);
        let seg_hi = (i64::from(vz + 1) * FIXED_ONE).min(z_hi);
        if seg_hi > seg_lo {
            let dh = seg_hi - seg_lo;
            let mid_z = (seg_lo + seg_hi) / 2;
            out.sum_dh += dh;
            out.sum_rho_dh += rho * i128::from(dh);
            out.sum_rho_dh_z += rho * i128::from(dh) * i128::from(mid_z);
            top_liq_vz = Some(vz);
        }
    }
    if let Some(last_vz) = top_liq_vz {
        for probe in (last_vz + 1)..=(last_vz + 6) {
            if !materials.is_liquid(mat_at(cache, probe)) {
                out.z_surf = Some(i64::from(probe) * FIXED_ONE);
                break;
            }
        }
    }
    out
}

/// Sub-octant hydrostatic integration result for one awake body.
struct SubOctantSample {
    v_total_f3: i128,
    v_sub_f3: i128,
    m_disp_f3: i128,
    moment_x_q30: i128,
    moment_y_q30: i128,
    moment_z_f3: i128,
    surf_z_max: Option<i64>,
}

/// Integrates displaced fluid volume, displaced fluid mass and submerged centroid moments across
/// the 8 local sub-octants of every [`LocalBox`](crate::LocalBox) in `body`.
fn integrate_sub_octants(world: &World, body: &RigidBody) -> SubOctantSample {
    let materials = world.materials();
    let mut cache = LocalChunkCache::new(world);
    let rot = body.rot_mat;
    let mut out = SubOctantSample {
        v_total_f3: 0,
        v_sub_f3: 0,
        m_disp_f3: 0,
        moment_x_q30: 0,
        moment_y_q30: 0,
        moment_z_f3: 0,
        surf_z_max: None,
    };

    for &lb in &body.boxes {
        let hx = i64::from(lb.half[0]).max(1);
        let hy = i64::from(lb.half[1]).max(1);
        let hz = i64::from(lb.half[2]).max(1);
        let v_box = 8 * i128::from(hx) * i128::from(hy) * i128::from(hz);
        let v_oct = v_box / 8;
        out.v_total_f3 += v_box;

        let sh = [(hx / 2).max(1), (hy / 2).max(1), (hz / 2).max(1)];
        let edges_q30: [[i128; 3]; 3] = [0, 1, 2].map(|col| {
            [
                i128::from(rot[0][col]) * i128::from(sh[col]),
                i128::from(rot[1][col]) * i128::from(sh[col]),
                i128::from(rot[2][col]) * i128::from(sh[col]),
            ]
        });
        let dz_q30 = edges_q30[0][2].abs() + edges_q30[1][2].abs() + edges_q30[2][2].abs();
        let dz_half = (shr_round(dz_q30, Q30_SHIFT) as i64).max(1);
        let h_tot = 2 * dz_half;

        // Smooth horizontal offset toward the highest corner of a tilted octant (`0` when upright,
        // continuous through `theta = 0` so axis-aligned crates receive zero spurious torque).
        let mut top_xy_q30 = [0i128; 2];
        if dz_q30 > 0 {
            for e in &edges_q30 {
                top_xy_q30[0] += div_round(e[2] * e[0], dz_q30);
                top_xy_q30[1] += div_round(e[2] * e[1], dz_q30);
            }
        }

        for oct in 0..8usize {
            let sx = if oct & 1 == 0 { -1 } else { 1 };
            let sy = if oct & 2 == 0 { -1 } else { 1 };
            let sz = if oct & 4 == 0 { -1 } else { 1 };
            let lc = [
                i64::from(lb.center[0]) + sx * sh[0],
                i64::from(lb.center[1]) + sy * sh[1],
                i64::from(lb.center[2]) + sz * sh[2],
            ];
            let r_q30 = [0, 1, 2].map(|row| {
                i128::from(rot[row][0]) * i128::from(lc[0])
                    + i128::from(rot[row][1]) * i128::from(lc[1])
                    + i128::from(rot[row][2]) * i128::from(lc[2])
            });
            let r_w = r_q30.map(|v| shr_round(v, Q30_SHIFT) as i64);
            let cw = [
                body.pos.0[0] + r_w[0],
                body.pos.0[1] + r_w[1],
                body.pos.0[2] + r_w[2],
            ];
            let vx = cw[0].div_euclid(FIXED_ONE) as i32;
            let vy = cw[1].div_euclid(FIXED_ONE) as i32;
            let slice = slice_liquid_column(
                &mut cache,
                &materials,
                vx,
                vy,
                cw[2] - dz_half,
                cw[2] + dz_half,
            );
            if let Some(zs) = slice.z_surf {
                out.surf_z_max = Some(out.surf_z_max.map_or(zs, |cur| cur.max(zs)));
            }
            if slice.sum_dh <= 0 || slice.sum_rho_dh <= 0 {
                continue;
            }

            let (v_sub_oct, m_oct, z_rel, xy_shift_q30) = if slice.sum_dh >= h_tot {
                let rho_avg = div_round(slice.sum_rho_dh, i128::from(slice.sum_dh));
                let m = if slice.sum_rho_dh == rho_avg * i128::from(slice.sum_dh) {
                    rho_avg * v_oct
                } else {
                    div_round(slice.sum_rho_dh * v_oct, i128::from(h_tot))
                };
                (v_oct, m, i128::from(r_w[2]), [0i128; 2])
            } else {
                let v = div_round(v_oct * i128::from(slice.sum_dh), i128::from(h_tot));
                let m = div_round(v_oct * slice.sum_rho_dh, i128::from(h_tot));
                let z_mid = div_round(slice.sum_rho_dh_z, slice.sum_rho_dh);
                let dz_slice =
                    (z_mid - i128::from(cw[2])).clamp(-i128::from(dz_half), i128::from(dz_half));
                let denom = 3 * i128::from(dz_half);
                let shift = [
                    div_round(dz_slice * top_xy_q30[0], denom),
                    div_round(dz_slice * top_xy_q30[1], denom),
                ];
                (v, m, z_mid - i128::from(body.pos.0[2]), shift)
            };

            if v_sub_oct <= 0 || m_oct <= 0 {
                continue;
            }
            out.v_sub_f3 += v_sub_oct;
            out.m_disp_f3 += m_oct;
            out.moment_x_q30 += m_oct * (r_q30[0] + xy_shift_q30[0]);
            out.moment_y_q30 += m_oct * (r_q30[1] + xy_shift_q30[1]);
            out.moment_z_f3 += m_oct * z_rel;
        }
    }
    out
}

/// Per-axis parameters for [`apply_drag_axis`].
struct DragAxis {
    u_dir: [i64; 3],
    speed_q8: i128,
    phi_weight_q16: i128,
    rho_mean: i128,
    stokes_1024: i128,
    cd_num: i128,
    max_frac_pct: i128,
}

/// Applies one directional hydrodynamic drag component (linear Stokes + quadratic Morison)
/// along unit direction `axis.u_dir` (`Q30`) at `C_b`, clamped to `<= max_frac_pct %` of
/// `M_eff * speed_q8` so impacts never reverse velocity sign.
fn apply_drag_axis(
    body: &RigidBody,
    inv_i_world: &crate::shape::Tensor3,
    r_cb: [i64; 3],
    axis: DragAxis,
    v_q8: &mut [i128; 3],
    w_q24: &mut [i128; 3],
) {
    if axis.speed_q8 <= 0 || axis.phi_weight_q16 <= 0 {
        return;
    }
    let u_dir = axis.u_dir;
    let rot = body.rot_mat;
    let col0 = [rot[0][0], rot[1][0], rot[2][0]];
    let col1 = [rot[0][1], rot[1][1], rot[2][1]];
    let col2 = [rot[0][2], rot[1][2], rot[2][2]];
    let d0 = shr_round(dot64(col0, u_dir).abs(), Q30_SHIFT);
    let d1 = shr_round(dot64(col1, u_dir).abs(), Q30_SHIFT);
    let d2 = shr_round(dot64(col2, u_dir).abs(), Q30_SHIFT);
    let mut a_proj_f2: i128 = 0;
    for &lb in &body.boxes {
        let hx = i128::from(lb.half[0].max(1));
        let hy = i128::from(lb.half[1].max(1));
        let hz = i128::from(lb.half[2].max(1));
        let ax = 4 * hy * hz;
        let ay = 4 * hx * hz;
        let az = 4 * hx * hy;
        a_proj_f2 += shr_round(ax * d0 + ay * d1 + az * d2, Q30_SHIFT);
    }
    let a_wet_f2 = shr_round(a_proj_f2 * axis.phi_weight_q16, 16);

    let rn = cross64(r_cb, u_dir).map(|c| shr_round(c, Q30_SHIFT));
    let i_rn = tensor_mul_vec(inv_i_world, rn);
    let i_rn_x_r = cross128(i_rn, r_cb.map(i128::from));
    let proj = i_rn_x_r[0] * i128::from(u_dir[0])
        + i_rn_x_r[1] * i128::from(u_dir[1])
        + i_rn_x_r[2] * i128::from(u_dir[2]);
    let k_ang = shr_round(proj, Q30_SHIFT + INERTIA_TO_MASS_SHIFT).max(0);
    let k_eff = (i128::from(body.inv_mass) + k_ang).max(1);
    let m_eff = div_round(1i128 << INV_MASS_SHIFT, k_eff).clamp(1, i128::from(body.mass));

    let lin_num = m_eff
        .saturating_mul(axis.speed_q8)
        .saturating_mul(axis.stokes_1024)
        .saturating_mul(axis.phi_weight_q16)
        .saturating_mul(axis.rho_mean);
    let j_lin_q8 = div_round(lin_num, 1000 * 1024 * 65_536);
    let quad_num = axis
        .cd_num
        .saturating_mul(axis.rho_mean)
        .saturating_mul(a_wet_f2)
        .saturating_mul(axis.speed_q8)
        .saturating_mul(axis.speed_q8);
    let j_quad_q8 = shr_round(quad_num, MORISON_QUAD_SHIFT);
    let max_j_q8 = (axis.max_frac_pct * m_eff * axis.speed_q8) / 100;
    let j_drag_q8 = j_lin_q8.saturating_add(j_quad_q8).min(max_j_q8);

    if j_drag_q8 > 0 {
        for k in 0..3 {
            let j_axis_q8 = shr_round(j_drag_q8 * i128::from(u_dir[k]), Q30_SHIFT);
            v_q8[k] -= div_round(j_axis_q8, i128::from(body.mass));
            w_q24[k] -= shr_round(j_drag_q8 * i_rn[k], 56);
        }
    }
}

/// Applies anisotropic face-projected linear Stokes plus quadratic Morison drag at `C_b`:
/// vertical plunging keeps full `phi`-weighted entry braking (`<= 85 %` per tick) while
/// horizontal skimming/drifting uses side-projected area `A_xy` and progressive `phi^2`
/// submergence weighting so forward-tossed props arc naturally across initial water touch
/// instead of snapping straight to vertical motion (ADR-0135, Plan 0184 Phase 4).
fn apply_morison_drag(
    body: &RigidBody,
    inv_i_world: &crate::shape::Tensor3,
    r_cb: [i64; 3],
    phi_q16: i128,
    rho_mean: i128,
    v_q8: &mut [i128; 3],
    w_q24: &mut [i128; 3],
) {
    let ang_cur = [0, 1, 2].map(|k| shr_round(w_q24[k], SUB_SHIFT) as i64);
    let wr = cross64(ang_cur, r_cb);
    let v_cb_q8 = [
        v_q8[0] + shr_round(wr[0], ANG_SHIFT - SUB_SHIFT),
        v_q8[1] + shr_round(wr[1], ANG_SHIFT - SUB_SHIFT),
        v_q8[2] + shr_round(wr[2], ANG_SHIFT - SUB_SHIFT),
    ];

    // 1. Vertical plunging drag along world Z (uses bottom/top face area and vertical speed only).
    let vz_abs = v_cb_q8[2].abs();
    if vz_abs > 0 {
        let u_z = [
            0,
            0,
            if v_cb_q8[2] >= 0 {
                1 << Q30_SHIFT
            } else {
                -(1 << Q30_SHIFT)
            },
        ];
        apply_drag_axis(
            body,
            inv_i_world,
            r_cb,
            DragAxis {
                u_dir: u_z,
                speed_q8: vz_abs,
                phi_weight_q16: phi_q16,
                rho_mean,
                stokes_1024: STOKES_Z_DRAG_1024,
                cd_num: MORISON_CD_Z_NUM,
                max_frac_pct: 85,
            },
            v_q8,
            w_q24,
        );
    }

    // 2. Horizontal skimming/drifting drag along world XY (side profile only, progressive `phi^2`).
    let speed_xy2 = (v_cb_q8[0] * v_cb_q8[0]).saturating_add(v_cb_q8[1] * v_cb_q8[1]);
    let speed_xy_q8 = isqrt(speed_xy2.cast_unsigned()).cast_signed();
    if speed_xy_q8 > 0
        && let Some(u_xy) = normalize_vec_q30([v_cb_q8[0], v_cb_q8[1], 0])
    {
        let phi_xy_q16 = shr_round(phi_q16 * phi_q16, 16).clamp(0, 65_536);
        let max_xy_pct = 20 + shr_round(45 * phi_xy_q16, 16);
        apply_drag_axis(
            body,
            inv_i_world,
            r_cb,
            DragAxis {
                u_dir: u_xy,
                speed_q8: speed_xy_q8,
                phi_weight_q16: phi_xy_q16,
                rho_mean,
                stokes_1024: STOKES_XY_DRAG_1024,
                cd_num: MORISON_CD_XY_NUM,
                max_frac_pct: max_xy_pct,
            },
            v_q8,
            w_q24,
        );
    }
}

/// Velocity and hydrostatic-calm inputs for [`commit_hydro_velocities`].
struct HydroVelUpdate {
    phi_q16: i128,
    net_z_q8: i128,
    dw_buoy_q24: [i128; 3],
    wave_forced: bool,
    v_q8: [i128; 3],
    w_q24: [i128; 3],
}

/// Applies air + submerged rotational damping, commits quantized velocities and sub-unit
/// residuals back to `body`/`state`, and updates hydrostatic sleep calm status.
fn commit_hydro_velocities(
    body: &mut RigidBody,
    state: &mut HydroBodyState,
    settings: &SolverSettings,
    upd: HydroVelUpdate,
) {
    let HydroVelUpdate {
        phi_q16,
        net_z_q8,
        dw_buoy_q24,
        wave_forced,
        mut v_q8,
        mut w_q24,
    } = upd;
    let dry_q16 = 65_536 - phi_q16;
    let air_lin_drop_1024 = shr_round(dry_q16 * i128::from(settings.linear_damping), 16);
    let lin_keep_1024 = (1024 - air_lin_drop_1024).clamp(0, 1024);

    let air_ang_drop_1024 = shr_round(dry_q16 * i128::from(settings.angular_damping), 16);
    let sub_ang_lin_1024 = shr_round(phi_q16 * SUBMERGED_ANG_DAMP_1024, 16);
    let r_vox = (i128::from(body.bound_radius) / i128::from(FIXED_ONE)).clamp(1, 16);
    let max_lin_q8 = i128::from(settings.max_linear_speed) << SUB_SHIFT;
    let max_ang_q24 = i128::from(settings.max_angular_speed) << SUB_SHIFT;

    for k in 0..3 {
        v_q8[k] = ((v_q8[k] * lin_keep_1024) / 1024).clamp(-max_lin_q8, max_lin_q8);
        let quad_ang_1024 = shr_round(phi_q16 * r_vox * (w_q24[k].abs() >> 14), 16);
        let total_ang_drop = (air_ang_drop_1024 + sub_ang_lin_1024 + quad_ang_1024).clamp(0, 850);
        let ang_keep_1024 = 1024 - total_ang_drop;
        w_q24[k] = ((w_q24[k] * ang_keep_1024) / 1024).clamp(-max_ang_q24, max_ang_q24);

        let lv = shr_round(v_q8[k], SUB_SHIFT) as i64;
        body.lin_vel.0[k] = lv.clamp(-settings.max_linear_speed, settings.max_linear_speed);
        state.lin_rem_q8[k] =
            (v_q8[k] - (i128::from(body.lin_vel.0[k]) << SUB_SHIFT)).clamp(-255, 255) as i16;

        let av = shr_round(w_q24[k], SUB_SHIFT) as i64;
        body.ang_vel[k] = av.clamp(
            -i64::from(settings.max_angular_speed),
            i64::from(settings.max_angular_speed),
        ) as i32;
        state.ang_rem_q8[k] =
            (w_q24[k] - (i128::from(body.ang_vel[k]) << SUB_SHIFT)).clamp(-255, 255) as i16;
    }

    state.pre_solve_lin = body.lin_vel.0;
    state.pre_solve_ang = body.ang_vel;
    state.in_liquid = true;
    let max_dw_q24 = dw_buoy_q24[0]
        .abs()
        .max(dw_buoy_q24[1].abs())
        .max(dw_buoy_q24[2].abs());
    state.hydro_calm = !wave_forced
        && net_z_q8.abs() <= HYDRO_CALM_LIN_ACCEL_Q8
        && max_dw_q24 <= HYDRO_CALM_ANG_ACCEL_Q24;

    if state.hydro_calm
        && body
            .lin_vel
            .0
            .iter()
            .all(|&v| v.abs() <= settings.sleep_linear_threshold)
        && body
            .ang_vel
            .iter()
            .all(|&w| w.abs() <= settings.sleep_angular_threshold)
        && body
            .ang_vel
            .iter()
            .all(|&w| i64::from(w.abs()) <= ANG_ONE / 256)
        && net_z_q8.abs() <= HYDRO_CALM_LIN_ACCEL_Q8 / 2
        && body.lin_vel.0[2].abs() <= 1
    {
        state.lin_rem_q8[2] = 0;
    }
}

/// Applies gravity, sub-octant Archimedes buoyancy at `C_b`, anisotropic progressive linear +
/// quadratic Morison drag, deterministic radial wave-packet coupling, submerged rotational
/// damping and non-authoritative [`WaterImpulse`] emission for one awake body.
pub(crate) fn step_body_hydro(
    world: &World,
    body: &mut RigidBody,
    state: &mut HydroBodyState,
    settings: &SolverSettings,
    waves: &mut WavePacketRing,
    impulses: &mut Vec<WaterImpulse>,
) {
    if body.boxes.is_empty() || body.mass <= 0 || body.inv_mass <= 0 {
        apply_gravity_and_damping(body, settings);
        return;
    }

    let sub = integrate_sub_octants(world, body);
    if sub.v_sub_f3 <= 0 || sub.m_disp_f3 <= 0 || sub.v_total_f3 <= 0 {
        if state.prev_sub_vol > 0 {
            let dv = -state.prev_sub_vol;
            if dv.abs() >= MIN_SPLASH_DV_F3 {
                push_water_impulse(
                    impulses,
                    WaterImpulse {
                        body_id: body.id,
                        pos_xy: [body.pos.0[0], body.pos.0[1]],
                        z_surf: state.last_z_surf,
                        radius: state.last_radius.max(FIXED_ONE / 2),
                        dv_sub: dv,
                        vel_xy: [body.lin_vel.0[0], body.lin_vel.0[1]],
                    },
                );
            }
        }
        *state = HydroBodyState {
            hydro_calm: true,
            ..HydroBodyState::default()
        };
        apply_gravity_and_damping(body, settings);
        return;
    }

    let pre_vz = body.lin_vel.0[2];
    let mut v_q8 = [0i128; 3];
    let mut w_q24 = [0i128; 3];
    for k in 0..3 {
        v_q8[k] = (i128::from(body.lin_vel.0[k]) << SUB_SHIFT) + i128::from(state.lin_rem_q8[k]);
        w_q24[k] = (i128::from(body.ang_vel[k]) << SUB_SHIFT) + i128::from(state.ang_rem_q8[k]);
    }

    let b_mass_f3 = i128::from(body.mass) << 24;
    let g_q8 = i128::from(settings.gravity) << SUB_SHIFT;
    let net_z_q8 = div_round((b_mass_f3 - sub.m_disp_f3) * g_q8, b_mass_f3);
    v_q8[2] += net_z_q8;

    let r_cb = [
        shr_round(div_round(sub.moment_x_q30, sub.m_disp_f3), Q30_SHIFT) as i64,
        shr_round(div_round(sub.moment_y_q30, sub.m_disp_f3), Q30_SHIFT) as i64,
        div_round(sub.moment_z_f3, sub.m_disp_f3) as i64,
    ];
    let inv_i_world = world_inv_inertia(&body.rot_mat, &body.inv_inertia_local);
    let f_bz = shr_round(sub.m_disp_f3 * (-i128::from(settings.gravity)), 24);
    let tau_buoy = [i128::from(r_cb[1]) * f_bz, -i128::from(r_cb[0]) * f_bz, 0];
    let dw_buoy_q24 = tensor_mul_vec(&inv_i_world, tau_buoy).map(|c| shr_round(c, 48));
    for k in 0..3 {
        w_q24[k] += dw_buoy_q24[k];
    }

    let phi_q16 = div_round(sub.v_sub_f3 << 16, sub.v_total_f3).clamp(0, 65_536);
    let rho_mean = div_round(sub.m_disp_f3, sub.v_sub_f3).max(1);
    apply_morison_drag(
        body,
        &inv_i_world,
        r_cb,
        phi_q16,
        rho_mean,
        &mut v_q8,
        &mut w_q24,
    );

    let (alo, ahi) = body.world_aabb();
    let straddles_surface =
        sub.v_sub_f3 < sub.v_total_f3 || state.prev_sub_vol == 0 || sub.surf_z_max.is_some();
    if let Some(zs) = sub.surf_z_max {
        state.last_z_surf = zs;
    } else if state.last_z_surf == 0 {
        state.last_z_surf = ahi[2];
    }
    let wave_forced = if straddles_surface {
        apply_wave_packets(
            waves,
            body,
            state.last_z_surf,
            phi_q16,
            &mut v_q8,
            &mut w_q24,
        )
    } else {
        false
    };

    commit_hydro_velocities(
        body,
        state,
        settings,
        HydroVelUpdate {
            phi_q16,
            net_z_q8,
            dw_buoy_q24,
            wave_forced,
            v_q8,
            w_q24,
        },
    );

    let radius = (((ahi[0] - alo[0]) + (ahi[1] - alo[1])) / 4).max(FIXED_ONE / 2);
    let sub_i64 = sub.v_sub_f3.min(i128::from(i64::MAX)) as i64;
    let dv_sub = sub_i64.saturating_sub(state.prev_sub_vol);
    state.last_radius = radius;
    state.prev_sub_vol = sub_i64;

    let wake_l1 = body.lin_vel.0[0]
        .abs()
        .saturating_add(body.lin_vel.0[1].abs());
    if straddles_surface && (dv_sub.abs() >= MIN_SPLASH_DV_F3 || wake_l1 >= MIN_WAKE_SPEED_L1) {
        let imp = WaterImpulse {
            body_id: body.id,
            pos_xy: [body.pos.0[0] + r_cb[0], body.pos.0[1] + r_cb[1]],
            z_surf: state.last_z_surf,
            radius,
            dv_sub,
            vel_xy: [body.lin_vel.0[0], body.lin_vel.0[1]],
        };
        // Only genuine downward plunges (`pre_vz <= -24` Fixed3/tick ≈ `-0.56 m/s`) that are not
        // themselves wave-driven seed authoritative radial wave packets, preventing perpetual
        // wave-bobbing feedback loops among clustered floating bodies.
        if !wave_forced && pre_vz <= -24 {
            waves.record_splash(&imp);
        }
        push_water_impulse(impulses, imp);
    }
}

#[inline]
fn push_water_impulse(buf: &mut Vec<WaterImpulse>, imp: WaterImpulse) {
    if buf.len() >= MAX_BUFFERED_WATER_IMPULSES {
        buf.remove(0);
    }
    buf.push(imp);
}
