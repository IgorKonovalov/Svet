//! Endless streamed seven-hue crystal cavern (`--source crystals`, Plan 0167).
//!
//! Pure integer math (`i64`/`u128` only, zero floats), so every chunk generates identically on
//! any thread, in any order, and on any platform. Uses the showcase material rows (`showcase
//! rock` at [`ROCK`] and all seven glowing crystal hues: [`CRYSTAL`], [`AMETHYST`], [`EMBER`],
//! [`JADE`], [`CITRINE`], [`ROSE`], [`SAPPHIRE`]).
//!
//! Cavern volume combines three brick-aligned integer `ValueNoise` octaves (cell sizes 128, 64
//! and 16 voxels) into wide interconnected subterranean chambers, joined with an open spawn
//! atrium around [`SPAWN`]. Crystal growth follows non-uniform Naica *Cueva de los Cristales*
//! hydrothermal mineralization: a low-frequency 3D mineralization vein field separates dark
//! bare fractured host-rock stretches (`0` crystals) from sparse boundary pockets and choked
//! cathedral chambers holding three faceted habits:
//! - Colossal crisscrossing tabular **mega-beams** (`6–13 m` long, `0.8–1.6 m` wide, monoclinic
//!   chisel terminations) anchored on a `128`-voxel macro grid.
//! - Dense radiating cauliflower/sea-urchin **rosettes** (`10–20` multi-length hexagonal and
//!   tabular blades erupting from shared rocky nucleation mounds).
//! - Chunky tabular **crust shelves** (`0.8–2.0 m`) encrusting mega-beam roots and overhangs.

use svet_world::hash::{ValueNoise, hash3};
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, VoxelCoord, WorldSource,
    layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot},
};

use crate::cave::ROCK;
use crate::showcase::{AMETHYST, CITRINE, CRYSTAL, EMBER, JADE, ROSE, SAPPHIRE};

/// All seven glowing crystal cluster material rows, in table order.
pub const CRYSTAL_HUES: [MaterialId; 7] = [CRYSTAL, AMETHYST, EMBER, JADE, CITRINE, ROSE, SAPPHIRE];

/// Spawn voxel in the crystal cavern atrium (matches `cave::UNBOUNDED_SPAWN`).
pub const SPAWN: VoxelCoord = VoxelCoord([32, 32, 32]);

/// Fixed-point basis unit (`1.0 == 1024`).
const K: i64 = 1024;
/// `sin(60 deg) * 1024` for 6-sided hexagonal and beveled tabular cross-sections.
const HEX_S: i64 = 887;
/// `cos(60 deg) * 1024`.
const HEX_C: i64 = 512;

/// 16-angle cosine table scaled by [`K`] (`sin(i) == cos((i + 12) & 15)`).
const ROLL_COS: [i64; 16] = [
    1024, 946, 724, 392, 0, -392, -724, -946, -1024, -946, -724, -392, 0, 392, 724, 946,
];

fn roll_cs(idx: usize) -> (i64, i64) {
    (ROLL_COS[idx & 15], ROLL_COS[(idx + 12) & 15])
}

/// Macro cell edge for colossal crisscrossing mega-beams (2 chunks = 12.8 m).
const MEGA_CELL: i32 = CHUNK_EDGE * 2;
/// Maximum axis-aligned reach (voxels) of any mega-beam or root crust from its anchor.
const MAX_MEGA_REACH: i32 = 152;

/// Coarse cell edge for dense radiating rosettes and wall crusts (1 chunk = 6.4 m).
const ROSETTE_CELL: i32 = CHUNK_EDGE;
/// Maximum axis-aligned reach (voxels) of any rosette blade from its anchor.
const MAX_ROSETTE_REACH: i32 = 64;

/// Density threshold above which a voxel is cavern air (~38-45% air: wide interconnected
/// subterranean chambers with solid rock floors, walls, arches and ceilings).
const AIR_ABOVE: i64 = 3600;
/// Medium octave shift (1/4 weight).
const MID_SHIFT: u32 = 2;
/// Fine octave shift (1/8 weight).
const FINE_SHIFT: u32 = 3;
/// Corner-bound rounding slack across the three brick-aligned octaves.
const MARGIN: i64 = 12;

/// Hydrothermal mineralization thresholds (`vein_n + vein_mid_n / 2`):
/// below [`MINERAL_BARE`] (~52% of space) chambers stay completely bare dark host rock;
/// above [`MINERAL_RICH`] (~26% of space) chambers hold crisscrossing mega-beams, dense
/// rosettes and basal crusts, separated by sparse transition pockets.
const MINERAL_BARE: i64 = -400;
const MINERAL_RICH: i64 = 2400;

/// Spawn atrium ellipsoid centre, semi-axes and undulating floor height (voxels).
const ATRIUM_CENTER: [i64; 3] = [56, 32, 28];
const ATRIUM_AXES: [i64; 3] = [84, 72, 48];
const ATRIUM_FLOOR_Z: i64 = 2;
const ATRIUM_FLOOR_THICK: i64 = 12;
const ATRIUM_K: i64 = 1 << 16;

/// Minimum clearance (voxels) between any crystal prism and [`SPAWN`].
const SPAWN_EYE_CLEAR: i64 = 22;

const MACRO_SALT: u64 = 0xC275_7A10_0000_0001;
const MID_SALT: u64 = 0xC275_7A10_0000_0002;
const FINE_SALT: u64 = 0xC275_7A10_0000_0003;
const VEIN_SALT: u64 = 0xC275_7A10_0000_0007;
const VEIN_MID_SALT: u64 = 0xC275_7A10_0000_0008;
const HUE_SALT: u64 = 0xC275_7A10_0000_0009;
const MEGA_SALT: u64 = 0xC275_7A10_0000_000A;
const ROSETTE_SALT: u64 = 0xC275_7A10_0000_000B;
const PRISM_SALT: u64 = 0xC275_7A10_0000_0005;
const HERO_SALT: u64 = 0xC275_7A10_0000_0006;

/// Regional `(primary, secondary)` hue pairs so chambers read as coherent hydrothermal veins
/// while every one of the 7 crystal hues appears equally across the cavern.
const VEIN_PALETTES: [(MaterialId, MaterialId); 7] = [
    (CRYSTAL, SAPPHIRE),
    (AMETHYST, ROSE),
    (CITRINE, EMBER),
    (JADE, CRYSTAL),
    (SAPPHIRE, AMETHYST),
    (ROSE, CITRINE),
    (EMBER, JADE),
];

/// Exact integer square root of `n`.
fn isqrt_u128(n: u128) -> i64 {
    if n == 0 {
        return 0;
    }
    let shift = (128 - n.leading_zeros()).div_ceil(2);
    let mut x = 1u128 << shift;
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x as i64;
        }
        x = next;
    }
}

fn dot3(a: [i64; 3], b: [i64; 3]) -> i64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [i64; 3], b: [i64; 3]) -> [i64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Normalises integer vector `v` to approximate length [`K`].
fn norm_k(v: [i64; 3]) -> [i64; 3] {
    let n2 = u128::try_from(dot3(v, v)).unwrap_or(0);
    let len = isqrt_u128(n2).max(1);
    [v[0] * K / len, v[1] * K / len, v[2] * K / len]
}

/// Faceted shape parameters for a crystal prism (pure integer fixed-point [`K`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FacetSpec {
    r_wide: i64,
    aspect: i64,
    taper_pct: i64,
    chisel_u: i64,
    chisel_v: i64,
    roll_idx: usize,
}

impl FacetSpec {
    const fn new(
        r_wide: i64,
        aspect: i64,
        taper_pct: i64,
        chisel_u: i64,
        chisel_v: i64,
        roll_idx: usize,
    ) -> Self {
        Self {
            r_wide,
            aspect,
            taper_pct,
            chisel_u,
            chisel_v,
            roll_idx,
        }
    }
}

/// One faceted hexagonal or tabular crystal prism (or rocky nucleation boss) with its inclusive
/// voxel AABB and precomputed orthonormal integer frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Prism {
    a: [i64; 3],
    d_hat: [i64; 3],
    u_hat: [i64; 3],
    v_hat: [i64; 3],
    len_vox: i64,
    len_k: i64,
    r_k: i64,
    aspect: i64,
    taper_k: i64,
    chisel_u: i64,
    chisel_v: i64,
    mat: MaterialId,
    lo: [i32; 3],
    hi: [i32; 3],
}

impl Prism {
    fn new(a: [i64; 3], b: [i64; 3], spec: FacetSpec, mat: MaterialId) -> Self {
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        let len_vox = isqrt_u128(u128::try_from(dot3(d, d)).unwrap_or(0)).max(1);
        let d_hat = [d[0] * K / len_vox, d[1] * K / len_vox, d[2] * K / len_vox];
        // Pick the cardinal axis least aligned with `d_hat` for a stable tangent basis.
        let ax = d_hat[0].abs();
        let ay = d_hat[1].abs();
        let az = d_hat[2].abs();
        let ref_axis = if ax <= ay && ax <= az {
            [1, 0, 0]
        } else if ay <= az {
            [0, 1, 0]
        } else {
            [0, 0, 1]
        };
        let u0 = norm_k(cross3(d_hat, ref_axis));
        let v0 = norm_k(cross3(d_hat, u0));
        let (cs, sn) = roll_cs(spec.roll_idx);
        let u_hat = [0, 1, 2].map(|k| (u0[k] * cs + v0[k] * sn) / K);
        let v_hat = [0, 1, 2].map(|k| (-u0[k] * sn + v0[k] * cs) / K);

        let r_wide = spec.r_wide.max(1);
        let len_k = len_vox * K;
        let r_k = r_wide * K;
        let aspect = spec.aspect.max(K);
        let taper_k = len_k * spec.taper_pct.clamp(45, 95) / 100;
        let pad = r_wide * 2 + 3;
        let lo = [0, 1, 2].map(|k| (a[k].min(b[k]) - pad) as i32);
        let hi = [0, 1, 2].map(|k| (a[k].max(b[k]) + pad) as i32);

        Self {
            a,
            d_hat,
            u_hat,
            v_hat,
            len_vox,
            len_k,
            r_k,
            aspect,
            taper_k,
            chisel_u: spec.chisel_u.clamp(0, 680),
            chisel_v: spec.chisel_v.clamp(-280, 280),
            mat,
            lo,
            hi,
        }
    }

    fn overlaps(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        (0..3).all(|k| self.lo[k] <= hi[k] && self.hi[k] >= lo[k])
    }

    /// Returns whether voxel `p` lies inside this faceted prism (flat planar side faces,
    /// monoclinic chisel/pyramidal termination, >= 1-voxel tip thickness for connectivity).
    fn contains(&self, p: [i32; 3]) -> bool {
        if (0..3).any(|k| p[k] < self.lo[k] || p[k] > self.hi[k]) {
            return false;
        }
        let w = [0, 1, 2].map(|k| i64::from(p[k]) - self.a[k]);
        let t = dot3(w, self.d_hat);
        if t < 0 || t > self.len_k + (self.r_k >> 1) {
            return false;
        }
        let pu = dot3(w, self.u_hat);
        let pv = dot3(w, self.v_hat);
        let t_chisel = t + ((pu.abs() * self.chisel_u + pv * self.chisel_v) >> 10);
        if t_chisel > self.len_k {
            return false;
        }
        let r_eff = if t > self.taper_k && self.r_k > K {
            let span = (self.len_k - self.taper_k).max(1);
            let rem = (self.len_k - t).max(0);
            K + (self.r_k - K) * rem / span
        } else {
            self.r_k
        };
        let pv_s = (pv * self.aspect) >> 10;
        let s0 = pv_s.abs();
        let s1 = (pu * HEX_S + pv_s * HEX_C).abs() >> 10;
        let s2 = (pu * HEX_S - pv_s * HEX_C).abs() >> 10;
        s0.max(s1).max(s2) <= r_eff
    }

    /// True if every point of this prism's AABB stays at least `clear` voxels from `eye`.
    fn clears_point(&self, eye: [i64; 3], clear: i64) -> bool {
        let mut d2 = 0i64;
        for (k, &e) in eye.iter().enumerate() {
            let c = e.clamp(i64::from(self.lo[k]), i64::from(self.hi[k]));
            let d = e - c;
            d2 += d * d;
        }
        d2 >= clear * clear
    }

    /// True if the prism AABB stays strictly inside `[foot - reach, foot + reach]` on all axes.
    fn within_reach(&self, foot: [i64; 3], reach: i32) -> bool {
        (0..3).all(|k| {
            i64::from(self.lo[k]) >= foot[k] - i64::from(reach)
                && i64::from(self.hi[k]) <= foot[k] + i64::from(reach)
        })
    }
}

/// Endless streamed seven-hue crystal cave world source.
#[derive(Clone, Debug)]
pub struct CrystalCaveSource {
    pub seed: u64,
    macro_n: ValueNoise,
    mid_n: ValueNoise,
    fine_n: ValueNoise,
    vein_n: ValueNoise,
    vein_mid_n: ValueNoise,
    hue_n: ValueNoise,
    hero_prisms: Vec<Prism>,
    hero_lo: [i32; 3],
    hero_hi: [i32; 3],
}

impl CrystalCaveSource {
    /// Constructs a seeded endless crystal cave source.
    pub fn new(seed: u64) -> Self {
        let mut s = Self {
            seed,
            macro_n: ValueNoise::new(seed ^ MACRO_SALT, 7),
            mid_n: ValueNoise::new(seed ^ MID_SALT, 6),
            fine_n: ValueNoise::new(seed ^ FINE_SALT, 4),
            vein_n: ValueNoise::new(seed ^ VEIN_SALT, 7),
            vein_mid_n: ValueNoise::new(seed ^ VEIN_MID_SALT, 6),
            hue_n: ValueNoise::new(seed ^ HUE_SALT, 7),
            hero_prisms: Vec::new(),
            hero_lo: [i32::MAX; 3],
            hero_hi: [i32::MIN; 3],
        };
        s.build_hero_atrium();
        s
    }

    /// The spawn voxel in the open crystal atrium.
    pub fn spawn(&self) -> VoxelCoord {
        SPAWN
    }

    /// Raw three-octave cavern density at `p`.
    fn density(&self, p: [i32; 3]) -> i64 {
        self.macro_n.sample(p)
            + (self.mid_n.sample(p) >> MID_SHIFT)
            + (self.fine_n.sample(p) >> FINE_SHIFT)
    }

    /// Low-frequency 3D hydrothermal mineralization field gating bare rock vs crystal pockets.
    fn mineral_at(&self, p: [i32; 3]) -> i64 {
        self.vein_n.sample(p) + (self.vein_mid_n.sample(p) >> 1)
    }

    /// Regional hydrothermal `(primary, secondary)` hue pair at `p`.
    fn vein_palette_at(&self, p: [i32; 3]) -> (MaterialId, MaterialId) {
        let n = self.hue_n.sample(p);
        let idx = ((n + 32768) / 3100
            + i64::from(p[0].div_euclid(192))
            + i64::from(p[1].div_euclid(192)) * 3
            + i64::from(p[2].div_euclid(192)) * 5)
            .rem_euclid(VEIN_PALETTES.len() as i64) as usize;
        VEIN_PALETTES[idx]
    }

    /// Picks a crystal hue from the local vein palette with occasional contrasting accents.
    fn pick_hue(&self, p: [i32; 3], h: u64) -> MaterialId {
        let (primary, secondary) = self.vein_palette_at(p);
        match h % 10 {
            0..=5 => primary,
            6..=8 => secondary,
            _ => CRYSTAL_HUES[((h >> 8) as usize) % CRYSTAL_HUES.len()],
        }
    }

    /// Horizontal ellipsoid footprint term `q_xy` of the spawn atrium, fixed-point `ATRIUM_K`.
    fn atrium_q_xy(x: i64, y: i64) -> i64 {
        let dx = x - ATRIUM_CENTER[0];
        let dy = y - ATRIUM_CENTER[1];
        dx * dx * ATRIUM_K / (ATRIUM_AXES[0] * ATRIUM_AXES[0])
            + dy * dy * ATRIUM_K / (ATRIUM_AXES[1] * ATRIUM_AXES[1])
    }

    /// Full 3D ellipsoid term `q` of the spawn atrium, fixed-point `ATRIUM_K`.
    fn atrium_q(p: [i32; 3]) -> i64 {
        let dz = i64::from(p[2]) - ATRIUM_CENTER[2];
        Self::atrium_q_xy(i64::from(p[0]), i64::from(p[1]))
            + dz * dz * ATRIUM_K / (ATRIUM_AXES[2] * ATRIUM_AXES[2])
    }

    /// Gently undulating floor height inside the spawn atrium.
    fn atrium_floor_z(&self, x: i32, y: i32) -> i64 {
        ATRIUM_FLOOR_Z + (self.fine_n.sample([x, y, 0]) >> 13)
    }

    /// Whether `p` is air before crystal prisms are stamped (natural caverns + spawn atrium).
    fn base_air(&self, p: [i32; 3]) -> bool {
        let qxy = Self::atrium_q_xy(i64::from(p[0]), i64::from(p[1]));
        if qxy <= ATRIUM_K {
            let floor = self.atrium_floor_z(p[0], p[1]);
            let z = i64::from(p[2]);
            if z <= floor && z > floor - ATRIUM_FLOOR_THICK {
                return false;
            }
            if z > floor && Self::atrium_q(p) <= ATRIUM_K {
                return true;
            }
        }
        self.density(p) > AIR_ABOVE
    }

    /// Whether box `lo..=hi` can intersect the spawn atrium or its floor slab.
    fn box_near_atrium(lo: [i32; 3], hi: [i32; 3]) -> bool {
        let min_b = [
            (ATRIUM_CENTER[0] - ATRIUM_AXES[0] - 4) as i32,
            (ATRIUM_CENTER[1] - ATRIUM_AXES[1] - 4) as i32,
            (ATRIUM_FLOOR_Z - ATRIUM_FLOOR_THICK - 6) as i32,
        ];
        let max_b = [
            (ATRIUM_CENTER[0] + ATRIUM_AXES[0] + 4) as i32,
            (ATRIUM_CENTER[1] + ATRIUM_AXES[1] + 4) as i32,
            (ATRIUM_CENTER[2] + ATRIUM_AXES[2] + 4) as i32,
        ];
        (0..3).all(|k| lo[k] <= max_b[k] && hi[k] >= min_b[k])
    }

    fn push_hero(&mut self, prism: Prism) {
        for a in 0..3 {
            self.hero_lo[a] = self.hero_lo[a].min(prism.lo[a]);
            self.hero_hi[a] = self.hero_hi[a].max(prism.hi[a]);
        }
        self.hero_prisms.push(prism);
    }

    fn ceiling_at(&self, x: i32, y: i32, z_start: i32) -> i64 {
        let mut z = z_start;
        while z < 115 && self.base_air([x, y, z]) {
            z += 1;
        }
        i64::from(z)
    }

    /// Builds the Naica-inspired spawn atrium hero composition: colossal crisscrossing faceted
    /// mega-beams, dense radiating cauliflower rosettes on rocky mounds, basal tabular crust
    /// shelves, and an exposed dark fractured host-rock vault on the upper-right ceiling
    /// (all 7 hues represented while keeping the `--path crystals` flight line clear).
    fn build_hero_atrium(&mut self) {
        let ceil_l = self.ceiling_at(100, 68, 52);
        let ceil_ros = self.ceiling_at(88, 54, 52);
        let f = |x, y, dz| [i64::from(x), i64::from(y), self.atrium_floor_z(x, y) + dz];
        let hero_beams: [([i64; 3], [i64; 3], FacetSpec, MaterialId); 6] = [
            // Iconic left-floor to upper-center-back Naica selenite girder (`CRYSTAL`).
            (
                f(76, 78, -6),
                [128, 34, 68],
                FacetSpec::new(7, 1850, 86, 560, 140, 2),
                CRYSTAL,
            ),
            // Low foreground sweeping right-to-left floor bridge (`SAPPHIRE`).
            (
                f(88, -14, -5),
                [118, 52, 24],
                FacetSpec::new(6, 1800, 86, 520, -120, 5),
                SAPPHIRE,
            ),
            // Towering right-floor leaning monolith framing the right edge (`CITRINE`).
            (
                f(112, -20, -6),
                [132, 0, 62],
                FacetSpec::new(6, 1700, 85, 580, 100, 11),
                CITRINE,
            ),
            // Left-ceiling hanging beam crisscrossing behind the icy girder (`AMETHYST`).
            (
                [100, 68, ceil_l + 5],
                [128, 40, 14],
                FacetSpec::new(6, 1750, 85, 540, -160, 7),
                AMETHYST,
            ),
            // Mid-back right-to-left crisscrossing floor girder (`ROSE`).
            (
                f(130, 0, -5),
                [102, 46, 32],
                FacetSpec::new(5, 1750, 86, 480, 110, 13),
                ROSE,
            ),
            // Far-right deep diagonal wall-to-vault girder (`EMBER`), clear of exit flight path.
            (
                [138, -22, 16],
                [154, 10, 56],
                FacetSpec::new(5, 1700, 86, 520, -90, 4),
                EMBER,
            ),
        ];
        // Four sculpted radiating rosettes (upper-right ceiling left bare dark fractured rock).
        let rosettes = [
            (f(76, 56, 0), [0, 0, 1], (CRYSTAL, SAPPHIRE)),
            (f(96, 4, 0), [0, 0, 1], (EMBER, CITRINE)),
            ([84, 86, 26], [0, -1, 0], (JADE, CRYSTAL)),
            ([88, 54, ceil_ros], [0, 0, -1], (AMETHYST, ROSE)),
        ];
        let eye = SPAWN.0.map(i64::from);
        for (idx, &(a, b, spec, mat)) in hero_beams.iter().enumerate() {
            self.push_hero(Prism::new(a, b, spec, mat));
            if idx % 2 == 0 {
                let out_axis = dominant_axis(norm_k([b[0] - a[0], b[1] - a[1], b[2] - a[2]]));
                let foot = [0, 1, 2].map(|k| a[k] + out_axis[k] * 4);
                let h = hash3(self.seed ^ HERO_SALT, [100 + idx as i32, 0, 0]);
                let mut shelf = Vec::new();
                build_crust_shelf(
                    foot,
                    out_axis,
                    mat,
                    self.seed ^ HERO_SALT,
                    [100 + idx as i32, 1, 0],
                    h,
                    &mut shelf,
                );
                for p in shelf
                    .into_iter()
                    .filter(|p| p.clears_point(eye, SPAWN_EYE_CLEAR))
                {
                    self.push_hero(p);
                }
            }
        }
        for (idx, &(foot, out_dir, hues)) in rosettes.iter().enumerate() {
            let mut buf = Vec::new();
            let h = hash3(self.seed ^ HERO_SALT, [200 + idx as i32, 0, 0]);
            build_rosette(
                foot,
                out_dir,
                hues,
                self.seed ^ HERO_SALT,
                [200 + idx as i32, 0, 0],
                h,
                &mut buf,
            );
            for p in buf
                .into_iter()
                .filter(|p| p.clears_point(eye, SPAWN_EYE_CLEAR))
            {
                self.push_hero(p);
            }
        }
    }

    /// Appends colossal Naica mega-beams and root crust shelves anchored inside macro cell
    /// `cell = [mx, my, mz]` (128-voxel cell edge). Every emitted prism stays within
    /// [`MAX_MEGA_REACH`] of its anchor inside the cell.
    fn mega_cell_prisms(&self, cell: [i32; 3], out: &mut Vec<Prism>) {
        let base = cell.map(|v| v * MEGA_CELL);
        let center = base.map(|v| v + MEGA_CELL / 2);
        let mineral = self.mineral_at(center);
        if mineral < MINERAL_BARE {
            return;
        }
        let rich = mineral >= MINERAL_RICH;
        let h_cell = hash3(self.seed ^ MEGA_SALT, [cell[0], cell[1], cell[2] ^ 0x55AA]);
        // Sparse transition zones place an isolated lone mega-beam in ~35% of macro cells;
        // choked cathedral pockets place 1..=2 crisscrossing mega-beams.
        if !rich && !h_cell.is_multiple_of(3) {
            return;
        }
        let max_placed = if rich {
            1 + i32::from(!(h_cell >> 4).is_multiple_of(3))
        } else {
            1
        };
        let max_probes = if rich { 8 } else { 4 };
        let mut placed = 0;
        let spawn = SPAWN.0.map(i64::from);

        for slot in 0..max_probes {
            if placed >= max_placed {
                break;
            }
            let h = hash3(
                self.seed ^ MEGA_SALT,
                [
                    cell[0].wrapping_mul(16).wrapping_add(slot),
                    cell[1],
                    cell[2],
                ],
            );
            let ox = 10 + ((h >> 4) % 108) as i32;
            let oy = 10 + ((h >> 12) % 108) as i32;
            let oz = 10 + ((h >> 20) % 108) as i32;
            let start = [base[0] + ox, base[1] + oy, base[2] + oz];
            let out_dir = pick_surface_dir(h >> 28);
            let Some(foot) = self.find_surface_in_box(base, MEGA_CELL, start, out_dir, 6) else {
                continue;
            };
            let foot_i32 = foot.map(|v| v as i32);
            if Self::atrium_q(foot_i32) <= ATRIUM_K {
                continue;
            }
            // Local mineralization check at the actual anchor surface.
            if self.mineral_at(foot_i32) < MINERAL_BARE {
                continue;
            }
            // Build steep crisscrossing beam direction into the chamber.
            let len = 62 + ((h >> 36) % 64) as i64; // 62..=125 voxels (6.2..12.5 m)
            let r_wide = 4 + ((h >> 44) % 3) as i64; // 4..=6 voxels (0.8..1.2 m tabular blade)
            let (u, v) = tangent_axes(out_dir);
            let tilt_max = (len * 72 / 100).max(16);
            let tilt_span = (2 * tilt_max + 1) as u64;
            let hk = hash3(
                self.seed ^ PRISM_SALT,
                [
                    cell[0].wrapping_mul(16).wrapping_add(slot),
                    cell[1],
                    cell[2],
                ],
            );
            let tu = ((hk % tilt_span) as i64) - tilt_max;
            let tv = (((hk >> 20) % tilt_span) as i64) - tilt_max;
            // Raw vector from root to tip, then normalised to target length `len`.
            let raw_dir = [0, 1, 2].map(|k| out_dir[k] * len + u[k] * tu + v[k] * tv);
            let dir_k = norm_k(raw_dir);
            // Verify open chamber space along the first 2.4 m of the beam.
            let p1 = [0, 1, 2].map(|k| (foot[k] + (dir_k[k] * 10) / K) as i32);
            let p2 = [0, 1, 2].map(|k| (foot[k] + (dir_k[k] * 24) / K) as i32);
            if !self.base_air(p1) || !self.base_air(p2) {
                continue;
            }

            let a = [0, 1, 2].map(|k| foot[k] - (dir_k[k] * 6) / K);
            let b = [0, 1, 2].map(|k| foot[k] + (dir_k[k] * len) / K);
            let mat = self.pick_hue(foot_i32, h >> 48);
            let spec = FacetSpec::new(
                r_wide,
                1850 + (((hk >> 40) % 350) as i64),
                84 + (((hk >> 50) % 6) as i64),
                460 + (((hk >> 54) % 180) as i64),
                (((hk >> 58) % 5) as i64 - 2) * 85,
                ((hk >> 16) & 15) as usize,
            );
            let beam = Prism::new(a, b, spec, mat);
            if !beam.clears_point(spawn, SPAWN_EYE_CLEAR)
                || !beam.within_reach(foot, MAX_MEGA_REACH)
            {
                continue;
            }
            out.push(beam);
            placed += 1;

            // In choked cathedral chambers, encrust ~50% of mega-beam roots with tabular shelves.
            if rich && ((hk >> 8) & 1) == 0 {
                let mut shelf = Vec::new();
                build_crust_shelf(
                    foot,
                    out_dir,
                    mat,
                    self.seed ^ PRISM_SALT,
                    [
                        cell[0].wrapping_mul(32).wrapping_add(slot + 16),
                        cell[1],
                        cell[2],
                    ],
                    hk ^ 0x5A5A_1234,
                    &mut shelf,
                );
                for sp in shelf {
                    if sp.clears_point(spawn, SPAWN_EYE_CLEAR)
                        && sp.within_reach(foot, MAX_MEGA_REACH)
                    {
                        out.push(sp);
                    }
                }
            }
        }
    }

    /// Appends dense radiating cauliflower rosettes and chunky wall crust clusters anchored
    /// inside coarse cell `cell = [cx, cy, cz]` (64-voxel cell edge).
    fn rosette_cell_prisms(&self, cell: [i32; 3], out: &mut Vec<Prism>) {
        let base = cell.map(|v| v * ROSETTE_CELL);
        let center = base.map(|v| v + ROSETTE_CELL / 2);
        let mineral = self.mineral_at(center);
        if mineral < MINERAL_BARE {
            return;
        }
        let rich = mineral >= MINERAL_RICH;
        let h_cell = hash3(self.seed ^ ROSETTE_SALT, cell);
        // Break 64^3 lattice regularity: irregular empty patches and occasional double-anchor
        // clumps inside rich pockets, sparse solo rosettes in transition pockets.
        let target: i32 = if rich {
            match h_cell % 20 {
                0..=13 => 0,
                14..=18 => 1,
                _ => 2,
            }
        } else if h_cell.is_multiple_of(12) {
            1
        } else {
            0
        };
        if target == 0 {
            return;
        }

        let max_probes = target * 3 + 1;
        let mut placed = 0;
        let spawn = SPAWN.0.map(i64::from);
        for slot in 0..max_probes {
            if placed >= target {
                break;
            }
            let h = hash3(
                self.seed ^ ROSETTE_SALT,
                [
                    cell[0].wrapping_mul(8).wrapping_add(slot + 1),
                    cell[1],
                    cell[2],
                ],
            );
            let ox = 6 + (h % 52) as i32;
            let oy = 6 + ((h >> 8) % 52) as i32;
            let oz = 6 + ((h >> 16) % 52) as i32;
            let start = [base[0] + ox, base[1] + oy, base[2] + oz];
            let out_dir = pick_surface_dir(h >> 24);
            let Some(foot) = self.find_surface_in_box(base, ROSETTE_CELL, start, out_dir, 4) else {
                continue;
            };
            let foot_i32 = foot.map(|v| v as i32);
            if Self::atrium_q(foot_i32) <= ATRIUM_K || self.mineral_at(foot_i32) < MINERAL_BARE {
                continue;
            }
            let p1 = [0, 1, 2].map(|k| (foot[k] + out_dir[k] * 6) as i32);
            let p2 = [0, 1, 2].map(|k| (foot[k] + out_dir[k] * 14) as i32);
            if !self.base_air(p1) || !self.base_air(p2) {
                continue;
            }
            let (mat_a, mat_b) = self.vein_palette_at(foot_i32);
            let primary = if ((h >> 36) & 3) == 0 { mat_b } else { mat_a };
            let secondary = if primary == mat_a { mat_b } else { mat_a };

            let mut buf = Vec::new();
            // 75% dense radiating cauliflower rosettes, 25% chunky tabular wall/ceiling shelves.
            if ((h >> 40) & 3) != 0 {
                build_rosette(
                    foot,
                    out_dir,
                    (primary, secondary),
                    self.seed ^ PRISM_SALT,
                    [cell[0].wrapping_mul(16) + slot, cell[1], cell[2]],
                    h,
                    &mut buf,
                );
            } else {
                build_crust_shelf(
                    foot,
                    out_dir,
                    primary,
                    self.seed ^ PRISM_SALT,
                    [cell[0].wrapping_mul(16) + slot + 8, cell[1], cell[2]],
                    h,
                    &mut buf,
                );
            }
            let mut kept = false;
            for pr in buf {
                if pr.clears_point(spawn, SPAWN_EYE_CLEAR)
                    && pr.within_reach(foot, MAX_ROSETTE_REACH)
                {
                    out.push(pr);
                    kept = true;
                }
            }
            if kept {
                placed += 1;
            }
        }
    }

    /// Marches from `start` along `±out_dir` inside `[base, base + edge)` to locate a
    /// rock-to-air boundary (`foot` rock, next step air).
    fn find_surface_in_box(
        &self,
        base: [i32; 3],
        edge: i32,
        start: [i32; 3],
        out_dir: [i64; 3],
        step: i32,
    ) -> Option<[i64; 3]> {
        let start_air = self.base_air(start);
        let step_dir: [i32; 3] = if start_air {
            out_dir.map(|v| -(v as i32) * step)
        } else {
            out_dir.map(|v| (v as i32) * step)
        };
        let steps = (edge / step).clamp(1, 24);
        let mut p = start;
        for _ in 0..steps {
            let next = [0, 1, 2].map(|k| p[k] + step_dir[k]);
            if (0..3).any(|k| next[k] < base[k] || next[k] >= base[k] + edge) {
                return None;
            }
            let next_air = self.base_air(next);
            if next_air != start_air {
                let rock = if start_air { next } else { p };
                return Some(rock.map(i64::from));
            }
            p = next;
        }
        None
    }

    /// Collects every prism (hero + mega-beams + rosettes/shelves) whose AABB overlaps `lo..=hi`.
    /// Exact across chunk and macro-cell boundaries via [`MAX_MEGA_REACH`] and [`MAX_ROSETTE_REACH`].
    fn prisms_overlapping(&self, lo: [i32; 3], hi: [i32; 3]) -> Vec<Prism> {
        let mut prisms = Vec::new();
        if (0..3).all(|k| self.hero_lo[k] <= hi[k] && self.hero_hi[k] >= lo[k]) {
            for p in &self.hero_prisms {
                if p.overlaps(lo, hi) {
                    prisms.push(*p);
                }
            }
        }

        let mut cell_buf = Vec::new();

        let mut collect =
            |cell_edge: i32, reach: i32, fill: fn(&Self, [i32; 3], &mut Vec<Prism>)| {
                let c_lo = lo.map(|v| (v - reach).div_euclid(cell_edge));
                let c_hi = hi.map(|v| (v + reach).div_euclid(cell_edge));
                for cz in c_lo[2]..=c_hi[2] {
                    for cy in c_lo[1]..=c_hi[1] {
                        for cx in c_lo[0]..=c_hi[0] {
                            cell_buf.clear();
                            fill(self, [cx, cy, cz], &mut cell_buf);
                            prisms.extend(cell_buf.iter().copied().filter(|p| p.overlaps(lo, hi)));
                        }
                    }
                }
            };
        collect(MEGA_CELL, MAX_MEGA_REACH, Self::mega_cell_prisms);
        collect(ROSETTE_CELL, MAX_ROSETTE_REACH, Self::rosette_cell_prisms);
        prisms
    }

    /// Evaluates overlapping prisms at `p`: crystal prisms take priority over rocky bosses.
    fn eval_prisms(prisms: &[Prism], p: [i32; 3]) -> Option<MaterialId> {
        let mut rock_hit = false;
        for pr in prisms {
            if pr.contains(p) {
                if pr.mat != ROCK {
                    return Some(pr.mat);
                }
                rock_hit = true;
            }
        }
        rock_hit.then_some(ROCK)
    }

    /// Pure per-voxel evaluation, matching [`WorldSource::chunk`] byte for byte.
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        if let Some(m) = Self::eval_prisms(&self.prisms_overlapping(p, p), p) {
            return m;
        }
        if self.base_air(p) { AIR } else { ROCK }
    }

    /// Uniform-brick proof from the eight brick corners when no prism or spawn atrium overlaps.
    fn uniform_from_corners(&self, lo: [i32; 3], hi: [i32; 3]) -> Option<MaterialId> {
        let corners: [[i32; 3]; 8] =
            std::array::from_fn(|i| [0, 1, 2].map(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] }));
        let d = corners.map(|c| self.density(c));
        if d.iter().all(|&v| v > AIR_ABOVE + MARGIN) {
            return Some(AIR);
        }
        if d.iter().all(|&v| v <= AIR_ABOVE - MARGIN) {
            return Some(ROCK);
        }
        None
    }

    /// Evaluates one 8x8x8 brick at minimum voxel `b` given the chunk's overlapping prisms.
    fn brick_with(&self, b: [i32; 3], chunk_prisms: &[Prism]) -> Brick {
        let hi = b.map(|v| v + BRICK_EDGE - 1);
        let brick_prisms: Vec<Prism> = chunk_prisms
            .iter()
            .copied()
            .filter(|pr| pr.overlaps(b, hi))
            .collect();
        let near_atrium = Self::box_near_atrium(b, hi);
        if brick_prisms.is_empty()
            && !near_atrium
            && let Some(m) = self.uniform_from_corners(b, hi)
        {
            return Brick::Uniform(m);
        }
        let mc = self.macro_n.corners(self.macro_n.cell_of(b));
        let dc = self.mid_n.corners(self.mid_n.cell_of(b));
        let fc = self.fine_n.corners(self.fine_n.cell_of(b));
        Brick::from_fn(|l| {
            let p = [0, 1, 2].map(|k| b[k] + l[k]);
            if let Some(m) = Self::eval_prisms(&brick_prisms, p) {
                return m;
            }
            if near_atrium {
                return if self.base_air(p) { AIR } else { ROCK };
            }
            let d = self.macro_n.interpolate(&mc, p)
                + (self.mid_n.interpolate(&dc, p) >> MID_SHIFT)
                + (self.fine_n.interpolate(&fc, p) >> FINE_SHIFT);
            if d > AIR_ABOVE { AIR } else { ROCK }
        })
    }
}

fn dominant_axis(v: [i64; 3]) -> [i64; 3] {
    let (ax, ay, az) = (v[0].abs(), v[1].abs(), v[2].abs());
    if az >= ax && az >= ay {
        [0, 0, if v[2] >= 0 { 1 } else { -1 }]
    } else if ax >= ay {
        [if v[0] >= 0 { 1 } else { -1 }, 0, 0]
    } else {
        [0, if v[1] >= 0 { 1 } else { -1 }, 0]
    }
}

fn pick_surface_dir(h: u64) -> [i64; 3] {
    let s = if (h >> 4) & 1 == 0 { 1 } else { -1 };
    match h % 6 {
        0..=2 => [0, 0, 1],
        3 => [0, 0, -1],
        4 => [s, 0, 0],
        _ => [0, s, 0],
    }
}

fn tangent_axes(out_dir: [i64; 3]) -> ([i64; 3], [i64; 3]) {
    if out_dir[2] != 0 && out_dir[0] == 0 && out_dir[1] == 0 {
        ([1, 0, 0], [0, 1, 0])
    } else if out_dir[0] != 0 {
        ([0, 1, 0], [0, 0, 1])
    } else {
        ([1, 0, 0], [0, 0, 1])
    }
}

/// Builds a dense radiating cauliflower / sea-urchin rosette (`10..=16` tightly packed blades
/// spanning `10..=36` voxels and `r = 2..=4`) erupting from a shared rocky nucleation mound.
fn build_rosette(
    foot: [i64; 3],
    out_dir: [i64; 3],
    (primary, secondary): (MaterialId, MaterialId),
    seed: u64,
    key: [i32; 3],
    h: u64,
    out: &mut Vec<Prism>,
) {
    let (u, v) = tangent_axes(out_dir);
    // Rocky nucleation boss (`ROCK`) anchoring the radiating blades.
    let mound_a = [0, 1, 2].map(|k| foot[k] - out_dir[k] * 4);
    let mound_b = [0, 1, 2].map(|k| foot[k] + out_dir[k] * 4);
    out.push(Prism::new(
        mound_a,
        mound_b,
        FacetSpec::new(
            6 + (h % 3) as i64,
            1120,
            55,
            180,
            0,
            ((h >> 4) & 15) as usize,
        ),
        ROCK,
    ));

    let count = 10 + ((h >> 8) % 7) as i32; // 10..=16 blades per rosette
    for i in 0..count {
        let hi = hash3(seed, [key[0], key[1].wrapping_mul(32) + i, key[2]]);
        let (len, r_wide, spread_num): (i64, i64, i64) = if i < 3 {
            (24 + ((hi >> 4) % 13) as i64, 3 + (hi & 1) as i64, 520)
        } else if i < count - 4 {
            (14 + ((hi >> 4) % 12) as i64, 2 + (hi & 1) as i64, 960)
        } else {
            (10 + ((hi >> 4) % 7) as i64, 2, 1550)
        };
        let (cs, sn) = roll_cs((i as usize) * 5 + ((hi >> 16) as usize));
        let radial = (spread_num * (650 + ((hi >> 24) % 450) as i64)) / K;
        let dir_k = norm_k(
            [0, 1, 2]
                .map(|k| out_dir[k] * K + u[k] * ((cs * radial) / K) + v[k] * ((sn * radial) / K)),
        );
        let (jit_u, jit_v) = (((hi >> 32) % 7) as i64 - 3, ((hi >> 36) % 7) as i64 - 3);
        let a = [0, 1, 2]
            .map(|k| foot[k] - out_dir[k] * 3 + u[k] * jit_u + v[k] * jit_v - (dir_k[k] * 2) / K);
        let b = [0, 1, 2].map(|k| a[k] + (dir_k[k] * len) / K);
        let roll = ((hi >> 12) & 15) as usize;
        let spec = if ((hi >> 44) & 1) == 0 {
            FacetSpec::new(
                r_wide,
                1400 + (((hi >> 46) % 450) as i64),
                80,
                420 + (((hi >> 54) % 160) as i64),
                (((hi >> 58) % 5) as i64 - 2) * 75,
                roll,
            )
        } else {
            FacetSpec::new(
                r_wide,
                1024 + (((hi >> 46) % 300) as i64),
                68 + (((hi >> 54) % 10) as i64),
                0,
                0,
                roll,
            )
        };
        let mat = if ((hi >> 61) & 3) == 0 {
            secondary
        } else {
            primary
        };
        out.push(Prism::new(a, b, spec, mat));
    }
}

/// Builds a chunky tabular wall/ceiling overgrowth shelf (`3..=5` broad `r = 3..=6`,
/// `len = 8..=20` prisms) encrusting mega-beam roots and cavern overhangs.
fn build_crust_shelf(
    foot: [i64; 3],
    out_dir: [i64; 3],
    mat: MaterialId,
    seed: u64,
    key: [i32; 3],
    h: u64,
    out: &mut Vec<Prism>,
) {
    let (u, v) = tangent_axes(out_dir);
    let count = 3 + ((h >> 4) % 3) as i32;
    for i in 0..count {
        let hi = hash3(seed, [key[0], key[1].wrapping_mul(16) + i, key[2]]);
        let len = 9 + ((hi >> 4) % 12) as i64;
        let r_wide = 3 + ((hi >> 12) % 4) as i64;
        let (off_u, off_v) = (((hi >> 16) % 15) as i64 - 7, ((hi >> 24) % 15) as i64 - 7);
        let (tu, tv) = (((hi >> 32) % 13) as i64 - 6, ((hi >> 40) % 13) as i64 - 6);
        let dir_k = norm_k([0, 1, 2].map(|k| out_dir[k] * 10 + u[k] * tu + v[k] * tv));
        let a = [0, 1, 2].map(|k| foot[k] - out_dir[k] * 4 + u[k] * off_u + v[k] * off_v);
        let b = [0, 1, 2].map(|k| a[k] + (dir_k[k] * len) / K);
        let spec = FacetSpec::new(
            r_wide,
            1350 + (((hi >> 48) % 500) as i64),
            82,
            380 + (((hi >> 56) % 180) as i64),
            (((hi >> 60) % 5) as i64 - 2) * 80,
            ((hi >> 8) & 15) as usize,
        );
        out.push(Prism::new(a, b, spec, mat));
    }
}

impl WorldSource for CrystalCaveSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        let hi = base.map(|v| v + CHUNK_EDGE - 1);
        let prisms = self.prisms_overlapping(base, hi);
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let b = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE);
            out.set_brick(slot, self.brick_with(b, &prisms));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_matches_material_and_populates_all_seven_hues() {
        let src = CrystalCaveSource::new(1);
        let mut counts = [0u64; 16];
        // Span atrium + 128-voxel macro-cell boundary (`cx = 0..=3`, `x = 0..256`).
        for coord in svet_world::ChunkExtent::new([0, -1, -1], [4, 2, 2]).coords() {
            let mut chunk = Chunk::default();
            src.chunk(coord, &mut chunk);
            let base = coord.min_voxel().0;
            for slot in 0..CHUNK_BRICKS {
                let bm = brick_of_slot(slot);
                let br = chunk.brick(slot);
                for idx in 0..512 {
                    counts[usize::from(br.get(idx))] += 1;
                }
                if slot % 16 == 0 {
                    for off in [[0, 0, 0], [3, 5, 2], [7, 7, 7]] {
                        let p = [0, 1, 2].map(|k| base[k] + bm[k] * BRICK_EDGE + off[k]);
                        let idx = (off[2] * 64 + off[1] * 8 + off[0]) as usize;
                        assert_eq!(br.get(idx), src.material(p), "mismatch at {p:?}");
                    }
                }
            }
        }
        for &h in &CRYSTAL_HUES {
            assert!(counts[usize::from(h)] > 0, "missing crystal hue {h}");
        }
    }

    #[test]
    fn naica_habits_span_rosettes_mega_beams_and_bare_rock() {
        let src = CrystalCaveSource::new(1);
        let (mut short_rosette, mut mega_beams) = (0usize, 0usize);
        let (mut bare_cavern_chunks, mut mixed_cavern_chunks) = (0usize, 0usize);
        let mut seen_hues = [false; 16];

        // Sample 12x4x3 procedural chunks across multiple veins (`cx = 4..=15`).
        for coord in svet_world::ChunkExtent::new([4, -2, -1], [16, 2, 2]).coords() {
            let base = coord.min_voxel().0;
            let hi = base.map(|v| v + CHUNK_EDGE - 1);
            for pr in src.prisms_overlapping(base, hi) {
                if pr.mat != ROCK {
                    seen_hues[usize::from(pr.mat)] = true;
                    short_rosette += usize::from(pr.len_vox < 25);
                    mega_beams += usize::from(pr.len_vox > 70);
                }
            }
            let mut chunk = Chunk::default();
            src.chunk(coord, &mut chunk);
            let (mut has_air, mut has_rock, mut has_crystal) = (false, false, false);
            let mut note = |m: MaterialId| {
                has_air |= m == AIR;
                has_rock |= m == ROCK;
                has_crystal |= CRYSTAL_HUES.contains(&m);
            };
            for b in chunk.bricks() {
                match b {
                    Brick::Uniform(m) => note(*m),
                    Brick::Full(p) => p.palette().into_iter().for_each(&mut note),
                }
            }
            if has_air && has_rock {
                mixed_cavern_chunks += 1;
                bare_cavern_chunks += usize::from(!has_crystal);
            }
        }

        assert!(
            short_rosette >= 10,
            "short prisms (< 2.5 m): {short_rosette}"
        );
        assert!(mega_beams >= 4, "mega-beams (> 7 m): {mega_beams}");
        assert!(
            mixed_cavern_chunks >= 20 && bare_cavern_chunks >= mixed_cavern_chunks / 5,
            "bare chunks: {bare_cavern_chunks}/{mixed_cavern_chunks}"
        );
        for &h in &CRYSTAL_HUES {
            assert!(seen_hues[usize::from(h)], "missing procedural hue {h}");
        }
    }
}
