//! A dig's held record (ADR-0082; ADR-0076 rule 3: the history is the store's provisional
//! record): at the edit, each cell of a brick the dig touched takes six sky visibilities made on
//! the CPU against the world, which the light pass reads as it reads any record (no ray cast, no
//! pair kept) until the dig's job lands and the store fades to it. Pure CPU.
//!
//! The value of direction `f` is the mean over the cell's faces of that direction: a face the
//! dig did not make (outside every edit box dilated by one voxel) keeps the cell's old record's
//! value, and a dig's face takes the removed surface's up visibility (the nearest record at or
//! above the cell within [`HELD_CELLS`], stale or not, else the chunk summary's), capped by the
//! cell's own old record's for `f` where it held one, times [`depth_form`] of an openness
//! along `f`: the share of [`HELD_RINGS`] x [`HELD_AZ`] fixed cosine-weighted rays that leave
//! [`HELD_REACH`] voxels without meeting an opaque voxel and go on, with no opaque voxel, until
//! they stand at the height the base was read at (the top of the record's cell above, or the
//! chunk's top for the summary; a base from the cell's own record keeps the near rays alone),
//! from the empty voxel before each of up to [`HELD_FACES`] of the cell's dig faces of direction
//! `f`, their mean; a ray that does not rise is closed, as the bake's are. No value is raised
//! to a floor, 0 included, and each of the cell's six values under one byte of the record is
//! written as 0 ([`written`]); a face the dig did not make reads after the edit what it read
//! before ([`held_cells`]).

use std::collections::HashMap;

use super::faces::{class_masks, mask_bit};
use super::*;

/// Cells above a cell walked for the removed surface's record.
pub(crate) const HELD_CELLS: i32 = 4;
/// The openness rays' rings about a direction, at equal cosine-weighted shares.
const HELD_RINGS: u32 = 3;
/// The openness rays a ring.
const HELD_AZ: u32 = 4;
/// Voxels an openness ray marches.
const HELD_REACH: i32 = 16;
/// Faces of one direction a cell's openness is read from, at most, spread through its faces
/// (the bake's record is the mean over all of them).
const HELD_FACES: usize = 8;
/// Bricks of margin about the touched bricks the opacity grid holds: a ray's reach and one.
const GRID_MARGIN: i32 = (HELD_REACH + 8) / 8;

/// The held value's share of its base from the share `s` of the rays that reach the base's height: `s^e`, with `e` 1 up to one of a face's
/// [`HELD_RINGS`] x [`HELD_AZ`] rays, 1/2 from two of them, and linear in `s` between, so the
/// form is continuous and rises with `s` (Plan 0105 Phase 4c).
fn depth_form(s: f32) -> f32 {
    let one = 1.0 / (HELD_RINGS * HELD_AZ) as f32;
    let e = if s <= one {
        1.0
    } else if s >= 2.0 * one {
        0.5
    } else {
        1.0 - 0.5 * (s - one) / one
    };
    s.powf(e)
}

/// The value the record takes for a held value `v`: a value under one perceptual byte of the
/// record (`decode_sky_byte(1)`) is 0, so a hole the bake will land at 0 never shows a byte of
/// sky that rounding up gave it; from one byte up, `v` (rounded to the byte as every record is).
fn written(v: f32) -> f32 {
    if v < decode_sky_byte(1) { 0.0 } else { v }
}

/// A brick's opaque mask (bit `x + 8 y` of word `z`) by global brick.
type BrickMask<'a> = Box<dyn FnMut([i32; 3]) -> [u64; 8] + 'a>;

/// The opaque voxels about a dig's touched bricks, a mask a brick over a box of bricks, each
/// read at its first use and kept by brick (the last one read cached); a voxel outside the box
/// reads empty.
pub(crate) struct Opaque<'a> {
    lo: [i32; 3],
    hi: [i32; 3],
    bricks: HashMap<[i32; 3], [u64; 8]>,
    last: Option<([i32; 3], [u64; 8])>,
    mask: BrickMask<'a>,
}

impl<'a> Opaque<'a> {
    /// The grid over global bricks `lo..=hi`, each brick's opaque mask `mask(brick)`.
    pub(crate) fn from_bricks(
        lo: [i32; 3],
        hi: [i32; 3],
        mask: impl FnMut([i32; 3]) -> [u64; 8] + 'a,
    ) -> Self {
        Self {
            lo,
            hi,
            bricks: HashMap::new(),
            last: None,
            mask: Box::new(mask),
        }
    }

    /// The grid about chunk `c`'s bricks `slots` in `world` under `classes`
    /// ([`face_classes`]), [`GRID_MARGIN`] bricks wide, grown to hold a far ray's march
    /// ([`far_extent`]); a chunk not resident reads empty. It reaches up to the highest height a base can be read at (chunk `c`'s top, or [`HELD_CELLS`]
    /// cells of `cell` voxels over the highest touched brick), and sideways by the outer
    /// ring's run over that rise.
    pub(crate) fn about(
        world: &'a World,
        classes: &'a [u8],
        c: [i32; 3],
        slots: &[u16],
        cell: u32,
    ) -> Self {
        let mut lo = [i32::MAX; 3];
        let mut hi = [i32::MIN; 3];
        for &s in slots {
            let b = brick_of_slot(usize::from(s));
            for k in 0..3 {
                lo[k] = lo[k].min(c[k] * 8 + b[k] - GRID_MARGIN);
                hi[k] = hi[k].max(c[k] * 8 + b[k] + GRID_MARGIN);
            }
        }
        if !slots.is_empty() {
            (lo, hi) = far_extent(lo, hi, c, cell);
        }
        let store = world.store();
        let mut chunks: BTreeMap<[i32; 3], Option<Arc<std::sync::RwLock<Chunk>>>> = BTreeMap::new();
        Self::from_bricks(lo, hi, move |g| {
            let cc = g.map(|v| v.div_euclid(8));
            let Some(h) = chunks
                .entry(cc)
                .or_insert_with(|| store.get(ChunkCoord(cc)))
            else {
                return [0; 8];
            };
            let chunk = h.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            let brick = &chunk.bricks()[brick_slot(g.map(|v| v.rem_euclid(8)))];
            class_masks(brick, classes).0
        })
    }

    /// Whether voxel `v` (global) lies in the grid's box.
    pub(crate) fn holds(&self, v: [i32; 3]) -> bool {
        (0..3).all(|k| (self.lo[k]..=self.hi[k]).contains(&v[k].div_euclid(8)))
    }

    /// Whether voxel `v` (global) is opaque.
    pub(crate) fn at(&mut self, v: [i32; 3]) -> bool {
        if !self.holds(v) {
            return false;
        }
        let g = v.map(|x| x.div_euclid(8));
        let l = v.map(|x| x.rem_euclid(8) as usize);
        let mask = match self.last {
            Some((b, m)) if b == g => m,
            _ => {
                let m = match self.bricks.get(&g) {
                    Some(m) => *m,
                    None => {
                        let m = (self.mask)(g);
                        self.bricks.insert(g, m);
                        m
                    }
                };
                self.last = Some((g, m));
                m
            }
        };
        mask_bit(&mask, l)
    }
}

/// The outer ring's run sideways a voxel of rise about a vertical normal (its share of the
/// cosine-weighted hemisphere is `(HELD_RINGS - 0.5) / HELD_RINGS` of `sin^2`, so the tangent
/// is the root of `2 HELD_RINGS - 1`).
fn outer_run() -> f32 {
    ((2 * HELD_RINGS - 1) as f32).sqrt()
}

/// The box of bricks `lo..=hi` about chunk `c`'s touched bricks grown to hold a far ray's
/// march: up to the highest base height (the chunk's top, or
/// [`HELD_CELLS`] cells of `cell` voxels over the box's top) and one brick, and sideways by
/// [`outer_run`] times the rise from the box's bottom to that height.
fn far_extent(lo: [i32; 3], hi: [i32; 3], c: [i32; 3], cell: u32) -> ([i32; 3], [i32; 3]) {
    let top = ((c[2] + 1) * 64).max((hi[2] + 1) * 8 + HELD_CELLS * cell as i32);
    let rise = top - lo[2] * 8;
    let side = (rise as f32 * outer_run() / 8.0).ceil() as i32;
    (
        [lo[0] - side, lo[1] - side, lo[2]],
        [hi[0] + side, hi[1] + side, hi[2].max(top.div_euclid(8) + 1)],
    )
}

/// The unit vector of face direction `f` (`2 axis + 1` toward `+axis`).
fn face_normal(f: usize) -> [f32; 3] {
    let mut n = [0.0; 3];
    n[f / 2] = if f % 2 == 1 { 1.0 } else { -1.0 };
    n
}

/// The near openness along face direction `f` from the empty voxel `o` (global): the share of
/// the fixed rays about `f` that leave [`HELD_REACH`] voxels with no opaque voxel; a direction
/// that looks down, 0. Beside it the far share: with `top`, of those rays the ones that go on
/// with no opaque voxel until their voxel's z reaches `top` (a ray that leaves the grid's box
/// first is closed); without, the near share.
pub(crate) fn openness(
    solid: &mut Opaque<'_>,
    o: [i32; 3],
    f: usize,
    top: Option<i32>,
) -> [f32; 2] {
    if f == 4 {
        return [0.0; 2];
    }
    let n = face_normal(f);
    let a0 = if n[2].abs() > 0.5 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let d0 = n[0] * a0[0] + n[1] * a0[1] + n[2] * a0[2];
    let t = normalize([a0[0] - n[0] * d0, a0[1] - n[1] * d0, a0[2] - n[2] * d0]);
    let b = [
        n[1] * t[2] - n[2] * t[1],
        n[2] * t[0] - n[0] * t[2],
        n[0] * t[1] - n[1] * t[0],
    ];
    let c = o.map(|v| v as f32 + 0.5);
    let mut open = 0u32;
    let mut far = 0u32;
    for r in 0..HELD_RINGS {
        let s2 = (r as f32 + 0.5) / HELD_RINGS as f32;
        let (st, ct) = (s2.sqrt(), (1.0 - s2).sqrt());
        for k in 0..HELD_AZ {
            // Vertical faces (`f < 4`) shift azimuths off the horizon (`a = pi/2, 3*pi/2`) so
            // exactly half the rays (6 of 12) rise cleanly above `d[2] == 0`.
            let shift = if f < 4 {
                0.5 - 0.25 * (r & 1) as f32
            } else {
                0.5 * (r & 1) as f32
            };
            let a = (k as f32 + shift) * std::f32::consts::TAU / HELD_AZ as f32;
            let d = [0, 1, 2].map(|i| n[i] * ct + (t[i] * a.cos() + b[i] * a.sin()) * st);
            let at = |i: i32| [0, 1, 2].map(|q| (c[q] + d[q] * i as f32).floor() as i32);
            let mut hit = d[2] <= 0.0;
            let mut i = 1;
            while !hit && i <= HELD_REACH {
                hit = solid.at(at(i));
                i += 1;
            }
            open += u32::from(!hit);
            if hit {
                continue;
            }
            let Some(top) = top else {
                far += 1;
                continue;
            };
            // On from the near reach until the ray's voxel stands at `top`: an opaque voxel or
            // the grid's edge on the way closes it.
            let mut v = at(i - 1);
            while !hit && v[2] < top {
                v = at(i);
                hit = !solid.holds(v) || solid.at(v);
                i += 1;
            }
            far += u32::from(!hit);
        }
    }
    let rays = (HELD_RINGS * HELD_AZ) as f32;
    [open as f32 / rays, far as f32 / rays]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-12);
    v.map(|x| x / l)
}

/// Global cell `g`'s record (cells of `cell` voxels) in `words` (the store's blocks by chunk),
/// stale or not.
fn cell_record(
    words: &BTreeMap<[i32; 3], Vec<u32>>,
    g: [i32; 3],
    cell: u32,
    record: usize,
) -> Option<&[u32]> {
    let per = 8 / cell as i32;
    let brick = g.map(|v| v.div_euclid(per));
    let block = words.get(&brick.map(|v| v.div_euclid(8)))?;
    let dir = block[brick_slot(brick.map(|v| v.rem_euclid(8)))];
    if dir == 0 {
        return None;
    }
    let run = (dir >> 11) as usize;
    let l = g.map(|v| v.rem_euclid(per));
    let sub = (l[0] + per * (l[1] + per * l[2])) as usize;
    let at = run - record + BRICK_WORDS * sub;
    Some(&block[at..at + BRICK_WORDS])
}

/// A record's visibility for `face` with [`VIS_BAKED`] and the direction, stale or not.
fn any_visibility(r: &[u32], face: usize) -> Option<f32> {
    record_visibility(r, face)
}

/// Where a held value's base came from (a reading's trace, [`HeldPart`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldBase {
    /// The record of the cell this many cells above (0: the cell's own).
    Above(i32),
    /// The chunk summary's up visibility.
    Summary,
}

/// Where a held cell's direction value (its stored radiance) comes from in the dig's
/// provisional block (`provisional_block`, one cell a brick), for a reading ([`HeldPart`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadianceFrom {
    /// The kept brick's old record held the direction.
    OldRecord,
    /// The kept brick's old record held other directions: their mean (`fill_directions`).
    Filled,
    /// The brick held no record: the mean of the records around it (or none).
    Neighbors,
}

/// One cell's held value of one direction with its parts, for a reading
/// (`BakeQueue::trace_held`): the dug cell, the value the record holds (the mean over the
/// cell's faces of the direction), the estimate its dig faces took, the removed surface's up
/// visibility and where it came from, the cell's own old record's value (the cap), the
/// openness (the mean over the picked faces), the faces the dig made and the faces it kept,
/// the record's words a brick (`record_words`), and where its direction value comes from
/// with the old record's luminance for it (the held direction's, or the mean of the held
/// ones' for a filled one; `None` for a brick with no record).
#[derive(Clone, Copy, Debug)]
pub struct HeldPart {
    /// The dug cell's chunk coordinate.
    pub chunk: [i32; 3],
    /// The cell's brick slot in the chunk.
    pub slot: u16,
    /// The cell's index within its brick.
    pub sub: u16,
    /// The direction (`2 axis + 1` toward `+axis`).
    pub face: u8,
    /// The value the record holds: the mean over the cell's faces of the direction.
    pub value: f32,
    /// The estimate the cell's dig faces took.
    pub estimate: f32,
    /// The removed surface's up visibility.
    pub up: f32,
    /// Where the up visibility came from.
    pub from: HeldBase,
    /// The cell's own old record's value (the cap); `None` with no old record.
    pub own: Option<f32>,
    /// The openness: the mean over the picked faces.
    pub open: f32,
    /// The share of the rays that also reach the base's height (the near share where the base
    /// is the cell's own record).
    pub reach: f32,
    /// The faces the dig made.
    pub new_faces: u16,
    /// The faces the dig kept.
    pub old_faces: u16,
    /// The record's words a brick.
    pub record: u32,
    /// Where the cell's direction value comes from.
    pub radiance_from: RadianceFrom,
    /// The old record's luminance for the direction; `None` for a brick with no record.
    pub old_radiance: Option<f32>,
}

/// A trace's source of `own`'s (the cell's old record's) direction `f` value and its
/// luminance, as `provisional_block` takes it for a cell of a brick.
fn radiance_source(own: Option<&[u32]>, f: usize) -> (RadianceFrom, Option<f32>) {
    let lum = |w: u32| {
        let c = rgb9e5_unpack(w);
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    };
    let Some(r) = own else {
        return (RadianceFrom::Neighbors, None);
    };
    let mask = r[6] >> 16;
    if mask & 1 << f != 0 {
        return (RadianceFrom::OldRecord, Some(lum(r[f])));
    }
    let held: Vec<f32> = (0..6)
        .filter(|d| mask & 1 << d != 0)
        .map(|d| lum(r[d]))
        .collect();
    let mean = (!held.is_empty()).then(|| held.iter().sum::<f32>() / held.len() as f32);
    (RadianceFrom::Filled, mean)
}

/// A cell's place and base for [`HeldAt::estimate`]: chunk `c`, the brick's global brick `gb`,
/// the cell's global cell `g` (cells of `cell` voxels) and the base (the removed surface's up
/// visibility and where it came from; `None` for none).
struct HeldAt {
    c: [i32; 3],
    gb: [i32; 3],
    g: [i32; 3],
    cell: u32,
    up: Option<(f32, HeldBase)>,
}

impl HeldAt {
    /// The dig's faces' (`new`, voxels in the brick) estimate of direction `f` with its parts
    /// (value, openness, reach, base, its source), where the cell has a base: the base (capped
    /// by `own_f`, the cell's old record's value) times [`depth_form`] of the reach.
    fn estimate(
        &self,
        solid: &mut Opaque<'_>,
        new: &[[i32; 3]],
        f: usize,
        own_f: Option<f32>,
    ) -> Option<(f32, f32, f32, f32, HeldBase)> {
        let (up, from) = self.up?;
        let n = face_normal(f).map(|x| x as i32);
        let picks = new.len().min(HELD_FACES);
        let capped = own_f.is_some_and(|o| o < up);
        let base = own_f.map_or(up, |o| o.min(up));
        // A far ray rises to the height the base was read at: the top of the record's cell
        // above, the chunk's top for the summary; a base from the cell's own record keeps the
        // near rays alone.
        let top = match from {
            HeldBase::Above(0) => None,
            _ if capped => None,
            HeldBase::Above(k) => Some((self.g[2] + k + 1) * self.cell as i32),
            HeldBase::Summary => Some((self.c[2] + 1) * 64),
        };
        let [open, reach] = (0..picks)
            .map(|i| {
                let lv = new[i * new.len() / picks];
                let o = [0, 1, 2].map(|k| self.gb[k] * 8 + lv[k] + n[k]);
                openness(solid, o, f, top)
            })
            .fold([0.0; 2], |s, x| [s[0] + x[0], s[1] + x[1]])
            .map(|s| s / picks as f32);
        Some((base * depth_form(reach), open, reach, up, from))
    }
}

/// [`held_cells`]' held visibilities alone (`None`: no held record).
#[cfg(test)]
#[allow(
    clippy::too_many_arguments,
    reason = "the edit's inputs and a reading's trace"
)]
pub(crate) fn held_visibilities(
    solid: &mut Opaque<'_>,
    words: &BTreeMap<[i32; 3], Vec<u32>>,
    boxes: &[[[i32; 3]; 2]],
    c: [i32; 3],
    faces: &ChunkFaces,
    touched: &[u16],
    cell: u32,
    trace: Option<&mut Vec<HeldPart>>,
) -> Vec<(u16, Vec<Option<[f32; 6]>>)> {
    held_cells(solid, words, boxes, c, faces, touched, cell, trace)
        .into_iter()
        .map(|(slot, cells)| (slot, cells.into_iter().map(|h| h.0).collect()))
        .collect()
}

/// A cell of [`held_cells`]: its held visibilities (`None`: no held record) and the held value
/// of the dig's faces of each direction that takes no held value because a kept face shares it
/// (NaN where none): the base times [`depth_form`], 0 with no base, as an all-dig direction's
/// ([`apply_held_cells`] keeps it beside the record).
pub(crate) type HeldCell = (Option<[f32; 6]>, [f32; 6]);

/// The held visibilities of chunk `c`'s bricks `touched` that `faces` lists, a `[f32; 6]` a
/// cell in cell order, from the store's blocks as the edit found them (`words`), the edit
/// boxes and the opacity about them: a direction's value is the mean over the cell's faces of
/// that direction, a face outside every box dilated by one voxel at the cell's old record's,
/// a face inside one at the held estimate. No value is raised to a floor, and each of the six
/// values under one byte is 0 ([`written`]).
///
/// A held record moves only the dig's faces: a face outside every
/// dilated box is kept whether or not the cell's record holds its direction; a cell with no
/// base holds 0 at the dig's faces and its kept faces' values beside them; a direction with a
/// kept face its old record holds no sky value for takes no held value (NaN, left out of the
/// mask by [`apply_held_cells`]); a cell with no held direction, or whose old record held such a
/// direction's stored value, is `None` (it keeps its provisional record). Each dig direction's
/// parts of a cell with a base are pushed to `trace` where given (a reading).
///
/// With each cell, the held value of the dig's faces of each direction that takes no held
/// value ([`HeldCell`]); a cell whose old record held such a
/// direction's stored value keeps none (its key words are not free).
#[allow(
    clippy::too_many_arguments,
    reason = "the edit's inputs and a reading's trace"
)]
pub(crate) fn held_cells(
    solid: &mut Opaque<'_>,
    words: &BTreeMap<[i32; 3], Vec<u32>>,
    boxes: &[[[i32; 3]; 2]],
    c: [i32; 3],
    faces: &ChunkFaces,
    touched: &[u16],
    cell: u32,
    mut trace: Option<&mut Vec<HeldPart>>,
) -> Vec<(u16, Vec<HeldCell>)> {
    let record = record_words(cell);
    let per = 8 / cell as i32;
    let summary_up = words.get(&c).and_then(|b| {
        let at = SUMMARY_AT as usize;
        any_visibility(&b[at..at + BRICK_WORDS], 5)
    });
    let mut out = Vec::new();
    for (slot, keys) in &faces.bricks {
        if !touched.contains(slot) {
            continue;
        }
        let b = brick_of_slot(usize::from(*slot));
        let gb = [0, 1, 2].map(|k| c[k] * 8 + b[k]);
        let mut cells = Vec::with_capacity((per * per * per) as usize);
        for sub in 0..per * per * per {
            let l = [sub % per, (sub / per) % per, sub / (per * per)];
            let g = [0, 1, 2].map(|k| gb[k] * per + l[k]);
            let up = (0..HELD_CELLS)
                .find_map(|k| {
                    cell_record(words, [g[0], g[1], g[2] + k], cell, record)
                        .and_then(|r| any_visibility(r, 5))
                        .map(|v| (v, HeldBase::Above(k)))
                })
                .or(summary_up.map(|v| (v, HeldBase::Summary)))
                .or_else(|| {
                    // A whole dig into an unbaked chunk has no record above or own summary;
                    // borrow the mean up visibility from baked horizontal neighbour cells across
                    // chunk borders (if any), still modulated by `depth_form(reach)`.
                    if words.contains_key(&c) {
                        return None;
                    }
                    let (mut sum, mut count) = (0.0f32, 0u32);
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            if dx == 0 && dy == 0 {
                                continue;
                            }
                            if let Some(v) = (0..HELD_CELLS).find_map(|k| {
                                cell_record(words, [g[0] + dx, g[1] + dy, g[2] + k], cell, record)
                                    .and_then(|r| any_visibility(r, 5))
                            }) {
                                sum += v;
                                count += 1;
                            }
                        }
                    }
                    (count > 0).then(|| (sum / count as f32, HeldBase::Summary))
                });
            // No record within the walk and no summary (a chunk that held no block, under the
            // walk's reach) is no base: the dig's faces hold 0, which errs dark, and the kept
            // faces are read as any cell's.
            let own = cell_record(words, g, cell, record);
            // The cell's faces by direction, voxel coordinates in the brick.
            let mut by_dir: [Vec<[i32; 3]>; 6] = Default::default();
            for &key in keys {
                let v = i32::from(key >> 3);
                let lv = [v % 8, (v / 8) % 8, v / 64];
                if (0..3).all(|k| lv[k] / cell as i32 == l[k]) {
                    by_dir[usize::from(key & 7)].push(lv);
                }
            }
            // A face the dig made: for a direction with an existing baked record (`own_f`), only
            // faces whose solid voxel or empty neighbour lies inside an edit box were exposed or
            // placed by the dig (untouched rim faces on the 1-voxel outer border keep `own_f`).
            // Without an existing record, keep the dilated-box classification.
            let in_box = |p: [i32; 3]| {
                boxes
                    .iter()
                    .any(|[lo, hi]| (0..3).all(|k| (lo[k]..=hi[k]).contains(&p[k])))
            };
            let dug_dilated = |lv: &[i32; 3]| {
                boxes.iter().any(|[lo, hi]| {
                    (0..3).all(|k| (lo[k] - 1..=hi[k] + 1).contains(&(gb[k] * 8 + lv[k])))
                })
            };
            // NaN: no held value (a direction with no face, filled below, or one with a kept
            // face its old record holds no value for).
            let mut vis = [f32::NAN; 6];
            // The directions read from the cell's faces; and whether the cell takes no held
            // record at all.
            let mut faced = 0u32;
            let mut unheld = false;
            // The dig's faces' value of a direction that takes no held value.
            let mut dig = [f32::NAN; 6];
            let at = HeldAt { c, gb, g, cell, up };
            for f in 0..6 {
                let list = &by_dir[f];
                if list.is_empty() {
                    continue;
                }
                let own_f = own.and_then(|r| any_visibility(r, f));
                let nf = face_normal(f).map(|x| x as i32);
                let (old, new): (Vec<[i32; 3]>, Vec<[i32; 3]>) = if own_f.is_some() {
                    list.iter().partition(|lv| {
                        let v = [0, 1, 2].map(|k| gb[k] * 8 + lv[k]);
                        let o = [0, 1, 2].map(|k| v[k] + nf[k]);
                        !(in_box(v) || in_box(o))
                    })
                } else {
                    list.iter().partition(|lv| !dug_dilated(lv))
                };
                faced |= 1 << f;
                if !old.is_empty() && own_f.is_none() {
                    // A kept face its old record holds no sky value for: the direction takes
                    // no held value, so the light pass reads those faces as before. Its mask
                    // bit goes with it, and the direction's stored value: where the old record
                    // held that value, the cell takes no held record.
                    unheld |= own.is_some_and(|r| (r[6] >> (16 + f)) & 1 != 0);
                    // Its dig faces' value is kept beside the record, read by them alone.
                    if !new.is_empty() {
                        let v = at.estimate(solid, &new, f, None).map_or(0.0, |e| e.0);
                        dig[f] = written(v);
                    }
                    continue;
                }
                let mut sum = old.len() as f32 * own_f.unwrap_or(0.0);
                let mut parts = None;
                // A cell with no base holds 0 at the dig's faces (`sum` gains nothing), after
                // the split: its kept faces keep their records' values.
                if let (false, Some((value, open, reach, up, from))) =
                    (new.is_empty(), at.estimate(solid, &new, f, own_f))
                {
                    sum += new.len() as f32 * value;
                    parts = Some((value, open, reach, new.len(), old.len(), up, from));
                }
                vis[f] = sum / list.len() as f32;
                if let (Some(t), Some((part, open, reach, n_new, n_old, up, from))) =
                    (trace.as_deref_mut(), parts)
                {
                    let (radiance_from, old_radiance) = radiance_source(own, f);
                    t.push(HeldPart {
                        chunk: c,
                        slot: *slot,
                        sub: sub as u16,
                        face: f as u8,
                        value: written(vis[f]),
                        estimate: part,
                        up,
                        from,
                        own: own_f,
                        open,
                        reach,
                        new_faces: n_new as u16,
                        old_faces: n_old as u16,
                        record: record as u32,
                        radiance_from,
                        old_radiance,
                    });
                }
            }
            // A direction with no face of the cell takes the mean of those with one (the light
            // pass's smoothed normal reads beside directions). A cell with no held direction,
            // or one whose old record held a dropped direction's stored value, takes no held
            // record.
            let held: Vec<f32> = vis.iter().copied().filter(|v| !v.is_nan()).collect();
            if held.is_empty() || unheld {
                cells.push((None, if unheld { [f32::NAN; 6] } else { dig }));
                continue;
            }
            let fill = held.iter().sum::<f32>() / held.len() as f32;
            let vis: [f32; 6] =
                std::array::from_fn(|f| match (vis[f].is_nan(), faced & 1 << f != 0) {
                    (false, _) => written(vis[f]),
                    (true, false) => written(fill),
                    (true, true) => f32::NAN,
                });
            cells.push((Some(vis), dig));
        }
        out.push((*slot, cells));
    }
    out
}

/// Writes `held` ([`held_visibilities`]) into `block`'s records: each held cell's two sky
/// visibility words with [`VIS_BAKED`] (no [`SKY_STALE`]: the light pass reads them as a
/// record), its key words cleared (the old surface's key light is not the hole's), every
/// direction that holds a value in its mask. A direction with no held value (NaN) is left out
/// of the mask, which takes its stored value out too (the light pass's `store_cell` and
/// `store_sky_cell` and shade's `sky_baked` read the one mask): its faces read the cell as
/// they read no record of that direction.
#[cfg(test)]
pub(crate) fn apply_held(block: &mut [u32], held: &[(u16, Vec<Option<[f32; 6]>>)], record: usize) {
    each_cell(block, held, record, |r, v| {
        if let Some(v) = v {
            write_held(r, v);
        }
    });
}

/// `apply_held` over [`held_cells`]' cells, then each cell's dig-only values ([`HeldCell`])
/// kept beside its record ([`mark_dig_held`]).
pub(crate) fn apply_held_cells(block: &mut [u32], held: &[(u16, Vec<HeldCell>)], record: usize) {
    each_cell(block, held, record, |r, (v, dig)| {
        if let Some(v) = v {
            write_held(r, v);
        }
        mark_dig_held(r, dig);
    });
}

/// `f` over each listed cell's record in `block` of `held`'s bricks with its entry.
fn each_cell<T>(
    block: &mut [u32],
    held: &[(u16, Vec<T>)],
    record: usize,
    mut f: impl FnMut(&mut [u32], &T),
) {
    for (slot, cells) in held {
        let dir = block[usize::from(*slot)];
        if dir == 0 {
            continue;
        }
        let run = (dir >> 11) as usize;
        for (i, v) in cells.iter().enumerate() {
            let at = run - record + BRICK_WORDS * i;
            f(&mut block[at..at + BRICK_WORDS], v);
        }
    }
}

/// Cell record `r` holding the held visibilities `v` (`apply_held`).
fn write_held(r: &mut [u32], v: &[f32; 6]) {
    let mask = (0..6)
        .filter(|&f| !v[f].is_nan())
        .fold(0u32, |m, f| m | 1 << f);
    r[VIS_WORD..VIS_WORD + 2].copy_from_slice(&visibility_words(
        v.map(|x| if x.is_nan() { 0.0 } else { x }),
    ));
    r[KEY_WORD] = 0;
    r[KEY_WORD + 1] = 0;
    r[6] = (r[6] & 0xFFFF) | mask << 16;
}

/// Keeps the dig-only values `dig` (NaN: none) in cell record `r` (ADR-0082):
/// direction `f`'s sky byte holds its value and bit `f` of the first key word ([`DIG_HELD`]) marks it, where the record reads no sky value for `f`
/// ([`record_visibility`]: its mask lacks the direction, or it holds no [`VIS_BAKED`]) and its
/// key words are free ([`KEY_BAKED`] clear: no key reader takes the word). Nothing else of the
/// record changes, so its kept faces, the other cells' taps, the stored value and the summary
/// read it as before; a dig's face inside a held box reads it ([`record_dig_visibility`]).
fn mark_dig_held(r: &mut [u32], dig: &[f32; 6]) {
    if r[KEY_WORD + 1] & KEY_BAKED != 0 {
        return;
    }
    for (f, &v) in dig.iter().enumerate() {
        if v.is_nan() || record_visibility(r, f).is_some() {
            continue;
        }
        let (w, at) = (VIS_WORD + f / 4, 8 * (f % 4));
        let byte = encode_sky_byte(v);
        r[w] = (r[w] & !(255 << at)) | byte << at;
        r[KEY_WORD] |= 1 << f;
    }
}

#[cfg(test)]
mod tests;
