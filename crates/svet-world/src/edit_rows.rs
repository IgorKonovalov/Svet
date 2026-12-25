//! Per-op cached voxel row spans over brick-row slabs, shared across chunks in `edit.rs`.

use crate::coords::{BRICK_EDGE, clip_box};
use crate::shape::{Shape, sphere_row_spans};

/// The span of every voxel row `(y, z)` of one op's voxel bounds `lo..=hi`, over the bounds'
/// whole `x` extent, each solved at most once per op: a sphere's all walked up front by
/// [`sphere_row_spans`], another shape's solved by [`Shape::row_span`] at its first use.
/// Rows are kept in slabs, one per brick row (fixed brick `y`, `z`) of the bounds, holding
/// only that brick row's rows inside the bounds: rows `ylo..=yhi` by `zlo..=zhi` (the brick
/// row clipped to the bounds) at `(y - ylo) + ny (z - zlo)`, at most 64 entries, empty as
/// `(1, 0)`. A slab is allocated when one of its rows is first asked for (the sphere's all
/// up front), so an op holds spans only for the brick rows it reaches: a long diagonal
/// capsule's bounds span a million rows, and it reaches a few thousand. The slabs share one
/// span arena, reserved up front for the bounds' rows (an address-space reservation: only
/// the reached slabs' rows are written), reached through a `u32` index per brick row. A
/// row's span is the same whichever chunk or brick asks: the inside centres of a row are one
/// interval within the bounds, and each brick clips it to its own `x` extent.
pub(crate) struct OpRows<'a> {
    shape: &'a Shape,
    lo: [i64; 3],
    hi: [i64; 3],
    /// The bounds' first brick `y` and `z`, and their brick-row count along `y`.
    by0: i64,
    bz0: i64,
    nby: i64,
    /// Per brick row `(by - by0) + nby (bz - bz0)`, its slab's place in `slabs`, or
    /// [`NO_SLAB`] before it is allocated.
    index: Vec<u32>,
    slabs: Vec<Slab>,
    /// Every allocated slab's rows, slab after slab.
    spans: Vec<(i64, i64)>,
    /// Span entries allocated so far: `spans.len()`, the rows of the reached brick rows
    /// inside the bounds (at most 64 per brick row).
    pub(crate) entries: usize,
}

/// [`OpRows::index`]'s mark of a brick row with no slab yet.
const NO_SLAB: u32 = u32::MAX;

/// One brick row's place in [`OpRows::spans`], and which of its rows are solved: bit `i`
/// for entry `i`; all set for a sphere's slabs, which are walked when allocated.
struct Slab {
    base: u32,
    solved: u64,
}

impl<'a> OpRows<'a> {
    pub(crate) fn new(shape: &'a Shape, lo: [i64; 3], hi: [i64; 3]) -> Self {
        let be = i64::from(BRICK_EDGE);
        let (by0, bz0) = (lo[1].div_euclid(be), lo[2].div_euclid(be));
        let nby = hi[1].div_euclid(be) - by0 + 1;
        let nbz = hi[2].div_euclid(be) - bz0 + 1;
        let brick_rows = (nby * nbz) as usize;
        let rows = ((hi[1] - lo[1] + 1) * (hi[2] - lo[2] + 1)) as usize;
        let mut op_rows = Self {
            shape,
            lo,
            hi,
            by0,
            bz0,
            nby,
            index: vec![NO_SLAB; brick_rows],
            slabs: Vec::with_capacity(brick_rows),
            spans: Vec::with_capacity(rows),
            entries: 0,
        };
        if matches!(*shape, Shape::Sphere { .. }) {
            for bz in bz0..bz0 + nbz {
                for by in by0..by0 + nby {
                    op_rows.slab(by, bz);
                }
            }
        }
        op_rows
    }

    /// Brick row `(by, bz)`'s rows inside the bounds: `(ylo, yhi)`, `(zlo, zhi)`.
    fn clipped(&self, by: i64, bz: i64) -> ((i64, i64), (i64, i64)) {
        let (lo, hi) = clip_box([0, by, bz], i64::from(BRICK_EDGE), self.lo, self.hi);
        ((lo[1], hi[1]), (lo[2], hi[2]))
    }

    /// The place in `slabs` of brick row `(by, bz)`'s slab, a brick row of the bounds,
    /// allocated on first use with only its rows inside the bounds; a sphere's is walked
    /// then.
    fn slab(&mut self, by: i64, bz: i64) -> usize {
        let i = ((by - self.by0) + self.nby * (bz - self.bz0)) as usize;
        if self.index[i] == NO_SLAB {
            let ((ylo, yhi), (zlo, zhi)) = self.clipped(by, bz);
            let n = ((yhi - ylo + 1) * (zhi - zlo + 1)) as usize;
            let base = self.spans.len();
            self.spans.resize(base + n, (1, 0));
            let mut solved = 0;
            if let Shape::Sphere { c, r } = *self.shape {
                sphere_row_spans(
                    c,
                    r,
                    (ylo, yhi),
                    (zlo, zhi),
                    (self.lo[0], self.hi[0]),
                    &mut self.spans[base..],
                );
                solved = u64::MAX;
            }
            self.entries += n;
            self.index[i] = u32::try_from(self.slabs.len()).expect("slabs fit u32");
            self.slabs.push(Slab {
                base: u32::try_from(base).expect("spans fit u32"),
                solved,
            });
        }
        self.index[i] as usize
    }

    /// The shape words of the brick whose minimum voxel is `bmin` over its edit box
    /// `elo..=ehi` (rows of the bounds): each row's span clipped to the brick's `x` extent,
    /// bit `x + 8 y` (brick-local) of word `z`; rows outside the box are empty. The box lies
    /// in one brick, so its rows are one slab's. Branch-free per row: the clipped span is the
    /// bits below `x1 + 1 - bmin.x` less the bits below `x0 - bmin.x`, both clamped to
    /// `0..=8`; an empty span `(1, 0)` has equal bounds and sets nothing.
    pub(crate) fn words(&mut self, bmin: [i64; 3], elo: [i64; 3], ehi: [i64; 3]) -> [u64; 8] {
        const ONES: [u64; 9] = [0, 1, 3, 7, 15, 31, 63, 127, 255];
        let be = i64::from(BRICK_EDGE);
        let (by, bz) = (bmin[1].div_euclid(be), bmin[2].div_euclid(be));
        let ((ylo, yhi), (zlo, _)) = self.clipped(by, bz);
        let ny = yhi - ylo + 1;
        let id = self.slab(by, bz);
        let (shape, x_lo, x_hi) = (self.shape, self.lo[0], self.hi[0]);
        let slab = &mut self.slabs[id];
        let span = &mut self.spans[slab.base as usize..];
        let mut w = [0u64; 8];
        for z in elo[2]..=ehi[2] {
            let mut layer = 0u64;
            for y in elo[1]..=ehi[1] {
                let i = ((y - ylo) + ny * (z - zlo)) as usize;
                if slab.solved >> i & 1 == 0 {
                    slab.solved |= 1 << i;
                    span[i] = shape.row_span(y, z, x_lo, x_hi).unwrap_or((1, 0));
                }
                let (a, b) = span[i];
                let lo = (a - bmin[0]).clamp(0, be) as usize;
                let hi = (b + 1 - bmin[0]).clamp(0, be) as usize;
                layer |= (ONES[hi] & !ONES[lo]) << (8 * (y - bmin[1]));
            }
            w[(z - bmin[2]) as usize] = layer;
        }
        w
    }
}
