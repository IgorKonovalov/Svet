//! The instances and the tree over the entities' boxes, built on the CPU each call
//! ([`EntityInstances::write`]); [`super::EntityMirror`] uploads the words.
//!
//! **Stable slots.** An entity's parts take a run of instance slots from a [`RangeAlloc`] over
//! the [`MAX_ENTITY_PARTS`] slots when it is first listed, and keep it while it stays listed
//! with the same part count; one that leaves the list frees its run. Each slot carries a
//! generation, bumped at most once a write when its occupant changes (a free, or a move by
//! compaction), and an instance's word 25 is `slot | generation << INSTANCE_SLOT_BITS`, which
//! `entity.wgsl` puts in the hit record. The record keeps the slot and the generation's low
//! bit ([`INSTANCE_RECORD_BITS`]): a generation moves at most once between two writes, so two
//! consecutive frames' records of a reused slot always differ in that bit. When no run fits a
//! new entity although enough slots are free, the live runs are packed down from slot 0 in
//! slot order (compaction); every moved slot's generation bumps.
//!
//! **Ghost leaves.** For one write after an entity's run is freed, the tree carries a leaf over
//! its last box with no parts and [`LEAF_MOVED`] set, so a shadow ray crossing where it stood
//! marks its pixel fresh. Ghosts take the tree's spare leaves: past [`MAX_ENTITIES`] leaves in
//! all, the rest are dropped.
//!
//! **No allocation per write** once the scratch has grown to the largest list: the runs live in
//! an ordered map changed only when an entity comes or goes, and every buffer is kept.

use std::collections::BTreeMap;

use svet_entity::{EntityId, EntitySet};

use super::alloc::RangeAlloc;
use super::display::{DisplayPose, PartXform};
use super::pool::{ModelHandle, VolumePool};
use super::{
    INSTANCE_GHOST, INSTANCE_HIDDEN, INSTANCE_MOVED, INSTANCE_VARIANT_MASK, INSTANCE_VARIANT_SHIFT,
    INSTANCE_WORD, INSTANCE_WORDS, LEAF_BIT, LEAF_MOVED, MARK_OUTLINE, MARK_TINT_SHIFT,
    MAX_ENTITIES, MAX_ENTITY_PARTS, Mark, NODE_WORDS, TREE_HEADER_WORD,
};

/// Bits of an instance's slot in its word 25 and in the hit record's instance field.
pub(crate) const INSTANCE_SLOT_BITS: u32 = 11;
/// Bits of the hit record's instance field: the 11-bit slot and the generation's low bit
/// packed across bits 6..15 (low 10 bits) and bits 3..4 (upper 2 bits, `HIT_AXIS_SHIFT`,
/// ADR-0127).
pub(crate) const INSTANCE_RECORD_BITS: u32 = INSTANCE_SLOT_BITS + 1;
const _: () = assert!(INSTANCE_RECORD_BITS <= 12 && 1 << INSTANCE_SLOT_BITS == MAX_ENTITY_PARTS);
/// A slot's generation wraps at this (17 bits: word 25 above the 11-bit slot).
const GENERATION_MASK: u32 = (1 << 17) - 1;

/// One instance slot: its generation, the write that last bumped it, the part-to-world and
/// variant/volume state it was drawn with at the last write, and whether it was allocated at
/// this write (no transform of the write before).
#[derive(Clone, Copy, Debug, Default)]
struct Slot {
    generation: u32,
    bumped: u64,
    prev: [[f32; 4]; 3],
    prev_size: [u32; 3],
    prev_vol_word: u32,
    prev_word28: u32,
    fresh: bool,
}

/// An entity's run of slots, the write that last listed it, and its box at that write.
#[derive(Clone, Copy, Debug)]
struct Run {
    first: u16,
    count: u16,
    seen: u64,
    bx: [[f32; 3]; 2],
    is_ghost: bool,
}

/// A listed entity this write: its id, handle, active variant index, and where its parts'
/// placements start in the kept placements.
#[derive(Clone, Copy, Debug)]
struct Listed {
    id: EntityId,
    handle: ModelHandle,
    variant: u8,
    at: u32,
    count: u16,
}

/// The instances and the tree of the last write, the slots and runs they were drawn in, and
/// what the write drew and counted.
pub struct EntityInstances {
    slots: Vec<Slot>,
    free: RangeAlloc,
    runs: BTreeMap<EntityId, Run>,
    write: u64,
    listed: Vec<Listed>,
    placements: Vec<(PartXform, f32)>,
    gone: Vec<EntityId>,
    ghosts: Vec<[[f32; 3]; 2]>,
    order_runs: Vec<(u16, EntityId)>,
    /// Every slot's words; the upload covers `[0, high * INSTANCE_WORDS)`.
    inst: Vec<u32>,
    high: usize,
    boxes: Vec<([[f32; 3]; 2], u32, u32)>,
    nodes: Vec<[u32; NODE_WORDS]>,
    order: Vec<usize>,
    tree: Vec<u32>,
    drawn: usize,
    parts: usize,
    opaque_parts: usize,
    departed_leaves: usize,
    over: usize,
    moved: bool,
    /// The marks by entity ([`EntityInstances::set_marks`]), and every slot's two mark words
    /// from them and the runs ([`Mark::words`]).
    marks: Vec<(EntityId, Mark)>,
    mark_words: Vec<u32>,
    /// True when at least one live slot carries an outline or non-zero tint.
    any_marks: bool,
    /// Semi-transparent ghost styles (`[r, g, b, alpha]`) keyed by entity id (Plan 0170 Phase 2).
    ghost_styles: Vec<(EntityId, [f32; 4])>,
    /// Variant indices keyed by entity id for `write` / `set_entity_displays` (ADR-0068).
    entity_variants: Vec<(EntityId, u8)>,
}

impl Default for EntityInstances {
    fn default() -> Self {
        Self::new()
    }
}

impl EntityInstances {
    /// An empty instance list, every part slot free.
    pub fn new() -> Self {
        Self {
            slots: vec![Slot::default(); MAX_ENTITY_PARTS],
            free: RangeAlloc::new(MAX_ENTITY_PARTS as u32),
            runs: BTreeMap::new(),
            write: 0,
            listed: Vec::new(),
            placements: Vec::new(),
            gone: Vec::new(),
            ghosts: Vec::new(),
            order_runs: Vec::new(),
            inst: vec![0; MAX_ENTITY_PARTS * INSTANCE_WORDS],
            high: 0,
            boxes: Vec::new(),
            nodes: Vec::new(),
            order: Vec::new(),
            tree: vec![0; INSTANCE_WORD],
            drawn: 0,
            parts: 0,
            opaque_parts: 0,
            departed_leaves: 0,
            over: 0,
            moved: false,
            marks: Vec::new(),
            mark_words: vec![0; 2 * MAX_ENTITY_PARTS],
            any_marks: false,
            ghost_styles: Vec::new(),
            entity_variants: Vec::new(),
        }
    }

    /// Sets semi-transparent ghost styles (`[r, g, b, alpha]`, `alpha > 0.0`) for the named
    /// entities; packed into instance word 26 on the next [`EntityInstances::write`].
    pub fn set_ghosts(&mut self, ghosts: &[(EntityId, [f32; 4])]) {
        self.ghost_styles.clear();
        self.ghost_styles.extend_from_slice(ghosts);
    }

    /// Sets active variant indices for [`EntityInstances::write`] (used by
    /// `EntityMirror::set_entity_displays`, ADR-0068). Unlisted entities default to variant `0`.
    pub fn set_variants(&mut self, variants: &[(EntityId, u8)]) {
        self.entity_variants.clear();
        self.entity_variants.extend_from_slice(variants);
    }

    /// The marks drawn from now on, by entity (ADR-0074): kept, and each live slot's mark
    /// words rewritten from them and the runs of the last write, as every write rewrites
    /// them. An entity listed twice takes its first mark.
    pub fn set_marks(&mut self, marks: &[(EntityId, Mark)]) {
        self.marks.clear();
        self.marks.extend_from_slice(marks);
        self.fill_marks();
    }

    /// Every slot's owner and mark words: a live slot's owner its run's first slot, its mark
    /// its entity's in the kept list; a free slot's words 0.
    fn fill_marks(&mut self) {
        self.mark_words.fill(0);
        self.any_marks = false;
        for (id, r) in &self.runs {
            if r.seen != self.write {
                continue;
            }
            let mark = self.marks.iter().find(|(m, _)| m == id).map(|&(_, m)| m);
            let words = Mark::words(mark, r.first);
            if (words[0] & (MARK_OUTLINE | (255 << MARK_TINT_SHIFT))) != 0 {
                self.any_marks = true;
            }
            for s in usize::from(r.first)..usize::from(r.first + r.count) {
                self.mark_words[2 * s..2 * s + 2].copy_from_slice(&words);
            }
        }
    }

    /// Every slot's two mark words of the last write or [`EntityInstances::set_marks`]: the
    /// marks buffer `composite.wgsl` reads ([`Mark::words`]).
    pub fn mark_words(&self) -> &[u32] {
        &self.mark_words
    }

    /// Whether any live slot currently carries an outline or non-zero tint.
    pub fn any_marks(&self) -> bool {
        self.any_marks
    }

    /// World-voxel AABBs `[lo, hi]` of all currently drawn non-ghost entities (used by the
    /// sub-voxel vegetation entity-push trail field, `ADR-0129`, `Plan 0127 Phase 4`).
    pub(crate) fn drawn_entity_boxes(&self) -> impl Iterator<Item = [[f32; 3]; 2]> + '_ {
        self.runs
            .values()
            .filter(|r| !r.is_ghost && r.count > 0)
            .map(|r| r.bx)
    }

    /// [`EntityInstances::write`] with each entity's parts placed and variant-selected as `set`
    /// holds them.
    pub fn set_entities(
        &mut self,
        pool: &VolumePool,
        set: &EntitySet,
        list: &[(EntityId, ModelHandle)],
    ) {
        let shown: Vec<_> = list
            .iter()
            .map(|&(id, h)| {
                let d = set.get(id).and_then(|(m, p)| DisplayPose::of(m, p));
                let v = set.variant(id).unwrap_or(0);
                (id, h, d, v)
            })
            .collect();
        self.write_with_variants(
            pool,
            shown.iter().map(|(id, h, d, v)| (*id, *h, d.as_ref(), *v)),
        );
    }

    /// The listed entities' instances, each in its run of slots (module docs), and the tree
    /// over their boxes and the ghosts of those that left. An entity past [`MAX_ENTITIES`], or
    /// whose parts would pass [`MAX_ENTITY_PARTS`] over the list so far, is counted and not
    /// drawn; so is an entry with no display pose, one whose handle names no model of `pool`,
    /// one whose display pose has not its model's part count, and an entity listed twice. An
    /// entity's box holds its parts now and at the write before.
    pub fn write<'a>(
        &mut self,
        pool: &VolumePool,
        list: impl Iterator<Item = (EntityId, ModelHandle, Option<&'a DisplayPose>)>,
    ) {
        let variants = std::mem::take(&mut self.entity_variants);
        self.write_with_variants(
            pool,
            list.map(|(id, h, d)| {
                let v = variants
                    .iter()
                    .find(|(eid, _)| *eid == id)
                    .map_or(0, |&(_, v)| v);
                (id, h, d, v)
            }),
        );
        self.entity_variants = variants;
    }

    fn write_with_variants<'a>(
        &mut self,
        pool: &VolumePool,
        list: impl Iterator<Item = (EntityId, ModelHandle, Option<&'a DisplayPose>, u8)>,
    ) {
        self.write += 1;
        let now = self.write;
        self.listed.clear();
        self.placements.clear();
        let (mut over, mut parts) = (0usize, 0usize);
        for (id, handle, shown, variant) in list {
            let fits = shown
                .zip(pool.model(handle))
                .filter(|(d, um)| d.parts.len() == um.part_count());
            let Some((shown, _)) = fits else {
                over += 1;
                continue;
            };
            let n = shown.parts.len();
            if self.listed.len() == MAX_ENTITIES
                || parts + n > MAX_ENTITY_PARTS
                || self.listed.iter().any(|l| l.id == id)
            {
                over += 1;
                continue;
            }
            self.listed.push(Listed {
                id,
                handle,
                variant,
                at: self.placements.len() as u32,
                count: n as u16,
            });
            self.placements.extend_from_slice(&shown.parts);
            parts += n;
        }
        self.keep_and_free(now);
        self.allocate(now);
        self.fill(pool);
        self.fill_marks();
        self.over = over;
    }

    /// Marks the runs of the entities listed again with their part count, and frees every
    /// other run, keeping its box as a ghost.
    fn keep_and_free(&mut self, now: u64) {
        for l in &self.listed {
            if let Some(r) = self.runs.get_mut(&l.id)
                && r.count == l.count
            {
                r.seen = now;
            }
        }
        self.gone.clear();
        self.gone.extend(
            self.runs
                .iter()
                .filter(|(_, r)| r.seen != now)
                .map(|(&id, _)| id),
        );
        self.ghosts.clear();
        for i in 0..self.gone.len() {
            let r = self.runs.remove(&self.gone[i]).expect("a run listed above");
            for s in r.first..r.first + r.count {
                self.bump(usize::from(s), now);
            }
            self.free.free(u32::from(r.first), u32::from(r.count));
            if !r.is_ghost {
                self.ghosts.push(r.bx);
            }
        }
    }

    /// A run for each listed entity without one, in the list's order, compacting the table
    /// when no free run is long enough.
    fn allocate(&mut self, now: u64) {
        for i in 0..self.listed.len() {
            let l = self.listed[i];
            if self.runs.contains_key(&l.id) {
                continue;
            }
            let n = u32::from(l.count);
            let first = match self.free.alloc(n) {
                Some(f) => f,
                None => {
                    self.compact(now);
                    // The listed parts are at most the table's slots, so packed they fit.
                    self.free.alloc(n).expect("the listed parts fit the table")
                }
            };
            for s in &mut self.slots[first as usize..(first + n) as usize] {
                s.fresh = true;
            }
            self.runs.insert(
                l.id,
                Run {
                    first: first as u16,
                    count: l.count,
                    seen: now,
                    bx: [[0.0; 3]; 2],
                    is_ghost: false,
                },
            );
        }
    }

    /// Packs the live runs down from slot 0 in slot order, each slot's transform moving with
    /// it; every slot a run leaves or enters bumps its generation.
    fn compact(&mut self, now: u64) {
        self.order_runs.clear();
        self.order_runs
            .extend(self.runs.iter().map(|(&id, r)| (r.first, id)));
        self.order_runs.sort_unstable();
        self.free = RangeAlloc::new(MAX_ENTITY_PARTS as u32);
        for i in 0..self.order_runs.len() {
            let (old, id) = self.order_runs[i];
            let count = self.runs[&id].count;
            let new = self
                .free
                .alloc(u32::from(count))
                .expect("packed at or below where it was") as u16;
            if new == old {
                continue;
            }
            // `new < old`: copying upward from the run's first slot reads each source slot
            // before a later copy overwrites it.
            for k in 0..usize::from(count) {
                let (o, n) = (usize::from(old) + k, usize::from(new) + k);
                let moved_slot = self.slots[o];
                self.bump(o, now);
                self.bump(n, now);
                self.slots[n].prev = moved_slot.prev;
                self.slots[n].prev_size = moved_slot.prev_size;
                self.slots[n].prev_vol_word = moved_slot.prev_vol_word;
                self.slots[n].prev_word28 = moved_slot.prev_word28;
                self.slots[n].fresh = moved_slot.fresh;
            }
            self.runs.get_mut(&id).expect("listed").first = new;
        }
    }

    /// Bumps slot `s`'s generation, once a write.
    fn bump(&mut self, s: usize, now: u64) {
        let slot = &mut self.slots[s];
        if slot.bumped != now {
            slot.generation = (slot.generation + 1) & GENERATION_MASK;
            slot.bumped = now;
        }
    }

    /// Writes each listed entity's instances into its slots and builds the tree over the
    /// entities' boxes and the ghosts.
    fn fill(&mut self, pool: &VolumePool) {
        let Self {
            slots,
            runs,
            listed,
            placements,
            ghosts,
            inst,
            high,
            boxes,
            nodes,
            order,
            tree,
            ..
        } = self;
        boxes.clear();
        *high = 0;
        let mut moved = false;
        let mut any_ghosts = false;
        let mut parts = 0;
        let mut opaque_parts = 0;
        for l in listed.iter() {
            let um = pool.model(l.handle).expect("checked when listed");
            let variant = if usize::from(l.variant) < um.variant_count() {
                usize::from(l.variant)
            } else {
                0
            };
            let run = runs
                .get_mut(&l.id)
                .expect("allocated for every listed entity");
            let first = usize::from(run.first);
            let n = usize::from(l.count);
            let ghost_word = pack_ghost_word(&self.ghost_styles, l.id);
            let is_ghost = ghost_word != 0;
            any_ghosts |= is_ghost;
            let mut entity_moved = false;
            let mut any_box = false;
            let mut bx = [[f32::MAX; 3], [f32::MIN; 3]];
            let mut part_boxes: [Option<[[f32; 3]; 2]>; svet_entity::MAX_PARTS] =
                [None; svet_entity::MAX_PARTS];
            for k in 0..n {
                let (xf, scale) = &placements[l.at as usize + k];
                let vp = um.part(variant, k);
                let vol = vp.volume;
                let (curr_p2w, curr_w2p) = apply_pivot_delta(xf, vp.pivot_delta);
                let word28 = vol.size[0]
                    | (vol.size[1] << 8)
                    | (vol.size[2] << 16)
                    | ((u32::from(vp.variant_slot) & INSTANCE_VARIANT_MASK)
                        << INSTANCE_VARIANT_SHIFT)
                    | if vp.hidden { INSTANCE_HIDDEN } else { 0 };
                let s = &mut slots[first + k];
                let before = if s.fresh { curr_p2w } else { s.prev };
                let was_visible = !s.fresh && (s.prev_word28 & INSTANCE_HIDDEN) == 0;
                let part_moved = !is_ghost
                    && !s.fresh
                    && (before != curr_p2w
                        || s.prev_vol_word != vol.word
                        || s.prev_word28 != word28);
                entity_moved |= part_moved;
                if !vp.hidden {
                    let curr_box = PartXform::world_box(&curr_p2w, vol.size);
                    part_boxes[k] = Some(curr_box);
                    for r in 0..3 {
                        bx[0][r] = bx[0][r].min(curr_box[0][r]);
                        bx[1][r] = bx[1][r].max(curr_box[1][r]);
                    }
                    any_box = true;
                }
                if was_visible {
                    let prev_box = PartXform::world_box(&before, s.prev_size);
                    for r in 0..3 {
                        bx[0][r] = bx[0][r].min(prev_box[0][r]);
                        bx[1][r] = bx[1][r].max(prev_box[1][r]);
                    }
                    any_box = true;
                }
                s.prev = curr_p2w;
                s.prev_size = vol.size;
                s.prev_vol_word = vol.word;
                s.prev_word28 = word28;
                s.fresh = false;
                let w = &mut inst[(first + k) * INSTANCE_WORDS..(first + k + 1) * INSTANCE_WORDS];
                for (j, v) in curr_w2p.iter().chain(&before).flatten().enumerate() {
                    w[j] = v.to_bits();
                }
                w[24..29].copy_from_slice(&[
                    vol.word,
                    (first + k) as u32 | s.generation << INSTANCE_SLOT_BITS,
                    (u32::from(part_moved) * INSTANCE_MOVED) | ghost_word,
                    scale.to_bits(),
                    word28,
                ]);
            }
            write_part_aabbs(inst, first, &part_boxes[..n], bx);
            run.is_ghost = is_ghost;
            *high = (*high).max(first + n);
            parts += n;
            if !is_ghost {
                opaque_parts += n;
            }
            moved |= entity_moved;
            if any_box {
                run.bx = bx;
                let count = n as u32 | if entity_moved { LEAF_MOVED } else { 0 };
                boxes.push((bx, first as u32, count));
            } else {
                run.bx = [[0.0; 3]; 2];
            }
        }
        let drawn = boxes.len();
        for g in ghosts.iter() {
            if boxes.len() == MAX_ENTITIES {
                break;
            }
            boxes.push((*g, 0, LEAF_MOVED));
        }
        nodes.clear();
        if !boxes.is_empty() {
            order.clear();
            order.extend(0..boxes.len());
            build(boxes, order, nodes);
        }
        tree.fill(0);
        for (i, n) in nodes.iter().enumerate() {
            tree[i * NODE_WORDS..(i + 1) * NODE_WORDS].copy_from_slice(n);
        }
        tree[TREE_HEADER_WORD..TREE_HEADER_WORD + 5].copy_from_slice(&[
            boxes.len() as u32,
            nodes.len() as u32,
            parts as u32,
            u32::from(moved),
            u32::from(any_ghosts),
        ]);
        self.drawn = drawn;
        self.parts = parts;
        self.opaque_parts = opaque_parts;
        self.departed_leaves = boxes.len() - drawn;
        self.moved = moved;
    }

    /// The tree's words of the last write, from the buffer's word 0 to [`INSTANCE_WORD`].
    pub fn tree_words(&self) -> &[u32] {
        &self.tree
    }

    /// The instances' words of the last write, from [`INSTANCE_WORD`] to the highest live
    /// slot's end.
    pub fn instance_words(&self) -> &[u32] {
        &self.inst[..self.high * INSTANCE_WORDS]
    }

    /// The tree's leaves of the last write: each box, its first slot and its count word (the
    /// part count, [`LEAF_MOVED`] when a part moved; a ghost's count is 0 with the bit set).
    pub fn leaves(&self) -> impl Iterator<Item = ([[f32; 3]; 2], u32, u32)> + '_ {
        self.boxes.iter().copied()
    }

    /// The run of slots `entity` holds: its first slot and its count.
    pub fn run_of(&self, entity: EntityId) -> Option<(u16, u16)> {
        self.runs.get(&entity).map(|r| (r.first, r.count))
    }

    /// Slot `slot`'s generation.
    pub fn generation(&self, slot: usize) -> u32 {
        self.slots[slot].generation
    }

    /// Whether the last write's tree holds any opaque entity or departed opaque shadow leaf
    /// (excluding `ENTITY_GHOST`-only scenes so `light` stays on `ENTITIES = false`, Plan 0190
    /// Phase 3).
    pub fn walks(&self) -> bool {
        self.opaque_parts > 0 || self.departed_leaves > 0
    }

    /// Entities the last write drew.
    pub fn entities_drawn(&self) -> usize {
        self.drawn
    }

    /// Parts the last write drew.
    pub fn parts_drawn(&self) -> usize {
        self.parts
    }

    /// Entities the last write was given and did not draw.
    pub fn entities_over_cap(&self) -> usize {
        self.over
    }

    /// Whether any part the last write drew moved since the write before.
    pub fn entities_moved(&self) -> bool {
        self.moved
    }
}

/// Packs semi-transparent ghost flags + 6-bit alpha + RGB tint into instance word 26, or `0`
/// when `entity` has no active ghost style.
fn pack_ghost_word(styles: &[(EntityId, [f32; 4])], entity: EntityId) -> u32 {
    styles
        .iter()
        .find(|(id, rgba)| *id == entity && rgba[3] > 0.0)
        .map(|(_, rgba)| {
            let a = (rgba[3].clamp(0.0, 1.0) * 63.0).round() as u32;
            let r = (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u32;
            let g = (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u32;
            let b = (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u32;
            INSTANCE_GHOST | (a << 2) | (r << 8) | (g << 16) | (b << 24)
        })
        .unwrap_or(0)
}

/// Quantizes each visible part's world AABB against the entity's finalized leaf box into words
/// 29..32 (ADR-0123); hidden parts carry `INSTANCE_HIDDEN` (culled in the `8x8` tile pass and
/// `entity_part`) and write the `0x0000_FFFF` sentinel into words 29..32.
fn write_part_aabbs(
    inst: &mut [u32],
    first: usize,
    part_boxes: &[Option<[[f32; 3]; 2]>],
    bx: [[f32; 3]; 2],
) {
    for (k, pb) in part_boxes.iter().enumerate() {
        let w = &mut inst[(first + k) * INSTANCE_WORDS..(first + k + 1) * INSTANCE_WORDS];
        match pb {
            Some(pb) => {
                for r in 0..3 {
                    w[29 + r] = quantize_aabb_axis(bx[0][r], bx[1][r], pb[0][r], pb[1][r]);
                }
            }
            None => {
                w[29..32].fill(0x0000_FFFF);
            }
        }
    }
}

/// Shifts `xf`'s model-space origin by `delta = (alt.pivot - base.pivot) / 256.0` so an
/// alternate volume with its own pivot lands at the exact same world pivot and orientation.
fn apply_pivot_delta(xf: &PartXform, delta: [f32; 3]) -> ([[f32; 4]; 3], [[f32; 4]; 3]) {
    if delta == [0.0; 3] {
        return (xf.part_to_world, xf.world_to_part);
    }
    let mut p2w = xf.part_to_world;
    let mut w2p = xf.world_to_part;
    for r in 0..3 {
        p2w[r][3] -= p2w[r][0] * delta[0] + p2w[r][1] * delta[1] + p2w[r][2] * delta[2];
        w2p[r][3] += delta[r];
    }
    (p2w, w2p)
}

/// Quantizes a part's `[part_lo, part_hi]` axis interval conservatively into `(q_lo | q_hi << 16)`
/// over `[leaf_lo, leaf_hi]`, padded slightly so GPU `f32` inverse-matrix rounding never rejects a
/// boundary hit.
fn quantize_aabb_axis(leaf_lo: f32, leaf_hi: f32, part_lo: f32, part_hi: f32) -> u32 {
    let ext = leaf_hi - leaf_lo;
    if ext <= 0.0 || !ext.is_finite() {
        return 0xFFFF_0000;
    }
    let pad = 1e-4_f32.max(ext * 5e-4);
    let lo_t = (part_lo - pad).max(leaf_lo);
    let hi_t = (part_hi + pad).min(leaf_hi);
    let mut q_lo = (((lo_t - leaf_lo) / ext) * 65535.0)
        .floor()
        .clamp(0.0, 65535.0) as u32;
    let mut q_hi = (((hi_t - leaf_lo) / ext) * 65535.0)
        .ceil()
        .clamp(0.0, 65535.0) as u32;
    let step = ext * (1.0 / 65535.0);
    while q_lo > 0 && leaf_lo + step * (q_lo as f32) > lo_t {
        q_lo -= 1;
    }
    while q_hi < 65535 && leaf_lo + step * (q_hi as f32) < hi_t {
        q_hi += 1;
    }
    q_lo | (q_hi << 16)
}

/// Appends the subtree over `order`'s boxes to `nodes`, by median split on the longest axis
/// of their centres' extent, one entity a leaf; returns its root's index.
fn build(
    boxes: &[([[f32; 3]; 2], u32, u32)],
    order: &mut [usize],
    nodes: &mut Vec<[u32; NODE_WORDS]>,
) -> u32 {
    let mut b = [[f32::MAX; 3], [f32::MIN; 3]];
    let mut c = [[f32::MAX; 3], [f32::MIN; 3]];
    for &i in order.iter() {
        for r in 0..3 {
            b[0][r] = b[0][r].min(boxes[i].0[0][r]);
            b[1][r] = b[1][r].max(boxes[i].0[1][r]);
            let m = 0.5 * (boxes[i].0[0][r] + boxes[i].0[1][r]);
            c[0][r] = c[0][r].min(m);
            c[1][r] = c[1][r].max(m);
        }
    }
    let at = nodes.len();
    let mut node = [0u32; NODE_WORDS];
    for r in 0..3 {
        node[r] = b[0][r].to_bits();
        node[3 + r] = b[1][r].to_bits();
    }
    nodes.push(node);
    if let [one] = order {
        nodes[at][6] = boxes[*one].1 | LEAF_BIT;
        nodes[at][7] = boxes[*one].2;
        return at as u32;
    }
    let axis = (0..3)
        .max_by(|&a, &k| (c[1][a] - c[0][a]).total_cmp(&(c[1][k] - c[0][k])))
        .unwrap_or(0);
    let center = |i: usize| boxes[i].0[0][axis] + boxes[i].0[1][axis];
    // Unstable sort, ties broken by index: the same order as a stable sort, with no buffer.
    order.sort_unstable_by(|&a, &k| center(a).total_cmp(&center(k)).then(a.cmp(&k)));
    let mid = order.len() / 2;
    let (lo, hi) = order.split_at_mut(mid);
    let l = build(boxes, lo, nodes);
    let r = build(boxes, hi, nodes);
    nodes[at][6] = l;
    nodes[at][7] = r;
    at as u32
}
