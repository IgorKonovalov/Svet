//! The light handle (ADR-0057's `Frame`, Plan 0071 Phase 3): the loaded light's store, its
//! bakes, the live queue on or off the bake thread, and the store's counters, reached through
//! [`Frame::light`] (reads) and [`Frame::light_mut`] (bakes and knobs). A handle borrows the
//! frame and holds nothing else, so it costs a reference to make; its methods live beside the
//! state they touch, in `baked.rs` and `bake_thread.rs`.
//!
//! The borrow means a caller cannot hold `frame.light_mut()` across `frame.encode()`: take the
//! handle for each call, as the frame loop's bake step and encode run in sequence.

use super::*;
use std::sync::Arc;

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

/// The paths these methods had before the handle; each forwards to it for one minor.
impl Frame {
    /// Moved to [`LightStoreMut::bake_until`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().bake_until`")]
    #[allow(
        clippy::too_many_arguments,
        reason = "the handle's signature, forwarded"
    )]
    pub fn bake_until(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gpu: &mut GpuWorld,
        world: &svet_world::World,
        extent: svet_world::ChunkExtent,
        settings: &crate::bake::BakeSettings,
        progress: &mut dyn FnMut(&crate::bake::BakeProgress),
    ) -> Result<crate::bake::BakeReport, crate::bake::BakeError> {
        self.light_mut()
            .bake_until(device, queue, gpu, world, extent, settings, progress)
    }

    /// Moved to [`LightStoreMut::start_bake_queue`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().start_bake_queue`")]
    pub fn start_bake_queue(
        &mut self,
        queue: &wgpu::Queue,
        gpu: &GpuWorld,
        settings: crate::bake::BakeSettings,
        slice_ms: f64,
    ) {
        self.light_mut()
            .start_bake_queue(queue, gpu, settings, slice_ms)
    }

    /// Moved to [`LightStoreMut::prepare_bake`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().prepare_bake`")]
    pub fn prepare_bake(&mut self, device: &wgpu::Device) {
        self.light_mut().prepare_bake(device)
    }

    /// Moved to [`LightStore::light_pixels`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().light_pixels`")]
    pub fn light_pixels(&self) -> u32 {
        self.light().light_pixels()
    }

    /// Moved to [`LightStore::bake_queue`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_queue`")]
    pub fn bake_queue(&self) -> Option<crate::bake::QueueRead<'_>> {
        self.light().bake_queue()
    }

    /// Moved to [`LightStoreMut::bake_queue_mut`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().bake_queue_mut`")]
    pub fn bake_queue_mut(&mut self) -> Option<&mut crate::bake::BakeQueue> {
        self.light_mut().bake_queue_mut()
    }

    /// Moved to [`LightStoreMut::set_bake_queue`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_bake_queue`")]
    pub fn set_bake_queue(
        &mut self,
        set: impl FnOnce(&mut crate::bake::BakeQueue) + Send + Sync + 'static,
    ) {
        self.light_mut().set_bake_queue(set)
    }

    /// Moved to [`LightStoreMut::set_bake_budget`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_bake_budget`")]
    pub fn set_bake_budget(&mut self, budget: crate::bake::Budget) {
        self.light_mut().set_bake_budget(budget)
    }

    /// Moved to [`LightStoreMut::set_bake_coarse`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_bake_coarse`")]
    pub fn set_bake_coarse(&mut self, samples: u32, near: i32) {
        self.light_mut().set_bake_coarse(samples, near)
    }

    /// Moved to [`LightStoreMut::set_bake_full_first`], through [`Frame::light_mut`].
    #[deprecated(
        since = "0.92.0",
        note = "use `Frame::light_mut().set_bake_full_first`"
    )]
    pub fn set_bake_full_first(&mut self, radius: Option<i32>) {
        self.light_mut().set_bake_full_first(radius)
    }

    /// Moved to [`LightStoreMut::set_bake_reach`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_bake_reach`")]
    pub fn set_bake_reach(&mut self, mode: crate::bake::ReachMode) {
        self.light_mut().set_bake_reach(mode)
    }

    /// Moved to [`LightStoreMut::set_bake_tiers`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_bake_tiers`")]
    pub fn set_bake_tiers(&mut self, tiers: [u32; 3]) {
        self.light_mut().set_bake_tiers(tiers)
    }

    /// Moved to [`LightStoreMut::set_bake_drain`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_bake_drain`")]
    pub fn set_bake_drain(&mut self, drain: Option<crate::bake::Drain>) {
        self.light_mut().set_bake_drain(drain)
    }

    /// Moved to [`LightStoreMut::set_bake_digs`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_bake_digs`")]
    pub fn set_bake_digs(&mut self, edit_ms: f64, reach_ring: bool) {
        self.light_mut().set_bake_digs(edit_ms, reach_ring)
    }

    /// Moved to [`LightStoreMut::set_bake_ring1_stretch`], through [`Frame::light_mut`].
    #[deprecated(
        since = "0.92.0",
        note = "use `Frame::light_mut().set_bake_ring1_stretch`"
    )]
    pub fn set_bake_ring1_stretch(&mut self, stretch: f64) {
        self.light_mut().set_bake_ring1_stretch(stretch)
    }

    /// Moved to [`LightStore::bake_knobs`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_knobs`")]
    pub fn bake_knobs(&self) -> crate::settings::BakeKnobs {
        self.light().bake_knobs()
    }

    /// Moved to [`LightStore::bake_passed`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_passed`")]
    pub fn bake_passed(&self, chunks: &[ChunkCoord]) -> bool {
        self.light().bake_passed(chunks)
    }

    /// Moved to [`LightStoreMut::take_prepared`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().take_prepared`")]
    pub fn take_prepared(
        &mut self,
        prepared: &[(ChunkCoord, svet_world::Prepared)],
        _world: &svet_world::World,
    ) {
        self.light_mut().take_prepared(prepared, _world)
    }

    /// Moved to [`LightStore::bake_settled`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_settled`")]
    pub fn bake_settled(&self, c: ChunkCoord, absent: bool) -> bool {
        self.light().bake_settled(c, absent)
    }

    /// Moved to [`LightStore::bake_held_for_start`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_held_for_start`")]
    pub fn bake_held_for_start(&self, c: ChunkCoord, absent: bool) -> bool {
        self.light().bake_held_for_start(c, absent)
    }

    /// Moved to [`LightStoreMut::bake_queue_step`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().bake_queue_step`")]
    pub fn bake_queue_step(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gpu: &mut GpuWorld,
        world: &svet_world::World,
        view: &crate::bake::QueueView,
    ) -> Option<Result<crate::bake::QueueStats, crate::bake::BakeError>> {
        self.light_mut()
            .bake_queue_step(device, queue, gpu, world, view)
    }

    /// Moved to [`LightStoreMut::rebake_digs`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().rebake_digs`")]
    pub fn rebake_digs(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gpu: &mut GpuWorld,
        world: &svet_world::World,
        settings: &crate::bake::BakeSettings,
        progress: &mut dyn FnMut(&crate::bake::BakeProgress),
    ) -> Option<Result<crate::bake::DigReport, crate::bake::BakeError>> {
        self.light_mut()
            .rebake_digs(device, queue, gpu, world, settings, progress)
    }

    /// Moved to [`LightStoreMut::set_count_store`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_count_store`")]
    pub fn set_count_store(&mut self, on: bool) {
        self.light_mut().set_count_store(on)
    }

    /// Moved to [`LightStore::counts_store`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().counts_store`")]
    pub fn counts_store(&self) -> bool {
        self.light().counts_store()
    }

    /// Moved to [`LightStore::read_history_rejections`], through [`Frame::light`].
    #[deprecated(
        since = "0.92.0",
        note = "use `Frame::light().read_history_rejections`"
    )]
    pub fn read_history_rejections(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> [u32; 4] {
        self.light().read_history_rejections(device, queue)
    }

    /// Moved to [`LightStoreMut::set_light_hooks`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_light_hooks`")]
    pub fn set_light_hooks(&mut self, hooks: LightHooks) {
        self.light_mut().set_light_hooks(hooks)
    }

    /// Moved to [`LightStore::read_store_stats`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().read_store_stats`")]
    pub fn read_store_stats(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> crate::bake::StoreStats {
        self.light().read_store_stats(device, queue)
    }

    /// Moved to [`LightStore::copy_store_stats`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().copy_store_stats`")]
    pub fn copy_store_stats(&self, encoder: &mut wgpu::CommandEncoder) {
        self.light().copy_store_stats(encoder)
    }

    /// Moved to [`LightStore::try_store_stats`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().try_store_stats`")]
    pub fn try_store_stats(&self, device: &wgpu::Device) -> Option<(crate::bake::StoreStats, u64)> {
        self.light().try_store_stats(device)
    }

    /// Moved to [`LightStoreMut::set_missing_light`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_missing_light`")]
    pub fn set_missing_light(&mut self, queue: &wgpu::Queue, mode: crate::bake::MissingLight) {
        self.light_mut().set_missing_light(queue, mode)
    }

    /// Moved to [`LightStore::missing_light`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().missing_light`")]
    pub fn missing_light(&self) -> crate::bake::MissingLight {
        self.light().missing_light()
    }

    /// Moved to [`LightStore::store_blocking_reads`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().store_blocking_reads`")]
    pub fn store_blocking_reads(&self) -> u64 {
        self.light().store_blocking_reads()
    }

    /// Moved to [`LightStore::store`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().store`")]
    pub fn store(&self) -> &crate::bake::Store {
        self.light().store()
    }

    /// Moved to [`LightStore::read_store_block`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().read_store_block`")]
    pub fn read_store_block(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        coord: ChunkCoord,
    ) -> Option<Vec<u32>> {
        self.light().read_store_block(device, queue, coord)
    }

    /// Moved to [`LightStore::read_table_word`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().read_table_word`")]
    pub fn read_table_word(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        coord: ChunkCoord,
    ) -> Option<u32> {
        self.light().read_table_word(device, queue, coord)
    }

    /// Moved to [`LightStoreMut::set_bake_thread`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_bake_thread`")]
    pub fn set_bake_thread(&mut self, queue: &wgpu::Queue, on: bool) {
        self.light_mut().set_bake_thread(queue, on)
    }

    /// Moved to [`LightStore::bake_thread`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_thread`")]
    pub fn bake_thread(&self) -> bool {
        self.light().bake_thread()
    }

    /// Moved to [`LightStoreMut::set_bake_depth`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_bake_depth`")]
    pub fn set_bake_depth(&mut self, depth: usize) {
        self.light_mut().set_bake_depth(depth)
    }

    /// Moved to [`LightStoreMut::set_apply_cap`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_apply_cap`")]
    pub fn set_apply_cap(&mut self, bytes: usize) {
        self.light_mut().set_apply_cap(bytes)
    }

    /// Moved to [`LightStore::apply_cap`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().apply_cap`")]
    pub fn apply_cap(&self) -> usize {
        self.light().apply_cap()
    }

    /// Moved to [`LightStoreMut::set_bake_slots`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().set_bake_slots`")]
    pub fn set_bake_slots(&mut self, slots: usize) {
        self.light_mut().set_bake_slots(slots)
    }

    /// Moved to [`LightStore::bake_round_trip`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_round_trip`")]
    pub fn bake_round_trip(&self) -> crate::BakeRoundTrip {
        self.light().bake_round_trip()
    }

    /// Moved to [`LightStore::bake_snapshot_reach`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_snapshot_reach`")]
    pub fn bake_snapshot_reach(&self) -> [u64; 4] {
        self.light().bake_snapshot_reach()
    }

    /// Moved to [`LightStore::bake_render_laps`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_render_laps`")]
    pub fn bake_render_laps(&self) -> &[[f32; 8]] {
        self.light().bake_render_laps()
    }

    /// Moved to [`LightStore::bake_lists_applied`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_lists_applied`")]
    pub fn bake_lists_applied(&self) -> crate::ListsApplied {
        self.light().bake_lists_applied()
    }

    /// Moved to [`LightStore::bake_dig_waits`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_dig_waits`")]
    pub fn bake_dig_waits(&self) -> &[[f32; 3]] {
        self.light().bake_dig_waits()
    }

    /// Moved to [`LightStore::bake_frame_issue`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_frame_issue`")]
    pub fn bake_frame_issue(&self) -> (f64, u64) {
        self.light().bake_frame_issue()
    }

    /// Moved to [`LightStore::bake_frame_wait_parts`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_frame_wait_parts`")]
    pub fn bake_frame_wait_parts(&self) -> Option<([f64; 6], f64)> {
        self.light().bake_frame_wait_parts()
    }

    /// Moved to [`LightStore::bake_frame_wait_span`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_frame_wait_span`")]
    pub fn bake_frame_wait_span(&self) -> Option<f64> {
        self.light().bake_frame_wait_span()
    }

    /// Moved to [`LightStore::bake_snapshot_ms`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_snapshot_ms`")]
    pub fn bake_snapshot_ms(&self) -> &[f32] {
        self.light().bake_snapshot_ms()
    }

    /// Moved to [`LightStore::bake_thread_cycles`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_thread_cycles`")]
    pub fn bake_thread_cycles(&self) -> Vec<[f64; 4]> {
        self.light().bake_thread_cycles()
    }

    /// Moved to [`LightStore::bake_frame_apply`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_frame_apply`")]
    pub fn bake_frame_apply(&self) -> (f64, usize) {
        self.light().bake_frame_apply()
    }

    /// Moved to [`LightStore::bake_fade_frames`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_fade_frames`")]
    pub fn bake_fade_frames(&self) -> [u64; 2] {
        self.light().bake_fade_frames()
    }

    /// Moved to [`LightStore::store_holds`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().store_holds`")]
    pub fn store_holds(&self, coord: svet_world::ChunkCoord) -> Option<(bool, bool)> {
        self.light().store_holds(coord)
    }

    /// Moved to [`LightStore::wait_bake_step`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().wait_bake_step`")]
    pub fn wait_bake_step(&self) {
        self.light().wait_bake_step()
    }

    /// Moved to [`LightStore::bake_thread_running`], through [`Frame::light`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light().bake_thread_running`")]
    pub fn bake_thread_running(&self) -> bool {
        self.light().bake_thread_running()
    }

    /// Moved to [`LightStoreMut::share_bake_world`], through [`Frame::light_mut`].
    #[deprecated(since = "0.92.0", note = "use `Frame::light_mut().share_bake_world`")]
    pub fn share_bake_world(&mut self, world: Arc<svet_world::World>) {
        self.light_mut().share_bake_world(world)
    }
}
