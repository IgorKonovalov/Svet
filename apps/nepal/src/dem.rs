//! Public-domain Upper Khumbu NASADEM_HGT v001 elevation tile decoder and outer-skirt
//! continuation (`Plan 0203`, `ADR-0142`).
//!
//! Pure integer / fixed-point math (`0` floats, `0` `HashMap`, `0` wall clock).

use std::sync::{Arc, OnceLock};

use svet_world::noise::GradientNoise;

/// Voxel `z = 0` corresponds to `4,000 m` ASL (`Sky::base_altitude_m = 4000.0`).
pub const DATUM_ASL_M: i32 = 4_000;
/// `30.0 m` per DEM post at `10 cm` voxels.
pub const POST_STEP_VOXELS: i32 = 300;
/// `576 x 576` posts = `17.28 x 17.28 km` Upper Khumbu core massif.
pub const DEM_SIDE: usize = 576;
/// Post index mapped to world voxel `(0, 0)`.
pub const GRID_ORIGIN_POST: i32 = 288;
/// Named camera shots supported by `--source nepal --shot <name>`.
pub const SHOT_NAMES: [&str; 4] = ["tarn", "amadablam", "glacier", "summit"];

/// Committed planar-predicted Golomb-Rice delta-packed NASADEM_HGT v001 Upper Khumbu tile.
pub const KHUMBU_DEM_BYTES: &[u8] = include_bytes!("../assets/khumbu_dem.bin");

/// Block min/max pyramid side (`64 x 64` blocks of `9 x 9` posts = `270 m` per block).
const BLOCK_POSTS: usize = 9;
const BLOCK_SIDE: usize = DEM_SIDE / BLOCK_POSTS;
const _: () = assert!(BLOCK_SIDE * BLOCK_POSTS == DEM_SIDE);

/// Outer continuation conservative elevation clamp in metres ASL.
pub const OUTER_MIN_M: i32 = 3_200;
pub const OUTER_MAX_M: i32 = 8_800;

const OUTER_BIG_SALT: u64 = 0x4E45_5041_4C5F_4249;
const OUTER_MED_SALT: u64 = 0x4E45_5041_4C5F_4D45;

/// Decoded `576 x 576` Upper Khumbu elevation tile (in metres ASL) with a `64 x 64` block
/// min/max pyramid for `O(1)` analytical `footprint_z_bounds`.
#[derive(Clone, Debug)]
pub struct DemGrid {
    heights_m: Arc<[i16]>,
    block_min_m: Arc<[i16]>,
    block_max_m: Arc<[i16]>,
    min_m: i16,
    max_m: i16,
    fnv1a: u32,
}

static SHARED_DEM: OnceLock<DemGrid> = OnceLock::new();

impl DemGrid {
    /// Returns a cheaply cloned handle to the shared decoded Khumbu DEM (`~664 KiB` RAM).
    pub fn shared() -> Self {
        SHARED_DEM
            .get_or_init(|| {
                Self::decode(KHUMBU_DEM_BYTES)
                    .unwrap_or_else(|e| panic!("khumbu_dem.bin decode failed: {e}"))
            })
            .clone()
    }

    /// Decodes a `KDEM` v1 planar-predicted Golomb-Rice binary buffer into a `576 x 576` grid.
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() < 20 || &bytes[0..4] != b"KDEM" {
            return Err("invalid KDEM header");
        }
        let ver = bytes[4];
        let k = u32::from(bytes[5]);
        let side = usize::from(u16::from_le_bytes([bytes[6], bytes[7]]));
        let datum = i32::from(i16::from_le_bytes([bytes[8], bytes[9]]));
        let step = i32::from(u16::from_le_bytes([bytes[10], bytes[11]]));
        let min_hdr = i16::from_le_bytes([bytes[12], bytes[13]]);
        let max_hdr = i16::from_le_bytes([bytes[14], bytes[15]]);
        let want_hash = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        if ver != 1 || side != DEM_SIDE || step != POST_STEP_VOXELS || k > 12 {
            return Err("unsupported KDEM parameters");
        }

        let mut grid = vec![0i16; side * side];
        let mut reader = BitReader::new(&bytes[20..]);
        let mut min_m = i16::MAX;
        let mut max_m = i16::MIN;

        for y in 0..side {
            let row = y * side;
            let prev_row = y.saturating_sub(1) * side;
            // x = 0
            {
                let u = reader.read_rice(k)?;
                let d = ((u >> 1) as i32) ^ -((u & 1) as i32);
                let pred = if y > 0 {
                    i32::from(grid[prev_row])
                } else {
                    datum
                };
                let val = pred.wrapping_add(d) as i16;
                grid[row] = val;
                min_m = min_m.min(val);
                max_m = max_m.max(val);
            }
            if y == 0 {
                let mut left = i32::from(grid[0]);
                for slot in &mut grid[1..side] {
                    let u = reader.read_rice(k)?;
                    let d = ((u >> 1) as i32) ^ -((u & 1) as i32);
                    left = left.wrapping_add(d);
                    let val = left as i16;
                    *slot = val;
                    min_m = min_m.min(val);
                    max_m = max_m.max(val);
                }
            } else {
                let mut left = i32::from(grid[row]);
                let mut top_left = i32::from(grid[prev_row]);
                for x in 1..side {
                    let u = reader.read_rice(k)?;
                    let d = ((u >> 1) as i32) ^ -((u & 1) as i32);
                    let top = i32::from(grid[prev_row + x]);
                    let val_i32 = left
                        .wrapping_add(top)
                        .wrapping_sub(top_left)
                        .wrapping_add(d);
                    let val = val_i32 as i16;
                    grid[row + x] = val;
                    left = val_i32;
                    top_left = top;
                    min_m = min_m.min(val);
                    max_m = max_m.max(val);
                }
            }
        }

        let got_hash = fnv1a_32(&grid);
        if got_hash != want_hash || min_m != min_hdr || max_m != max_hdr {
            return Err("KDEM integrity check failed");
        }

        let (block_min_m, block_max_m) = build_block_pyramid(&grid);
        Ok(Self {
            heights_m: Arc::from(grid),
            block_min_m: Arc::from(block_min_m),
            block_max_m: Arc::from(block_max_m),
            min_m,
            max_m,
            fnv1a: got_hash,
        })
    }

    /// Raw decoded `576 x 576` post slice in metres ASL (row-major, `+y` north).
    #[inline]
    pub fn posts_m(&self) -> &[i16] {
        &self.heights_m
    }

    /// Minimum elevation in metres ASL inside the `576 x 576` core tile.
    #[inline]
    pub const fn min_m(&self) -> i16 {
        self.min_m
    }

    /// Maximum elevation in metres ASL inside the `576 x 576` core tile.
    #[inline]
    pub const fn max_m(&self) -> i16 {
        self.max_m
    }

    /// Deterministic FNV-1a 32-bit digest of the decoded `576 x 576` `i16` posts.
    #[inline]
    pub const fn fnv1a(&self) -> u32 {
        self.fnv1a
    }

    /// Unchecked in-bounds post elevation in metres ASL (`0..576`).
    #[inline]
    pub fn raw_m(&self, ix: i32, iy: i32) -> i32 {
        let x = ix.clamp(0, DEM_SIDE as i32 - 1) as usize;
        let y = iy.clamp(0, DEM_SIDE as i32 - 1) as usize;
        i32::from(self.heights_m[y * DEM_SIDE + x])
    }

    /// Elevation in metres ASL at any integer post `(ix, iy)`: exact NASADEM inside `0..576`,
    /// smoothly continued into surrounding Himalayan massifs past the `17.28 km` core out to
    /// `+-22 km` and beyond.
    #[inline]
    pub fn post_m(&self, ix: i32, iy: i32) -> i32 {
        let max_i = DEM_SIDE as i32 - 1;
        if (0..=max_i).contains(&ix) && (0..=max_i).contains(&iy) {
            return i32::from(self.heights_m[iy as usize * DEM_SIDE + ix as usize]);
        }
        self.outer_post_m(ix, iy)
    }

    /// Smooth outer Himalayan massif continuation past the `576 x 576` core boundary.
    fn outer_post_m(&self, ix: i32, iy: i32) -> i32 {
        let max_i = DEM_SIDE as i32 - 1;
        let cx = ix.clamp(0, max_i);
        let cy = iy.clamp(0, max_i);
        let edge_m = self.raw_m(cx, cy);

        let sx = if ix < 0 {
            ((self.raw_m(0, cy) - self.raw_m(4, cy)) / 4).clamp(-10, 10)
        } else if ix > max_i {
            ((self.raw_m(max_i, cy) - self.raw_m(max_i - 4, cy)) / 4).clamp(-10, 10)
        } else {
            0
        };
        let sy = if iy < 0 {
            ((self.raw_m(cx, 0) - self.raw_m(cx, 4)) / 4).clamp(-10, 10)
        } else if iy > max_i {
            ((self.raw_m(cx, max_i) - self.raw_m(cx, max_i - 4)) / 4).clamp(-10, 10)
        } else {
            0
        };

        let dx = ix - cx;
        let dy = iy - cy;
        let d2 = i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy);
        let dist = d2.isqrt() as i32;
        let proj = edge_m + (sx * dx.abs().min(24) + sy * dy.abs().min(24)) / (1 + dist / 16);

        // Dramatic outer Himalayan massif field: domain-warped pyramidal massifs (`7.7 km`
        // primary + `3.8 km` secondary arêtes, `40-52 deg` natural peak slopes) separated by
        // deep glacial valleys (`3,300..8,350 m` ASL) — monumental relief with zero spiky needles.
        let wx = GradientNoise::new(OUTER_BIG_SALT ^ 0x11, 8)
            .sample2([ix, iy])
            .value;
        let wy = GradientNoise::new(OUTER_BIG_SALT ^ 0x22, 8)
            .sample2([ix + 409, iy - 271])
            .value;
        let qx = ix + ((wx * 56) >> 15);
        let qy = iy + ((wy * 56) >> 15);

        let n_big = GradientNoise::new(OUTER_BIG_SALT, 8)
            .sample2([qx, qy])
            .value;
        let n_med = GradientNoise::new(OUTER_MED_SALT, 7)
            .sample2([qx + (qy >> 2), qy - (qx >> 2)])
            .value;
        let n_shoulder = GradientNoise::new(OUTER_MED_SALT ^ 0x33, 6)
            .sample2([qx, qy])
            .value;

        // Ridged folding on broad Himalayan wavelengths yields steep concave glacial troughs
        // and clean pyramidal peaks matching Ama Dablam and Lhotse silhouettes.
        let r_big = 32_768 - n_big.abs();
        let sharp_big = (i64::from(r_big) * i64::from(r_big)) >> 15;
        let r_med = 32_768 - n_med.abs();
        let sharp_med = (i64::from(r_med) * i64::from(r_med)) >> 15;
        let r_shoulder = 32_768 - n_shoulder.abs();

        // Regional macro massif envelope: towering 7,500-8,350 m Makalu/Everest/Cho Oyu flanks on
        // the north/east and deep 3,400 m Dudh Koshi gorge cutting south-west.
        let regional = 3_750
            + ((iy - GRID_ORIGIN_POST).clamp(-600, 600) * 7) / 4
            + ((ix - GRID_ORIGIN_POST).clamp(-600, 600) * 4) / 4;
        let ridge_m = ((sharp_big * 2_650) >> 15) as i32
            + ((sharp_med * 1_050) >> 15) as i32
            + ((r_shoulder * 280) >> 15);
        let outer_m = (regional + ridge_m).clamp(3_300, 8_350);

        // Smooth rational blend: 0% at border, 50% at 32 posts (~960 m), >95% by 4.5 km.
        let w_q12 = (d2 * 4_096) / (d2 + 1_024);
        let blended = (i64::from(proj) * (4_096 - w_q12) + i64::from(outer_m) * w_q12) >> 12;
        (blended as i32).clamp(OUTER_MIN_M, OUTER_MAX_M)
    }

    /// Converts metres ASL to voxel `z` relative to [`DATUM_ASL_M`] (`10 cm` voxels).
    #[inline]
    pub const fn m_to_vox(m: i32) -> i32 {
        (m - DATUM_ASL_M) * 10
    }

    /// Conservative `(z_lo_vox, z_hi_vox)` bounds of the monotonic bicubic DEM over world
    /// voxel rectangle `lo_xy..=hi_xy`.
    ///
    /// Because monotonic Catmull-Rom Hermite interpolation stays strictly within the `[min, max]`
    /// of the covering cell posts, scanning the exact covered posts (or `64 x 64` block pyramid
    /// for wide footprints) yields razor-tight bounds in `O(1)`.
    pub fn footprint_z_bounds(&self, lo_xy: [i32; 2], hi_xy: [i32; 2]) -> (i32, i32) {
        let p_lo = lo_xy.map(world_vox_to_post_floor);
        let p_hi = hi_xy.map(|v| world_vox_to_post_floor(v) + 1);
        let max_i = DEM_SIDE as i32 - 1;

        let inside_core = p_lo[0] >= 0 && p_lo[1] >= 0 && p_hi[0] <= max_i && p_hi[1] <= max_i;
        if !inside_core {
            let mut lo_m = OUTER_MAX_M;
            let mut hi_m = OUTER_MIN_M;
            // Small outer footprints scan exact posts directly so air/deep-rock early-outs work
            // outside the core too; wide footprints fall back to outer conservative envelope.
            let span_x = p_hi[0] - p_lo[0];
            let span_y = p_hi[1] - p_lo[1];
            if span_x <= 8 && span_y <= 8 {
                for iy in p_lo[1]..=p_hi[1] {
                    for ix in p_lo[0]..=p_hi[0] {
                        let m = self.post_m(ix, iy);
                        lo_m = lo_m.min(m);
                        hi_m = hi_m.max(m);
                    }
                }
                return (Self::m_to_vox(lo_m) - 10, Self::m_to_vox(hi_m) + 10);
            }
            return (Self::m_to_vox(OUTER_MIN_M), Self::m_to_vox(OUTER_MAX_M));
        }

        let span_x = p_hi[0] - p_lo[0];
        let span_y = p_hi[1] - p_lo[1];
        let mut lo_m = i32::MAX;
        let mut hi_m = i32::MIN;
        if span_x <= 8 && span_y <= 8 {
            for iy in p_lo[1]..=p_hi[1] {
                let row = iy as usize * DEM_SIDE;
                for ix in p_lo[0]..=p_hi[0] {
                    let m = i32::from(self.heights_m[row + ix as usize]);
                    lo_m = lo_m.min(m);
                    hi_m = hi_m.max(m);
                }
            }
        } else {
            let bx0 = (p_lo[0] as usize) / BLOCK_POSTS;
            let by0 = (p_lo[1] as usize) / BLOCK_POSTS;
            let bx1 = (p_hi[0] as usize) / BLOCK_POSTS;
            let by1 = (p_hi[1] as usize) / BLOCK_POSTS;
            for by in by0..=by1 {
                let row = by * BLOCK_SIDE;
                for bx in bx0..=bx1 {
                    lo_m = lo_m.min(i32::from(self.block_min_m[row + bx]));
                    hi_m = hi_m.max(i32::from(self.block_max_m[row + bx]));
                }
            }
        }
        (Self::m_to_vox(lo_m) - 10, Self::m_to_vox(hi_m) + 10)
    }
}

/// Floor integer post index containing world voxel coordinate `v` (`post 288` at `v = 0`).
#[inline]
pub const fn world_vox_to_post_floor(v: i32) -> i32 {
    let shifted = v + GRID_ORIGIN_POST * POST_STEP_VOXELS;
    shifted.div_euclid(POST_STEP_VOXELS)
}

/// Converts post index `(ix, iy)` to world voxel `(x, y)`.
#[inline]
pub const fn post_to_world_vox(ix: i32, iy: i32) -> [i32; 2] {
    [
        (ix - GRID_ORIGIN_POST) * POST_STEP_VOXELS,
        (iy - GRID_ORIGIN_POST) * POST_STEP_VOXELS,
    ]
}

fn build_block_pyramid(grid: &[i16]) -> (Vec<i16>, Vec<i16>) {
    let mut bmin = vec![i16::MAX; BLOCK_SIDE * BLOCK_SIDE];
    let mut bmax = vec![i16::MIN; BLOCK_SIDE * BLOCK_SIDE];
    for by in 0..BLOCK_SIDE {
        for bx in 0..BLOCK_SIDE {
            let mut lo = i16::MAX;
            let mut hi = i16::MIN;
            for dy in 0..BLOCK_POSTS {
                let row = (by * BLOCK_POSTS + dy) * DEM_SIDE + bx * BLOCK_POSTS;
                for dx in 0..BLOCK_POSTS {
                    let v = grid[row + dx];
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            let idx = by * BLOCK_SIDE + bx;
            bmin[idx] = lo;
            bmax[idx] = hi;
        }
    }
    (bmin, bmax)
}

fn fnv1a_32(grid: &[i16]) -> u32 {
    let mut h = 0x811c_9dc5u32;
    for &v in grid {
        let [lo, hi] = v.to_le_bytes();
        h = (h ^ u32::from(lo)).wrapping_mul(0x0100_0193);
        h = (h ^ u32::from(hi)).wrapping_mul(0x0100_0193);
    }
    h
}

/// Fast LSB-first `u64`-buffered Golomb-Rice bitstream reader.
struct BitReader<'a> {
    bytes: &'a [u8],
    pos: usize,
    buf: u64,
    bits: u32,
}

impl<'a> BitReader<'a> {
    #[inline]
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pos: 0,
            buf: 0,
            bits: 0,
        }
    }

    #[inline]
    fn refill(&mut self) {
        if self.pos + 8 <= self.bytes.len() && self.bits < 56 {
            let word = u64::from_le_bytes(
                self.bytes[self.pos..self.pos + 8]
                    .try_into()
                    .expect("8 bytes checked"),
            );
            self.buf |= word << self.bits;
            let bytes_added = ((64 - self.bits) >> 3) as usize;
            self.pos += bytes_added;
            self.bits += (bytes_added as u32) << 3;
            return;
        }
        while self.bits <= 56 && self.pos < self.bytes.len() {
            self.buf |= u64::from(self.bytes[self.pos]) << self.bits;
            self.pos += 1;
            self.bits += 8;
        }
    }

    #[inline]
    fn read_rice(&mut self, k: u32) -> Result<u32, &'static str> {
        let mut q = 0u32;
        loop {
            if self.bits < 32 {
                self.refill();
            }
            if self.bits == 0 {
                return Err("truncated KDEM bitstream");
            }
            let tz = self.buf.trailing_zeros().min(self.bits);
            if tz < self.bits {
                q += tz;
                if q > 65_536 {
                    return Err("corrupt KDEM residual");
                }
                let take = tz + 1;
                self.buf >>= take;
                self.bits -= take;
                break;
            }
            q += self.bits;
            if q > 65_536 {
                return Err("corrupt KDEM residual");
            }
            self.buf = 0;
            self.bits = 0;
        }
        if self.bits < k {
            self.refill();
        }
        if self.bits < k {
            return Err("truncated KDEM remainder");
        }
        let r = (self.buf & ((1u64 << k) - 1)) as u32;
        self.buf >>= k;
        self.bits -= k;
        Ok((q << k) | r)
    }
}
