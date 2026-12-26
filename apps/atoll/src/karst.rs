//! Bounded 3D karst limestone sea-stacks, coastal headlands, wave-undercut intertidal notches,
//! submerged reef arches and sea-caves near [`SEA_LEVEL_Z`] (`Plan 0183 Phase 2`).
//!
//! Every formation carries a tight 3D voxel AABB (`lo..=hi`) precomputed in `O(1)` from `seed`
//! so pelagic ocean chunks, sky chunks and deep bedrock chunks cull all karst features in a few
//! integer comparisons without touching noise.

use svet_world::hash::{ValueNoise, mix64};
use svet_world::{AIR, MaterialId};

use crate::bathymetry::{Atoll, Rows, SEA_LEVEL_Z, dir_q12, isqrt_u128, smooth_lerp};

/// Maximum voxel `z` any 3D karst sea-stack can reach (`21.0 m` above sea level).
pub const MAX_KARST_Z: i32 = 210;
/// Lowest voxel `z` any karst arch or sea-cave modifies (`-6.4 m`).
pub const MIN_KARST_Z: i32 = -64;

const KARST_SALT: u64 = 0x4B41_5253_5400_0001;
const FLUTE_SALT: u64 = 0x4B41_5253_5400_0002;

/// Result of evaluating 3D karst formations at a single world voxel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KarstVoxel {
    /// Leave the base bathymetry column untouched.
    None,
    /// Write a solid karst material (`limestone` or weathered summit `coral_sand` pocket).
    Solid(MaterialId),
    /// Carve a submerged sea-cave or coral-arch portal to hydrostatic `water` (or `AIR` above
    /// `SEA_LEVEL_Z`).
    Hollow,
}

/// One towering wave-undercut 3D karst limestone sea-stack or coastal headland.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeaStack {
    pub center: [i32; 2],
    pub radius: i32,
    pub peak_z: i32,
    /// Whether a submerged coastal sea-cave pierces the base below `SEA_LEVEL_Z`.
    pub has_cave: bool,
    pub cave_dir: [i32; 2],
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

/// Precomputed bounded 3D karst formations for one seeded [`Atoll`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Karst {
    pub seed: u64,
    pub stacks: [SeaStack; 4],
    pub arch: ReefArch,
    /// Union AABB covering every stack and the submerged reef arch.
    pub bounds_lo: [i32; 3],
    pub bounds_hi: [i32; 3],
}

impl Karst {
    /// Builds deterministic 3D karst formations anchored to `atoll`'s motus, lagoon and reef pass.
    pub fn new(atoll: &Atoll) -> Self {
        let h = mix64(atoll.seed ^ KARST_SALT);
        let base = atoll.base_angle;

        // Stack 0: towering coastal karst headland on Motu 0's `a` end (`>= 172` voxels = 17.2 m
        // tall, hosting the `overlook` brink and a submerged sea-cave at its waterline base).
        let head_xy = atoll.unwarped_xy(atoll.motus[0].a);
        let cave_dir = dir_q12(base.wrapping_sub(16));
        let stack0 = make_stack(head_xy, 96, 178, true, cave_dir);

        // Stack 1: freestanding mushroom karst sea-stack rising `>= 142` voxels (`14.2 m`) out
        // of the shallow turquoise lagoon across from the central sandbar (`lagoon` shot focal).
        let s1_ang = base.wrapping_add(23);
        let s1_d = dir_q12(s1_ang);
        let s1_xy = [
            ((i64::from(s1_d[0]) * 940) >> 12) as i32,
            ((i64::from(s1_d[1]) * 940) >> 12) as i32,
        ];
        let stack1 = make_stack(s1_xy, 66, 146, false, s1_d);

        // Stack 2: weathered sea-stack off Motu 1 (`128` voxels = `12.8 m` tall).
        let m1_xy = atoll.unwarped_xy(atoll.motus[1].a);
        let s2_d = dir_q12(base.wrapping_add(17));
        let s2_xy = [
            m1_xy[0] + (((i64::from(s2_d[0]) * 95) >> 12) as i32),
            m1_xy[1] + (((i64::from(s2_d[1]) * 95) >> 12) as i32),
        ];
        let stack2 = make_stack(s2_xy, 58, 128 + ((h & 7) as i32), false, s2_d);

        // Stack 3: outer rim karst pinnacle off Motu 2 (`122` voxels = `12.2 m` tall).
        let m2_xy = atoll.unwarped_xy(atoll.motus[2].b);
        let stack3 = make_stack(m2_xy, 54, 122 + (((h >> 4) & 7) as i32), false, cave_dir);

        // Submerged Reef Arch bridging the middle of `atoll.reef_pass`:
        // canyon floor at `-48`, clear `36`-voxel water opening `-47..=-12`, solid `limestone`
        // arch bridge `-11..=-5` submerged 5 voxels below `SEA_LEVEL_Z = 0`.
        let pass_mid_q = [
            (atoll.reef_pass.a[0] * 5 + atoll.reef_pass.b[0] * 3) / 8,
            (atoll.reef_pass.a[1] * 5 + atoll.reef_pass.b[1] * 3) / 8,
        ];
        let arch_xy = atoll.unwarped_xy(pass_mid_q);
        let along_q12 = dir_q12(base.wrapping_add(10));
        let half_span = 36;
        let half_thick = 7;
        let pad = half_span + 44;
        let arch = ReefArch {
            center: arch_xy,
            along_q12,
            half_span,
            half_thick,
            soffit_z: -11,
            crown_z: -5,
            floor_z: -48,
            lo: [arch_xy[0] - pad, arch_xy[1] - pad, -58],
            hi: [arch_xy[0] + pad, arch_xy[1] + pad, -3],
        };

        let stacks = [stack0, stack1, stack2, stack3];
        let mut bounds_lo = arch.lo;
        let mut bounds_hi = arch.hi;
        for s in &stacks {
            for k in 0..3 {
                bounds_lo[k] = bounds_lo[k].min(s.lo[k]);
                bounds_hi[k] = bounds_hi[k].max(s.hi[k]);
            }
        }

        Self {
            seed: atoll.seed,
            stacks,
            arch,
            bounds_lo,
            bounds_hi,
        }
    }

    /// Whether the inclusive 3D voxel box `lo..=hi` meets any karst formation.
    #[inline]
    pub fn meets_box(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        if !boxes_meet(lo, hi, self.bounds_lo, self.bounds_hi) {
            return false;
        }
        boxes_meet(lo, hi, self.arch.lo, self.arch.hi)
            || self.stacks.iter().any(|s| boxes_meet(lo, hi, s.lo, s.hi))
    }

    /// Whether the inclusive 2D XY rectangle `lo..=hi` meets any karst formation's XY box.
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
    }

    /// Evaluates 3D karst modifications at world voxel `p = [x, y, z]`.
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

    /// Highest solid voxel `z` at column `(x, y)` including 3D karst stacks (`bed_z` when no
    /// stack covers `(x, y)`).
    pub fn solid_top(&self, x: i32, y: i32, bed_z: i32, rows: &Rows) -> i32 {
        if !self.meets_xy([x, y], [x, y]) {
            return bed_z;
        }
        let mut top = bed_z;
        for z in (bed_z + 1..=self.bounds_hi[2]).rev() {
            if matches!(self.voxel([x, y, z], rows), KarstVoxel::Solid(_)) {
                top = z;
                break;
            }
        }
        top
    }

    fn eval_stack(&self, s: &SeaStack, p: [i32; 3], rows: &Rows) -> KarstVoxel {
        let dx = p[0] - s.center[0];
        let dy = p[1] - s.center[1];
        let d2 = dx * dx + dy * dy;
        let max_r = s.radius + 18;
        if d2 > max_r * max_r {
            return KarstVoxel::None;
        }
        let r = isqrt_u128(d2 as u128) as i32;
        let z = p[2];

        // Submerged sea-cave tunnel piercing the base of Stack 0 (`z in -36..=-5`, >= 24 voxels
        // of unbroken water under the solid limestone headland roof!).
        if s.has_cave && (-36..=-5).contains(&z) {
            let along = ((i64::from(dx) * i64::from(s.cave_dir[0])
                + i64::from(dy) * i64::from(s.cave_dir[1]))
                >> 12) as i32;
            let across = ((i64::from(-dx) * i64::from(s.cave_dir[1])
                + i64::from(dy) * i64::from(s.cave_dir[0]))
                >> 12) as i32;
            if along >= -24 && along <= s.radius + 16 {
                let arch_ceiling = -6 - (across * across) / 26;
                if z <= arch_ceiling && z >= -34 && across.abs() <= 22 {
                    return KarstVoxel::Hollow;
                }
            }
        }

        // 3D karst fluting + bedding ledges + wave-cut intertidal bioerosion notch near z = 0.
        let flute =
            ((ValueNoise::new(self.seed ^ FLUTE_SALT, 4).sample([p[0] * 2, p[1] * 2, z / 3]) * 13)
                >> 15) as i32;
        let bed_ledge = ((ValueNoise::new(self.seed ^ KARST_SALT, 3).sample([p[0], p[1], z * 2])
            * 5)
            >> 15) as i32;

        // Mushroom intertidal undercut notch (`z in -8..=16`, deepest at `z = +3`: 14 voxels in).
        let notch = if (-8..=16).contains(&z) {
            let dz = (z - 3).abs();
            smooth_lerp(14, 0, i64::from(dz), 13)
        } else {
            0
        };

        // Envelope tapers slightly toward the summit terrace while swelling out above the notch
        // (`z in 22..85`) to form overhanging tropical Rock-Island cliffs.
        let profile_r = if z < 0 {
            s.radius + ((-z) / 3).min(16)
        } else if z <= 48 {
            s.radius + smooth_lerp(0, 8, i64::from(z), 48)
        } else if z <= s.peak_z {
            smooth_lerp(
                s.radius + 8,
                (s.radius * 38) / 100,
                i64::from(z - 48),
                i64::from((s.peak_z - 48).max(1)),
            )
        } else {
            return KarstVoxel::None;
        };

        let eff_r = profile_r - notch + flute + bed_ledge;
        // Summit dome variation so the crown reads weathered rather than sliced flat.
        let crown_drop = if r > (s.radius * 22) / 100 {
            ((r - (s.radius * 22) / 100) * 9) / 16
        } else {
            0
        };
        if r <= eff_r && z <= s.peak_z - crown_drop + (bed_ledge / 2) {
            KarstVoxel::Solid(rows.limestone)
        } else {
            KarstVoxel::None
        }
    }

    fn eval_arch(&self, p: [i32; 3], rows: &Rows) -> KarstVoxel {
        let a = &self.arch;
        let dx = p[0] - a.center[0];
        let dy = p[1] - a.center[1];
        // Local arch coordinates: `v_along` parallel to the reef pass sightline, `u_across`
        // spanning from wall to wall across the canyon.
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

        // Solid limestone arch bridge and canyon-wall abutments.
        if v_along.abs() <= half_w
            && z <= crown
            && z >= a.floor_z - 6
            && (u_across.abs() > a.half_span || z >= soffit)
        {
            return KarstVoxel::Solid(rows.limestone);
        }

        // Flanking submerged coral-ledge benches along the canyon floor (`|u| in 14..34`).
        if (14..=a.half_span).contains(&u_across.abs()) && v_along.abs() <= 28 {
            let bench_z = -39 + (u_across.abs() - 14) / 2 + (rough / 2);
            if z >= a.floor_z - 6 && z <= bench_z.min(soffit - 8) {
                return KarstVoxel::Solid(rows.limestone);
            }
        }

        // Keep the sunlit canyon portal under the arch clear water down to `floor_z = -48`
        // (`36` unbroken vertical water voxels `-47..=-12` under the `-11..=-5` keystone!).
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

fn make_stack(
    center: [i32; 2],
    radius: i32,
    peak_z: i32,
    has_cave: bool,
    cave_dir: [i32; 2],
) -> SeaStack {
    let pad = radius + 24;
    SeaStack {
        center,
        radius,
        peak_z,
        has_cave,
        cave_dir,
        lo: [center[0] - pad, center[1] - pad, MIN_KARST_Z],
        hi: [center[0] + pad, center[1] + pad, peak_z + 6],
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
