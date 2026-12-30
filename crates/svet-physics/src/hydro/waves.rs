//! Deterministic `32`-slot expanding radial surface wave-packet ring for splash-to-body
//! coupling inside `BodyWorld` (`0` GPU->CPU readback, `+0` wire bytes; ADR-0135).

use svet_world::FIXED_ONE;
use svet_world::fixed::isqrt;

use crate::hydro::{
    HydroBodyState, MAX_WAVE_PACKETS, MIN_WAVE_PACKET_DV_F3, VOX_VOL_F3, WaterImpulse,
};
use crate::shape::{Q30_SHIFT, div_round, normalize_vec_q30, shr_round};
use crate::solver::RigidBody;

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
pub(crate) fn apply_wave_packets(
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
