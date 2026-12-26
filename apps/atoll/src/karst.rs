//! Bounded 3D Seychelles-scale coastal granite/karst boulder headlands, wave-undercut lagoon
//! sea-stacks, towering `45–85 m` offshore twin volcanic/karst peak silhouettes, submerged
//! reef arches and sea-caves (`Plan 0183` Phases 2 & 4).
//!
//! Every formation carries a tight 3D voxel AABB (`lo..=hi`) precomputed in `O(1)` from `seed`
//! so pelagic ocean chunks, sky chunks and deep bedrock chunks cull all karst features in a few
//! integer comparisons without touching noise.

use svet_world::hash::{ValueNoise, mix64};
use svet_world::{AIR, MaterialId};

use crate::bathymetry::{Atoll, Rows, SEA_LEVEL_Z, dir_q12, isqrt_u128, smooth_lerp};

/// Maximum voxel `z` any 3D offshore volcanic/karst peak can reach (`88.0 m` above sea level).
pub const MAX_KARST_Z: i32 = 880;
/// Lowest voxel `z` any coastal headland dome or reef arch modifies (`-6.4 m`).
pub const MIN_KARST_Z: i32 = -64;
/// Lowest voxel `z` any deep offshore volcanic/karst peak skirt extends to (`-36.0 m`).
pub const MIN_PEAK_Z: i32 = -360;

const KARST_SALT: u64 = 0x4B41_5253_5400_0001;
const FLUTE_SALT: u64 = 0x4B41_5253_5400_0002;
const PEAK_SALT: u64 = 0x5045_414B_0000_0003;

/// Result of evaluating 3D karst formations at a single world voxel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KarstVoxel {
    /// Leave the base bathymetry column untouched.
    None,
    /// Write a solid karst/volcanic material (`limestone`, coastal `coral_sand`, or hillside
    /// `scrub`/`frond_shade`).
    Solid(MaterialId),
    /// Carve a submerged sea-cave or coral-arch portal to hydrostatic `water` (or `AIR` above
    /// `SEA_LEVEL_Z`).
    Hollow,
}

/// One sculptural Seychelles-scale coastal headland boulder dome or wave-undercut lagoon
/// karst sea-stack (`18–35 m` tall on primary headlands, cascading down into `8–16 m` cove
/// boulders).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeaStack {
    pub center: [i32; 2],
    /// Semi-axes `[rx, ry]` aligned with `axis_q12` and its perpendicular, in voxels.
    pub rx: i32,
    pub ry: i32,
    /// Unit orientation `[cos_q12, sin_q12]` of the boulder dome's long axis.
    pub axis_q12: [i32; 2],
    /// Gentle center lean `[dx, dy]` at summit height `peak_z`, giving boulders natural tilt.
    pub tilt: [i32; 2],
    pub radius: i32,
    pub peak_z: i32,
    /// Whether this dome is a wave-undercut freestanding lagoon sea-stack (`true`) or a
    /// sweeping rounded Seychelles coastal granite/karst boulder dome (`false`).
    pub has_notch: bool,
    /// Whether a submerged coastal sea-cave pierces the base below `SEA_LEVEL_Z`.
    pub has_cave: bool,
    pub cave_dir: [i32; 2],
    pub lo: [i32; 3],
    pub hi: [i32; 3],
}

/// One dramatic `45–85 m` (`450–850` voxel) ridged offshore volcanic/karst islet peak with a
/// companion secondary shoulder spire and vegetated tropical mid-slopes (`ref-2.jpg` Mokulua
/// Islands silhouette).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OffshorePeak {
    pub center: [i32; 2],
    pub base_r: i32,
    pub peak_z: i32,
    /// Unit direction `[cos_q12, sin_q12]` along the islet's main volcanic ridge crest.
    pub ridge_q12: [i32; 2],
    /// Offset `[dx, dy]` of the companion shoulder spire from `center`.
    pub twin_offset: [i32; 2],
    pub twin_r: i32,
    pub twin_peak_z: i32,
    pub lo: [i32; 3],
    pub hi: [i32; 3],
}

/// A submerged 3D karst limestone reef arch bridging the sunlit barrier-reef pass canyon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReefArch {
    pub center: [i32; 2],
    /// Unit direction `[cos_q12, sin_q12]` along the reef pass channel (the sightline through
    /// the arch portal).
    pub along_q12: [i32; 2],
    /// Half-span across the canyon opening, in voxels.
    pub half_span: i32,
    /// Half-thickness of the arch bridge along the canyon, in voxels.
    pub half_thick: i32,
    /// Keystone underside `z` (`< SEA_LEVEL_Z`, leaving `>= 30` voxels of water above `-48` bed).
    pub soffit_z: i32,
    /// Keystone top `z` (`<= SEA_LEVEL_Z - 4`, completely submerged under unbroken ocean waves).
    pub crown_z: i32,
    /// Canyon floor `z` maintained clear under the arch portal.
    pub floor_z: i32,
    pub lo: [i32; 3],
    pub hi: [i32; 3],
}

/// Precomputed bounded 3D karst headlands, sea-stacks, offshore volcanic peaks and submerged
/// reef arch for one seeded [`Atoll`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Karst {
    pub seed: u64,
    pub stacks: [SeaStack; 12],
    pub peaks: [OffshorePeak; 4],
    pub arch: ReefArch,
    /// Union AABB covering every headland dome, offshore peak and the submerged reef arch.
    pub bounds_lo: [i32; 3],
    pub bounds_hi: [i32; 3],
}

impl Karst {
    /// Builds deterministic 3D Seychelles coastal boulder headlands, lagoon sea-stacks,
    /// `45–85 m` twin offshore volcanic/karst peaks and the submerged reef arch.
    pub fn new(atoll: &Atoll) -> Self {
        let h = mix64(atoll.seed ^ KARST_SALT);
        let stacks = build_stacks(atoll, h);
        let peaks = build_peaks(atoll, h);
        let arch = build_arch(atoll);

        let mut bounds_lo = arch.lo;
        let mut bounds_hi = arch.hi;
        for s in &stacks {
            for k in 0..3 {
                bounds_lo[k] = bounds_lo[k].min(s.lo[k]);
                bounds_hi[k] = bounds_hi[k].max(s.hi[k]);
            }
        }
        for pk in &peaks {
            for k in 0..3 {
                bounds_lo[k] = bounds_lo[k].min(pk.lo[k]);
                bounds_hi[k] = bounds_hi[k].max(pk.hi[k]);
            }
        }

        Self {
            seed: atoll.seed,
            stacks,
            peaks,
            arch,
            bounds_lo,
            bounds_hi,
        }
    }

    /// Whether the inclusive 3D voxel box `lo..=hi` meets any karst or volcanic formation.
    #[inline]
    pub fn meets_box(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        if !boxes_meet(lo, hi, self.bounds_lo, self.bounds_hi) {
            return false;
        }
        boxes_meet(lo, hi, self.arch.lo, self.arch.hi)
            || self.stacks.iter().any(|s| boxes_meet(lo, hi, s.lo, s.hi))
            || self.peaks.iter().any(|pk| boxes_meet(lo, hi, pk.lo, pk.hi))
    }

    /// Whether the inclusive 2D XY rectangle `lo..=hi` meets any formation's XY box.
    #[inline]
    pub fn meets_xy(&self, lo: [i32; 2], hi: [i32; 2]) -> bool {
        if lo[0] > self.bounds_hi[0]
            || hi[0] < self.bounds_lo[0]
            || lo[1] > self.bounds_hi[1]
            || hi[1] < self.bounds_lo[1]
        {
            return false;
        }
        xy_meet(lo, hi, self.arch.lo, self.arch.hi)
            || self.stacks.iter().any(|s| xy_meet(lo, hi, s.lo, s.hi))
            || self.peaks.iter().any(|pk| xy_meet(lo, hi, pk.lo, pk.hi))
    }

    /// Tight `(z_min, z_max)` over only the formations whose XY box meets `lo..=hi`, or `None`
    /// when no formation touches `lo..=hi`. Keeps sky chunks over low motus/lagoon early-outing.
    #[inline]
    pub fn z_band_xy(&self, lo: [i32; 2], hi: [i32; 2]) -> Option<(i32, i32)> {
        if lo[0] > self.bounds_hi[0]
            || hi[0] < self.bounds_lo[0]
            || lo[1] > self.bounds_hi[1]
            || hi[1] < self.bounds_lo[1]
        {
            return None;
        }
        let mut z_lo = i32::MAX;
        let mut z_hi = i32::MIN;
        if xy_meet(lo, hi, self.arch.lo, self.arch.hi) {
            z_lo = z_lo.min(self.arch.lo[2]);
            z_hi = z_hi.max(self.arch.hi[2]);
        }
        for s in &self.stacks {
            if xy_meet(lo, hi, s.lo, s.hi) {
                z_lo = z_lo.min(s.lo[2]);
                z_hi = z_hi.max(s.hi[2]);
            }
        }
        for pk in &self.peaks {
            if xy_meet(lo, hi, pk.lo, pk.hi) {
                z_lo = z_lo.min(pk.lo[2]);
                z_hi = z_hi.max(pk.hi[2]);
            }
        }
        (z_lo <= z_hi).then_some((z_lo, z_hi))
    }

    /// Evaluates 3D karst and offshore peak formations at world voxel `p = [x, y, z]`.
    pub fn voxel(&self, p: [i32; 3], rows: &Rows) -> KarstVoxel {
        if !point_in_box(p, self.bounds_lo, self.bounds_hi) {
            return KarstVoxel::None;
        }
        if point_in_box(p, self.arch.lo, self.arch.hi) {
            let v = self.eval_arch(p, rows);
            if v != KarstVoxel::None {
                return v;
            }
        }
        for stack in &self.stacks {
            if point_in_box(p, stack.lo, stack.hi) {
                let v = self.eval_stack(stack, p, rows);
                if v != KarstVoxel::None {
                    return v;
                }
            }
        }
        for pk in &self.peaks {
            if point_in_box(p, pk.lo, pk.hi) {
                let v = self.eval_peak(pk, p, rows);
                if v != KarstVoxel::None {
                    return v;
                }
            }
        }
        KarstVoxel::None
    }

    /// Resolves the final terrain + karst voxel material at `p` over `base_mat` (`bed_z`).
    #[inline]
    pub fn resolve(&self, p: [i32; 3], base_mat: MaterialId, rows: &Rows) -> MaterialId {
        match self.voxel(p, rows) {
            KarstVoxel::None => base_mat,
            KarstVoxel::Solid(m) => m,
            KarstVoxel::Hollow => {
                if p[2] <= SEA_LEVEL_Z {
                    rows.water
                } else {
                    AIR
                }
            }
        }
    }

    /// Highest solid voxel `z` at column `(x, y)` including 3D karst stacks and offshore peaks
    /// (`bed_z` when no formation covers `(x, y)`).
    pub fn solid_top(&self, x: i32, y: i32, bed_z: i32, rows: &Rows) -> i32 {
        let Some((_, z_hi)) = self.z_band_xy([x, y], [x, y]) else {
            return bed_z;
        };
        let mut top = bed_z;
        for z in (bed_z + 1..=z_hi).rev() {
            if matches!(self.voxel([x, y, z], rows), KarstVoxel::Solid(_)) {
                top = z;
                break;
            }
        }
        top
    }

    fn eval_stack(&self, s: &SeaStack, p: [i32; 3], rows: &Rows) -> KarstVoxel {
        let z = p[2];
        if z > s.peak_z + 6 {
            return KarstVoxel::None;
        }
        // Submerged sea-cave tunnel piercing the base of Stack 0 (`z in -36..=-5`, >= 24 voxels
        // of unbroken water under the solid limestone headland roof).
        if s.has_cave && (-36..=-5).contains(&z) {
            let dx0 = p[0] - s.center[0];
            let dy0 = p[1] - s.center[1];
            let along = ((i64::from(dx0) * i64::from(s.cave_dir[0])
                + i64::from(dy0) * i64::from(s.cave_dir[1]))
                >> 12) as i32;
            let across = ((i64::from(-dx0) * i64::from(s.cave_dir[1])
                + i64::from(dy0) * i64::from(s.cave_dir[0]))
                >> 12) as i32;
            if along >= -28 && along <= s.radius + 24 {
                let arch_ceiling = -6 - (across * across) / 26;
                if z <= arch_ceiling && z >= -34 && across.abs() <= 22 {
                    return KarstVoxel::Hollow;
                }
            }
        }

        // Apply gentle boulder lean along `s.tilt` as height rises (`ref-3.jpg` tilted granite
        // monoliths leaning into one another).
        let z_clamped = z.clamp(0, s.peak_z.max(1));
        let cx = s.center[0] + (s.tilt[0] * z_clamped) / s.peak_z.max(1);
        let cy = s.center[1] + (s.tilt[1] * z_clamped) / s.peak_z.max(1);
        let dx = p[0] - cx;
        let dy = p[1] - cy;
        let max_r = s.radius + 26;
        if dx.abs() > max_r || dy.abs() > max_r {
            return KarstVoxel::None;
        }

        // Project onto the boulder dome's oriented elliptical axes `[u, v]`.
        let u = ((i64::from(dx) * i64::from(s.axis_q12[0])
            + i64::from(dy) * i64::from(s.axis_q12[1]))
            >> 12) as i32;
        let v = ((i64::from(-dx) * i64::from(s.axis_q12[1])
            + i64::from(dy) * i64::from(s.axis_q12[0]))
            >> 12) as i32;

        // Vertical Seychelles rain-fluting (`karren` channels) + subtle broad boulder faceting.
        let rain_flute =
            ((ValueNoise::new(self.seed ^ FLUTE_SALT, 4).sample([p[0] * 3, p[1] * 3, z / 10]) * 16)
                >> 15) as i32;
        let broad_swell = ((ValueNoise::new(self.seed ^ KARST_SALT, 5).sample([p[0], p[1], z / 2])
            * 11)
            >> 15) as i32;

        // Wave-cut intertidal undercut notch on freestanding lagoon sea-stacks (`has_notch`),
        // while Seychelles beach boulders swell smoothly down into the sand (`ref-3.jpg`).
        let notch = if s.has_notch && (-10..=22).contains(&z) {
            let dz = (z - 4).abs();
            smooth_lerp(18, 0, i64::from(dz), 18)
        } else {
            0
        };

        // Normalized elliptical horizontal radius `r_norm_q12` (`4096` = nominal boulder perimeter).
        let rx_eff = (s.rx - notch + rain_flute + broad_swell).max(12);
        let ry_eff = (s.ry - notch + rain_flute + broad_swell).max(12);
        let u_q12 = (i64::from(u) * 4096) / i64::from(rx_eff);
        let v_q12 = (i64::from(v) * 4096) / i64::from(ry_eff);
        let r2_q24 = u_q12 * u_q12 + v_q12 * v_q12;
        if r2_q24 > 24_000_000 {
            return KarstVoxel::None;
        }

        // Smooth sculptural rounded Seychelles granite dome profile:
        // - Below `z = 0`: gently flares into seabed (`r_scale` up to `1.14x`).
        // - Lower/mid shoulder (`0..peak_z`): rounded superellipsoidal dome
        //   `(u/rx)^2 + (v/ry)^2 + (z/H)^2.5 <= 1` approximation in pure `i64`:
        //   we blend `(z/H)^2` and `(z/H)^3` (`(3*t2 + 5*t3) / 8`) so the sides stand bold and
        //   monumental before curving cleanly across the rounded summit crown (`ref-3.jpg`)!
        if z < 0 {
            let flare_q12 = 4096 + ((-z) * 14).min(580);
            let lim_q24 = i64::from(flare_q12) * i64::from(flare_q12);
            if r2_q24 <= lim_q24 {
                return KarstVoxel::Solid(rows.limestone);
            }
            return KarstVoxel::None;
        }

        let h_eff = (s.peak_z + (broad_swell / 2)).max(24);
        if z > h_eff {
            return KarstVoxel::None;
        }
        let z_q12 = (i64::from(z) * 4096) / i64::from(h_eff);
        let z2_q24 = z_q12 * z_q12;
        let z3_q24 = (z2_q24 * z_q12) >> 12;
        let z_term_q24 = (3 * z2_q24 + 5 * z3_q24) >> 3;
        // Slight mid-body swell on wave-undercut lagoon sea-stacks.
        let lim_q24 = if s.has_notch && (24..=120).contains(&z) {
            18_400_000
        } else {
            16_777_216 // 4096^2
        };

        if r2_q24 + z_term_q24 <= lim_q24 {
            KarstVoxel::Solid(rows.limestone)
        } else {
            KarstVoxel::None
        }
    }

    fn eval_peak(&self, pk: &OffshorePeak, p: [i32; 3], rows: &Rows) -> KarstVoxel {
        let z = p[2];
        if z > pk.peak_z + 16 {
            return KarstVoxel::None;
        }
        let h_surf = self.peak_surface_z(pk, p[0], p[1]);
        if h_surf <= SEA_LEVEL_Z - 6 && z > h_surf {
            return KarstVoxel::None;
        }
        if z <= h_surf {
            // Below sea level or near base shoreline rock apron: weathered `limestone`, with
            // a crisp narrow white `coral_sand` pocket right at the gentle waterline skirt
            // (`ref-2.jpg` thin sand crescent around the volcanic islet base).
            if z <= 0 {
                return KarstVoxel::Solid(rows.limestone);
            }
            if h_surf <= 9 && z <= 5 {
                return KarstVoxel::Solid(if z <= 2 {
                    rows.wet_sand
                } else {
                    rows.coral_sand
                });
            }
            // Exposed rocky volcanic/karst cliff ribs vs lush dark-green tropical hillside
            // canopy extending organically up to the ridge crest (no artificial pale cap!).
            let veg_n =
                ValueNoise::new(self.seed ^ PEAK_SALT, 5).sample([p[0] * 2, p[1] * 2, z * 2]);
            let ridge_crag = ValueNoise::new(self.seed ^ FLUTE_SALT, 5).sample([p[0], p[1], z / 4]);
            if z >= 18 && ridge_crag < 11_500 {
                let mat = if veg_n > 3_500 {
                    rows.scrub
                } else {
                    rows.frond_shade
                };
                return KarstVoxel::Solid(mat);
            }
            return KarstVoxel::Solid(rows.limestone);
        }
        KarstVoxel::None
    }

    /// Concave volcanic/karst ridge-fluted surface elevation `z` of `pk` at `(x, y)` in `O(1)`
    /// pure integer math.
    fn peak_surface_z(&self, pk: &OffshorePeak, x: i32, y: i32) -> i32 {
        let h_main = self.spire_height(
            x - pk.center[0],
            y - pk.center[1],
            pk.base_r,
            pk.peak_z,
            pk.ridge_q12,
        );
        let h_twin = self.spire_height(
            x - (pk.center[0] + pk.twin_offset[0]),
            y - (pk.center[1] + pk.twin_offset[1]),
            pk.twin_r,
            pk.twin_peak_z,
            pk.ridge_q12,
        );
        h_main.max(h_twin)
    }

    /// Evaluates one sharp concave fluted volcanic/karst spire centered at `(dx, dy)`.
    #[inline]
    fn spire_height(&self, dx: i32, dy: i32, base_r: i32, peak_z: i32, ridge_q12: [i32; 2]) -> i32 {
        let max_r = base_r + 120;
        if dx.abs() > max_r || dy.abs() > max_r {
            return MIN_PEAK_Z - 1;
        }
        // Elongate strongly along the volcanic ridge (`1.42x` along ridge, `0.94x` across) and
        // skew `across` asymmetrically so one cliff face drops steeper while the opposite flank
        // sweeps gracefully down to the sea (`ref-2.jpg` Mokulua Islands profile).
        let along = ((i64::from(dx) * i64::from(ridge_q12[0])
            + i64::from(dy) * i64::from(ridge_q12[1]))
            >> 12) as i32;
        let across = ((i64::from(-dx) * i64::from(ridge_q12[1])
            + i64::from(dy) * i64::from(ridge_q12[0]))
            >> 12) as i32;
        let sx = (i64::from(along) * 100) / 142;
        let sy = if across >= 0 {
            (i64::from(across) * 124) / 100
        } else {
            (i64::from(across) * 92) / 100
        };
        let d = isqrt_u128((sx * sx + sy * sy) as u128) as i32;

        // Broad sculpted volcanic buttresses + craggy ridge ribs.
        let n_broad = (ValueNoise::new(self.seed ^ PEAK_SALT, 6).sample([dx, dy, 0]) * 64) >> 15;
        let n_fine =
            (ValueNoise::new(self.seed ^ FLUTE_SALT, 4).sample([dx * 2, dy * 2, 17]) * 22) >> 15;
        let rib_q12 = if d > 8 {
            let c1 = (i64::from(across.abs()) * 4096) / i64::from(d);
            let c2 = (i64::from(along.abs()) * 4096) / i64::from(d);
            let sharp = 4096 - c1.min(c2).min(4096);
            ((sharp * sharp) >> 12) as i32
        } else {
            4096
        };
        let rib_boost = (rib_q12 * 48) >> 12;
        let eff_r = (base_r + n_broad as i32 + n_fine as i32 + rib_boost).max(32);

        if d >= eff_r {
            let skirt = d - eff_r;
            if skirt >= 130 {
                return MIN_PEAK_Z - 1;
            }
            return smooth_lerp(0, MIN_PEAK_Z, i64::from(skirt), 130);
        }

        // Broad natural volcanic massif slope (`t = 1 - d/R`, `(t^2 + 2*t) / 3` with soft ridge
        // shoulder) — sweeps boldly out of the turquoise water without looking like a thin cone.
        let t_q12 = ((i64::from(eff_r - d) * 4096) / i64::from(eff_r)).clamp(0, 4096);
        let t2_q12 = (t_q12 * t_q12) >> 12;
        let curve_q12 = (t2_q12 + 2 * t_q12) / 3;
        let h = ((i64::from(peak_z) * curve_q12) >> 12) as i32;
        h + ((n_fine as i32) / 2)
    }

    fn eval_arch(&self, p: [i32; 3], rows: &Rows) -> KarstVoxel {
        let a = &self.arch;
        let dx = p[0] - a.center[0];
        let dy = p[1] - a.center[1];
        let v_along = ((i64::from(dx) * i64::from(a.along_q12[0])
            + i64::from(dy) * i64::from(a.along_q12[1]))
            >> 12) as i32;
        let u_across = ((i64::from(-dx) * i64::from(a.along_q12[1])
            + i64::from(dy) * i64::from(a.along_q12[0]))
            >> 12) as i32;
        let z = p[2];

        let outer_u = a.half_span + 34;
        if u_across.abs() > outer_u || v_along.abs() > a.half_thick + 28 {
            return KarstVoxel::None;
        }

        let rough =
            ((ValueNoise::new(self.seed ^ FLUTE_SALT, 3).sample([p[0], p[1], z]) * 3) >> 15) as i32;

        // Parabolic arch soffit (`-11` at `u = 0`, curving down into the pillars at `|u| = 36`)
        // and submerged karst crown (`-5` at `u = 0`, strictly `<= -4` below `SEA_LEVEL_Z = 0`).
        let soffit = a.soffit_z - (u_across * u_across) / 54 + (rough / 2);
        let crown = (a.crown_z - (u_across * u_across) / 260 + rough).min(SEA_LEVEL_Z - 4);
        let half_w = a.half_thick + (u_across * u_across) / 96 + rough;

        if v_along.abs() <= half_w
            && z <= crown
            && z >= a.floor_z - 6
            && (u_across.abs() > a.half_span || z >= soffit)
        {
            return KarstVoxel::Solid(rows.limestone);
        }

        if (14..=a.half_span).contains(&u_across.abs()) && v_along.abs() <= 28 {
            let bench_z = -39 + (u_across.abs() - 14) / 2 + (rough / 2);
            if z >= a.floor_z - 6 && z <= bench_z.min(soffit - 8) {
                return KarstVoxel::Solid(rows.limestone);
            }
        }

        if u_across.abs() <= a.half_span - 2
            && v_along.abs() <= a.half_thick + 24
            && z > a.floor_z
            && z < soffit
        {
            return KarstVoxel::Hollow;
        }

        KarstVoxel::None
    }
}

#[inline]
fn polar_xy(ang: u8, rad: i32) -> [i32; 2] {
    let d = dir_q12(ang);
    [
        ((i64::from(d[0]) * i64::from(rad)) >> 12) as i32,
        ((i64::from(d[1]) * i64::from(rad)) >> 12) as i32,
    ]
}

#[inline]
fn step_xy(p: [i32; 2], ang: u8, dist: i32) -> [i32; 2] {
    let d = dir_q12(ang);
    [
        p[0] + (((i64::from(d[0]) * i64::from(dist)) >> 12) as i32),
        p[1] + (((i64::from(d[1]) * i64::from(dist)) >> 12) as i32),
    ]
}

fn build_stacks(atoll: &Atoll, h: u64) -> [SeaStack; 12] {
    let base = atoll.base_angle;

    // Cluster 0: Motu 0 `a`-end Grand Seychelles La Digue Headland (`overlook` anchor).
    let head_xy = atoll.unwarped_xy(atoll.motus[0].a);
    let cave_dir = dir_q12(base.wrapping_sub(16));
    let stack0 = make_stack(
        head_xy,
        [168, 134],
        dir_q12(base.wrapping_add(12)),
        [14, -10],
        308,
        false,
        true,
        cave_dir,
    );
    let stack1 = make_stack(
        step_xy(head_xy, base.wrapping_add(14), 148),
        [122, 96],
        dir_q12(base.wrapping_add(20)),
        [-12, 8],
        232,
        false,
        false,
        cave_dir,
    );
    let stack2 = make_stack(
        step_xy(head_xy, base.wrapping_add(22), 235),
        [92, 74],
        dir_q12(base.wrapping_sub(6)),
        [8, 10],
        158,
        false,
        false,
        cave_dir,
    );
    let stack3 = make_stack(
        step_xy(head_xy, base.wrapping_add(28), 305),
        [68, 56],
        dir_q12(base.wrapping_add(4)),
        [-6, 6],
        94,
        false,
        false,
        cave_dir,
    );

    // Cluster 1: Motu 0 `b`-flank coastal Seychelles boulder cluster.
    let m0_b = atoll.unwarped_xy(atoll.motus[0].b);
    let cove_main = step_xy(m0_b, base.wrapping_add(26), 135);
    let stack4 = make_stack(
        cove_main,
        [118, 92],
        dir_q12(base.wrapping_add(6)),
        [10, -8],
        218,
        false,
        false,
        cave_dir,
    );
    let stack5 = make_stack(
        step_xy(cove_main, base.wrapping_add(18), 115),
        [74, 60],
        dir_q12(base.wrapping_sub(10)),
        [-8, 6],
        124,
        false,
        false,
        cave_dir,
    );

    // Cluster 2: Freestanding lagoon hero sea-stack (`lagoon` shot focal) + companion boulder.
    let s1_ang = base.wrapping_add(23);
    let s1_d = dir_q12(s1_ang);
    let s1_xy = polar_xy(s1_ang, 940);
    let stack6 = make_stack(
        s1_xy,
        [104, 88],
        dir_q12(base.wrapping_add(30)),
        [12, 8],
        275,
        true,
        false,
        s1_d,
    );
    let stack7 = make_stack(
        step_xy(s1_xy, base.wrapping_add(36), 124),
        [70, 58],
        dir_q12(base.wrapping_add(14)),
        [-8, 6],
        156,
        true,
        false,
        s1_d,
    );

    // Cluster 3: Motu 1 & Motu 2 coastal Seychelles headlands.
    let s8_xy = step_xy(
        atoll.unwarped_xy(atoll.motus[1].a),
        base.wrapping_add(17),
        110,
    );
    let stack8 = make_stack(
        s8_xy,
        [132, 106],
        dir_q12(base.wrapping_add(24)),
        [10, 12],
        256 + ((h & 15) as i32),
        false,
        false,
        s1_d,
    );
    let stack9 = make_stack(
        step_xy(s8_xy, base.wrapping_add(4), 125),
        [82, 68],
        dir_q12(base.wrapping_add(8)),
        [-8, 6],
        146,
        false,
        false,
        s1_d,
    );

    let m2_xy = atoll.unwarped_xy(atoll.motus[2].b);
    let stack10 = make_stack(
        m2_xy,
        [140, 112],
        dir_q12(base.wrapping_add(40)),
        [-12, 10],
        278 + (((h >> 4) & 15) as i32),
        false,
        false,
        cave_dir,
    );
    let stack11 = make_stack(
        step_xy(m2_xy, base.wrapping_add(50), 132),
        [86, 70],
        dir_q12(base.wrapping_add(28)),
        [8, -8],
        158,
        false,
        false,
        cave_dir,
    );

    [
        stack0, stack1, stack2, stack3, stack4, stack5, stack6, stack7, stack8, stack9, stack10,
        stack11,
    ]
}

fn build_peaks(atoll: &Atoll, h: u64) -> [OffshorePeak; 4] {
    let base = atoll.base_angle;

    // Twin Pair A: Mokulua-style broad asymmetric twin volcanic ridges rising across the
    // turquoise reef shelf right-of-center from `shore` (`+16 deg` & `+39 deg`), keeping the
    // central `0 deg` sightline and sunset reflection path wide-open to the `1 km` horizon.
    let peak0 = make_peak(
        polar_xy(base.wrapping_add(5), 4_350),
        440,
        545 + (((h >> 8) & 31) as i32),
        dir_q12(base.wrapping_add(20)),
        235,
        310,
        415,
    );
    let p1_a = polar_xy(base.wrapping_add(2), 4_480);
    let p1_b = polar_xy(base.wrapping_add(3), 4_480);
    let peak1 = make_peak(
        [(p1_a[0] + p1_b[0]) / 2, (p1_a[1] + p1_b[1]) / 2],
        375,
        465 + (((h >> 14) & 31) as i32),
        dir_q12(base.wrapping_add(14)),
        195,
        265,
        355,
    );

    // Twin Pair B: Monumental wide-shouldered `74 m` & `58 m` volcanic ridges rising across
    // the far lagoon horizon in `overlook` and behind `Stack 6` in `lagoon`.
    let peak2 = make_peak(
        polar_xy(base.wrapping_add(26), 4_120),
        560,
        745 + (((h >> 20) & 31) as i32),
        dir_q12(base.wrapping_add(39)),
        310,
        395,
        565,
    );
    let peak3 = make_peak(
        polar_xy(base.wrapping_add(31), 4_280),
        475,
        575 + (((h >> 26) & 31) as i32),
        dir_q12(base.wrapping_add(46)),
        255,
        335,
        435,
    );

    [peak0, peak1, peak2, peak3]
}

fn build_arch(atoll: &Atoll) -> ReefArch {
    let pass_mid_q = [
        (atoll.reef_pass.a[0] * 5 + atoll.reef_pass.b[0] * 3) / 8,
        (atoll.reef_pass.a[1] * 5 + atoll.reef_pass.b[1] * 3) / 8,
    ];
    let arch_xy = atoll.unwarped_xy(pass_mid_q);
    let along_q12 = dir_q12(atoll.base_angle.wrapping_add(10));
    let half_span = 36;
    let half_thick = 7;
    let pad = half_span + 44;
    ReefArch {
        center: arch_xy,
        along_q12,
        half_span,
        half_thick,
        soffit_z: -11,
        crown_z: -5,
        floor_z: -48,
        lo: [arch_xy[0] - pad, arch_xy[1] - pad, -58],
        hi: [arch_xy[0] + pad, arch_xy[1] + pad, -3],
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "internal constructor for deterministic SeaStack geometry"
)]
fn make_stack(
    center: [i32; 2],
    axes: [i32; 2],
    axis_q12: [i32; 2],
    tilt: [i32; 2],
    peak_z: i32,
    has_notch: bool,
    has_cave: bool,
    cave_dir: [i32; 2],
) -> SeaStack {
    let radius = axes[0].max(axes[1]);
    let pad = radius + tilt[0].abs().max(tilt[1].abs()) + 34;
    SeaStack {
        center,
        rx: axes[0],
        ry: axes[1],
        axis_q12,
        tilt,
        radius,
        peak_z,
        has_notch,
        has_cave,
        cave_dir,
        lo: [center[0] - pad, center[1] - pad, MIN_KARST_Z],
        hi: [center[0] + pad, center[1] + pad, peak_z + 10],
    }
}

fn make_peak(
    center: [i32; 2],
    base_r: i32,
    peak_z: i32,
    ridge_q12: [i32; 2],
    twin_dist: i32,
    twin_r: i32,
    twin_peak_z: i32,
) -> OffshorePeak {
    let twin_offset = [
        ((i64::from(ridge_q12[0]) * i64::from(twin_dist)) >> 12) as i32,
        ((i64::from(ridge_q12[1]) * i64::from(twin_dist)) >> 12) as i32,
    ];
    let main_pad = ((base_r * 145) / 100) + 210;
    let twin_pad = ((twin_r * 145) / 100) + 210;
    let tx = center[0] + twin_offset[0];
    let ty = center[1] + twin_offset[1];
    let lo_x = (center[0] - main_pad).min(tx - twin_pad);
    let hi_x = (center[0] + main_pad).max(tx + twin_pad);
    let lo_y = (center[1] - main_pad).min(ty - twin_pad);
    let hi_y = (center[1] + main_pad).max(ty + twin_pad);
    OffshorePeak {
        center,
        base_r,
        peak_z,
        ridge_q12,
        twin_offset,
        twin_r,
        twin_peak_z,
        lo: [lo_x, lo_y, MIN_PEAK_Z],
        hi: [hi_x, hi_y, peak_z.max(twin_peak_z) + 16],
    }
}

#[inline]
const fn boxes_meet(a_lo: [i32; 3], a_hi: [i32; 3], b_lo: [i32; 3], b_hi: [i32; 3]) -> bool {
    a_lo[0] <= b_hi[0]
        && a_hi[0] >= b_lo[0]
        && a_lo[1] <= b_hi[1]
        && a_hi[1] >= b_lo[1]
        && a_lo[2] <= b_hi[2]
        && a_hi[2] >= b_lo[2]
}

#[inline]
const fn xy_meet(a_lo: [i32; 2], a_hi: [i32; 2], b_lo: [i32; 3], b_hi: [i32; 3]) -> bool {
    a_lo[0] <= b_hi[0] && a_hi[0] >= b_lo[0] && a_lo[1] <= b_hi[1] && a_hi[1] >= b_lo[1]
}

#[inline]
const fn point_in_box(p: [i32; 3], lo: [i32; 3], hi: [i32; 3]) -> bool {
    p[0] >= lo[0]
        && p[0] <= hi[0]
        && p[1] >= lo[1]
        && p[1] <= hi[1]
        && p[2] >= lo[2]
        && p[2] <= hi[2]
}
