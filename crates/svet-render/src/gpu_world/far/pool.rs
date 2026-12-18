//! The far quad pool's buffers: the quads, the chunk entries and the shared index buffer the
//! raster pass draws runs of (`far_raster.wgsl`).

use super::*;

/// The most quads the pool holds: an indexed draw's base vertex, four times its first quad,
/// is an `i32`.
pub(super) const MOST_POOL_QUADS: u64 = i32::MAX as u64 / 4;

/// The quads on the GPU: the pool reserved once, its ranges, the shared index buffer and the
/// draws.
pub(crate) struct MeshPool {
    pub(crate) quads: wgpu::Buffer,
    pub(crate) chunks: wgpu::Buffer,
    /// [`QuadIndices`]' indices, `u32`.
    pub(crate) index: wgpu::Buffer,
    indices: QuadIndices,
    /// The draws by slot.
    pub(crate) draws: BTreeMap<u32, DrawChunk>,
    pub(super) ranges: QuadRanges,
}

impl MeshPool {
    /// A pool of `capacity` quads ([`pool_capacity`] under what one storage binding of
    /// `device` holds), and `slots` chunk entries.
    pub(super) fn new(device: &wgpu::Device, capacity: u32, slots: u32) -> Self {
        let capacity = pool_capacity(capacity, device.limits().max_storage_buffer_binding_size);
        let buffer = |label, bytes: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes.max(16),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            quads: buffer("far quads", u64::from(capacity) * QUAD_BYTES),
            chunks: buffer("far chunks", u64::from(slots) * CHUNK_ENTRY_BYTES),
            index: index_buffer(device, 0),
            indices: QuadIndices::default(),
            draws: BTreeMap::new(),
            ranges: QuadRanges::new(capacity),
        }
    }

    /// Grows the index buffer to a mesh of `n` quads when it holds fewer.
    pub(super) fn hold_indices(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, n: u32) {
        if let Some(indices) = self.indices.grow(n) {
            self.index = index_buffer(device, n);
            queue.write_buffer(&self.index, 0, bytemuck::cast_slice(&indices));
        }
    }

    pub(super) fn alloc(&mut self, n: u32) -> Option<u32> {
        let first = self.ranges.alloc(n)?;
        debug_assert!(u64::from(first) + u64::from(n) <= MOST_POOL_QUADS);
        Some(first)
    }

    pub(super) fn release(&mut self, d: &DrawChunk) {
        self.ranges.release(d.first, d.ends[5]);
    }
}

/// The quads a pool asked for `capacity` holds under a storage binding of `bind` bytes and
/// [`MOST_POOL_QUADS`].
pub(super) fn pool_capacity(capacity: u32, bind: u64) -> u32 {
    capacity.min((bind / QUAD_BYTES).min(MOST_POOL_QUADS) as u32)
}

/// The shared index buffer's contents: two triangles a quad, `0 1 2 0 2 3` past its first
/// corner (`far_raster.wgsl`'s corner table), for the largest mesh written.
#[derive(Debug, Default)]
pub(super) struct QuadIndices {
    pub(super) quads: u32,
}

impl QuadIndices {
    /// The indices of `n` quads when the buffer holds fewer, which it then holds; none when
    /// it holds `n` already.
    pub(super) fn grow(&mut self, n: u32) -> Option<Vec<u32>> {
        if n <= self.quads {
            return None;
        }
        self.quads = n;
        Some(
            (0..n)
                .flat_map(|q| [0, 1, 2, 0, 2, 3].map(|c| 4 * q + c))
                .collect(),
        )
    }
}

/// An index buffer of `quads` quads' indices, at least 16 bytes.
fn index_buffer(device: &wgpu::Device, quads: u32) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("far quad indices"),
        size: (u64::from(quads) * 6 * 4).max(16),
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
