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

    /// Reads up to `len` (`1..=8`) voxels of brick row `(ly, lz)` into `out[..len]` (`AIR` where
    /// unwritten) and returns the row's low `len` write-mask bits.
    #[inline]
    pub(crate) fn row(&self, ly: u32, lz: u32, len: usize, out: &mut [MaterialId; 8]) -> u8 {
        let lz = lz as usize;
        let yshift = (ly * PREFAB_BRICK_EDGE) as usize;
        let row_bits = ((self.0[1 + lz] >> yshift) as u8) & (((1u16 << len) - 1) as u8);
        out[..len].fill(AIR);
        let mut bits = row_bits;
        while bits != 0 {
            let lx = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            out[lx] = self.material_at(lz, yshift + lx);
        }
        row_bits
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

    let mut pal = [0u16; 17];
    let mut n = 0usize;
    'collect: for z in 0..8 {
        let mut bits = raw.mask[z];
        while bits != 0 {
            let b = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let m = raw.voxels[z * 64 + b];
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
    debug_assert!(n >= 1, "non-uniform brick has at least one written voxel");

    if n <= 16 {
        pal[..n].sort_unstable();
    }

    match n {
        1 => {
            out.push(FB_MASK | (u64::from(pal[0]) << 16));
            out.extend_from_slice(&raw.mask);
        }
        2 => {
            out.push(FB_PLANE1 | (u64::from(pal[0]) << 16) | (u64::from(pal[1]) << 32));
            out.extend_from_slice(&raw.mask);
            let mut p0 = [0u64; 8];
            for (z, p0z) in p0.iter_mut().enumerate() {
                let mut bits = raw.mask[z];
                while bits != 0 {
                    let b = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    if raw.voxels[z * 64 + b] == pal[1] {
                        *p0z |= 1u64 << b;
                    }
                }
            }
            out.extend_from_slice(&p0);
        }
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
