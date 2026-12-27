//! Pull-evaluated integer bathymetry and 4-corner water-tint grading for a tropical coral
//! atoll, white-sand motu archipelago, shallow carbonate lagoon (`1–5 m`), barrier-reef crest
//! and `1 km` pelagic open ocean (`20–40 m` depth on all four horizons).
//!
//! Every column is an `O(1)` pure integer function of `(seed, x, y)` using domain-warped
//! radial shelf profiles, deterministic seeded motu islands, tidal sandbar spits and a
//! barrier-reef pass, with zero region-tile erosion and zero floating point.

use svet_world::hash::mix64;
use svet_world::noise::GradientNoise;
use svet_world::{AIR, CHUNK_EDGE, MaterialId, MaterialTable};
use terrain::Warp;
use terrain::fbm::{Octave, fbm2};

/// Hydrostatic sea level in world voxel `z` (`0.10 m` per voxel): submerged water fills
/// `bed_z < z <= SEA_LEVEL_Z`, dry land sits at `z > SEA_LEVEL_Z`.
pub const SEA_LEVEL_Z: i32 = 0;

/// Carbonate coral-sand skin thickness over subsurface reef limestone, in voxels (`0.6 m`).
pub const SAND_DEPTH: i32 = 6;

/// Minimum seabed elevation across the entire pelagic ocean (`-40.0 m`).
pub const MIN_BED_Z: i32 = -400;
/// Maximum sand elevation of bare bathymetry motu berms before 3D karst stacks (`+4.8 m`).
pub const MAX_MOTU_Z: i32 = 48;
/// Pelagic shelf floor ceiling (`-26.2 m`), strictly below `-256` so clip levels 1 and 2 answer
/// pelagic sub-surface water chunks as `ClipFill::Uniform(water)`.
pub const PELAGIC_MAX_Z: i32 = -262;
/// Euclidean radius past which the warped radial profile is provably on the flat pelagic shelf.
pub const PELAGIC_FAST_R: i32 = 5_120;

/// Number of muted-natural coral and sponge carbonate material rows.
pub const CORAL_ROWS: usize = 5;

/// Reef weight threshold at or above which submerged reef crests expose bare `limestone`.
pub const REEF_ROCK_THRESHOLD: u8 = 185;

/// Names of every row in `assets/materials.txt`, in canonical order.
pub const ROW_NAMES: [&str; 14] = [
    "coral-sand",
    "wet-sand",
    "limestone",
    "water",
    "palm-bark",
    "frond-sun",
    "frond-shade",
    "scrub",
    "coral-ochre",
    "coral-rose",
    "coral-lavender",
    "coral-olive",
    "sponge-amber",
    "dry-frond",
];

const SHIFT: u32 = 15;
const MACRO_WARP_SALT: u64 = 0xA701_1000_0000_0001;
const FINE_WARP_SALT: u64 = 0xA701_2000_0000_0002;
const LAGOON_SALT: u64 = 0xA701_3000_0000_0003;
const PELAGIC_SALT: u64 = 0xA701_4000_0000_0004;
const PATCH_SALT: u64 = 0xA701_5000_0000_0005;
const TINT_SALT: u64 = 0xA701_6000_0000_0006;
const LAYOUT_SALT: u64 = 0xA701_7000_0000_0007;

const LAGOON_OCTAVES: [Octave; 3] = [
    Octave {
        cell_log2: 8,
        amplitude: 7,
        rotated: false,
    },
    Octave {
        cell_log2: 6,
        amplitude: 4,
        rotated: true,
    },
    Octave {
        cell_log2: 4,
        amplitude: 2,
        rotated: true,
    },
];

const PELAGIC_OCTAVES: [Octave; 3] = [
    Octave {
        cell_log2: 10,
        amplitude: 34,
        rotated: false,
    },
    Octave {
        cell_log2: 8,
        amplitude: 14,
        rotated: true,
    },
    Octave {
        cell_log2: 6,
        amplitude: 5,
        rotated: true,
    },
];

/// First-quadrant `round(4096 * cos(k * pi / 32))` lookup table for `k in 0..=16`.
const COS_Q12_QUAD: [i32; 17] = [
    4096, 4076, 4017, 3920, 3784, 3612, 3406, 3166, 2896, 2598, 2276, 1931, 1567, 1189, 799, 402, 0,
];

const fn cos_q12(k: usize) -> i32 {
    match k & 63 {
        q @ 0..=16 => COS_Q12_QUAD[q],
        q @ 17..=32 => -COS_Q12_QUAD[32 - q],
        q @ 33..=48 => -COS_Q12_QUAD[q - 32],
        q => COS_Q12_QUAD[64 - q],
    }
}

/// Unit circle direction `[cos_q12, sin_q12]` at `angle` (`0..64` wrapping).
pub const fn dir_q12(angle: u8) -> [i32; 2] {
    let a = (angle & 63) as usize;
    [cos_q12(a), cos_q12(a.wrapping_add(48))]
}

/// Exact integer floor square root `floor(sqrt(n))`.
pub const fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let shift = (128 - n.leading_zeros()).div_ceil(2);
    let mut x = 1u128 << shift;
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Resolved material ids of [`ROW_NAMES`] in a world's [`MaterialTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rows {
    pub coral_sand: MaterialId,
    pub wet_sand: MaterialId,
    pub limestone: MaterialId,
    pub water: MaterialId,
    pub palm_bark: MaterialId,
    pub frond_sun: MaterialId,
    pub frond_shade: MaterialId,
    pub dry_frond: MaterialId,
    pub scrub: MaterialId,
    pub coral: [MaterialId; CORAL_ROWS],
}

impl Rows {
    /// Resolves every row in [`ROW_NAMES`] by name from `table`.
    pub fn from_table(table: &MaterialTable) -> Result<Self, String> {
        let id = |name: &str| {
            table
                .rows()
                .iter()
                .position(|m| m.name == name)
                .and_then(|i| MaterialId::try_from(i).ok())
                .ok_or_else(|| format!("atoll: the table has no row `{name}`"))
        };
        let mut coral = [AIR; CORAL_ROWS];
        for (slot, name) in coral.iter_mut().zip(&ROW_NAMES[8..8 + CORAL_ROWS]) {
            *slot = id(name)?;
        }
        Ok(Self {
            coral_sand: id("coral-sand")?,
            wet_sand: id("wet-sand")?,
            limestone: id("limestone")?,
            water: id("water")?,
            palm_bark: id("palm-bark")?,
            frond_sun: id("frond-sun")?,
            frond_shade: id("frond-shade")?,
            dry_frond: id("dry-frond")?,
            scrub: id("scrub")?,
            coral,
        })
    }
}

/// Pull-evaluated bathymetry at one `(x, y)` voxel column (`Plan 0183`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BathymetryColumn {
    /// Top solid seabed or beach voxel `z` (`SEA_LEVEL_Z = 0`).
    pub bed_z: i32,
    /// `0` = shallow carbonate lagoon (turquoise) .. `256` = open pelagic ocean (cobalt).
    pub pelagic_q8: u16,
    /// Reef limestone exposure and submerged coral scatter weight (`0..=255`).
    pub reef_weight: u8,
}

impl BathymetryColumn {
    /// Highest non-air voxel in this column (`SEA_LEVEL_Z` when submerged, `bed_z` when dry).
    #[inline]
    pub const fn surface(&self) -> i32 {
        if self.bed_z > SEA_LEVEL_Z {
            self.bed_z
        } else {
            SEA_LEVEL_Z
        }
    }

    /// Base material at world voxel `z` before 3D karst overhangs or planted prefabs.
    #[inline]
    pub const fn material(&self, z: i32, rows: &Rows) -> MaterialId {
        if z > self.bed_z {
            if z <= SEA_LEVEL_Z { rows.water } else { AIR }
        } else if self.reef_weight >= REEF_ROCK_THRESHOLD || self.bed_z <= -220 {
            if self.bed_z <= -220 && z > self.bed_z - 2 {
                rows.wet_sand
            } else {
                rows.limestone
            }
        } else if z > self.bed_z - SAND_DEPTH {
            if self.bed_z >= -2 && z >= -2 && z <= 2 {
                rows.wet_sand
            } else {
                rows.coral_sand
            }
        } else {
            rows.limestone
        }
    }

    /// Representative voxel `z` for a coarse clip cell of edge `e` starting at `zl = cz * e`,
    /// keeping the `+z` `water` surface on the cell containing [`SEA_LEVEL_Z`] across clip
    /// levels `1..3` while preserving sandy seabed/beach top skins.
    #[inline]
    pub const fn coarse_z(&self, zl: i32, e: i32) -> i32 {
        if zl <= self.bed_z {
            if self.bed_z < zl + e {
                self.bed_z
            } else {
                zl + e - 1
            }
        } else if zl <= SEA_LEVEL_Z {
            SEA_LEVEL_Z
        } else {
            zl
        }
    }
}

/// An emergent white-sand motu island capsule evaluated in fine-warped coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motu {
    pub a: [i32; 2],
    pub b: [i32; 2],
    pub radius: i32,
    pub apron: i32,
    pub peak_z: i32,
}

/// A low tidal white-sand spit inside the shallow carbonate lagoon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sandbar {
    pub a: [i32; 2],
    pub b: [i32; 2],
    pub half_width: i32,
    pub crest_z: i32,
}

/// A sunlit tidal reef pass cutting through the barrier-reef crest into the outer drop-off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReefPass {
    pub a: [i32; 2],
    pub b: [i32; 2],
    pub half_width: i32,
    pub floor_z: i32,
}

/// Deterministic tropical atoll geography derived from `seed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Atoll {
    pub seed: u64,
    macro_warp: Warp,
    fine_warp: Warp,
    pub motus: [Motu; 4],
    pub sandbars: [Sandbar; 2],
    pub reef_pass: ReefPass,
    pub base_angle: u8,
}

impl Atoll {
    /// Builds the `O(1)` atoll descriptor for `seed`.
    pub fn new(seed: u64) -> Self {
        let h0 = mix64(seed ^ LAYOUT_SALT);
        let h1 = mix64(h0.wrapping_add(0x9E37_79B9_7F4A_7C15));
        let base = ((h0 & 63) as u8).wrapping_add(35) & 63;

        let pt = |ang: u8, rad: i32| -> [i32; 2] {
            let d = dir_q12(ang);
            [
                ((i64::from(d[0]) * i64::from(rad)) >> 12) as i32,
                ((i64::from(d[1]) * i64::from(rad)) >> 12) as i32,
            ]
        };

        // Motu 0: main crescent rim island flanking the barrier-reef pass on its `b` spit end
        // and anchoring the Seychelles-scale coastal headland on its `a` end.
        let main_a = pt(base.wrapping_sub(4), 1_760);
        let main_b = pt(base.wrapping_add(4), 1_840);
        let motu0 = Motu {
            a: main_a,
            b: main_b,
            radius: 205,
            apron: 225,
            peak_z: 42,
        };

        // Three satellite rim & inner-lagoon motus distributed around the lagoon.
        let jitter = |bits: u64, span: i32| -> i32 { (bits as i32).rem_euclid(span) - span / 2 };
        let a1 = base.wrapping_add(19);
        let r1 = 1_460 + jitter(h0 >> 8, 180);
        let motu1 = Motu {
            a: pt(a1.wrapping_sub(2), r1),
            b: pt(a1.wrapping_add(2), r1 + 50),
            radius: 175,
            apron: 195,
            peak_z: 36,
        };

        let a2 = base.wrapping_add(35);
        let r2 = 1_620 + jitter(h0 >> 20, 180);
        let motu2 = Motu {
            a: pt(a2.wrapping_sub(3), r2),
            b: pt(a2.wrapping_add(2), r2 - 40),
            radius: 190,
            apron: 210,
            peak_z: 38,
        };

        let a3 = base.wrapping_add(49);
        let r3 = 960 + jitter(h1, 140);
        let motu3 = Motu {
            a: pt(a3.wrapping_sub(2), r3),
            b: pt(a3.wrapping_add(2), r3 + 40),
            radius: 135,
            apron: 160,
            peak_z: 30,
        };

        // Sandbar 0: central lagoon dry-crested tidal sandbar spit (`z = +5` crest, wadeable
        // shoals on both sides). Sandbar 1: secondary intertidal spit off Motu 1.
        let sb_ang = base.wrapping_add(9);
        let sandbar0 = Sandbar {
            a: pt(sb_ang, 300),
            b: pt(sb_ang.wrapping_add(7), 820),
            half_width: 92,
            crest_z: 6,
        };
        let sandbar1 = Sandbar {
            a: pt(a1.wrapping_add(3), r1 - 120),
            b: pt(a1.wrapping_add(8), r1 - 460),
            half_width: 78,
            crest_z: 3,
        };

        // Sunlit tidal reef pass cutting radially across the barrier-reef crest near Motu 0's
        // `b` spit so `shore` sees shallow turquoise water + reef drop-off to the 1 km horizon
        // and `reef` sits inside the pass's coral canyon.
        let pass_ang = base.wrapping_add(10);
        let reef_pass = ReefPass {
            a: pt(pass_ang, 2_150),
            b: pt(pass_ang, 3_350),
            half_width: 185,
            floor_z: -46,
        };

        Self {
            seed,
            macro_warp: Warp {
                seed: mix64(seed ^ MACRO_WARP_SALT),
                cell_log2: 10,
                amount: 320,
            },
            fine_warp: Warp {
                seed: mix64(seed ^ FINE_WARP_SALT),
                cell_log2: 7,
                amount: 58,
            },
            motus: [motu0, motu1, motu2, motu3],
            sandbars: [sandbar0, sandbar1],
            reef_pass,
            base_angle: base,
        }
    }

    /// Overall bathymetry `z` range `(min_bed_z, max_surface_z)` for preview normalization.
    pub const fn z_range(&self) -> (i32, i32) {
        (MIN_BED_Z, 850)
    }

    /// Fine-warped `(qx, qy)` coordinate used by motus, sandbars and reef-pass shapes.
    #[inline]
    pub fn fine_xy(&self, x: i32, y: i32) -> [i32; 2] {
        self.fine_warp.warp2([x, y]).0
    }

    /// Unwarped world `[x, y]` estimate for a feature anchor `target_q` in fine-warped space
    /// (two fixed-point Picard iterations invert the smooth `58`-voxel `cell_log2 = 7` warp to
    /// within a few voxels).
    pub fn unwarped_xy(&self, target_q: [i32; 2]) -> [i32; 2] {
        let mut p = target_q;
        for _ in 0..3 {
            let q = self.fine_xy(p[0], p[1]);
            p = [p[0] + (target_q[0] - q[0]), p[1] + (target_q[1] - q[1])];
        }
        p
    }

    /// Conservative `(min_bed_z, max_bed_z)` bound over the inclusive world XY rectangle
    /// `lo..=hi` in `O(1)` time without scanning columns.
    #[inline]
    pub fn band(&self, lo: [i32; 2], hi: [i32; 2]) -> (i32, i32) {
        let nearest_axis = |a: i32, b: i32| -> i128 {
            if a <= 0 && b >= 0 {
                0
            } else {
                i128::from(a.unsigned_abs().min(b.unsigned_abs()))
            }
        };
        let dx = nearest_axis(lo[0], hi[0]);
        let dy = nearest_axis(lo[1], hi[1]);
        let min_d2 = dx * dx + dy * dy;
        let fast = i128::from(PELAGIC_FAST_R);
        if min_d2 >= fast * fast {
            (MIN_BED_Z, PELAGIC_MAX_Z)
        } else {
            (MIN_BED_Z, MAX_MOTU_Z)
        }
    }

    /// Evaluates [`BathymetryColumn`] at world voxel `(x, y)` in `O(1)` integer math.
    pub fn column(&self, x: i32, y: i32) -> BathymetryColumn {
        let d2_raw = i128::from(x) * i128::from(x) + i128::from(y) * i128::from(y);
        let fast = i128::from(PELAGIC_FAST_R);
        if d2_raw >= fast * fast {
            let pel = (fbm2(self.seed ^ PELAGIC_SALT, &PELAGIC_OCTAVES, SHIFT, [x, y]).height >> 16)
                as i32;
            return BathymetryColumn {
                bed_z: (-324 + pel).clamp(MIN_BED_Z + 8, PELAGIC_MAX_Z),
                pelagic_q8: 256,
                reef_weight: 0,
            };
        }

        let q_macro = self.macro_warp.warp2([x, y]).0;
        let r_w = isqrt_u128(
            (i128::from(q_macro[0]) * i128::from(q_macro[0])
                + i128::from(q_macro[1]) * i128::from(q_macro[1])) as u128,
        ) as i32;

        let shelf = radial_shelf_z(r_w);
        let lag_n =
            (fbm2(self.seed ^ LAGOON_SALT, &LAGOON_OCTAVES, SHIFT, [x, y]).height >> 16) as i32;
        let pel_n = if r_w > 2_850 {
            (fbm2(self.seed ^ PELAGIC_SALT, &PELAGIC_OCTAVES, SHIFT, [x, y]).height >> 16) as i32
        } else {
            0
        };

        let mut bed_z = if r_w <= 2_850 {
            (shelf + lag_n).clamp(-49, -10)
        } else if r_w >= 4_550 {
            (-324 + pel_n).clamp(MIN_BED_Z + 8, PELAGIC_MAX_Z)
        } else {
            let n = smooth_lerp(lag_n, pel_n, i64::from(r_w - 2_850), 4_550 - 2_850);
            (shelf + n).clamp(MIN_BED_Z + 8, -10)
        };

        let q_fine = self.fine_xy(x, y);

        // Reef pass carves a sunlit coral canyon across the barrier-reef crest.
        let (pass_d, _) = segment_distance(q_fine, self.reef_pass.a, self.reef_pass.b);
        if pass_d < self.reef_pass.half_width {
            let carved = smooth_lerp(
                self.reef_pass.floor_z + (lag_n / 3),
                bed_z,
                i64::from(pass_d),
                i64::from(self.reef_pass.half_width),
            );
            bed_z = bed_z.min(carved);
        }

        // Emergent white-sand motu islands and gently sloping beach aprons.
        let mut on_sand_feature = false;
        for motu in &self.motus {
            let (d, along_q8) = segment_distance(q_fine, motu.a, motu.b);
            let outer = motu.radius + motu.apron;
            if d < outer {
                let tip = tip_taper_q8(along_q8);
                let target_peak = ((i64::from(motu.peak_z) * i64::from(176 + (tip >> 2))) >> 8)
                    as i32
                    + (lag_n / 4);
                let h = if d <= motu.radius {
                    smooth_lerp(target_peak, 10, i64::from(d), i64::from(motu.radius))
                } else {
                    smooth_lerp(10, bed_z, i64::from(d - motu.radius), i64::from(motu.apron))
                };
                if h > bed_z {
                    bed_z = h;
                    if d < motu.radius + (motu.apron * 3) / 4 {
                        on_sand_feature = true;
                    }
                }
            }
        }

        // Low tidal sandbar spits across the shallow lagoon.
        for bar in &self.sandbars {
            let (d, along_q8) = segment_distance(q_fine, bar.a, bar.b);
            if d < bar.half_width {
                let tip = tip_taper_q8(along_q8);
                let crest = smooth_lerp(-14, bar.crest_z, i64::from(tip), 256);
                let h = smooth_lerp(crest, bed_z, i64::from(d), i64::from(bar.half_width));
                if h > bed_z {
                    bed_z = h;
                    on_sand_feature = true;
                }
            }
        }

        // Reef limestone & coral outcrop weight: concentrated on the barrier-reef crest,
        // fore-reef spur-and-groove drop-off, reef-pass canyon walls and lagoon patch reefs.
        let mut reef_w = 0i32;
        if !on_sand_feature && bed_z < -3 {
            if (2_500..=3_750).contains(&r_w) {
                let crest_d = (r_w - 2_900).abs();
                reef_w = reef_w.max(smooth_lerp(235, 30, i64::from(crest_d), 850));
            }
            if pass_d >= 55 && pass_d < self.reef_pass.half_width + 45 {
                let wall_d = (pass_d - 110).abs();
                reef_w = reef_w.max(smooth_lerp(245, 40, i64::from(wall_d), 110));
            }
            if r_w < 2_550 && bed_z <= -14 {
                let patch = GradientNoise::new(self.seed ^ PATCH_SALT, 6)
                    .sample2([x, y])
                    .value;
                if patch > 6_500 {
                    reef_w = reef_w.max((patch - 6_500) * 180 / 26_268);
                }
            }
        }

        // Pelagic Q8 water-tint factor: 0 in turquoise carbonate shallows -> 256 in open ocean.
        let rad_q8 = if r_w <= 2_450 {
            0
        } else if r_w >= 4_450 {
            256
        } else {
            smooth_lerp(0, 256, i64::from(r_w - 2_450), 4_450 - 2_450)
        };
        let depth = (SEA_LEVEL_Z - bed_z).max(0);
        let depth_q8 = if depth <= 18 {
            0
        } else if depth >= 245 {
            256
        } else {
            smooth_lerp(0, 256, i64::from(depth - 18), 245 - 18)
        };
        let pelagic_q8 = ((rad_q8 * 3 + depth_q8 * 2 + 2) / 5).clamp(0, 256) as u16;

        BathymetryColumn {
            bed_z: bed_z.clamp(MIN_BED_Z, MAX_MOTU_Z),
            pelagic_q8,
            reef_weight: reef_w.clamp(0, 255) as u8,
        }
    }

    /// Four-corner chunk water tint `[r, g, b, clarity]` evaluated at chunk-corner lattice
    /// coordinate `(gx, gy)` (`vx = gx * CHUNK_EDGE`, `vy = gy * CHUNK_EDGE`) in pure integer
    /// math so adjacent chunks sharing a corner always agree bit-for-bit (`ADR-0029`).
    pub fn water_tint_corner(&self, gx: i32, gy: i32) -> [u8; 4] {
        const SHALLOW: [i32; 4] = [150, 252, 238, 255];
        const REEF: [i32; 4] = [68, 186, 236, 212];
        const PELAGIC: [i32; 4] = [26, 84, 214, 112];

        let vx = gx.saturating_mul(CHUNK_EDGE);
        let vy = gy.saturating_mul(CHUNK_EDGE);
        let t = i32::from(self.column(vx, vy).pelagic_q8);
        let mut rgba = if t <= 128 {
            std::array::from_fn(|k| {
                ((SHALLOW[k] * (128 - t) + REEF[k] * t + 64) >> 7).clamp(0, 255)
            })
        } else {
            let u = t - 128;
            std::array::from_fn(|k| {
                ((REEF[k] * (128 - u) + PELAGIC[k] * u + 64) >> 7).clamp(0, 255)
            })
        };

        // Subtle deterministic broad-current hue variation (`+-5` u8) across the 1.64 km ocean
        // so pelagic horizons breathe organically without breaking turquoise-vs-cobalt grading.
        let drift = (GradientNoise::new(self.seed ^ TINT_SALT, 9)
            .sample2([vx, vy])
            .value
            * 5)
            >> 15;
        rgba[1] = (rgba[1] + drift).clamp(0, 255);
        rgba[2] = (rgba[2] - drift / 2).clamp(0, 255);
        rgba.map(|v| v as u8)
    }
}

/// Smooth Hermite interpolation between `y0` and `y1` over `0..=span` in pure `i64`.
#[inline]
pub fn smooth_lerp(y0: i32, y1: i32, t: i64, span: i64) -> i32 {
    if span <= 0 || t <= 0 {
        return y0;
    }
    if t >= span {
        return y1;
    }
    let u = (t * 4096) / span;
    let s = (u * u * (3 * 4096 - 2 * u)) >> 24;
    y0 + (((i64::from(y1 - y0)) * s + 2048) >> 12) as i32
}

/// Radial shelf baseline `z` (in 10 cm voxels) as a smooth monotone-per-zone function of
/// macro-warped radius `r_w`.
fn radial_shelf_z(r_w: i32) -> i32 {
    const KNOTS: [(i32, i32); 8] = [
        (0, -35),
        (1_100, -29),
        (1_950, -21),
        (2_600, -15),
        (2_900, -12),
        (3_300, -34),
        (4_050, -215),
        (4_550, -324),
    ];
    if r_w <= KNOTS[0].0 {
        return KNOTS[0].1;
    }
    for w in KNOTS.windows(2) {
        let (r0, z0) = w[0];
        let (r1, z1) = w[1];
        if r_w <= r1 {
            return smooth_lerp(z0, z1, i64::from(r_w - r0), i64::from(r1 - r0));
        }
    }
    KNOTS[KNOTS.len() - 1].1
}

/// Euclidean distance from `p` to segment `a..b` and normalized projection `along_q8` (`0..=256`).
pub fn segment_distance(p: [i32; 2], a: [i32; 2], b: [i32; 2]) -> (i32, i32) {
    let abx = i128::from(b[0] - a[0]);
    let aby = i128::from(b[1] - a[1]);
    let apx = i128::from(p[0] - a[0]);
    let apy = i128::from(p[1] - a[1]);
    let len2 = abx * abx + aby * aby;
    let t_q12 = if len2 <= 0 {
        0i128
    } else {
        ((apx * abx + apy * aby) * 4096 / len2).clamp(0, 4096)
    };
    let cx = i128::from(a[0]) + ((abx * t_q12 + 2048) >> 12);
    let cy = i128::from(a[1]) + ((aby * t_q12 + 2048) >> 12);
    let dx = i128::from(p[0]) - cx;
    let dy = i128::from(p[1]) - cy;
    let dist = isqrt_u128((dx * dx + dy * dy) as u128) as i32;
    let along_q8 = ((t_q12 + 8) >> 4) as i32;
    (dist, along_q8)
}

/// Smooth spit taper `0..=256` (`256` across the middle of a segment, tapering at `0` and `256`).
#[inline]
fn tip_taper_q8(along_q8: i32) -> i32 {
    let edge = along_q8.min(256 - along_q8).clamp(0, 64);
    smooth_lerp(0, 256, i64::from(edge), 64)
}
