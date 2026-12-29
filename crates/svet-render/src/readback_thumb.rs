//! Non-blocking triple-buffered `256x144` `Rgba8UnormSrgb` thumbnail downsample and
//! `wgpu::Buffer::map_async` staging ring for profiler timeline replay (Plan 0193 Phase 2).
//!
//! Strictly never calls blocking `device.poll(PollType::wait_indefinitely())` on the render
//! thread: if all [`THUMB_RING_SLOTS`] staging buffers are still mapping, a frame's thumbnail is
//! skipped cleanly and counted in [`ThumbnailTap::dropped_frames`].

use crate::frame::PassTimer;
use crate::present::PRESENT_WGSL;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// Thumbnail width in pixels (`256 * 4 = 1024` bytes/row, an exact multiple of
/// `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT` = `256` so mapped staging rows carry zero padding).
pub const THUMB_WIDTH: u32 = 256;

/// Thumbnail height in pixels (`16:9` aspect).
pub const THUMB_HEIGHT: u32 = 144;

/// Tightly packed RGBA8 byte size of one `256x144` GPU staging frame (`147,456 B`).
pub const THUMB_BYTES: usize = (THUMB_WIDTH * THUMB_HEIGHT * 4) as usize;

/// Number of staging buffers in the non-blocking `map_async` readback ring.
pub const THUMB_RING_SLOTS: usize = 3;

const BYTES_PER_ROW: u32 = THUMB_WIDTH * 4;
const _: () = assert!(
    BYTES_PER_ROW.is_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT),
    "256x4 must align to wgpu COPY_BYTES_PER_ROW_ALIGNMENT (256 B)"
);

enum SlotPhase {
    Idle,
    /// `copy_texture_to_buffer` encoded for `frame_index`; not yet asked to map.
    Copied {
        frame_index: u64,
    },
    /// `map_async` pending or complete (`0` pending, `1` ok, `2` failed).
    Mapping {
        frame_index: u64,
        done: Arc<AtomicU8>,
    },
}

struct StagingSlot {
    buffer: wgpu::Buffer,
    phase: SlotPhase,
}

/// Self-contained `320x180` `Rgba8UnormSrgb` downsample pass + triple-buffered `map_async`
/// staging ring (Plan 0193 Phase 2).
///
/// Constructed lazily on first profiler capture (`Record` / `Arm`) and invoked strictly while
/// capturing: idle/closed profilers perform `0` blits and hold `0` mapped buffers.
pub struct ThumbnailTap {
    device: wgpu::Device,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Cached source bind group (rebuilt only when `source` texture handle changes).
    bind: Option<(wgpu::Texture, wgpu::BindGroup)>,
    target: wgpu::Texture,
    target_view: wgpu::TextureView,
    slots: Vec<StagingSlot>,
    timer: Option<PassTimer>,
    last_gpu_ms: Option<f32>,
    blits_recorded: u64,
    dropped_frames: u64,
    mapped_frames: u64,
}

impl ThumbnailTap {
    /// Builds the `320x180` `Rgba8UnormSrgb` downsample render pipeline, target texture, optional
    /// GPU timestamp timer (`gpu:thumb`), and triple-buffered `MAP_READ` staging ring.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("thumb present.wgsl"),
            source: wgpu::ShaderSource::Wgsl(PRESENT_WGSL.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("thumb blit"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("thumb blit"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let cache = crate::gpu_util::pipeline_cache(device);
        let pipeline = crate::gpu_util::create_render_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("thumb blit"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_srgb"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: cache.as_ref(),
            },
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("thumb blit linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("profiler thumb 256x144"),
            size: wgpu::Extent3d {
                width: THUMB_WIDTH,
                height: THUMB_HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let slots = (0..THUMB_RING_SLOTS)
            .map(|i| StagingSlot {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(&format!("profiler thumb staging {i}")),
                    size: THUMB_BYTES as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                phase: SlotPhase::Idle,
            })
            .collect();
        Self {
            device: device.clone(),
            pipeline,
            layout,
            sampler,
            bind: None,
            target,
            target_view,
            slots,
            timer: PassTimer::new(device, queue),
            last_gpu_ms: None,
            blits_recorded: 0,
            dropped_frames: 0,
            mapped_frames: 0,
        }
    }

    /// Number of `320x180` downsample + copy passes recorded so far.
    pub fn blits_recorded(&self) -> u64 {
        self.blits_recorded
    }

    /// Number of frames skipped because all [`THUMB_RING_SLOTS`] staging buffers were still
    /// mapping (never blocks).
    pub fn dropped_frames(&self) -> u64 {
        self.dropped_frames
    }

    /// Number of completed thumbnails successfully read back from the staging ring.
    pub fn mapped_frames(&self) -> u64 {
        self.mapped_frames
    }

    /// Number of blocking GPU reads performed by this tap (always `0`).
    pub fn blocking_reads(&self) -> u64 {
        self.timer.as_ref().map_or(0, PassTimer::blocking_reads)
    }

    /// Most recent non-blocking GPU duration of the `320x180` downsample pass (`gpu:thumb`), in
    /// milliseconds, when `TIMESTAMP_QUERY` is available.
    pub fn last_gpu_ms(&self) -> Option<f32> {
        self.last_gpu_ms
    }

    fn bind_for(&mut self, source: &wgpu::Texture) -> wgpu::BindGroup {
        if let Some((tex, bind)) = self.bind.as_ref()
            && tex == source
        {
            return bind.clone();
        }
        let view = crate::gpu_util::view(source);
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("thumb blit"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.bind = Some((source.clone(), bind.clone()));
        bind
    }

    /// Records the `320x180` linear downsample of `source` and `copy_texture_to_buffer` into an
    /// idle staging slot on `encoder`. Returns `false` (skipping cleanly without blocking) if all
    /// [`THUMB_RING_SLOTS`] slots are busy mapping.
    pub fn encode(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
        frame_index: u64,
    ) -> bool {
        let oldest_copied = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match s.phase {
                SlotPhase::Copied { frame_index } => Some((frame_index, i)),
                _ => None,
            })
            .min()
            .map(|(_, i)| i);
        let Some(slot_idx) = self
            .slots
            .iter()
            .position(|s| matches!(s.phase, SlotPhase::Idle))
            .or(oldest_copied)
        else {
            self.dropped_frames += 1;
            return false;
        };

        let bind = self.bind_for(source);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gpu:thumb"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: self.timer.as_ref().map(PassTimer::render_writes),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.slots[slot_idx].buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(BYTES_PER_ROW),
                    rows_per_image: Some(THUMB_HEIGHT),
                },
            },
            wgpu::Extent3d {
                width: THUMB_WIDTH,
                height: THUMB_HEIGHT,
                depth_or_array_layers: 1,
            },
        );
        if let Some(t) = self.timer.as_ref() {
            t.resolve(encoder);
        }
        self.slots[slot_idx].phase = SlotPhase::Copied { frame_index };
        self.blits_recorded += 1;
        true
    }

    /// Requests asynchronous `MAP_READ` mapping for every copied slot after its command buffer
    /// has been submitted. Pair with one non-blocking `device.poll(PollType::Poll)` and
    /// [`Self::collect_mapped`].
    pub fn request_maps(&mut self) {
        for slot in &mut self.slots {
            if let SlotPhase::Copied { frame_index } = slot.phase {
                let done = Arc::new(AtomicU8::new(0));
                let flag = Arc::clone(&done);
                slot.buffer.map_async(wgpu::MapMode::Read, .., move |res| {
                    flag.store(if res.is_ok() { 1 } else { 2 }, Ordering::Release);
                });
                slot.phase = SlotPhase::Mapping { frame_index, done };
            }
        }
    }

    /// Resets every staging slot back to idle, unmapping any pending or completed mapped buffer so
    /// `0` buffers remain mapped while idle and stale pre-session slots cannot leak into the next
    /// capture session.
    pub fn reset(&mut self) {
        for slot in &mut self.slots {
            if let SlotPhase::Mapping { done, .. } = &slot.phase
                && done.load(Ordering::Acquire) != 2
            {
                slot.buffer.unmap();
            }
            slot.phase = SlotPhase::Idle;
        }
    }

    /// Drains every staging slot whose `map_async` callback has completed, invoking
    /// `on_frame(frame_index, rgba_bytes)` in ascending `frame_index` order, unmapping each slot,
    /// and updating [`Self::last_gpu_ms`] without blocking. Returns the count drained.
    pub fn collect_mapped(&mut self, mut on_frame: impl FnMut(u64, &[u8])) -> usize {
        let mut ready = [(0u64, 0usize); THUMB_RING_SLOTS];
        let mut ready_len = 0usize;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let SlotPhase::Mapping { frame_index, done } = &slot.phase else {
                continue;
            };
            match done.load(Ordering::Acquire) {
                0 => {
                    if Arc::strong_count(done) == 1 {
                        slot.phase = SlotPhase::Idle;
                    }
                }
                1 => {
                    ready[ready_len] = (*frame_index, i);
                    ready_len += 1;
                }
                _ => slot.phase = SlotPhase::Idle,
            }
        }
        let ready_slice = &mut ready[..ready_len];
        ready_slice.sort_unstable_by_key(|&(idx, _)| idx);
        let mut count = 0usize;
        for &(frame_index, slot_idx) in ready_slice.iter() {
            let slot = &mut self.slots[slot_idx];
            if let Ok(view) = slot.buffer.get_mapped_range(..) {
                on_frame(frame_index, &view);
                drop(view);
                count += 1;
                self.mapped_frames += 1;
            }
            slot.buffer.unmap();
            slot.phase = SlotPhase::Idle;
        }
        if let Some(t) = self.timer.as_ref()
            && let Some(ms) = t.try_read_ms()
        {
            self.last_gpu_ms = Some(ms as f32);
        }
        count
    }

    /// Requests pending maps, issues one strictly non-blocking `PollType::Poll`, and collects any
    /// completed `320x180` thumbnails without ever waiting on the GPU.
    pub fn drain_nonblocking(&mut self, on_frame: impl FnMut(u64, &[u8])) -> usize {
        self.request_maps();
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.collect_mapped(on_frame)
    }
}
