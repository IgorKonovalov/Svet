//! The entity mirror (ADR-0050): voxel-model parts in a pool of their own, one instance a posed
//! part, and a tree over the entities' boxes, all in one storage buffer that `entity.wgsl`
//! walks after the world march.
//!
//! The buffer's words, from 0:
//!
//! - the tree: `ENTITY_NODES` nodes of `NODE_WORDS` words, the root at node 0. A node is
//!   its box's minimum and maximum in world voxels (six `f32`), then for an inner node its two
//!   children's indices, for a leaf its first instance with `LEAF_BIT` set and its instance
//!   count, with `LEAF_MOVED` set when any of the entity's parts moved (a ghost leaf, over
//!   the box of an entity that left at this write, has no instance and the bit set). The last
//!   node's slot is the header (`TREE_HEADER_WORD`): the leaves (the entities drawn and the
//!   ghosts), the nodes, the instances drawn, and whether any instance moved.
//! - the instances from `INSTANCE_WORD`: [`MAX_ENTITY_PARTS`] of `INSTANCE_WORDS` words. An
//!   instance is its world-to-part transform (3 x 4 `f32`, row-major, model voxels from world
//!   voxels), the part-to-world transform of the frame before (3 x 4 `f32`), the word its
//!   volume starts at, its slot and its slot's generation (`slot | generation << 11`, the
//!   instances module's docs; the 12-bit hit record packs into bits 6..15 and bits 3..4 of
//!   `hit_info`), its flags (`INSTANCE_MOVED`),
//!   smallest scaled world voxel extent (`(coarse / detail) * min(s) / 256`, ADR-0064) as `f32`,
//!   the volume's size packed as
//!   `x | y << 8 | z << 16 | variant_slot << 24 | INSTANCE_HIDDEN` (bits `24..28` pick one of up
//!   to 16 appended `256`-word palettes and bit `31` hides the part, ADR-0068), and the part's
//!   conservative world AABB quantized as `u16` lo/hi pairs relative to its leaf box in the last
//!   three words (ADR-0123).
//! - the pool from `POOL_WORD`: each volume once, keyed by its prefab's id. A volume is a
//!   header of `VOLUME_HEADER_WORDS` words (its size, then the word offsets of its 4 x 4 x 4
//!   block presence bits, block prefix popcounts, sparse block records and palette from the
//!   volume's start, plus the non-empty block count), one bit per 4 x 4 x 4 block that holds a
//!   voxel, one prefix-sum word per 32 blocks, 18 words per non-empty 4 x 4 x 4 block (2
//!   occupancy words + 16 palette-byte words; empty blocks allocate 0 bytes, ADR-0127), and a
//!   palette of 256 material ids. A solid 16-voxel cube is
//!   `32 + 8 + 8 + 64 * 72 + 1024` = 5680 bytes; an empty 16-voxel cube is 1072 bytes.
//!
//! The marks (ADR-0074) are a buffer of their own, `MARK_BUFFER_BYTES`, that the composite
//! binds: two words per instance slot, the slot's owner and its mark (`Mark::words`),
//! rewritten from the runs and the kept marks at each write.
//!
//! The pool frees (ADR-0060): the consumer that uploaded a model frees it by its handle
//! ([`EntityMirror::free_model`], or [`EntityMirror::clear`] for every model), and a volume no
//! model claims returns its words to a coalescing free list ([`VolumePool`]). A volume never
//! moves.
//!
//! **Queue order is the rule that makes a freed range reusable at once.** Every write to this
//! buffer is a `queue.write_buffer`, which the queue orders after every command buffer
//! submitted before it and before the next submission. A range freed and refilled between two
//! frames is read with its old words by the frame already submitted and with its new words by
//! the next; nothing in flight sees a mix, so no free waits for a frame. A path that maps this
//! buffer for writing, or writes it from a frame's own commands, breaks the rule.

pub(crate) mod alloc;
mod display;
pub(crate) mod instances;
pub(crate) mod pool;

pub use display::DisplayPose;
pub(crate) use instances::EntityInstances;
pub(crate) use pool::VolumePool;
pub use pool::{FreedBytes, ModelHandle};

use svet_entity::{EntityId, EntitySet, Model};
use svet_world::{MaterialTable, Prefab};

/// Entities drawn at most; the rest are counted ([`EntityMirror::entities_over_cap`]).
pub const MAX_ENTITIES: usize = 512;
/// Parts (instances) drawn at most, over every entity.
pub const MAX_ENTITY_PARTS: usize = 2048;
/// The pool's bytes by default (ADR-0127).
pub(crate) const DEFAULT_ENTITY_POOL_BYTES: u64 = 32 << 20;

/// The entries of `entity.wgsl`'s fixed walk stack. The tree is built by median split, so over
/// at most [`MAX_ENTITIES`] leaves it is `ceil(log2(MAX_ENTITIES))` deep, and a depth-first
/// walk that pops a node and pushes its two children holds at most that plus one entries.
pub(crate) const ENTITY_STACK: usize = 12;
const _: () = assert!(
    (MAX_ENTITIES.next_power_of_two().ilog2() as usize) < ENTITY_STACK,
    "entity.wgsl's walk stack is too small for MAX_ENTITIES leaves"
);

/// Tree nodes the buffer holds room for: `2 * MAX_ENTITIES - 1` nodes and the header.
pub(crate) const ENTITY_NODES: usize = 2 * MAX_ENTITIES;
/// Words of a tree node.
pub(crate) const NODE_WORDS: usize = 8;
/// The header's first word: the last node's slot.
pub(crate) const TREE_HEADER_WORD: usize = (ENTITY_NODES - 1) * NODE_WORDS;
/// A leaf's first-instance word carries this bit.
pub(crate) const LEAF_BIT: u32 = 1 << 31;
/// A leaf's count word carries this bit when any of its entity's parts moved since the call
/// before (a shadow ray that enters its box marks its pixel fresh, `entity.wgsl`).
pub(crate) const LEAF_MOVED: u32 = 1 << 31;
/// The first instance's word.
pub(crate) const INSTANCE_WORD: usize = ENTITY_NODES * NODE_WORDS;
/// Words of an instance (128 bytes).
pub(crate) const INSTANCE_WORDS: usize = 32;
/// The pool's first word.
pub(crate) const POOL_WORD: usize = INSTANCE_WORD + MAX_ENTITY_PARTS * INSTANCE_WORDS;
/// Words of a volume's header.
pub(crate) const VOLUME_HEADER_WORDS: usize = 8;
/// An instance's flag: its transform differs from the frame before's.
pub(crate) const INSTANCE_MOVED: u32 = 1;
/// An instance's flag: semi-transparent placement/carve ghost (Plan 0170 Phase 2).
/// Skipped by opaque/shadow marches and composited front-to-back in `hit.wgsl`; bits 2..8 carry
/// 6-bit opacity and bits 8..32 carry RGB tint bytes.
pub(crate) const INSTANCE_GHOST: u32 = 1 << 1;
/// Instance word 28 bit shift for the 4-bit variant palette slot (`bits 24..28`, ADR-0068).
pub(crate) const INSTANCE_VARIANT_SHIFT: u32 = 24;
/// Mask for the 4-bit variant palette slot (`0..=15`) after shifting word 28 by
/// [`INSTANCE_VARIANT_SHIFT`].
pub(crate) const INSTANCE_VARIANT_MASK: u32 = 0xF;
/// Instance word 28 bit 31: part is hidden by the entity's active variant (ADR-0068).
pub(crate) const INSTANCE_HIDDEN: u32 = 1 << 31;
/// A volume's palette entries.
pub(crate) const PALETTE: usize = 256;

/// The marks buffer's bytes: two words per instance slot.
pub(crate) const MARK_BUFFER_BYTES: u64 = (MAX_ENTITY_PARTS * 2 * 4) as u64;
/// The colours a consumer reaches for first (ADR-0074): a blue, then an orange, the pair the
/// colour-blind guidance names. The render settings' default `mark_colors`.
pub const MARK_COLORS: [[f32; 3]; 2] = [[0.35, 0.65, 1.0], [1.0, 0.55, 0.15]];
/// A slot's owner word: its run's first slot in the low 11 bits, then these.
pub(crate) const MARK_LIVE: u32 = 1 << 11;
pub(crate) const MARK_OUTLINE: u32 = 1 << 12;
pub(crate) const MARK_TINT_SHIFT: u32 = 13;

/// How an entity is marked on screen (ADR-0074): its shaded colour mixed toward `color` by
/// `tint` (0 to 1), and with `outline` a one-pixel line of `color` where the entity's
/// silhouette meets the world or another entity. The renderer gives a mark no meaning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// The mark's colour, RGB, each channel 0 to 1.
    pub color: [f32; 3],
    /// Whether a one-pixel line of `color` traces the entity's silhouette.
    pub outline: bool,
    /// How far the shaded colour mixes toward `color`, 0 to 1.
    pub tint: f32,
}

impl Mark {
    /// A slot's two words in the marks buffer for an entity whose run starts at `owner`:
    /// `owner | MARK_LIVE`, the outline bit and the tint in 8 bits from bit 13; then the
    /// colour's channels in 8 bits each, red lowest. An unmarked entity's slot keeps only its
    /// owner, which the composite's edge test still compares.
    pub(crate) fn words(mark: Option<Mark>, owner: u16) -> [u32; 2] {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        let mut w = [u32::from(owner) | MARK_LIVE, 0];
        if let Some(m) = mark {
            w[0] |= (u32::from(m.outline) * MARK_OUTLINE) | (q(m.tint) << MARK_TINT_SHIFT);
            w[1] = q(m.color[0]) | q(m.color[1]) << 8 | q(m.color[2]) << 16;
        }
        w
    }
}

/// Why [`EntityMirror::upload_model`] refused a model, or [`EntityMirror::free_model`] a
/// handle. Nothing is written on a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EntityUploadError {
    /// The model's new volumes need `needed` bytes in one range; the pool holds `free` bytes
    /// over all its holes, `largest` in its largest. `largest < needed <= free` is a
    /// fragmented pool, which a [`EntityMirror::clear`] and a re-upload answers.
    PoolFull {
        /// The bytes the model's new volumes need in one range.
        needed: u64,
        /// The bytes free over all the pool's holes.
        free: u64,
        /// The bytes of the pool's largest hole.
        largest: u64,
    },
    /// Part `part` holds more than 255 materials.
    Palette {
        /// The part's index in the model.
        part: usize,
    },
    /// Part `part` holds a material the table has no row for.
    UnknownMaterial {
        /// The part's index in the model.
        part: usize,
        /// The material id with no row.
        material: u16,
    },
    /// The handle names no model of this mirror: freed, or another mirror's.
    UnknownModel,
    /// The model table holds 65 536 live models.
    TooManyModels,
}

impl std::fmt::Display for EntityUploadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::PoolFull {
                needed,
                free,
                largest,
            } => {
                write!(
                    f,
                    "the entity pool is full: {needed} bytes needed, {free} free, \
                     {largest} in the largest hole"
                )
            }
            Self::Palette { part } => write!(f, "part {part} holds more than 255 materials"),
            Self::UnknownMaterial { part, material } => {
                write!(f, "part {part} holds material {material}, which has no row")
            }
            Self::UnknownModel => write!(f, "the handle names no model of this mirror"),
            Self::TooManyModels => write!(f, "the mirror holds 65536 models"),
        }
    }
}

impl std::error::Error for EntityUploadError {}

/// The entity mirror: one storage buffer holding the tree, the instances and the pool
/// (module docs), the pool's bookkeeping, and the instances of the last write.
pub struct EntityMirror {
    buffer: wgpu::Buffer,
    marks: wgpu::Buffer,
    /// The queue the mirror was built with (ADR-0105), which every write goes through.
    queue: wgpu::Queue,
    pool: VolumePool,
    instances: EntityInstances,
}

impl EntityMirror {
    /// An empty mirror whose pool holds `pool_bytes` (rounded down to whole words). It keeps a
    /// clone of `queue` (ADR-0105).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, pool_bytes: u64) -> Self {
        let pool_words = (pool_bytes / 4) as usize;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("entities"),
            size: ((POOL_WORD + pool_words) * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let marks = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("entity marks"),
            size: MARK_BUFFER_BYTES,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            buffer,
            marks,
            queue: queue.clone(),
            pool: VolumePool::new(pool_bytes),
            instances: EntityInstances::new(),
        }
    }

    /// The buffer `entity.wgsl` binds.
    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// The marks buffer the composite binds (module docs).
    pub fn marks_buffer(&self) -> &wgpu::Buffer {
        &self.marks
    }

    /// Whether any live entity slot currently carries an outline or non-zero tint.
    pub(crate) fn any_marks(&self) -> bool {
        self.instances.any_marks()
    }

    /// World-voxel AABBs `[lo, hi]` of all currently drawn non-ghost entities (`Plan 0127`).
    pub(crate) fn drawn_entity_boxes(&self) -> impl Iterator<Item = [[f32; 3]; 2]> + '_ {
        self.instances.drawn_entity_boxes()
    }

    /// Bytes the mirror's buffer occupies: the tree, the instances and the pool. The marks
    /// buffer is `MARK_BUFFER_BYTES` beside it.
    pub fn bytes(&self) -> u64 {
        self.buffer.size()
    }

    /// Sets semi-transparent ghost styles (`[r, g, b, alpha]` with `alpha > 0.0`) by entity id.
    /// Ghost entities are skipped by opaque primary/shadow marches and composited as translucent
    /// overlays in `hit.wgsl`, taking effect on the next `set_entity_displays` / `set_entities`
    /// upload.
    pub fn set_ghosts(&mut self, ghosts: &[(EntityId, [f32; 4])]) {
        self.instances.set_ghosts(ghosts);
    }

    /// Sets active variant indices by entity id for [`EntityMirror::set_entity_displays`]
    /// (ADR-0068). Entities not listed default to variant `0`; [`EntityMirror::set_entities`]
    /// reads each entity's variant directly from `EntitySet::variant`.
    pub fn set_variants(&mut self, variants: &[(EntityId, u8)]) {
        self.instances.set_variants(variants);
    }

    /// The marks drawn from now on, by entity (ADR-0074), kept across writes: every write
    /// rewrites each live slot's mark from this list, so an entity's mark follows its slots
    /// and an entity not listed is drawn unmarked. Written at once from the runs of the last
    /// write, and again by the next.
    pub fn set_marks(&mut self, marks: &[(EntityId, Mark)]) {
        self.instances.set_marks(marks);
        self.upload_marks();
    }

    fn upload_marks(&self) {
        self.queue.write_buffer(
            &self.marks,
            0,
            bytemuck::cast_slice(self.instances.mark_words()),
        );
    }

    /// The pool's bookkeeping: its free list, and each model's words.
    pub fn pool(&self) -> &VolumePool {
        &self.pool
    }

    /// Bytes of the pool in use: the live models' distinct volumes.
    pub fn pool_used_bytes(&self) -> u64 {
        self.pool.used_bytes()
    }

    /// The pool's bytes.
    pub fn pool_total_bytes(&self) -> u64 {
        self.pool.total_bytes()
    }

    /// The bytes [`EntityMirror::upload_model`] would write for `prefab`: its sparse volume's
    /// words (empty `4^3` blocks allocate 0 bytes, ADR-0127).
    pub fn volume_bytes(prefab: &Prefab) -> u64 {
        pool::volume_bytes(prefab)
    }

    /// Writes each part's volume of `model` not yet in the pool, keyed by its prefab's id (two
    /// models sharing a prefab share its words), into one range, first fit from the pool's
    /// lowest word. Every material must have a row in `table`. Free the model with
    /// [`EntityMirror::free_model`] once nothing draws it.
    pub fn upload_model(
        &mut self,
        model: &Model,
        table: &MaterialTable,
    ) -> Result<ModelHandle, EntityUploadError> {
        let up = self.pool.upload(model, table)?;
        for (word, words) in &up.writes {
            self.queue.write_buffer(
                &self.buffer,
                u64::from(*word) * 4,
                bytemuck::cast_slice(words),
            );
        }
        Ok(up.handle)
    }

    /// Frees the model `handle` names: its volumes no other model claims return to the pool,
    /// reusable by the next upload at once (module docs, the queue-order rule). An entity
    /// listed under the handle afterwards is counted and not drawn.
    pub fn free_model(&mut self, handle: ModelHandle) -> Result<FreedBytes, EntityUploadError> {
        self.pool.free_model(handle)
    }

    /// Frees every model: the pool is empty and every handle names nothing.
    pub fn clear(&mut self) {
        self.pool.clear();
    }

    /// Writes one instance a part of the entities in `list` (in its order) as `set` poses
    /// them, and the tree over their boxes ([`EntityInstances::write`] names what is counted
    /// and not drawn). At most one call a frame: the hit record holds one bit of a slot's
    /// generation. An entity left out of `list` leaves a ghost leaf (its last box, marking the
    /// pixels its shadow left fresh) until the next call, so a caller makes one more call
    /// after the list last changed; [`EntityMirror::walks_entities`] is true until then.
    pub fn set_entities(&mut self, set: &EntitySet, list: &[(EntityId, ModelHandle)]) {
        self.instances.set_entities(&self.pool, set, list);
        self.upload_instances();
    }

    /// [`EntityMirror::set_entities`] with each entity's parts placed by a [`DisplayPose`]
    /// (between two ticks, say) in place of a pose in a set. An entry whose display pose has
    /// not its model's part count is counted and not drawn. `list` is any iterator, so a
    /// caller keeping its display poses across frames passes them with no list to build. The
    /// call rules of [`EntityMirror::set_entities`] hold.
    pub fn set_entity_displays<'a>(
        &mut self,
        list: impl IntoIterator<Item = (EntityId, ModelHandle, &'a DisplayPose)>,
    ) {
        self.instances.write(
            &self.pool,
            list.into_iter().map(|(id, h, d)| (id, h, Some(d))),
        );
        self.upload_instances();
    }

    fn upload_instances(&self) {
        self.upload_marks();
        self.queue.write_buffer(
            &self.buffer,
            0,
            bytemuck::cast_slice(self.instances.tree_words()),
        );
        let inst = self.instances.instance_words();
        if !inst.is_empty() {
            self.queue.write_buffer(
                &self.buffer,
                (INSTANCE_WORD * 4) as u64,
                bytemuck::cast_slice(inst),
            );
        }
    }

    /// The instance slots and the tree of the last [`EntityMirror::set_entities`]: each
    /// entity's run of slots and their generations.
    pub fn instances(&self) -> &EntityInstances {
        &self.instances
    }

    /// Whether the last [`EntityMirror::set_entities`] left a tree to walk: an entity drawn, or
    /// the ghost of one that left (a shadow ray crossing it marks its pixel fresh), so the
    /// light pass walks entities.
    pub fn walks_entities(&self) -> bool {
        self.instances.walks()
    }

    /// Entities the last [`EntityMirror::set_entities`] drew.
    pub fn entities_drawn(&self) -> usize {
        self.instances.entities_drawn()
    }

    /// Parts the last [`EntityMirror::set_entities`] drew.
    pub fn parts_drawn(&self) -> usize {
        self.instances.parts_drawn()
    }

    /// Entities the last [`EntityMirror::set_entities`] was given and did not draw.
    pub fn entities_over_cap(&self) -> usize {
        self.instances.entities_over_cap()
    }

    /// Whether any part drawn by the last [`EntityMirror::set_entities`] moved since the call
    /// before.
    pub fn entities_moved(&self) -> bool {
        self.instances.entities_moved()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svet_world::AIR;

    #[test]
    fn the_layout_constants_hold_the_plans_arithmetic() {
        assert_eq!(INSTANCE_WORD * 4, 32_768);
        assert_eq!(MAX_ENTITY_PARTS * INSTANCE_WORDS * 4, 262_144);
        assert_eq!(
            POOL_WORD * 4 + DEFAULT_ENTITY_POOL_BYTES as usize,
            33_849_344
        );
    }

    /// `hitrec.wgsl` masks the slot and unpacks the 12-bit entity instance field across bits
    /// 6..15 (low 10 bits) and bits 3..4 (upper 2 bits, `HIT_AXIS_SHIFT`).
    #[test]
    fn the_shader_reads_the_slot_bits_the_mirror_packs() {
        let wgsl = include_str!("../shaders/hitrec.wgsl");
        let slot_mask = (1u32 << instances::INSTANCE_SLOT_BITS) - 1;
        assert!(wgsl.contains(&format!("const ENTITY_SLOT_MASK: u32 = {slot_mask}u;")));
        assert!(wgsl.contains(&format!(
            "const ENTITY_RECORD_BITS: u32 = {}u;",
            instances::INSTANCE_RECORD_BITS
        )));
        assert!(wgsl.contains("fn hit_entity_instance("));
        assert!(wgsl.contains("fn hit_axis("));
        // The record's 12-bit instance field spans bits 6..15 (10 bits) and bits 3..4 (2 bits).
        assert_eq!(10 + 2, instances::INSTANCE_RECORD_BITS);
        assert_eq!(1 << instances::INSTANCE_SLOT_BITS, MAX_ENTITY_PARTS);
    }

    #[test]
    fn sparse_volume_bytes_skip_empty_blocks() {
        let empty_cube = Prefab::new([16; 3], vec![AIR; 4096], None);
        assert_eq!(EntityMirror::volume_bytes(&empty_cube), 1072);
        let solid_cube = Prefab::new([16; 3], vec![1; 4096], None);
        assert_eq!(EntityMirror::volume_bytes(&solid_cube), 5680);
        // Hollow 64^3 wireframe (12 one-voxel edges): < 25 % of dense 296_480 B (ADR-0127).
        let frame = Prefab::from_fn([64; 3], |[x, y, z]| {
            let edges = u8::from(x == 0 || x == 63)
                + u8::from(y == 0 || y == 63)
                + u8::from(z == 0 || z == 63);
            (edges >= 2).then_some(1)
        });
        let dense_64 = (8 + 262_144 / 32 + 4096 / 32 + 262_144 / 4 + 256) * 4;
        assert_eq!(dense_64, 296_480);
        let sparse_64 = EntityMirror::volume_bytes(&frame);
        assert!(
            sparse_64 * 4 < dense_64,
            "sparse hollow 64^3 frame ({sparse_64} B) should be < 25 % of dense ({dense_64} B)"
        );
    }
}
