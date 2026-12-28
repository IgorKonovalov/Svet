//! Explicit subterranean `WeatherZone` micro-climates (`ADR-0134`, `Plan 0182` Phase 2).
//!
//! Bounded AABB volumes handed to [`crate::Frame::set_weather_zones`] (`MAX_WEATHER_ZONES = 16`).
//! Inside a zone, `fall_map.wgsl` starts its downward trace from `min(ceiling_z_m, aabb_max_m.z)`
//! instead of `+z_top`, giving `30..100 m` megacaves ceiling condensation drips, floor puddles,
//! `LIQUID` lake ripple rings, frost/snow cover, airborne bioluminescent spores and vault arcs,
//! while stone bridges below `ceiling_z_m` shelter the floor beneath and outside tunnels or tall
//! architectural interiors stay 100 % dry.

use super::channel::DirectedStrike;
use super::lightning::{AFTERGLOW_END_S, LEADER_TIME_S};

/// Maximum simultaneous subterranean weather zones accepted by [`crate::Frame::set_weather_zones`].
pub const MAX_WEATHER_ZONES: usize = 16;

/// Subterranean micro-climate kind inside a [`WeatherZone`] (`ADR-0134`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeatherZoneKind {
    /// Ceiling condensation drips, floor wetness/puddles, splashes and `LIQUID` lake ripple rings.
    #[default]
    Drip,
    /// Ice-cavern snowfall and exposed floor/ledge frost cover (`snow_cover`).
    Snow,
    /// Drifting bioluminescent airborne spores strictly inside the zone AABB (no wetness/frost).
    Spores,
    /// Periodic seeded vault-to-floor/pillar 3D lightning arcs strictly inside the zone AABB.
    Arcs,
}

impl WeatherZoneKind {
    /// Numeric kind code mirrored in `WeatherZoneGpu::wind_kind[2]`.
    pub(crate) const fn code(self) -> f32 {
        match self {
            Self::Drip => 0.0,
            Self::Snow => 1.0,
            Self::Spores => 2.0,
            Self::Arcs => 3.0,
        }
    }
}

/// Bounded subterranean weather micro-climate volume (`ADR-0134`, `Plan 0182` Phase 2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeatherZone {
    /// World-metre AABB minimum `(x, y, z)` in Z-up.
    pub aabb_min_m: [f32; 3],
    /// Vault ceiling altitude in world metres where `FallMap` begins tracing downward.
    pub ceiling_z_m: f32,
    /// World-metre AABB maximum `(x, y, z)` in Z-up.
    pub aabb_max_m: [f32; 3],
    /// Effect strength in `[0, 1]`.
    pub intensity: f32,
    /// Local Z-up horizontal draft velocity `(x, y)` in `m/s`.
    pub wind_m_s: [f32; 2],
    /// Subterranean micro-climate kind (`Drip`, `Snow`, `Spores` or `Arcs`).
    pub kind: WeatherZoneKind,
}

impl Default for WeatherZone {
    fn default() -> Self {
        Self {
            aabb_min_m: [0.0; 3],
            ceiling_z_m: 32.0,
            aabb_max_m: [32.0; 3],
            intensity: 0.0,
            wind_m_s: [0.0; 2],
            kind: WeatherZoneKind::Drip,
        }
    }
}

impl WeatherZone {
    /// Clamps non-finite coordinates, orders `aabb_min_m <= aabb_max_m`, and clamps `ceiling_z_m`
    /// and `intensity` into valid ranges.
    pub(crate) fn sanitize(self) -> Self {
        let fin = |x: f32| if x.is_finite() { x } else { 0.0 };
        let mut lo = self.aabb_min_m.map(fin);
        let mut hi = self.aabb_max_m.map(fin);
        for c in 0..3 {
            if lo[c] > hi[c] {
                std::mem::swap(&mut lo[c], &mut hi[c]);
            }
        }
        let ceiling_z_m = fin(self.ceiling_z_m).clamp(lo[2], hi[2]);
        let intensity = fin(self.intensity).clamp(0.0, 1.0);
        let wind_m_s = [
            fin(self.wind_m_s[0]).clamp(-30.0, 30.0),
            fin(self.wind_m_s[1]).clamp(-30.0, 30.0),
        ];
        Self {
            aabb_min_m: lo,
            ceiling_z_m,
            aabb_max_m: hi,
            intensity,
            wind_m_s,
            kind: self.kind,
        }
    }

    /// True when the zone has positive volume and positive intensity.
    pub(crate) fn is_active(&self) -> bool {
        self.intensity > 0.0
            && self.aabb_max_m[0] > self.aabb_min_m[0]
            && self.aabb_max_m[1] > self.aabb_min_m[1]
            && self.ceiling_z_m > self.aabb_min_m[2]
    }

    /// Packs this zone into its 48-byte `WeatherUniform` GPU record.
    pub(crate) fn to_gpu(self) -> WeatherZoneGpu {
        let z = self.sanitize();
        WeatherZoneGpu {
            min_ceil: [
                z.aabb_min_m[0],
                z.aabb_min_m[1],
                z.aabb_min_m[2],
                z.ceiling_z_m,
            ],
            max_inten: [
                z.aabb_max_m[0],
                z.aabb_max_m[1],
                z.aabb_max_m[2],
                z.intensity,
            ],
            wind_kind: [
                z.wind_m_s[0],
                z.wind_m_s[1],
                z.kind.code(),
                if z.is_active() { 1.0 } else { 0.0 },
            ],
        }
    }
}

/// GPU representation of one [`WeatherZone`] packed into `WeatherUniform` (`48 B`, `Pod`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct WeatherZoneGpu {
    /// `[aabb_min.x, aabb_min.y, aabb_min.z, ceiling_z_m]`.
    pub(crate) min_ceil: [f32; 4],
    /// `[aabb_max.x, aabb_max.y, aabb_max.z, intensity]`.
    pub(crate) max_inten: [f32; 4],
    /// `[wind_x, wind_y, kind_code (0..3), active (0 or 1)]`.
    pub(crate) wind_kind: [f32; 4],
}

const _: () = assert!(size_of::<WeatherZoneGpu>() == 48);
const _: () = assert!(align_of::<WeatherZoneGpu>() == 4);

/// Deterministic hash of the active zone list for `FallMap` dirty-tile invalidation.
pub(crate) fn zones_fingerprint(zones: &[WeatherZone]) -> u64 {
    let mut h = 0x517C_C1B7_2722_0A95_u64 ^ (zones.len() as u64);
    for z in zones {
        let g = z.to_gpu();
        for w in bytemuck::cast_slice::<WeatherZoneGpu, u32>(std::slice::from_ref(&g)) {
            h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(*w);
            h ^= h >> 30;
        }
    }
    h
}

/// Resolves the winning [`WeatherZone`] at world-metre point `p_m` (picking the lowest
/// `ceiling_z_m` whose `[aabb_min.z, ceiling_z_m]` encloses `p_m.z`, matching `weather.wgsl`).
#[cfg(test)]
pub(crate) fn resolve_zone_at(
    zones: &[WeatherZone],
    p_m: [f32; 3],
) -> Option<(usize, WeatherZone)> {
    let mut best: Option<(usize, WeatherZone)> = None;
    for (i, &z) in zones.iter().take(MAX_WEATHER_ZONES).enumerate() {
        if !z.is_active() {
            continue;
        }
        if p_m[0] >= z.aabb_min_m[0]
            && p_m[0] <= z.aabb_max_m[0]
            && p_m[1] >= z.aabb_min_m[1]
            && p_m[1] <= z.aabb_max_m[1]
            && p_m[2] >= z.aabb_min_m[2]
            && p_m[2] <= z.ceiling_z_m
            && best.is_none_or(|(_, prev)| z.ceiling_z_m < prev.ceiling_z_m)
        {
            best = Some((i, z));
        }
    }
    best
}

fn hash_u64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn unit_f32(h: u64) -> f32 {
    ((h >> 40) as f32) * (1.0 / 16_777_216.0)
}

/// Evaluates an active vault-to-floor/pillar [`DirectedStrike`] for a [`WeatherZoneKind::Arcs`]
/// zone at `(seed, tick, tick_hz)`, returning `(strike, age_s)` strictly inside the zone AABB.
pub(crate) fn vault_arc_for_zone(
    zone: &WeatherZone,
    zone_idx: usize,
    seed: u64,
    tick: u64,
    tick_hz: u32,
) -> Option<(DirectedStrike, f32)> {
    if zone.kind != WeatherZoneKind::Arcs || !zone.is_active() {
        return None;
    }
    let hz = f64::from(tick_hz.max(1));
    // Slot cadence scales gently with intensity: ~2.6 s at intensity = 1.0, ~4.5 s at 0.25.
    let period_s = 4.6 - 2.0 * f64::from(zone.intensity);
    let period_ticks = (period_s * hz).round().max(60.0) as u64;
    let slot = tick / period_ticks;
    let lead_ticks = (f64::from(LEADER_TIME_S) * hz).ceil() as u64;

    // Check current slot and next slot (for leader anticipation window).
    for cand_slot in [slot, slot + 1] {
        let base_h = hash_u64(
            seed ^ (zone_idx as u64).wrapping_mul(0x517C_C1B7_2722_0A95)
                ^ cand_slot.wrapping_mul(0xD1B5_4A32_D192_ED03),
        );
        // Fire near the start of each slot (offset 0..0.35 * period) so a new vault arc fires
        // promptly at tick 0 as well as periodically during longer stays.
        let offset_ticks = if cand_slot == 0 {
            lead_ticks
        } else {
            lead_ticks + ((unit_f32(base_h) as f64) * 0.30 * (period_ticks as f64)) as u64
        };
        let contact_tick = cand_slot * period_ticks + offset_ticks;
        let age_s = (tick as i64 - contact_tick as i64) as f32 / (tick_hz.max(1) as f32);
        if (-LEADER_TIME_S..AFTERGLOW_END_S).contains(&age_s) {
            let h1 = hash_u64(base_h ^ 1);
            let h2 = hash_u64(base_h ^ 2);
            let h3 = hash_u64(base_h ^ 3);
            let span_x = zone.aabb_max_m[0] - zone.aabb_min_m[0];
            let span_y = zone.aabb_max_m[1] - zone.aabb_min_m[1];
            let fx = zone.aabb_min_m[0] + (0.20 + 0.60 * unit_f32(h1)) * span_x;
            let fy = zone.aabb_min_m[1] + (0.20 + 0.60 * unit_f32(h1 >> 16)) * span_y;
            let fz = zone.ceiling_z_m - 0.15;
            let tx = zone.aabb_min_m[0] + (0.15 + 0.70 * unit_f32(h2)) * span_x;
            let ty = zone.aabb_min_m[1] + (0.15 + 0.70 * unit_f32(h2 >> 16)) * span_y;
            let tz = zone.aabb_min_m[2]
                + 0.15
                + 0.18 * unit_f32(h3) * (fz - zone.aabb_min_m[2]).max(0.5);
            let strike = DirectedStrike {
                tick: contact_tick,
                from_m: [fx, fy, fz],
                to_m: [tx, ty, tz],
                seed: (base_h as u32) ^ 0xA5A5_5A5A,
                strength: (0.75 + 0.25 * unit_f32(h3 >> 16)) * zone.intensity,
                forks: 4,
            };
            return Some((strike, age_s));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_zones_pick_lowest_ceiling_deterministically() {
        let big = WeatherZone {
            aabb_min_m: [0.0, 0.0, 0.0],
            ceiling_z_m: 58.0,
            aabb_max_m: [60.0, 60.0, 60.0],
            intensity: 0.9,
            wind_m_s: [0.0, 0.0],
            kind: WeatherZoneKind::Drip,
        };
        let alcove = WeatherZone {
            aabb_min_m: [10.0, 10.0, 0.0],
            ceiling_z_m: 22.0,
            aabb_max_m: [30.0, 30.0, 24.0],
            intensity: 0.8,
            wind_m_s: [0.0, 0.0],
            kind: WeatherZoneKind::Snow,
        };
        let zones = [big, alcove];
        // Inside alcove: lowest ceiling wins regardless of slice order.
        let (_, win_a) = resolve_zone_at(&zones, [15.0, 15.0, 5.0]).expect("inside alcove");
        let (_, win_b) =
            resolve_zone_at(&[alcove, big], [15.0, 15.0, 5.0]).expect("inside alcove rev");
        assert_eq!(win_a.kind, WeatherZoneKind::Snow);
        assert_eq!(win_b.kind, WeatherZoneKind::Snow);
        // Above alcove ceiling (z = 30 m): outer big cavern wins.
        let (_, upper) = resolve_zone_at(&zones, [15.0, 15.0, 30.0]).expect("upper cavern");
        assert_eq!(upper.kind, WeatherZoneKind::Drip);
        // Outside both: None (100 % dry).
        assert!(resolve_zone_at(&zones, [80.0, 15.0, 5.0]).is_none());
    }

    #[test]
    fn vault_arc_endpoints_stay_strictly_inside_arcs_zone() {
        let z = WeatherZone {
            aabb_min_m: [10.0, 10.0, 2.0],
            ceiling_z_m: 58.0,
            aabb_max_m: [50.0, 50.0, 60.0],
            intensity: 1.0,
            wind_m_s: [0.0, 0.0],
            kind: WeatherZoneKind::Arcs,
        };
        let (strike, age_s) = vault_arc_for_zone(&z, 0, 7, 7, 60).expect("arc active near tick 7");
        assert!(age_s.abs() < 0.05);
        for c in 0..2 {
            assert!(strike.from_m[c] >= z.aabb_min_m[c] && strike.from_m[c] <= z.aabb_max_m[c]);
            assert!(strike.to_m[c] >= z.aabb_min_m[c] && strike.to_m[c] <= z.aabb_max_m[c]);
        }
        assert!(strike.from_m[2] <= z.ceiling_z_m && strike.to_m[2] >= z.aabb_min_m[2]);
    }
}
