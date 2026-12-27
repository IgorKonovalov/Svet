//! Palette bit-plane compression for non-uniform `8^3` prefab bricks (Plan 0191 Phase 1).
//!
//! Every class stores `mask: [u64; 8]` at words `1..9`, so write-mask reads never branch on
//! class:
//! - `FB_MASK`   (1 written material):   `[hdr(m0), mask[8]]`                         =   9 words (72 B)
//! - `FB_PLANE1` (2 written materials):  `[hdr(m0,m1), mask[8], p0[8]]`                =  17 words (136 B)
//! - `FB_PLANE2` (3..=4 materials):      `[hdr(n), mask[8], p0[8], p1[8], pal[1]]`     =  26 words (208 B)
//! - `FB_PLANE4` (5..=16 materials):     `[hdr(n), mask[8], p0..p3[32], pal[4]]`       =  45 words (360 B)
//! - `FB_WIDE`   (>16 materials):        `[hdr, mask[8], voxels[128]]`                 = 137 words (1096 B)

use crate::material::{AIR, MaterialId};
use crate::prefab::{BRICK_CELLS, FULL, PREFAB_BRICK_EDGE};

const FB_MASK: u64 = 0;
const FB_PLANE1: u64 = 1;
const FB_PLANE2: u64 = 2;
const FB_PLANE4: u64 = 3;
const FB_WIDE: u64 = 4;

/// Uncompressed scratch brick used while assembling a [`crate::Prefab`] before packing into
/// `full_words`. Cells outside the prefab box and masked-out cells are [`AIR`] and unwritten.
#[derive(Clone, Debug)]
pub(crate) struct RawBrick {
    pub(crate) voxels: [MaterialId; BRICK_CELLS],
    pub(crate) mask: [u64; 8],
}

/// Borrowed view of one palette-compressed non-uniform brick inside `Prefab::full_words`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FullBrickRef<'a>(pub(crate) &'a [u64]);

impl<'a> FullBrickRef<'a> {
    /// Write mask word for local layer `lz` (`0..8`), bit `lx + 8 * ly`.
    #[inline]
    pub(crate) fn mask_word(&self, lz: usize) -> u64 {
        self.0[1 + lz]
    }

    /// All eight write mask words.
    #[inline]
    pub(crate) fn mask(&self) -> &'a [u64] {
        &self.0[1..9]
    }

    /// Material of a written cell at layer `lz` (`0..8`) and bit `bit = lx + 8 * ly` (`0..64`).
    #[inline]
    pub(crate) fn material_at(&self, lz: usize, bit: usize) -> MaterialId {
        let h = self.0[0];
        match h & 0x7 {
            FB_MASK => ((h >> 16) & 0xFFFF) as MaterialId,
            FB_PLANE1 => {
                let idx = ((self.0[9 + lz] >> bit) & 1) as u32;
                ((h >> (16 + 16 * idx)) & 0xFFFF) as MaterialId
            }
            FB_PLANE2 => {
                let idx =
                    (((self.0[9 + lz] >> bit) & 1) | (((self.0[17 + lz] >> bit) & 1) << 1)) as u32;
                ((self.0[25] >> (16 * idx)) & 0xFFFF) as MaterialId
            }
            FB_PLANE4 => {
                let idx = (((self.0[9 + lz] >> bit) & 1)
                    | (((self.0[17 + lz] >> bit) & 1) << 1)
                    | (((self.0[25 + lz] >> bit) & 1) << 2)
                    | (((self.0[33 + lz] >> bit) & 1) << 3)) as usize;
                ((self.0[41 + idx / 4] >> (16 * (idx % 4))) & 0xFFFF) as MaterialId
            }
            _ => {
                let i = lz * 64 + bit;
                ((self.0[9 + i / 4] >> (16 * (i % 4))) & 0xFFFF) as MaterialId
            }
        }
    }

    /// `(material, written)` at brick-local `l` (each component in `0..8`).
    #[inline]
    pub(crate) fn get(&self, l: [u32; 3]) -> (MaterialId, bool) {
        let lz = l[2] as usize;
        let bit = (l[0] + PREFAB_BRICK_EDGE * l[1]) as usize;
        if (self.0[1 + lz] >> bit) & 1 == 0 {
            (AIR, false)
        } else {
            (self.material_at(lz, bit), true)
        }
    }

    /// Folds `len` (`1..=8`) voxels of brick row `(ly, lz)` directly into `fnv_state` (tracking
    /// deferred zero-byte runs in `zeros`), avoiding intermediate `[MaterialId; 8]` fills and
    /// `trailing_zeros` branches in [`crate::Prefab::id`].
    #[inline]
    pub(crate) fn hash_row_fnv(
        &self,
        ly: u32,
        lz: usize,
        len: usize,
        fnv_state: &mut u64,
        zeros: &mut u64,
        flush_zeros: impl FnOnce(&mut u64, u64),
    ) {
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let yshift = (ly * PREFAB_BRICK_EDGE) as usize;
        let row_bits = ((self.0[1 + lz] >> yshift) as u8) & (((1u16 << len) - 1) as u8);
        if row_bits == 0 {
            *zeros += 2 * len as u64;
            return;
        }
        let z_run = std::mem::take(zeros);
        if z_run > 0 {
            flush_zeros(fnv_state, z_run);
        }
        let h = self.0[0];
        let mut s = *fnv_state;
        match h & 0x7 {
            FB_MASK => {
                let m0 = (h >> 16) & 0xFFFF;
                let lo = m0 & 0xFF;
                let hi = m0 >> 8;
                for lx in 0..len {
                    if (row_bits >> lx) & 1 != 0 {
                        s = (s ^ lo).wrapping_mul(PRIME);
                        s = (s ^ hi).wrapping_mul(PRIME);
                    } else {
                        s = s.wrapping_mul(PRIME).wrapping_mul(PRIME);
                    }
                }
            }
            FB_PLANE1 => {
                let m0 = (h >> 16) & 0xFFFF;
                let m1 = (h >> 32) & 0xFFFF;
                let p0_row = (self.0[9 + lz] >> yshift) as u8;
                for lx in 0..len {
                    let m = if (row_bits >> lx) & 1 == 0 {
                        0u64
                    } else if (p0_row >> lx) & 1 == 0 {
                        m0
                    } else {
                        m1
                    };
                    s = (s ^ (m & 0xFF)).wrapping_mul(PRIME);
                    s = (s ^ (m >> 8)).wrapping_mul(PRIME);
                }
            }
            _ => {
                for lx in 0..len {
                    let m = if (row_bits >> lx) & 1 == 0 {
                        0u64
                    } else {
                        u64::from(self.material_at(lz, yshift + lx))
                    };
                    s = (s ^ (m & 0xFF)).wrapping_mul(PRIME);
                    s = (s ^ (m >> 8)).wrapping_mul(PRIME);
                }
            }
        }
        *fnv_state = s;
    }

    /// Visits every written voxel in this brick with `f(lx, ly, lz, material)`, hoisting the
    /// brick class switch outside the bit loop.
    #[inline]
    pub(crate) fn for_each_written(
        &self,
        z_len: usize,
        mut f: impl FnMut(u32, u32, u32, MaterialId),
    ) {
        let h = self.0[0];
        match h & 0x7 {
            FB_MASK => {
                let m0 = ((h >> 16) & 0xFFFF) as MaterialId;
                for lz in 0..z_len {
                    let mut bits = self.0[1 + lz];
                    while bits != 0 {
                        let bit = bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        f((bit & 7) as u32, (bit >> 3) as u32, lz as u32, m0);
                    }
                }
            }
            FB_PLANE1 => {
                let m0 = ((h >> 16) & 0xFFFF) as MaterialId;
                let m1 = ((h >> 32) & 0xFFFF) as MaterialId;
                for lz in 0..z_len {
                    let mut bits = self.0[1 + lz];
                    let p0 = self.0[9 + lz];
                    while bits != 0 {
                        let bit = bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        let mat = if (p0 >> bit) & 1 == 0 { m0 } else { m1 };
                        f((bit & 7) as u32, (bit >> 3) as u32, lz as u32, mat);
                    }
                }
            }
            _ => {
                for lz in 0..z_len {
                    let mut bits = self.0[1 + lz];
                    while bits != 0 {
                        let bit = bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        f(
                            (bit & 7) as u32,
                            (bit >> 3) as u32,
                            lz as u32,
                            self.material_at(lz, bit),
                        );
                    }
                }
            }
        }
    }

    /// Expands this packed brick back to its canonical 512-voxel + 8-mask-word form for wire
    /// encoding (`LOG_FORMAT` 3+).
    pub(crate) fn decode_into(&self, voxels: &mut [MaterialId; BRICK_CELLS], mask: &mut [u64; 8]) {
        mask.copy_from_slice(&self.0[1..9]);
        voxels.fill(AIR);
        for (lz, &m) in mask.iter().enumerate() {
            let mut bits = m;
            while bits != 0 {
                let b = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                voxels[lz * 64 + b] = self.material_at(lz, b);
            }
        }
    }
}

/// Packs canonical non-uniform `raw` into `out` and returns its starting word offset.
pub(crate) fn encode_full_brick(raw: &RawBrick, out: &mut Vec<u64>) -> u32 {
    let offset = u32::try_from(out.len()).expect("prefab full brick arena fits 31-bit offset");
    assert!(offset < FULL, "prefab full brick arena exceeded 2^31 words");

    // Fast single-pass path for 1–2 material bricks (the common case): builds `p0` while
    // discovering materials and falls through to the general palette path only on a 3rd material.
    let mut m0 = 0u16;
    let mut m1 = 0u16;
    let mut n = 0usize;
    let mut p0 = [0u64; 8];
    let mut overflow_z = 8usize;
    'fast: for (z, p0z) in p0.iter_mut().enumerate() {
        let mut bits = raw.mask[z];
        let base = z * 64;
        let mut plane = 0u64;
        while bits != 0 {
            let b = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let m = raw.voxels[base + b];
            if n == 0 {
                m0 = m;
                n = 1;
            } else if m == m0 {
                // bit stays 0 in p0
            } else if n == 1 {
                m1 = m;
                n = 2;
                plane |= 1u64 << b;
            } else if m == m1 {
                plane |= 1u64 << b;
            } else {
                overflow_z = z;
                break 'fast;
            }
        }
        *p0z = plane;
    }

    if overflow_z == 8 {
        debug_assert!(n >= 1, "non-uniform brick has at least one written voxel");
        if n == 1 {
            out.push(FB_MASK | (u64::from(m0) << 16));
            out.extend_from_slice(&raw.mask);
        } else {
            if m1 < m0 {
                std::mem::swap(&mut m0, &mut m1);
                for (z, p0z) in p0.iter_mut().enumerate() {
                    *p0z = raw.mask[z] & !*p0z;
                }
            }
            out.push(FB_PLANE1 | (u64::from(m0) << 16) | (u64::from(m1) << 32));
            out.extend_from_slice(&raw.mask);
            out.extend_from_slice(&p0);
        }
        return offset;
    }

    let mut pal = [0u16; 17];
    pal[0] = m0;
    pal[1] = m1;
    let mut n = 2usize;
    'collect: for z in overflow_z..8 {
        let mut bits = raw.mask[z];
        let base = z * 64;
        while bits != 0 {
            let b = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let m = raw.voxels[base + b];
            if !pal[..n].contains(&m) {
                if n == 16 {
                    n = 17;
                    break 'collect;
                }
                pal[n] = m;
                n += 1;
            }
        }
    }

    if n <= 16 {
        pal[..n].sort_unstable();
    }

    match n {
        3..=4 => {
            out.push(FB_PLANE2 | ((n as u64) << 8));
            out.extend_from_slice(&raw.mask);
            let mut p0 = [0u64; 8];
            let mut p1 = [0u64; 8];
            for z in 0..8 {
                let mut bits = raw.mask[z];
                while bits != 0 {
                    let b = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let m = raw.voxels[z * 64 + b];
                    let j = pal[..n].iter().position(|&x| x == m).expect("in palette");
                    if j & 1 != 0 {
                        p0[z] |= 1u64 << b;
                    }
                    if j & 2 != 0 {
                        p1[z] |= 1u64 << b;
                    }
                }
            }
            out.extend_from_slice(&p0);
            out.extend_from_slice(&p1);
            let mut pw = 0u64;
            for (j, &m) in pal[..n].iter().enumerate() {
                pw |= u64::from(m) << (16 * j);
            }
            out.push(pw);
        }
        5..=16 => {
            out.push(FB_PLANE4 | ((n as u64) << 8));
            out.extend_from_slice(&raw.mask);
            let mut planes = [[0u64; 8]; 4];
            for z in 0..8 {
                let mut bits = raw.mask[z];
                while bits != 0 {
                    let b = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let m = raw.voxels[z * 64 + b];
                    let j = pal[..n].binary_search(&m).expect("in sorted palette");
                    for (k, plane) in planes.iter_mut().enumerate() {
                        if (j >> k) & 1 != 0 {
                            plane[z] |= 1u64 << b;
                        }
                    }
                }
            }
            for plane in &planes {
                out.extend_from_slice(plane);
            }
            let mut pwords = [0u64; 4];
            for (j, &m) in pal[..n].iter().enumerate() {
                pwords[j / 4] |= u64::from(m) << (16 * (j % 4));
            }
            out.extend_from_slice(&pwords);
        }
        _ => {
            out.push(FB_WIDE);
            out.extend_from_slice(&raw.mask);
            for chunk in 0..128 {
                let base = chunk * 4;
                let mut w = 0u64;
                for r in 0..4 {
                    let i = base + r;
                    let m = if (raw.mask[i / 64] >> (i % 64)) & 1 != 0 {
                        raw.voxels[i]
                    } else {
                        AIR
                    };
                    w |= u64::from(m) << (16 * r);
                }
                out.push(w);
            }
        }
    }
    offset
}
