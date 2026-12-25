//! Bounded RAM rings for profiler timeline viewport replay (Plan 0193 Phase 2):
//! - [`ThumbnailRing`]: up to [`THUMB_RING_CAP`] (`480`) `320x180` RGBA8 frames (`<= 105.5 MiB`,
//!   allocated lazily on first capture, reusing evicted backing buffers and freed on `clear()`).
//! - [`FramePoseRing`]: up to [`POSE_RING_CAP`] (`3,600`) [`FramePose`] records (`< 256 KiB`,
//!   allocated lazily and freed on `clear()`).

use super::FramePose;
use std::collections::VecDeque;
use std::sync::Arc;

/// Width in pixels of captured timeline replay thumbnails.
pub const THUMB_WIDTH: u32 = 320;

/// Height in pixels of captured timeline replay thumbnails.
pub const THUMB_HEIGHT: u32 = 180;

/// Tightly packed RGBA8 byte size of one thumbnail (`320 * 180 * 4 = 230,400 B`).
pub const THUMB_RGBA_BYTES: usize = (THUMB_WIDTH * THUMB_HEIGHT * 4) as usize;

/// Maximum `320x180` RGBA8 thumbnails retained in RAM (`480 * 230,400 = 110,592,000 B`,
/// `105.47 MiB <= 110 MiB`).
pub const THUMB_RING_CAP: usize = 480;

/// Maximum per-frame [`FramePose`] records retained in RAM (~60 s @ 60 fps, `< 256 KiB`).
pub const POSE_RING_CAP: usize = 3_600;

/// One `320x180` RGBA8 thumbnail captured for a specific profiler frame index, shared cheaply
/// across snapshots via [`Arc`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameThumbnail {
    /// Profiler frame index matching [`super::ProfilerFrame::index`].
    pub frame_index: u64,
    /// Thumbnail width in pixels (`320`).
    pub width: u32,
    /// Thumbnail height in pixels (`180`).
    pub height: u32,
    /// Tightly packed RGBA8 pixels (`width * height * 4` bytes).
    pub rgba: Arc<Vec<u8>>,
}

/// Bounded `480`-frame RAM ring of `320x180` RGBA8 thumbnails (Plan 0193 Phase 2).
///
/// Allocates `0 B` while idle, caps pixel memory at `480 * 230,400 = 110,592,000 B` (`105.5 MiB`)
/// across arbitrarily long recordings by recycling evicted `Vec<u8>` buffers when unshared, and
/// frees all backing memory on [`Self::clear`].
#[derive(Clone, Debug, Default)]
pub struct ThumbnailRing {
    frames: VecDeque<FrameThumbnail>,
}

impl ThumbnailRing {
    /// Creates an empty ring with `0 B` allocated.
    pub const fn new() -> Self {
        Self {
            frames: VecDeque::new(),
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

    /// Total RGBA pixel bytes currently retained in the ring (`<= 110,592,000 B`).
    pub fn pixel_bytes(&self) -> usize {
        self.frames.iter().map(|t| t.rgba.len()).sum()
    }

    /// Frees all stored thumbnails and shrinks the backing ring to `0`.
    pub fn clear(&mut self) {
        self.frames.clear();
        self.frames.shrink_to_fit();
    }

    /// Appends one `320x180` RGBA8 thumbnail for `frame_index`, evicting any thumbnail outside
    /// the `480`-frame index window or past [`THUMB_RING_CAP`] and reusing an evicted buffer when
    /// uniquely owned. Ignores slices whose length does not match [`THUMB_RGBA_BYTES`] or frames
    /// already older than the retained `480`-frame window.
    pub fn push(&mut self, frame_index: u64, rgba: &[u8]) {
        if rgba.len() != THUMB_RGBA_BYTES {
            return;
        }
        let newest_idx = self
            .frames
            .back()
            .map_or(frame_index, |last| last.frame_index.max(frame_index));
        if newest_idx.saturating_sub(frame_index) >= THUMB_RING_CAP as u64 {
            return;
        }
        let mut recycled = None;
        while self
            .frames
            .front()
            .is_some_and(|f| newest_idx.saturating_sub(f.frame_index) >= THUMB_RING_CAP as u64)
        {
            if let Some(old) = self.frames.pop_front()
                && recycled.is_none()
            {
                recycled = Arc::try_unwrap(old.rgba).ok();
            }
        }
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
                    recycled = Arc::try_unwrap(old.rgba).ok();
                }
            }
        }
        let mut buf = recycled.unwrap_or_else(|| Vec::with_capacity(THUMB_RGBA_BYTES));
        buf.clear();
        buf.extend_from_slice(rgba);
        let thumb = FrameThumbnail {
            frame_index,
            width: THUMB_WIDTH,
            height: THUMB_HEIGHT,
            rgba: Arc::new(buf),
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
    /// enforcing both the [`THUMB_RING_CAP`] count ceiling and the `480`-frame index window
    /// without copying pixel bytes.
    pub fn push_shared(&mut self, thumb: FrameThumbnail) {
        if thumb.rgba.len() != (thumb.width as usize) * (thumb.height as usize) * 4 {
            return;
        }
        let frame_index = thumb.frame_index;
        let newest_idx = self
            .frames
            .back()
            .map_or(frame_index, |last| last.frame_index.max(frame_index));
        if newest_idx.saturating_sub(frame_index) >= THUMB_RING_CAP as u64 {
            return;
        }
        while self
            .frames
            .front()
            .is_some_and(|f| newest_idx.saturating_sub(f.frame_index) >= THUMB_RING_CAP as u64)
        {
            self.frames.pop_front();
        }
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

    /// Exact thumbnail for `frame_index`, if retained within the `480`-frame filmstrip window.
    pub fn get(&self, frame_index: u64) -> Option<&FrameThumbnail> {
        let pos = self.frames.partition_point(|t| t.frame_index < frame_index);
        self.frames
            .get(pos)
            .filter(|t| t.frame_index == frame_index)
    }

    /// Most recent thumbnail with `t.frame_index <= frame_index`, or `None` if the ring is empty
    /// or all retained thumbnails are strictly newer than `frame_index`.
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

    /// Cheap [`Arc`]-cloned newest thumbnail for live streaming snapshots (avoids cloning 480
    /// `Arc` handles on every live poll).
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
            } else {
                if self.entries.len() >= POSE_RING_CAP {
                    self.entries.pop_front();
                    let adj = pos.saturating_sub(1).min(self.entries.len());
                    self.entries.insert(adj, entry);
                } else {
                    self.entries.insert(pos, entry);
                }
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
    fn thumbnail_ring_caps_ram_at_480_frames_across_over_1000_frames_and_frees_on_clear() {
        let mut ring = ThumbnailRing::new();
        assert_eq!(ring.len(), 0);
        assert_eq!(ring.pixel_bytes(), 0);

        let mut px = vec![0u8; THUMB_RGBA_BYTES];
        for i in 0..1_200u64 {
            px[0] = (i % 251) as u8;
            px[1] = ((i / 251) % 251) as u8;
            px[2] = 0x7f;
            px[3] = 0xff;
            ring.push(i, &px);
        }

        assert_eq!(ring.len(), THUMB_RING_CAP);
        assert_eq!(ring.pixel_bytes(), THUMB_RING_CAP * THUMB_RGBA_BYTES);
        assert!(
            ring.pixel_bytes() <= 110 * 1024 * 1024,
            "RAM {} B exceeds 110 MiB cap",
            ring.pixel_bytes()
        );
        // Oldest retained frame must be 1200 - 480 = 720; earlier frames evicted.
        assert!(ring.get(719).is_none());
        let first = ring.get(720).expect("frame 720 retained");
        assert_eq!(first.rgba[0], (720 % 251) as u8);
        let last = ring.get(1_199).expect("frame 1199 retained");
        assert_eq!(last.rgba[0], (1_199 % 251) as u8);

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
