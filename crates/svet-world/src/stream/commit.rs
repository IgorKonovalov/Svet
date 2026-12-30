//! Poll-time result absorption, clip/store commit and spill scheduling extracted from
//! `stream/mod.rs` (ADR-0003).

use super::workers::{DemoteJob, LodChunk, SpillJob, chunk_is_non_uniform};
use super::*;

/// What one batch of finished jobs leaves for the store and the queue: full chunks to insert,
/// those of them inserted outside the full band, and chunks to queue again if still wanted.
pub(super) struct Absorbed {
    pub(super) inserts: Vec<LoadedFull>,
    pub(super) outside: Vec<ChunkCoord>,
    pub(super) requeue: Vec<ChunkCoord>,
    /// Finished coarse calls, in arrival order; `None` an `Unsupported` answer.
    pub(super) clips: Vec<(ClipCoord, Option<ClipChunk>, Option<Prepared>)>,
    /// Popped clip jobs skipped as stale via [`SharedFocus`].
    pub(super) clip_skipped: Vec<ClipCoord>,
    /// Finished overlay builds, in arrival order.
    pub(super) overlays: Vec<(ChunkCoord, u64, Arc<ChunkMips>)>,
    /// Generated chunks of the LOD-only loads inserted, for the keep.
    pub(super) kept: Vec<(ChunkCoord, Box<Chunk>)>,
    /// LOD-tier feed transitions deferred so the whole poll commits in one post-lock batch.
    pub(super) lod_feed_ops: Vec<(ChunkCoord, ChunkState)>,
    /// Sole-owner unedited chunks discarded before insertion, to be freed on worker threads.
    pub(super) trash: Vec<Box<Chunk>>,
}

/// Output of [`Streamer::commit_residency`].
pub(super) struct ResidencyCommitted {
    pub(super) evict: Vec<(ChunkCoord, Tier)>,
    pub(super) demoting: Vec<Held>,
    pub(super) placed: Vec<ChunkCoord>,
    pub(super) trash: Vec<Box<Chunk>>,
}

impl Streamer {
    /// Takes each finished job's result in order: LOD-only chunks and demotions are applied
    /// here, full chunks are returned for the store's write lock, failures are recorded.
    pub(super) fn absorb_done(
        &mut self,
        world: &World,
        done: Vec<Done>,
        ev: &mut StreamEvents,
    ) -> Absorbed {
        let keep_full2 = self.plan.residency.keep_full2();
        let keep_lod2 = self.plan.residency.keep_lod2();
        let mut inserts: Vec<LoadedFull> = Vec::new();
        let mut outside = Vec::new();
        let mut requeue = Vec::new();
        let mut clips = Vec::new();
        let mut clip_skipped = Vec::new();
        let mut overlays = Vec::new();
        let mut kept = Vec::new();
        let mut lod_feed_ops = Vec::new();
        let mut trash = Vec::new();
        for d in done {
            match d {
                Done::Full {
                    coord,
                    chunk,
                    restored,
                    kept,
                    non_uniform,
                    prepared,
                    taken,
                } => {
                    if kept {
                        self.promoted += 1;
                    } else if restored {
                        self.restored += 1;
                    } else {
                        self.generated += 1;
                    }
                    self.plan.in_flight.remove(&coord);
                    let since = self.plan.wanted_since.remove(&coord);
                    let d = self.plan.d2(coord);
                    // A chunk that left both bands while it loaded is dropped, or goes back
                    // to persistence if it holds edits.
                    if d > keep_lod2 {
                        self.persist_or_trash(coord, chunk, &mut trash);
                        requeue.push(coord);
                        continue;
                    }
                    // Past the full band it is inserted anyway; the next poll's sweep demotes
                    // it (this poll's sweep runs before the insert, so it cannot).
                    if d > keep_full2 {
                        outside.push(coord);
                    }
                    inserts.push((coord, chunk, non_uniform));
                    ev.loaded.push((coord, Tier::Full));
                    ev.taken.push(taken);
                    if let Some(p) = prepared {
                        ev.prepared.push((coord, p));
                    }
                    let since = since.unwrap_or(self.plan.tick);
                    ev.latency_ticks
                        .push(u32::try_from(self.plan.tick - since).unwrap_or(u32::MAX));
                }
                Done::Lod {
                    coord,
                    mut mips,
                    generated,
                    chunk,
                } => {
                    if generated {
                        self.generated += 1;
                    }
                    self.plan.in_flight.remove(&coord);
                    if self.plan.d2(coord) <= keep_lod2 && !self.plan.resident.contains_key(&coord)
                    {
                        let stamped = {
                            let pending = crate::store::lock(&world.store.pending);
                            if pending.has(coord) {
                                let mut c = match &chunk {
                                    LodChunk::Generated(b) | LodChunk::Spilled(b) => (**b).clone(),
                                    LodChunk::Ram(r) => read(r).clone(),
                                };
                                pending.peek(coord, &mut c).then_some(c)
                            } else {
                                None
                            }
                        };
                        if let Some(c) = stamped {
                            mips = Arc::new(ChunkMips::build(&c));
                        }
                        world.put_lod(coord, mips);
                        lod_feed_ops.push((coord, ChunkState::Lod));
                        self.plan.set_resident(coord, Tier::LodOnly);
                        ev.loaded.push((coord, Tier::LodOnly));
                        if self.keep_cap_bytes() > 0
                            && let LodChunk::Generated(c) = chunk
                        {
                            kept.push((coord, c));
                        }
                    }
                    requeue.push(coord);
                }
                Done::Demoted { coord, mips } => {
                    self.plan.in_flight.remove(&coord);
                    if self.plan.wanted_tier(coord) != Some(Tier::Full)
                        && self.plan.d2(coord) <= keep_lod2
                    {
                        world.put_lod(coord, mips);
                        lod_feed_ops.push((coord, ChunkState::Lod));
                        self.plan.set_resident(coord, Tier::LodOnly);
                        ev.demoted.push(coord);
                    } else {
                        // Wanted full again, or out of range: the mirror still holds the
                        // full chunk it had, so report it gone.
                        lod_feed_ops.push((coord, ChunkState::Gone));
                        self.plan.unset_resident(coord);
                        ev.evicted.push(coord);
                        requeue.push(coord);
                    }
                }
                Done::LoadFailed { coord, kind } => {
                    self.plan.in_flight.remove(&coord);
                    self.plan.wanted_since.remove(&coord);
                    self.plan.load_failed.insert(coord);
                    ev.errors.push(StreamError::Spill { coord, kind });
                }
                Done::Spilled { coord, result } => {
                    self.spilling.remove(&coord);
                    if let Err(kind) = result {
                        self.spill_failed.insert(coord);
                        ev.errors.push(StreamError::Spill { coord, kind });
                    }
                }
                Done::Clip {
                    at,
                    chunk,
                    prepared,
                } => clips.push((at, chunk, prepared)),
                Done::Overlay { coord, seq, mips } => overlays.push((coord, seq, mips)),
                Done::Skipped { coord } => {
                    self.plan.in_flight.remove(&coord);
                    self.plan.wanted_since.remove(&coord);
                    if !self.shared.focus.is_stale_near(coord) {
                        requeue.push(coord);
                    }
                }
                Done::ClipSkipped { at } => clip_skipped.push(at),
                Done::Panicked(e) => std::panic::resume_unwind(e),
            }
        }
        Absorbed {
            inserts,
            outside,
            requeue,
            clips,
            clip_skipped,
            overlays,
            kept,
            lod_feed_ops,
            trash,
        }
    }

    /// The clip levels' share of a poll: the sweep's evictions, then the finished coarse
    /// calls inserted where still kept, each with the overlay written over it. An
    /// `Unsupported` answer turns the far field off: the clip queue is emptied and every
    /// resident clip chunk dropped, and the overlay with them. Returns the clip chunks
    /// inserted.
    pub(super) fn commit_clips(
        &mut self,
        world: &World,
        clips: Vec<(ClipCoord, Option<ClipChunk>, Option<Prepared>)>,
        clip_skipped: Vec<ClipCoord>,
        ev: &mut StreamEvents,
    ) -> ClipSet {
        let oracle = oracle(&self.plan);
        let mut inserted = ClipSet::default();
        let Some(plan) = &mut self.clip else {
            return inserted;
        };
        if plan.unsupported {
            return inserted;
        }
        let mut requeue_clips = Vec::new();
        for at in clip_skipped {
            if let Some(key) = plan.skipped(
                at,
                &self.plan.focus,
                self.plan.residency.r_full,
                self.plan.tick,
            ) {
                requeue_clips.push(key);
            }
        }
        if !requeue_clips.is_empty() {
            let mut q = lock(&self.shared.queue);
            for key in requeue_clips {
                let pos = q.clip.partition_point(|k| *k > key);
                q.clip.insert(pos, key);
            }
            drop(q);
            self.shared.wake.notify_all();
        }
        if plan.sweep_due() {
            for at in plan.sweep(oracle) {
                world.remove_clip(at);
                ev.clip_evicted.push(at);
            }
        }
        for (at, chunk, prepared) in clips {
            let Some(mut chunk) = chunk else {
                let mut q = lock(&self.shared.queue);
                q.clip.clear();
                q.overlay.clear();
                drop(q);
                world.clear_coarse_clip_source();
                for at in plan.disable() {
                    world.remove_clip(at);
                    ev.clip_evicted.push(at);
                }
                self.overlay.clear();
                self.overlay_wanted.clear();
                self.overlay_bytes = 0;
                inserted.clear();
                return inserted;
            };
            self.generated_clip += 1;
            if let Some(ticks) = plan.arrived(at, self.plan.tick) {
                // A result is of the chunk as generated: one the overlay rewrote has none.
                let overlaid = overlay_into(&self.overlay, at, &mut chunk);
                if !overlaid && let Some(p) = prepared {
                    ev.clip_prepared.push((at, p));
                }
                world.insert_streamed_clip(at, Arc::new(chunk), overlaid);
                inserted.insert(at);
                ev.clip_loaded.push(at);
                ev.clip_latency_ticks.push(ticks);
            }
        }
        inserted
    }

    /// The sweep, then under the store's write lock the inserts (each written by the pending
    /// placements that meet it first, ADR-0066), the evictions and the full chunks of the
    /// demotions leaving the store; then persisting outside the lock. Returns the evictions,
    /// the demoted chunks, whose mips a worker builds, and the inserted chunks a placement
    /// changed.
    pub(super) fn commit_residency(
        &mut self,
        world: &World,
        mut inserts: Vec<LoadedFull>,
        outside: Vec<ChunkCoord>,
        mut feed_ops: Vec<(ChunkCoord, ChunkState)>,
        mut trash: Vec<Box<Chunk>>,
    ) -> ResidencyCommitted {
        let mut evict = Vec::new();
        let mut demote = Vec::new();
        if self.plan.sweep {
            self.plan.sweep = false;
            (evict, demote) = self.plan.sweep_lists();
        }
        // Checked by the next sweep, which a full scan would find them in. The sweep above ran
        // before these chunks are inserted below.
        self.plan.recheck_later(outside);
        // Before `world.store.write_lock()`: snapshot and blit matching pending placements into
        // newly loaded chunks while `world.store.chunks` is unlocked (Plan 0084 Phase 1).
        let (pending_watermark, pre_blitted) = if !inserts.is_empty() {
            let (watermark, jobs) = {
                let pending = crate::store::lock(&world.store.pending);
                if pending.list.is_empty() {
                    (pending.watermark(), Vec::new())
                } else {
                    let coords: Vec<ChunkCoord> = inserts.iter().map(|(c, _, _)| *c).collect();
                    pending.snapshot_for(&coords)
                }
            };
            let mut flags = vec![false; inserts.len()];
            for (i, chunk_jobs) in jobs.into_iter().enumerate() {
                if chunk_jobs.is_empty() {
                    continue;
                }
                let (coord, ref chunk, ref mut non_uniform) = inserts[i];
                let mut guard = crate::store::write(chunk);
                let mut changed = false;
                for job in &chunk_jobs {
                    #[cfg(test)]
                    if let Some(hook) = &self.plan.on_pending_blit {
                        hook();
                    }
                    changed |= job.blit(coord, &mut guard);
                }
                if changed {
                    guard.mark_edited();
                    *non_uniform = chunk_is_non_uniform(&guard);
                    flags[i] = true;
                }
            }
            (watermark, flags)
        } else {
            (0, Vec::new())
        };
        // Chunks inserted now that the sweep found outside their bands are left for the next
        // sweep; none is both inserted and removed in one poll.
        let mut removed = Vec::new();
        let mut demoting = Vec::new();
        let mut placed = Vec::new();
        let mut inserted_coords = Vec::with_capacity(inserts.len());
        let mut external_bumps = 0u64;
        let needs_store_lock = !inserts.is_empty()
            || !demote.is_empty()
            || evict.iter().any(|(_, tier)| *tier == Tier::Full);
        if needs_store_lock {
            feed_ops.reserve(inserts.len() + evict.len());
            let mut map = world.store.write_lock_with_ops(feed_ops);
            if !inserts.is_empty() {
                let mut pending = crate::store::lock(&world.store.pending);
                for (i, (coord, chunk, mut non_uniform)) in inserts.into_iter().enumerate() {
                    let mut changed = pre_blitted[i];
                    if !pending.list.is_empty()
                        && pending.consume_and_apply_since(pending_watermark, coord, &chunk)
                    {
                        changed = true;
                        non_uniform = chunk_is_non_uniform(&crate::store::read(&chunk));
                    }
                    if changed {
                        placed.push(coord);
                    }
                    map.insert(coord, chunk);
                    inserted_coords.push((coord, non_uniform));
                }
            }
            for &(coord, tier) in &evict {
                if tier == Tier::Full
                    && let Some(chunk) = map.remove(coord)
                {
                    removed.push((coord, chunk));
                }
            }
            for &coord in &demote {
                if let Some(chunk) = map.take(coord) {
                    demoting.push((coord, chunk));
                }
            }
            (feed_ops, external_bumps) = map.finish_map();
        }
        // Outside `world.store.write_lock()`: plan residency updates, single-lock LOD-map drops
        // and the single batched ChangeFeed commit never hold `chunks.write()` (Plan 0151, ADR-0152).
        let mut promoted_lods = Vec::new();
        for (coord, non_uniform) in inserted_coords {
            let prev = self.plan.set_resident(coord, Tier::Full);
            if non_uniform {
                self.plan.set_surface(coord, true);
            } else if prev == Some(Tier::Full) {
                self.plan.set_surface(coord, false);
            }
            if prev == Some(Tier::LodOnly) {
                // A promotion: the insert moved the chunk's index entry to `Full`.
                promoted_lods.push(coord);
            }
        }
        let mut evicted_lods = Vec::new();
        for &(coord, tier) in &evict {
            if tier != Tier::Full {
                evicted_lods.push(coord);
            }
            self.plan.unset_resident(coord);
        }
        world.drop_lods_batch(&promoted_lods, &evicted_lods, &mut feed_ops);
        if !feed_ops.is_empty() || external_bumps > 0 {
            world.store.feed.apply_batch(&feed_ops, external_bumps);
        }
        // Outside the map lock: persisting reads each chunk's flag under its own lock, and
        // sole-owner unedited chunks go to `trash` for worker-thread deallocation.
        for (coord, chunk) in removed {
            self.persist_or_trash(coord, chunk, &mut trash);
        }
        for (coord, chunk) in &demoting {
            self.persist_or_trash(*coord, chunk.clone(), &mut trash);
            // Neither in the store nor LOD-only until its mips arrive; the mirror keeps the
            // full chunk it has meanwhile.
            self.plan.unset_resident(*coord);
            self.plan.in_flight.insert(*coord, Tier::LodOnly);
        }
        ResidencyCommitted {
            evict,
            demoting,
            placed,
            trash,
        }
    }

    /// Queues the spill writes now due and the demotions' mips, then the loads of chunks
    /// still wanted at a tier they lack.
    pub(super) fn schedule_io(&mut self, demoting: Vec<Held>, requeue: Vec<ChunkCoord>) {
        let spills = {
            let persisted = lock(&self.shared.persisted);
            self.spills_due(&persisted)
        };
        if !spills.is_empty() || !demoting.is_empty() {
            let mut q = lock(&self.shared.queue);
            for job in spills {
                self.spilling.insert(job.coord);
                q.io.push_back(job);
            }
            for (coord, chunk) in demoting {
                q.demote.push_back(DemoteJob { coord, chunk });
            }
            drop(q);
            self.shared.wake.notify_all();
        }
        for c in requeue {
            self.requeue(c);
        }
    }

    /// Spill writes that bring persisted RAM under the cap, oldest entries first, skipping
    /// entries already being written or whose write failed.
    fn spills_due(&self, p: &Persisted) -> Vec<SpillJob> {
        let mut jobs = Vec::new();
        if self.shared.spill_dir.is_none() {
            return jobs;
        }
        let cap = self.cfg.persist.ram_cap_bytes;
        let mut bytes: u64 = p
            .ram
            .iter()
            .filter(|(c, _)| !self.spilling.contains(c))
            .map(|(_, e)| e.bytes)
            .sum();
        for (&seq, &coord) in &p.by_seq {
            if bytes <= cap {
                break;
            }
            if self.spilling.contains(&coord) || self.spill_failed.contains(&coord) {
                continue;
            }
            bytes -= p.ram[&coord].bytes;
            jobs.push(SpillJob { coord, seq });
        }
        jobs
    }
}

/// Writes every overlay entry under clip chunk `at` over its cells, in chunk order.
pub(super) fn overlay_into(
    overlay: &ChunkMap<Overlaid>,
    at: ClipCoord,
    chunk: &mut ClipChunk,
) -> bool {
    if overlay.is_empty() {
        return false;
    }
    let mut under: Vec<ChunkCoord> = overlay
        .keys()
        .copied()
        .filter(|&c| ClipCoord::of_chunk(at.level, c) == at)
        .collect();
    under.sort_unstable();
    for &c in &under {
        chunk.patch(at, c, &overlay[&c].mips);
    }
    !under.is_empty()
}

/// Whether the residency checks its incremental updates against a rebuild (test support).
pub(super) fn oracle(plan: &ResidencyPlan) -> bool {
    #[cfg(any(test, feature = "stream-oracle"))]
    return plan.oracle;
    #[cfg(not(any(test, feature = "stream-oracle")))]
    {
        let _ = plan;
        false
    }
}
