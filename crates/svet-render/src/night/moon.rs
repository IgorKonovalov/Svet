//! Orthographic near-side lunar `(albedo_u8, height_u8)` hemisphere maps and deterministic
//! CPU mip-chain packing for `night_data` (`@group(2) @binding(17)`, ADR-0148, Plan 0209).

use std::fmt;

/// Minimum supported orthographic [`MoonMap`] base resolution (matches the coarsest mip).
const MOON_MAP_MIN_RES: u32 = 16;
/// Maximum supported orthographic [`MoonMap`] base resolution.
const MOON_MAP_MAX_RES: u32 = 512;

/// Embedded `256 x 256` US-public-domain NASA LRO WAC albedo + LOLA elevation near-side map
/// (`MLRO` v1, 16 B header + 131,072 B payload = 131,088 B), packed by `scripts/pack-moon-lro.mjs`.
const EARTH_LRO_BYTES: &[u8] = include_bytes!("../../assets/moon_lro_256.bin");

const MLRO_MAGIC: &[u8; 4] = b"MLRO";
const MLRO_VERSION: u8 = 1;
const MLRO_HEADER_BYTES: usize = 16;

/// Error returned by [`MoonMap::from_orthographic`] on invalid dimensions or buffer length.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoonMapError {
    /// Resolution is not a power of two in `16..=512`.
    InvalidResolution {
        /// The unsupported edge resolution supplied by the caller.
        res: u32,
    },
    /// Input texel count does not equal `res * res`.
    LengthMismatch {
        /// Required texel count (`res * res`).
        expected: usize,
        /// Actual slice length supplied by the caller.
        actual: usize,
    },
}

impl fmt::Display for MoonMapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidResolution { res } => write!(
                f,
                "invalid moon map resolution {res} (must be a power of two in {MOON_MAP_MIN_RES}..={MOON_MAP_MAX_RES})"
            ),
            Self::LengthMismatch { expected, actual } => {
                write!(
                    f,
                    "moon map texel length mismatch: expected {expected}, got {actual}"
                )
            }
        }
    }
}

impl std::error::Error for MoonMapError {}

/// Mipmapped orthographic near-side lunar hemisphere storing `(albedo_u8, height_u8)` texels
/// from `base_res` down to `16` (`2` texels packed per `u32` word, ADR-0148).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoonMap {
    base_res: u32,
    mip_count: u32,
    packed_mips: Vec<u32>,
}

impl MoonMap {
    /// Decodes the embedded `256 x 256` NASA LRO WAC/LOLA near-side Earth Moon map (`5` mips
    /// `256..16` = `43,648` `u32` words / `174,592 B` GPU storage), verifying its `MLRO` v1
    /// header and FNV-1a32 payload checksum.
    pub fn earth() -> Self {
        assert!(
            EARTH_LRO_BYTES.len() >= MLRO_HEADER_BYTES,
            "embedded moon_lro_256.bin truncated"
        );
        assert_eq!(
            &EARTH_LRO_BYTES[0..4],
            MLRO_MAGIC,
            "embedded moon_lro_256.bin bad magic"
        );
        assert_eq!(
            EARTH_LRO_BYTES[4], MLRO_VERSION,
            "embedded moon_lro_256.bin unsupported version"
        );
        let res = u32::from(u16::from_le_bytes([EARTH_LRO_BYTES[6], EARTH_LRO_BYTES[7]]));
        let want_hash = u32::from_le_bytes([
            EARTH_LRO_BYTES[8],
            EARTH_LRO_BYTES[9],
            EARTH_LRO_BYTES[10],
            EARTH_LRO_BYTES[11],
        ]);
        let payload = &EARTH_LRO_BYTES[MLRO_HEADER_BYTES..];
        let expected_bytes = (res as usize) * (res as usize) * 2;
        assert_eq!(
            payload.len(),
            expected_bytes,
            "embedded moon_lro_256.bin payload length mismatch"
        );
        let got_hash = fnv1a32(payload);
        assert_eq!(
            got_hash, want_hash,
            "embedded moon_lro_256.bin FNV-1a32 checksum mismatch"
        );
        let mut texels = Vec::with_capacity((res as usize) * (res as usize));
        for pair in payload.chunks_exact(2) {
            texels.push([pair[0], pair[1]]);
        }
        Self::from_orthographic(res, &texels).expect("embedded moon_lro_256.bin is valid")
    }

    /// Synthesizes a deterministic `256 x 256` procedural cratered basin-and-ray lunar
    /// hemisphere from `seed` using integer/fixed-point arithmetic (bit-identical across
    /// platforms and distinct across seeds).
    pub fn generate(seed: u32) -> Self {
        const RES: u32 = 256;
        let mut state = seed ^ 0x9e37_79b9;
        let mut next_u32 = || -> u32 {
            state = state.wrapping_add(0x9e37_79b9);
            let mut z = state;
            z = (z ^ (z >> 16)).wrapping_mul(0x85eb_ca6b);
            z = (z ^ (z >> 13)).wrapping_mul(0xc2b2_ae35);
            z ^ (z >> 16)
        };

        // 28 deterministic circular impact craters: (cx_q12, cy_q12, rad_q12, depth_q8, ray_mask).
        let mut craters = [(0i32, 0i32, 0i32, 0i32, 0u32); 28];
        for (i, c) in craters.iter_mut().enumerate() {
            let rx = ((next_u32() & 0x1fff) as i32) - 4096; // [-4096, 4095] in Q12
            let ry = ((next_u32() & 0x1fff) as i32) - 4096;
            let rad = if i < 6 {
                650 + (next_u32() % 900) as i32
            } else if i < 16 {
                260 + (next_u32() % 420) as i32
            } else {
                120 + (next_u32() % 180) as i32
            };
            let depth = 24 + (next_u32() % 44) as i32;
            let rays = if i < 3 { next_u32() | 1 } else { 0 };
            *c = (rx, ry, rad, depth, rays);
        }

        let mut texels = vec![[0u8; 2]; (RES * RES) as usize];
        let noise_seed = next_u32();
        for iy in 0..RES {
            let dy_q12 = 4096 - (((iy as i32) * 2 + 1) * 4096) / (RES as i32);
            for ix in 0..RES {
                let dx_q12 = (((ix as i32) * 2 + 1) * 4096) / (RES as i32) - 4096;
                // Clamp coordinates radially onto the unit disc so corners bleed limb values.
                let r2 = (i64::from(dx_q12) * i64::from(dx_q12)
                    + i64::from(dy_q12) * i64::from(dy_q12))
                    >> 12;
                let (ux, uy) = if r2 > 4096 {
                    let r = isqrt_u64((r2 as u64) << 12).max(1) as i64;
                    (
                        ((i64::from(dx_q12) << 12) / r) as i32,
                        ((i64::from(dy_q12) << 12) / r) as i32,
                    )
                } else {
                    (dx_q12, dy_q12)
                };

                // Multi-octave integer value noise for mare basins vs highlands.
                let n0 = int_vnoise2(ux, uy, 1024, noise_seed);
                let n1 = int_vnoise2(ux, uy, 512, noise_seed.wrapping_add(17));
                let n2 = int_vnoise2(ux, uy, 256, noise_seed.wrapping_add(53));
                let n3 = int_vnoise2(ux, uy, 128, noise_seed.wrapping_add(97));
                let fbm = (n0 * 5 + n1 * 3 + n2 * 2 + n3) / 11; // 0..255

                // Maria sit in low-fbm basins; highlands sit brighter and higher.
                let basin = (fbm - 92).clamp(0, 120);
                let mut alb = 46 + (basin * 135) / 120 + (n2 - 128) / 8;
                let mut h = 72 + (basin * 110) / 120 + (n1 - 128) / 6;

                // Apply circular impact craters: depressed bowl, raised rim, and ejecta rays.
                for &(cx, cy, rad, depth, rays) in &craters {
                    let ox = ux - cx;
                    let oy = uy - cy;
                    if ox.abs() > rad * 3 || oy.abs() > rad * 3 {
                        continue;
                    }
                    let d2 = i64::from(ox) * i64::from(ox) + i64::from(oy) * i64::from(oy);
                    let dist = isqrt_u64(d2 as u64) as i32;
                    if dist < rad {
                        // Parabolic bowl floor + subtle raised inner wall.
                        let t = (dist * 256) / rad.max(1); // 0..255
                        let bowl = (256 * 256 - t * t) >> 8; // 256 at center -> 0 at rim
                        h -= (depth * bowl) >> 8;
                        alb -= (depth * bowl) >> 10;
                    } else if dist < (rad * 3) / 2 {
                        // Raised crater rim falling off cleanly outside `rad`.
                        let rim_w = (rad / 2).max(1);
                        let t = 256 - (((dist - rad) * 256) / rim_w).clamp(0, 256);
                        h += (depth * t) >> 9;
                        alb += (depth * t) >> 9;
                    }
                    if rays != 0 && dist > rad / 2 && dist < rad * 3 {
                        // Deterministic angular ray spokes from `(ox, oy)`.
                        let ang_hash = ray_spoke(ox, oy, rays);
                        let falloff =
                            256 - (((dist - rad / 2) * 256) / ((rad * 5) / 2)).clamp(0, 256);
                        alb += ((ang_hash * falloff) >> 10).min(64);
                    }
                }

                texels[(iy * RES + ix) as usize] =
                    [alb.clamp(24, 248) as u8, h.clamp(0, 255) as u8];
            }
        }
        Self::from_orthographic(RES, &texels).expect("procedural 256x256 moon map is valid")
    }

    /// Builds a mipmapped [`MoonMap`] from a row-major `res x res` orthographic `[albedo_u8, height_u8]`
    /// grid (`res` must be a power of two in `16..=512`, `y = 0` north, `x = 0` west).
    pub fn from_orthographic(res: u32, texels: &[[u8; 2]]) -> Result<Self, MoonMapError> {
        if !(MOON_MAP_MIN_RES..=MOON_MAP_MAX_RES).contains(&res) || !res.is_power_of_two() {
            return Err(MoonMapError::InvalidResolution { res });
        }
        let expected = (res as usize) * (res as usize);
        if texels.len() != expected {
            return Err(MoonMapError::LengthMismatch {
                expected,
                actual: texels.len(),
            });
        }
        let mip_count = res.trailing_zeros() - MOON_MAP_MIN_RES.trailing_zeros() + 1;
        let total_words = (2 * (res * res - 64)) / 3;
        let mut packed_mips = Vec::with_capacity(total_words as usize);

        let mut cur_res = res as usize;
        let mut cur: Vec<[u8; 2]> = texels.to_vec();
        for mip in 0..mip_count {
            for pair in cur.chunks_exact(2) {
                let lo = u32::from(pair[0][0]) | (u32::from(pair[0][1]) << 8);
                let hi = u32::from(pair[1][0]) | (u32::from(pair[1][1]) << 8);
                packed_mips.push(lo | (hi << 16));
            }
            if mip + 1 < mip_count {
                let next_res = cur_res / 2;
                let mut next = vec![[0u8; 2]; next_res * next_res];
                for y in 0..next_res {
                    let y0 = y * 2;
                    for x in 0..next_res {
                        let x0 = x * 2;
                        let p00 = cur[y0 * cur_res + x0];
                        let p10 = cur[y0 * cur_res + x0 + 1];
                        let p01 = cur[(y0 + 1) * cur_res + x0];
                        let p11 = cur[(y0 + 1) * cur_res + x0 + 1];
                        let a = ((u16::from(p00[0])
                            + u16::from(p10[0])
                            + u16::from(p01[0])
                            + u16::from(p11[0])
                            + 2)
                            >> 2) as u8;
                        let h = ((u16::from(p00[1])
                            + u16::from(p10[1])
                            + u16::from(p01[1])
                            + u16::from(p11[1])
                            + 2)
                            >> 2) as u8;
                        next[y * next_res + x] = [a, h];
                    }
                }
                cur = next;
                cur_res = next_res;
            }
        }
        debug_assert_eq!(packed_mips.len(), total_words as usize);
        Ok(Self {
            base_res: res,
            mip_count,
            packed_mips,
        })
    }

    /// Base (mip 0) orthographic edge resolution in texels (`16..=512`, power of two).
    pub fn resolution(&self) -> u32 {
        self.base_res
    }

    /// Number of mip levels stored from [`Self::resolution`] down to `16` inclusive.
    pub fn mip_count(&self) -> u32 {
        self.mip_count
    }

    /// Packed 2-texel-per-word mip pyramid uploaded into `night_data` (`@group(2) @binding(17)`).
    pub(crate) fn packed_words(&self) -> &[u32] {
        &self.packed_mips
    }
}

fn fnv1a32(bytes: &[u8]) -> u32 {
    let mut h = 0x811c_9dc5_u32;
    for &b in bytes {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = 1u64 << ((64 - n.leading_zeros()).div_ceil(2));
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

fn hash2(x: i32, y: i32, seed: u32) -> i32 {
    let mut h = seed ^ (x as u32).wrapping_mul(0x27d4_eb2d) ^ (y as u32).wrapping_mul(0x1656_67b1);
    h = (h ^ (h >> 15)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    ((h ^ (h >> 16)) & 0xff) as i32
}

/// Bilinear integer value noise in `0..=255` over Q12 coordinates at integer cell size `step`.
fn int_vnoise2(x: i32, y: i32, step: i32, seed: u32) -> i32 {
    let ix = x.div_euclid(step);
    let iy = y.div_euclid(step);
    let fx = (x.rem_euclid(step) * 256) / step;
    let fy = (y.rem_euclid(step) * 256) / step;
    // Cubic smoothstep in Q8: t * t * (3 - 2t)
    let sx = (fx * fx * (768 - 2 * fx)) >> 16;
    let sy = (fy * fy * (768 - 2 * fy)) >> 16;
    let n00 = hash2(ix, iy, seed);
    let n10 = hash2(ix + 1, iy, seed);
    let n01 = hash2(ix, iy + 1, seed);
    let n11 = hash2(ix + 1, iy + 1, seed);
    let nx0 = n00 + (((n10 - n00) * sx) >> 8);
    let nx1 = n01 + (((n11 - n01) * sx) >> 8);
    nx0 + (((nx1 - nx0) * sy) >> 8)
}

/// Deterministic integer spoke intensity (`0..255`) around `(ox, oy)` for bright ejecta rays.
fn ray_spoke(ox: i32, oy: i32, seed: u32) -> i32 {
    let ax = ox.abs();
    let ay = oy.abs();
    let denom = (ax + ay).max(1);
    // Octant-ordered coarse angle bucket in `0..128`.
    let q = (ox >= 0) as i32 * 2 + (oy >= 0) as i32;
    let frac = if ax >= ay {
        (ay * 16) / denom
    } else {
        32 - (ax * 16) / denom
    };
    let bin = (q * 32 + frac) & 127;
    let v0 = hash2(bin >> 2, (seed & 0xff) as i32, seed);
    let v1 = hash2(((bin >> 2) + 1) & 31, (seed & 0xff) as i32, seed);
    let t = (bin & 3) * 64;
    let v = v0 + (((v1 - v0) * t) >> 8);
    (v - 150).max(0) * 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earth_decodes_embedded_lro_asset_with_exact_mips_and_quadrant_order() {
        assert!(
            EARTH_LRO_BYTES.len() <= 131_088,
            "moon_lro_256.bin exceeded 131,088 B budget: {}",
            EARTH_LRO_BYTES.len()
        );
        let map = MoonMap::earth();
        assert_eq!(map.resolution(), 256);
        assert_eq!(map.mip_count(), 5);
        assert_eq!(map.packed_words().len(), 43_648);
        assert_eq!(map.packed_words().len() * 4, 174_592);

        // Verify near-side quadrant luminance ordering on mip 0:
        // NW (Procellarum/Imbrium) < NE (Serenitatis/Crisium) < SW (Tycho/Nubium) < SE (Highlands).
        let mut quad_sum = [0u64; 4];
        let mut quad_cnt = [0u64; 4];
        for iy in 0..256usize {
            let cy = 1.0 - ((iy as f64 + 0.5) / 256.0) * 2.0;
            for ix in 0..256usize {
                let cx = ((ix as f64 + 0.5) / 256.0) * 2.0 - 1.0;
                if cx * cx + cy * cy > 0.85 * 0.85 {
                    continue;
                }
                let idx = iy * 256 + ix;
                let word = map.packed_words()[idx >> 1];
                let packed = (word >> ((idx & 1) * 16)) & 0xffff;
                let albedo = packed & 0xff;
                let qi = usize::from(cy < 0.0) * 2 + usize::from(cx >= 0.0);
                quad_sum[qi] += u64::from(albedo);
                quad_cnt[qi] += 1;
            }
        }
        let q: [f64; 4] = std::array::from_fn(|i| quad_sum[i] as f64 / quad_cnt[i] as f64);
        assert!(
            q[0] < q[1] && q[1] < q[2] && q[2] < q[3],
            "expected NW < NE < SW < SE lunar quadrant albedo order, got {q:?}"
        );
    }

    #[test]
    fn generate_is_deterministic_and_distinct_across_seeds() {
        let a = MoonMap::generate(42);
        let b = MoonMap::generate(42);
        let c = MoonMap::generate(99);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.resolution(), 256);
        assert_eq!(a.mip_count(), 5);
        assert_eq!(a.packed_words().len(), 43_648);
    }

    #[test]
    fn from_orthographic_validates_resolution_and_length() {
        for bad in [0, 8, 12, 24, 100, 255, 513, 1024] {
            assert_eq!(
                MoonMap::from_orthographic(bad, &[]),
                Err(MoonMapError::InvalidResolution { res: bad }),
                "res={bad}"
            );
        }
        assert_eq!(
            MoonMap::from_orthographic(16, &[[128, 128]; 10]),
            Err(MoonMapError::LengthMismatch {
                expected: 256,
                actual: 10,
            })
        );
        for (res, want_mips, want_words) in [
            (16, 1, 128),
            (32, 2, 640),
            (64, 3, 2_688),
            (128, 4, 10_880),
            (256, 5, 43_648),
            (512, 6, 174_720),
        ] {
            let texels = vec![[100u8, 200u8]; (res * res) as usize];
            let m = MoonMap::from_orthographic(res, &texels).expect("valid");
            assert_eq!(m.resolution(), res);
            assert_eq!(m.mip_count(), want_mips);
            assert_eq!(m.packed_words().len(), want_words);
        }
    }
}
