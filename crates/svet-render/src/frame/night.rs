//! Night sky GPU state for [`Frame`] (ADR-0032, Plan 0037): `NightUniform` (`@group(0)
//! @binding(25)`), lazy `night_data` (`@group(2) @binding(17)`, `~170 KiB` at 9,000 stars, `+0 B`
//! while `set_night(None)` and no catalogue is bound), and [`Frame::set_night`] /
//! [`Frame::set_star_catalog`].

use super::*;
use crate::night::{
    MoonMap, NIGHT_OFFSETS_BASE, Night, NightTint, NightUniform, SkyBodiesFull, SkyBody,
    StarCatalog, pack_sky_bodies,
};

pub(crate) const NIGHT_WGSL: &str = include_str!("../shaders/night.wgsl");

/// The frame's night-sky GPU state.
pub(super) struct NightState {
    pub(super) night: Option<Night>,
    pub(super) tint: Option<NightTint>,
    pub(super) uniform: wgpu::Buffer,
    /// Lazily allocated `night_data: array<u32>` holding sky bodies, cube-cell offsets, packed
    /// stars and `MoonMap` mips; `None` until the first `set_star_catalog(Some(..))`, non-empty
    /// sky bodies, or `set_moon_map(Some(..))`.
    data: Option<wgpu::Buffer>,
    /// 16-byte placeholder bound while `data` is `None` (not counted in [`NightState::bytes`]).
    placeholder: wgpu::Buffer,
    data_bytes: u64,
    star_count: u32,
    body_count: u32,
    moon_map_res: u32,
    moon_map_offset: u32,
    /// Cached body words (`256 u32` = `16 * 64 B`) so catalog updates preserve active bodies.
    body_words: Vec<u32>,
    /// Cached star offsets + packed stars so body updates preserve the active catalog.
    catalog_words: Vec<u32>,
    /// Cached packed `MoonMap` mip pyramid words appended into `night_data` (ADR-0148).
    moon_map_words: Vec<u32>,
}

impl NightState {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let initial = NightUniform::default();
        let uniform = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("night uniform"),
                contents: bytemuck::bytes_of(&initial),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );
        let placeholder = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("night data placeholder"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        Self {
            night: None,
            tint: None,
            uniform,
            data: None,
            placeholder,
            data_bytes: 0,
            star_count: 0,
            body_count: 0,
            moon_map_res: 0,
            moon_map_offset: 0,
            body_words: vec![0u32; NIGHT_OFFSETS_BASE as usize],
            catalog_words: Vec::new(),
            moon_map_words: Vec::new(),
        }
    }

    /// The `night_data` buffer bound at `@group(2) @binding(17)` in `composite` and `liquid`.
    pub(super) fn data_buffer(&self) -> &wgpu::Buffer {
        self.data.as_ref().unwrap_or(&self.placeholder)
    }

    /// Airglow zenith radiance fed into `SkyUniform` and `sky_view.wgsl`.
    pub(super) fn background(&self) -> [f32; 3] {
        self.night.map_or([0.0; 3], |n| n.background)
    }

    /// Bytes occupied by night-sky GPU allocations (`0` while `Night` and `NightTint` are `None`
    /// and no catalogue, sky bodies, or `MoonMap` mips are allocated).
    pub(super) fn bytes(&self) -> u64 {
        let uni = if self.night.is_some() || self.tint.is_some() || self.data.is_some() {
            size_of::<NightUniform>() as u64
        } else {
            0
        };
        uni + self.data_bytes
    }

    fn write_uniform(&self, queue: &wgpu::Queue) {
        let u = NightUniform::of(
            self.night.as_ref(),
            self.tint.as_ref(),
            self.star_count,
            self.body_count,
            self.moon_map_offset,
            self.moon_map_res,
        );
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
    }

    /// Rebuilds or updates `self.data` from `self.body_words`, `self.catalog_words` and
    /// `self.moon_map_words`. Drops `self.data` when all three are empty so `bytes()` returns `0`.
    fn sync_data(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.star_count == 0 && self.body_count == 0 && self.moon_map_res == 0 {
            self.data = None;
            self.data_bytes = 0;
            self.moon_map_offset = 0;
            return;
        }
        let prefix_words = if self.star_count > 0 {
            NIGHT_OFFSETS_BASE as usize + self.catalog_words.len()
        } else if self.body_count > 0 {
            NIGHT_OFFSETS_BASE as usize
        } else {
            0
        };
        self.moon_map_offset = if self.moon_map_res > 0 {
            prefix_words as u32
        } else {
            0
        };
        let words_len = prefix_words + self.moon_map_words.len();
        let bytes = (words_len * 4) as u64;
        if self.data.is_none() || self.data_bytes != bytes {
            let mut full = Vec::with_capacity(words_len);
            if prefix_words > 0 {
                full.extend_from_slice(&self.body_words);
                if self.star_count > 0 {
                    full.extend_from_slice(&self.catalog_words);
                }
            }
            if self.moon_map_res > 0 {
                full.extend_from_slice(&self.moon_map_words);
            }
            self.data = Some(wgpu::util::DeviceExt::create_buffer_init(
                device,
                &wgpu::util::BufferInitDescriptor {
                    label: Some("night data"),
                    contents: bytemuck::cast_slice(&full),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                },
            ));
            self.data_bytes = bytes;
        } else if let Some(buf) = &self.data {
            if prefix_words > 0 {
                queue.write_buffer(buf, 0, bytemuck::cast_slice(&self.body_words));
                if self.star_count > 0 {
                    queue.write_buffer(
                        buf,
                        u64::from(NIGHT_OFFSETS_BASE) * 4,
                        bytemuck::cast_slice(&self.catalog_words),
                    );
                }
            }
            if self.moon_map_res > 0 {
                queue.write_buffer(
                    buf,
                    u64::from(self.moon_map_offset) * 4,
                    bytemuck::cast_slice(&self.moon_map_words),
                );
            }
        }
    }
}

impl Frame {
    /// Sets the per-frame night-sky parameters (ADR-0032), or `None` to disable night-sky
    /// rendering (`+0 B` reserved when never set).
    pub fn set_night(&mut self, night: Option<Night>) {
        self.night.night = night;
        self.night.write_uniform(&self.queue);
    }

    /// Uploads a cube-binned [`StarCatalog`] for night-sky star rendering, or `None` to clear
    /// stars and release the catalogue buffer (`+0 B` while cleared and no sky bodies are set).
    pub fn set_star_catalog(&mut self, catalog: Option<&StarCatalog>) {
        let device = self.device.clone();
        let queue = self.queue.clone();
        match catalog {
            Some(c) if !c.is_empty() => {
                self.night.star_count = c.len() as u32;
                self.night.catalog_words.clear();
                self.night.catalog_words.extend_from_slice(c.packed_words());
            }
            _ => {
                self.night.star_count = 0;
                self.night.catalog_words.clear();
            }
        }
        self.night.sync_data(&device, &queue);
        self.night.write_uniform(&queue);
    }

    /// Uploads up to [`crate::MAX_SKY_BODIES`] consumer-supplied celestial bodies (planets,
    /// comets, meteors) drawn analytically on night miss pixels and water reflections (ADR-0032).
    pub fn set_sky_bodies(&mut self, bodies: &[SkyBody]) -> Result<(), SkyBodiesFull> {
        let (count, words) = pack_sky_bodies(bodies)?;
        let device = self.device.clone();
        let queue = self.queue.clone();
        self.night.body_count = count;
        self.night.body_words = words;
        self.night.sync_data(&device, &queue);
        self.night.write_uniform(&queue);
        Ok(())
    }

    /// Sets the luminance-preserving Purkinje scotopic night tint (ADR-0032), applied in
    /// `composite.wgsl` after `meter_of` (leaving `AutoExposure` bit-identical) and before
    /// tone mapping / FSR 2 `HDR` output, or `None` to disable it.
    pub fn set_night_tint(&mut self, tint: Option<NightTint>) {
        self.night.tint = tint;
        self.night.write_uniform(&self.queue);
    }

    /// Uploads a mipmapped orthographic [`MoonMap`] into `night_data` (`+0` bindings, ADR-0148),
    /// or `None` to release its storage (`+0 B` while cleared).
    pub fn set_moon_map(&mut self, map: Option<&MoonMap>) {
        let device = self.device.clone();
        let queue = self.queue.clone();
        match map {
            Some(m) => {
                self.night.moon_map_res = m.resolution();
                self.night.moon_map_words.clear();
                self.night
                    .moon_map_words
                    .extend_from_slice(m.packed_words());
            }
            None => {
                self.night.moon_map_res = 0;
                self.night.moon_map_words.clear();
            }
        }
        self.night.sync_data(&device, &queue);
        self.night.write_uniform(&queue);
    }
}
