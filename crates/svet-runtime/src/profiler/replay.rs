//! Bounded RAM rings for profiler timeline viewport replay (Plan 0193):
//! - [`ThumbnailRing`]: 2-tier decimated `256x144` RGB8 (`110,592 B`/frame) retention covering
//!   the full `3,600`-frame (`60 s`) timeline inside `<= 110 MiB` RAM (`1:1` for the newest
//!   [`THUMB_TIER1_FRAMES`] = `240` frames, `1:5` (`frame_index % 5 == 0`) up to
//!   [`THUMB_WINDOW_FRAMES`] = `3,600` frames; at most `913` frames = `96.3 MiB <= 110 MiB`,
//!   recycling evicted `Vec<u8>` buffers via `Arc::try_unwrap` and freeing all RAM on `clear()`).
//! - [`FramePoseRing`]: up to [`POSE_RING_CAP`] (`3,600`) [`FramePose`] records (`< 256 KiB`,
//!   allocated lazily and freed on `clear()`).

use super::FramePose;
use std::collections::VecDeque;
use std::sync::Arc;

/// Width in pixels of captured timeline replay thumbnails (`256 * 4 = 1024 B/row` GPU staging).
pub const THUMB_WIDTH: u32 = 256;

/// Height in pixels of captured timeline replay thumbnails (`16:9` aspect).
pub const THUMB_HEIGHT: u32 = 144;

/// Tightly packed RGB8 byte size of one retained thumbnail (`256 * 144 * 3 = 110,592 B`).
pub const THUMB_RGB_BYTES: usize = (THUMB_WIDTH * THUMB_HEIGHT * 3) as usize;

/// Tightly packed RGBA8 byte size of one GPU staging frame (`256 * 144 * 4 = 147,456 B`).
pub const THUMB_RGBA_BYTES: usize = (THUMB_WIDTH * THUMB_HEIGHT * 4) as usize;

/// Tier 1 (recent window): exact `1:1` (`60 Hz`) thumbnail retention for the newest `240` frames.
pub const THUMB_TIER1_FRAMES: usize = 240;

/// Tier 2 (older timeline): `1:5` (`12 Hz`, 1 frame every `83 ms`) retention stride.
pub const THUMB_TIER2_STRIDE: u64 = 5;

/// Full timeline window covered by 2-tier thumbnail retention (`3,600` frames = `60 s` @ 60 Hz).
pub const THUMB_WINDOW_FRAMES: usize = 3_600;

/// Maximum `256x144` RGB8 thumbnails retained simultaneously (`240 + 3,360 / 5 + 1 anchor = 913`
/// frames, `100,970,496 B = 96.29 MiB <= 110 MiB`).
pub const THUMB_RING_CAP: usize = THUMB_TIER1_FRAMES
    + (THUMB_WINDOW_FRAMES - THUMB_TIER1_FRAMES) / THUMB_TIER2_STRIDE as usize
    + 1;

/// Maximum age retained so `latest_at_or_before(frame)` always finds a Tier-2 anchor within
/// `<= 4` frames across the entire `3,600`-frame timeline regardless of alignment.
const THUMB_MAX_AGE: u64 = (THUMB_WINDOW_FRAMES as u64) + THUMB_TIER2_STRIDE - 1;

/// Maximum per-frame [`FramePose`] records retained in RAM (~60 s @ 60 fps, `< 256 KiB`).
pub const POSE_RING_CAP: usize = 3_600;

/// One `256x144` RGB8 thumbnail captured for a specific profiler frame index, shared cheaply
/// across snapshots via [`Arc`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameThumbnail {
    /// Profiler frame index matching [`super::ProfilerFrame::index`].
    pub frame_index: u64,
    /// Thumbnail width in pixels (`256`).
    pub width: u32,
    /// Thumbnail height in pixels (`144`).
    pub height: u32,
    /// Tightly packed RGB8 pixels (`width * height * 3` bytes).
    pub rgb: Arc<Vec<u8>>,
}

/// 2-tier bounded RAM ring of `256x144` RGB8 thumbnails covering the full `3,600`-frame (`60 s`)
/// timeline inside `<= 110 MiB` RAM (Plan 0193).
///
/// - Tier 1: retains every frame (`1:1`) within the newest [`THUMB_TIER1_FRAMES`] (`240`) frames.
/// - Tier 2: as frames age past `newest_idx - 240`, retains frames with `frame_index % 5 == 0`
///   (`1:5`, `12 Hz`) up to `newest_idx - 3,600`, recycling evicted `Vec<u8>` buffers via
///   [`Arc::try_unwrap`] so steady-state recording allocates `0` new pixel buffers.
#[derive(Clone, Debug, Default)]
pub struct ThumbnailRing {
    frames: VecDeque<FrameThumbnail>,
    /// All stored entries strictly below this frame index already satisfy Tier-2 (`idx % 5 == 0`).
    decimated_below: u64,
}

impl ThumbnailRing {
    /// Creates an empty ring with `0 B` allocated.
    pub const fn new() -> Self {
        Self {
            frames: VecDeque::new(),
            decimated_below: 0,
        }
    }

    /// Number of thumbnails currently stored (`0..=THUMB_RING_CAP`).
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Whether no thumbnails are stored.
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Total RGB8 pixel bytes currently retained in the ring (`<= 100,970,496 B <= 110 MiB`).
    pub fn pixel_bytes(&self) -> usize {
        self.frames.iter().map(|t| t.rgb.len()).sum()
    }

    /// Frees all stored thumbnails and shrinks the backing ring to `0`.
    pub fn clear(&mut self) {
        self.frames.clear();
        self.frames.shrink_to_fit();
        self.decimated_below = 0;
    }

    /// Prunes frames older than the `3,600`-frame window and decimates newly aged Tier-1 frames
    /// to Tier-2 (`frame_index % 5 == 0`), returning one uniquely owned evicted `Vec<u8>` for
    /// buffer recycling when available.
    fn prune_and_decimate(&mut self, newest_idx: u64) -> Option<Vec<u8>> {
        let mut recycled = None;
        while self
            .frames
            .front()
            .is_some_and(|f| newest_idx.saturating_sub(f.frame_index) >= THUMB_MAX_AGE)
        {
            if let Some(old) = self.frames.pop_front()
                && recycled.is_none()
            {
                recycled = Arc::try_unwrap(old.rgb).ok();
            }
        }
        let tier1_start = newest_idx.saturating_sub((THUMB_TIER1_FRAMES - 1) as u64);
        if tier1_start > self.decimated_below {
            let start = self
                .frames
                .partition_point(|t| t.frame_index < self.decimated_below);
            let end = self.frames.partition_point(|t| t.frame_index < tier1_start);
            for i in (start..end).rev() {
                if !self.frames[i]
                    .frame_index
                    .is_multiple_of(THUMB_TIER2_STRIDE)
                    && let Some(old) = self.frames.remove(i)
                    && recycled.is_none()
                {
                    recycled = Arc::try_unwrap(old.rgb).ok();
                }
            }
            self.decimated_below = tier1_start;
        }
        recycled
    }

    /// Appends one `256x144` thumbnail for `frame_index` from either a `THUMB_RGBA_BYTES` GPU
    /// staging slice (stripping the unused alpha channel into compact RGB8) or a `THUMB_RGB_BYTES`
    /// RGB8 slice, enforcing 2-tier retention and recycling evicted pixel buffers.
    pub fn push(&mut self, frame_index: u64, pixels: &[u8]) {
        let is_rgba = pixels.len() == THUMB_RGBA_BYTES;
        if !is_rgba && pixels.len() != THUMB_RGB_BYTES {
            return;
        }
        let newest_idx = self
            .frames
            .back()
            .map_or(frame_index, |last| last.frame_index.max(frame_index));
        if newest_idx.saturating_sub(frame_index) >= THUMB_MAX_AGE {
            return;
        }
        let tier1_start = newest_idx.saturating_sub((THUMB_TIER1_FRAMES - 1) as u64);
        if frame_index < tier1_start && !frame_index.is_multiple_of(THUMB_TIER2_STRIDE) {
            return;
        }
        let mut recycled = self.prune_and_decimate(newest_idx);

        let is_new_back = self
            .frames
            .back()
            .is_none_or(|last| frame_index > last.frame_index);
        let replace_pos = if is_new_back {
            None
        } else {
            let pos = self.frames.partition_point(|t| t.frame_index < frame_index);
            self.frames
                .get(pos)
                .filter(|existing| existing.frame_index == frame_index)
                .map(|_| pos)
        };
        if replace_pos.is_none() {
            while self.frames.len() >= THUMB_RING_CAP {
                if let Some(old) = self.frames.pop_front()
                    && recycled.is_none()
                {
                    recycled = Arc::try_unwrap(old.rgb).ok();
                }
            }
        }
        let mut buf = recycled.unwrap_or_else(|| Vec::with_capacity(THUMB_RGB_BYTES));
        if is_rgba {
            buf.resize(THUMB_RGB_BYTES, 0);
            for (dst, src) in buf.chunks_exact_mut(3).zip(pixels.chunks_exact(4)) {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
            }
        } else {
            buf.clear();
            buf.extend_from_slice(pixels);
        }
        let thumb = FrameThumbnail {
            frame_index,
            width: THUMB_WIDTH,
            height: THUMB_HEIGHT,
            rgb: Arc::new(buf),
        };
        if is_new_back {
            self.frames.push_back(thumb);
        } else if let Some(pos) = replace_pos {
            self.frames[pos] = thumb;
        } else {
            // Keep ascending frame_index order if an async slot arrives slightly out of sequence.
            let pos = self.frames.partition_point(|t| t.frame_index < frame_index);
            self.frames.insert(pos, thumb);
        }
    }

    /// Inserts an already-wrapped [`FrameThumbnail`] (used when merging snapshots in `svet-editor`),
    /// enforcing 2-tier retention and the [`THUMB_RING_CAP`] ceiling without copying pixel bytes.
    pub fn push_shared(&mut self, thumb: FrameThumbnail) {
        if thumb.rgb.len() != (thumb.width as usize) * (thumb.height as usize) * 3 {
            return;
        }
        let frame_index = thumb.frame_index;
        let newest_idx = self
            .frames
            .back()
            .map_or(frame_index, |last| last.frame_index.max(frame_index));
        if newest_idx.saturating_sub(frame_index) >= THUMB_MAX_AGE {
            return;
        }
        let tier1_start = newest_idx.saturating_sub((THUMB_TIER1_FRAMES - 1) as u64);
        if frame_index < tier1_start && !frame_index.is_multiple_of(THUMB_TIER2_STRIDE) {
            return;
        }
        let _ = self.prune_and_decimate(newest_idx);
        if self
            .frames
            .back()
            .is_none_or(|last| frame_index > last.frame_index)
        {
            while self.frames.len() >= THUMB_RING_CAP {
                self.frames.pop_front();
            }
            self.frames.push_back(thumb);
        } else {
            let pos = self.frames.partition_point(|t| t.frame_index < frame_index);
            if let Some(existing) = self.frames.get_mut(pos)
                && existing.frame_index == frame_index
            {
                *existing = thumb;
            } else {
                while self.frames.len() >= THUMB_RING_CAP {
                    self.frames.pop_front();
                }
                let pos = self.frames.partition_point(|t| t.frame_index < frame_index);
                self.frames.insert(pos, thumb);
            }
        }
    }

    /// Exact thumbnail for `frame_index`, if retained at exact 1:1 or on a Tier-2 multiple of 5.
    pub fn get(&self, frame_index: u64) -> Option<&FrameThumbnail> {
        let pos = self.frames.partition_point(|t| t.frame_index < frame_index);
        self.frames
            .get(pos)
            .filter(|t| t.frame_index == frame_index)
    }

    /// Most recent thumbnail with `t.frame_index <= frame_index`, or `None` if the ring is empty
    /// or all retained thumbnails are strictly newer than `frame_index`. Across any full
    /// `3,600`-frame recording, this always returns a thumbnail within `<= 4` frames (`<= 67 ms`).
    pub fn latest_at_or_before(&self, frame_index: u64) -> Option<&FrameThumbnail> {
        let pos = self
            .frames
            .partition_point(|t| t.frame_index <= frame_index);
        pos.checked_sub(1).and_then(|i| self.frames.get(i))
    }

    /// Newest captured thumbnail, if any.
    pub fn latest(&self) -> Option<&FrameThumbnail> {
        self.frames.back()
    }

    /// Cheap [`Arc`]-cloned list of all stored thumbnails (oldest first) for frozen snapshots.
    pub fn snapshot_all(&self) -> Vec<FrameThumbnail> {
        self.frames.iter().cloned().collect()
    }

    /// Cheap [`Arc`]-cloned newest thumbnail for live streaming snapshots (avoids cloning every
    /// `Arc` handle on every live poll).
    pub fn snapshot_latest(&self) -> Vec<FrameThumbnail> {
        self.frames.back().cloned().into_iter().collect()
    }
}

/// One frame's recorded [`FramePose`] paired with its profiler frame index.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FramePoseEntry {
    /// Profiler frame index matching [`super::ProfilerFrame::index`].
    pub frame_index: u64,
    /// Recorded camera, time-of-day, and simulation pose for [`Self::frame_index`].
    pub pose: FramePose,
}

/// Bounded `3,600`-frame RAM ring of [`FramePose`] records (`< 256 KiB`, Plan 0193 Phase 2).
///
/// Allocates `0 B` while idle and frees backing storage on [`Self::clear`].
#[derive(Clone, Debug, Default)]
pub struct FramePoseRing {
    entries: VecDeque<FramePoseEntry>,
}

impl FramePoseRing {
    /// Creates an empty ring with `0 B` allocated.
    pub const fn new() -> Self {
        Self {
            entries: VecDeque::new(),
        }
    }

    /// Number of stored poses (`0..=POSE_RING_CAP`).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no poses are stored.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Approximate backing RAM in bytes (`len * size_of::<FramePoseEntry>()`).
    pub fn bytes(&self) -> usize {
        self.entries.len() * std::mem::size_of::<FramePoseEntry>()
    }

    /// Clears all stored poses and releases backing storage.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.entries.shrink_to_fit();
    }

    /// Records `pose` for `frame_index`, evicting the oldest entry at [`POSE_RING_CAP`].
    pub fn push(&mut self, frame_index: u64, pose: FramePose) {
        let entry = FramePoseEntry { frame_index, pose };
        if self
            .entries
            .back()
            .is_none_or(|last| frame_index > last.frame_index)
        {
            if self.entries.len() >= POSE_RING_CAP {
                self.entries.pop_front();
            }
            self.entries.push_back(entry);
        } else {
            let pos = self
                .entries
                .partition_point(|e| e.frame_index < frame_index);
            if let Some(existing) = self.entries.get_mut(pos)
                && existing.frame_index == frame_index
            {
                *existing = entry;
            } else if self.entries.len() >= POSE_RING_CAP {
                self.entries.pop_front();
                let adj = pos.saturating_sub(1).min(self.entries.len());
                self.entries.insert(adj, entry);
            } else {
                self.entries.insert(pos, entry);
            }
        }
    }

    /// Looks up the exact recorded [`FramePose`] for `frame_index`.
    pub fn get(&self, frame_index: u64) -> Option<FramePose> {
        let pos = self
            .entries
            .partition_point(|e| e.frame_index < frame_index);
        self.entries
            .get(pos)
            .filter(|e| e.frame_index == frame_index)
            .map(|e| e.pose)
    }

    /// Most recent pose recorded at or before `frame_index`.
    pub fn latest_at_or_before(&self, frame_index: u64) -> Option<FramePose> {
        let pos = self
            .entries
            .partition_point(|e| e.frame_index <= frame_index);
        pos.checked_sub(1)
            .and_then(|i| self.entries.get(i))
            .map(|e| e.pose)
    }

    /// Newest stored pose, if any.
    pub fn latest(&self) -> Option<FramePoseEntry> {
        self.entries.back().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_ring_2tier_covers_3600_frames_under_110_mib_and_frees_on_clear() {
        let mut ring = ThumbnailRing::new();
        assert_eq!(ring.len(), 0);
        assert_eq!(ring.pixel_bytes(), 0);

        let mut rgba = vec![0u8; THUMB_RGBA_BYTES];
        for i in 0..3_600u64 {
            rgba[0] = (i % 251) as u8;
            rgba[1] = ((i / 251) % 251) as u8;
            rgba[2] = 0x7f;
            rgba[3] = 0xff;
            ring.push(i, &rgba);
        }

        // Tier 1 (3360..3600 = 240) + Tier 2 (0, 5, ..., 3355 = 672) = 912 thumbnails.
        assert_eq!(ring.len(), 912);
        assert!(ring.len() <= THUMB_RING_CAP);
        assert_eq!(ring.pixel_bytes(), 912 * THUMB_RGB_BYTES);
        assert!(
            ring.pixel_bytes() <= 110 * 1024 * 1024,
            "RAM {} B exceeds 110 MiB cap",
            ring.pixel_bytes()
        );

        // Every frame across 0..3600 resolves within <= 4 frames (<= 67 ms); newest 240 are exact.
        for idx in 0..3_600u64 {
            let thumb = ring
                .latest_at_or_before(idx)
                .unwrap_or_else(|| panic!("missing thumbnail at or before frame {idx}"));
            let gap = idx - thumb.frame_index;
            if idx >= 3_600 - THUMB_TIER1_FRAMES as u64 {
                assert_eq!(gap, 0, "Tier-1 frame {idx} must be retained 1:1");
            } else {
                assert!(
                    gap < THUMB_TIER2_STRIDE,
                    "Tier-2 frame {idx} gap {gap} exceeded 4 frames"
                );
                assert_eq!(thumb.frame_index % THUMB_TIER2_STRIDE, 0);
            }
            assert_eq!(thumb.rgb[0], (thumb.frame_index % 251) as u8);
            assert_eq!(thumb.rgb[2], 0x7f);
        }

        // Pushing past 3,600 frames keeps RAM bounded and preserves <= 4 frame gap across the
        // sliding 3,600-frame window even on unaligned window boundaries.
        for i in 3_600..4_103u64 {
            rgba[0] = (i % 251) as u8;
            ring.push(i, &rgba);
        }
        assert!(ring.len() <= THUMB_RING_CAP);
        assert!(ring.pixel_bytes() <= 110 * 1024 * 1024);
        let newest = 4_102u64;
        for idx in (newest - (THUMB_WINDOW_FRAMES as u64 - 1))..=newest {
            let thumb = ring
                .latest_at_or_before(idx)
                .unwrap_or_else(|| panic!("missing thumbnail for sliding frame {idx}"));
            assert!(
                idx - thumb.frame_index < THUMB_TIER2_STRIDE,
                "sliding frame {idx} gap exceeded 4 frames"
            );
        }

        ring.clear();
        assert_eq!(ring.len(), 0);
        assert_eq!(ring.pixel_bytes(), 0);
    }

    #[test]
    fn frame_pose_ring_retains_3600_frames_under_256_kib() {
        let mut ring = FramePoseRing::new();
        assert_eq!(ring.bytes(), 0);
        for i in 0..4_000u64 {
            ring.push(
                i,
                FramePose {
                    position: [i as f32, 2.0, 3.0],
                    yaw: 0.5,
                    pitch: -0.2,
                    vfov: 1.0,
                    time_of_day_s: 43_200.0,
                    entity_tick: i * 2,
                    op_seq: i as u32,
                },
            );
        }
        assert_eq!(ring.len(), POSE_RING_CAP);
        assert!(ring.bytes() < 256 * 1024, "pose ring {} B", ring.bytes());
        assert!(ring.get(399).is_none());
        assert_eq!(ring.get(400).unwrap().position[0], 400.0);
        assert_eq!(ring.get(3_999).unwrap().entity_tick, 7_998);
        ring.clear();
        assert_eq!(ring.bytes(), 0);
    }
}
