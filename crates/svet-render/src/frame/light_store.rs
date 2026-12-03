//! The light handle (ADR-0057's `Frame`, Plan 0071 Phase 3): the loaded light's store, its
//! bakes, the live queue on or off the bake thread, and the store's counters, reached through
//! [`Frame::light`] (reads) and [`Frame::light_mut`] (bakes and knobs). A handle borrows the
//! frame and holds nothing else, so it costs a reference to make; its methods live beside the
//! state they touch, in `baked.rs` and `bake_thread.rs`.
//!
//! The borrow means a caller cannot hold `frame.light_mut()` across `frame.encode()`: take the
//! handle for each call, as the frame loop's bake step and encode run in sequence.

use super::*;

/// The light store read through a borrowed [`Frame`] ([`Frame::light`]): the store, the live
/// queue's state and the bake thread's readings. `Copy`, so a getter takes it by value and
/// what it returns borrows the frame, not the handle.
#[derive(Clone, Copy)]
pub struct LightStore<'a> {
    pub(super) frame: &'a Frame,
}

/// The light store driven through a mutably borrowed [`Frame`] ([`Frame::light_mut`]): the
/// one-shot bakes, the live queue's start, step and knobs, the bake thread, the digs and the
/// counters' switches. Reads go through [`Frame::light`].
pub struct LightStoreMut<'a> {
    pub(super) frame: &'a mut Frame,
}

impl Frame {
    /// The light store's reads: the store, the live queue and the bake thread's readings.
    pub fn light(&self) -> LightStore<'_> {
        LightStore { frame: self }
    }

    /// The light store's bakes, live queue and knobs.
    pub fn light_mut(&mut self) -> LightStoreMut<'_> {
        LightStoreMut { frame: self }
    }
}
