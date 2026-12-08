//! A chunk: 8 × 8 × 8 brick slots (64³ voxels) (ADR-0002).
//!
//! The chunk is the unit of generation and upload. It does not know its own coordinate; the
//! store's key is the coordinate. Which of its bricks changed is the change feed's to say
//! ([`crate::World::changes`], ADR-0106), not the chunk's.

use crate::brick::Brick;
use crate::coords::CHUNK_BRICKS;
use crate::material::{AIR, MaterialId};

/// 8 × 8 × 8 brick slots (64³ voxels) and a flag set by any edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    bricks: [Brick; CHUNK_BRICKS],
    /// Set by any edit that changed a voxel, never cleared: an evicted edited chunk is
    /// persisted instead of dropped (ADR-0003).
    edited: bool,
}

impl Default for Chunk {
    fn default() -> Self {
        Self::uniform(AIR)
    }
}

impl Chunk {
    /// A chunk of one material.
    pub fn uniform(m: MaterialId) -> Self {
        Self {
            bricks: std::array::from_fn(|_| Brick::Uniform(m)),
            edited: false,
        }
    }

    /// The brick in slot `slot` (`x + 8 y + 64 z`).
    pub fn brick(&self, slot: usize) -> &Brick {
        &self.bricks[slot]
    }

    /// Every slot's brick, in slot order.
    pub fn bricks(&self) -> &[Brick; CHUNK_BRICKS] {
        &self.bricks
    }

    /// Replaces slot `slot`.
    pub fn set_brick(&mut self, slot: usize, brick: Brick) {
        self.bricks[slot] = brick;
    }

    /// Writable access for edits, which report the slots they changed to the change feed.
    pub(crate) fn brick_mut(&mut self, slot: usize) -> &mut Brick {
        &mut self.bricks[slot]
    }

    /// Whether an edit has ever changed a voxel of this chunk.
    pub fn is_edited(&self) -> bool {
        self.edited
    }

    pub(crate) fn mark_edited(&mut self) {
        self.edited = true;
    }
}
