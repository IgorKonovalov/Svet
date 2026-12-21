//! Lazy liquid targets and placeholders for [`Frame`] (ADR-0029).
//!
//! Dry worlds allocate zero full-resolution liquid targets (`bytes() == 0`). On the first
//! encode over a [`GpuWorld`] with a `LIQUID` material row, `LiquidState::ensure` allocates
//! `liquid_rec` (`16 B/px` storage buffer, `vec4<u32>` per pixel so `hit.wgsl` stays within
//! `wgpu`'s 4 storage-texture limit), `liquid_add` (`Rgba16Float`, `8 B/px`) and `liquid_mul`
//! (`Rgba16Float`, `8 B/px`) = `32 B/px` total at the internal resolution.

use std::sync::OnceLock;

/// Internal-resolution liquid targets allocated lazily on the first liquid world encode.
pub(super) struct LiquidTargets {
    pub(super) width: u32,
    pub(super) height: u32,
    /// Per-pixel liquid record written by `hit.wgsl` (`vec4<u32>`, `16 B/px`).
    pub(super) rec: wgpu::Buffer,
    /// Pre-exposed reflected + in-scattered liquid radiance (`Rgba16Float`, `8 B/px`).
    pub(super) add: wgpu::Texture,
    /// Transmitted floor multiplier `(1 - F) * T` in rgb and surface `t` in a (`-1` when dry),
    /// `Rgba16Float`, `8 B/px`.
    pub(super) mul: wgpu::Texture,
}

impl LiquidTargets {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let px = u64::from(width) * u64::from(height);
        let rec = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("liquid rec"),
            size: (px * 16).max(16),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let tex = |label| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        Self {
            width,
            height,
            rec,
            add: tex("liquid add"),
            mul: tex("liquid mul"),
        }
    }

    fn bytes(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height) * 32
    }
}

/// The frame's lazy liquid resources and dry-world placeholders.
pub(super) struct LiquidState {
    targets: OnceLock<LiquidTargets>,
    placeholder_rec: wgpu::Buffer,
    placeholder_f16: wgpu::Texture,
}

impl LiquidState {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let placeholder_rec = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("liquid rec placeholder"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let placeholder_f16 = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("liquid placeholder"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        Self {
            targets: OnceLock::new(),
            placeholder_rec,
            placeholder_f16,
        }
    }

    /// Allocates internal-resolution liquid targets on first use and returns them.
    pub(super) fn ensure(&self, device: &wgpu::Device, size: [u32; 2]) -> &LiquidTargets {
        self.targets
            .get_or_init(|| LiquidTargets::new(device, size[0], size[1]))
    }

    /// Drops any allocated targets on resize; dry frames stay at `0 B`.
    pub(super) fn clear_targets(&mut self) {
        self.targets = OnceLock::new();
    }

    /// The targets if allocated (for debug readback).
    pub(super) fn targets(&self) -> Option<&LiquidTargets> {
        self.targets.get()
    }

    /// The `liquid_rec` buffer bound to `hit.wgsl` (full buffer when active, 16-byte placeholder
    /// on dry worlds where `hit.wgsl` never writes it).
    pub(super) fn rec_buffer(&self, active: bool) -> &wgpu::Buffer {
        if active {
            &self
                .targets
                .get()
                .expect("LiquidState::ensure called before rec_buffer(true)")
                .rec
        } else {
            &self.placeholder_rec
        }
    }

    /// The `(liquid_add, liquid_mul)` textures bound to `composite.wgsl` bindings 5 and 6.
    pub(super) fn composite_inputs(&self, active: bool) -> [&wgpu::Texture; 2] {
        if active {
            let t = self
                .targets
                .get()
                .expect("LiquidState::ensure called before composite_inputs(true)");
            [&t.add, &t.mul]
        } else {
            [&self.placeholder_f16, &self.placeholder_f16]
        }
    }

    /// Bytes occupied by the liquid targets: `0` on dry worlds, `32 B/px` once allocated.
    pub(super) fn bytes(&self) -> u64 {
        self.targets.get().map_or(0, LiquidTargets::bytes)
    }
}
