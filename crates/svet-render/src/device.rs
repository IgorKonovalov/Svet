//! The one device helper the library offers: a device and queue with no window.
//!
//! The adapter is chosen by what `wgpu` is asked for (the backends an instance enumerates, the
//! fallback flag, the power preference), never by reading the adapter's backend or vendor back.

use std::sync::{Arc, OnceLock};

use crate::GpuWorldConfig;

/// A terminal or uncaptured fault reported by `wgpu` on a registered device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceFault {
    /// `wgpu`'s device-lost callback fired (`wgpu::Device::set_device_lost_callback`).
    Lost {
        /// Formatted `wgpu::DeviceLostReason` and driver message.
        reason: String,
    },
    /// An uncaptured validation, out-of-memory or internal error reached
    /// `wgpu::Device::on_uncaptured_error`.
    UncapturedError {
        /// Formatted `wgpu::Error` text.
        message: String,
    },
}

impl std::fmt::Display for DeviceFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lost { reason } => write!(f, "device lost: {reason}"),
            Self::UncapturedError { message } => write!(f, "uncaptured wgpu error: {message}"),
        }
    }
}

impl std::error::Error for DeviceFault {}

fn format_device_lost(reason: wgpu::DeviceLostReason, message: &str) -> String {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        format!("{reason:?}")
    } else {
        format!("{reason:?}: {trimmed}")
    }
}

/// Shared lock-free latch wired to `wgpu::Device::on_uncaptured_error` and
/// `wgpu::Device::set_device_lost_callback`.
#[derive(Debug, Default)]
pub struct DeviceHealth {
    lost: OnceLock<String>,
    uncaptured: OnceLock<String>,
}

impl DeviceHealth {
    /// Registers non-panicking `on_uncaptured_error` and `set_device_lost_callback` handlers on
    /// `device` that latch the first fault of each kind into this [`DeviceHealth`].
    pub fn register(device: &wgpu::Device) -> Arc<Self> {
        let health = Arc::new(Self::default());
        let on_err = Arc::clone(&health);
        device.on_uncaptured_error(Arc::new(move |err: wgpu::Error| {
            let _ = on_err.uncaptured.set(err.to_string());
        }));
        let on_lost = Arc::clone(&health);
        device.set_device_lost_callback(move |reason, message| {
            let _ = on_lost.lost.set(format_device_lost(reason, &message));
        });
        health
    }

    /// Returns the latched [`DeviceFault`], if any ([`DeviceFault::Lost`] takes precedence over
    /// an earlier [`DeviceFault::UncapturedError`]).
    pub fn fault(&self) -> Option<DeviceFault> {
        if let Some(reason) = self.lost.get() {
            return Some(DeviceFault::Lost {
                reason: reason.clone(),
            });
        }
        self.uncaptured
            .get()
            .map(|message| DeviceFault::UncapturedError {
                message: message.clone(),
            })
    }

    /// Whether neither device-lost nor an uncaptured `wgpu` error has been latched.
    pub fn is_healthy(&self) -> bool {
        self.lost.get().is_none() && self.uncaptured.get().is_none()
    }
}

/// Which adapter [`headless_device`] opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevicePreference {
    /// The software adapter (`wgpu::DeviceType::Cpu`, `wgpu`'s fallback adapter; Vulkan's
    /// first, which is Mesa's lavapipe on Linux): slow, but present wherever its driver is
    /// installed, with no GPU, and the adapter the renderer's goldens are blessed on.
    Software,
    /// The adapter `wgpu` picks for high performance: a discrete GPU where there is one.
    HighPerformance,
}

/// Why [`headless_device`] opened no device.
#[derive(Debug)]
#[non_exhaustive]
pub enum DeviceError {
    /// No adapter of the preferred kind on this machine.
    NoAdapter(DevicePreference),
    /// The adapter offers less than the frame's shaders bind.
    Limits(LimitsError),
    /// The adapter refused the device.
    Request(wgpu::RequestDeviceError),
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoAdapter(p) => write!(f, "no {p:?} adapter"),
            Self::Limits(e) => e.fmt(f),
            Self::Request(e) => write!(f, "the adapter refused the device: {e}"),
        }
    }
}

impl std::error::Error for DeviceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoAdapter(_) => None,
            Self::Limits(e) => Some(e),
            Self::Request(e) => Some(e),
        }
    }
}

/// The adapter `options` asks for from an instance over `backends`, if one answers.
fn adapter_on(
    backends: wgpu::Backends,
    options: &wgpu::RequestAdapterOptions<'_, '_>,
) -> Option<wgpu::Adapter> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    pollster::block_on(instance.request_adapter(options)).ok()
}

/// A device and queue with no window, on the adapter `prefer` names, with the frame's
/// features and limits for the default mirror ([`GpuWorldConfig::device_request`] of
/// [`GpuWorldConfig::default`], capped at what the adapter offers, including
/// `wgpu::Features::SHADER_F16` whenever offered, ADR-0088): what a tool, a test or a server
/// renders offscreen with. A windowed application asks for its device through its shell
/// instead, with the same [`GpuWorldConfig::device_request`].
///
/// [`DevicePreference::Software`] asks for `wgpu`'s fallback adapter from a Vulkan-only
/// instance first, then from every backend: Vulkan first is a mask on the instance.
pub fn headless_device(
    prefer: DevicePreference,
) -> Result<(wgpu::Device, wgpu::Queue), DeviceError> {
    let adapter = match prefer {
        DevicePreference::Software => {
            let options = wgpu::RequestAdapterOptions {
                force_fallback_adapter: true,
                ..Default::default()
            };
            adapter_on(wgpu::Backends::VULKAN, &options)
                .or_else(|| adapter_on(wgpu::Backends::all(), &options))
        }
        DevicePreference::HighPerformance => {
            let options = wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            };
            adapter_on(wgpu::Backends::all(), &options)
        }
    }
    .ok_or(DeviceError::NoAdapter(prefer))?;
    let (required_features, required_limits) = GpuWorldConfig::default()
        .device_request(&adapter)
        .map_err(DeviceError::Limits)?;
    let desc = wgpu::DeviceDescriptor {
        required_features,
        required_limits,
        ..Default::default()
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&desc)).map_err(DeviceError::Request)?;
    let _ = DeviceHealth::register(&device);
    Ok((device, queue))
}

impl GpuWorldConfig {
    /// Features and limits a mirror of this config and a [`crate::Frame`] request from
    /// `adapter`: [`wgpu::Features::SHADER_F16`] when offered (`ADR-0088`) paired with
    /// [`GpuWorldConfig::limits`].
    pub fn device_request(
        &self,
        adapter: &wgpu::Adapter,
    ) -> Result<(wgpu::Features, wgpu::Limits), LimitsError> {
        self.device_request_within(adapter.features(), &adapter.limits())
    }

    /// Pure form of [`GpuWorldConfig::device_request`] over `offered_features` and
    /// `offered_limits`: requests [`wgpu::Features::SHADER_F16`] when offered
    /// ([`wgpu::Features::empty()`] when absent) paired with [`GpuWorldConfig::limits_within`].
    pub fn device_request_within(
        &self,
        offered_features: wgpu::Features,
        offered_limits: &wgpu::Limits,
    ) -> Result<(wgpu::Features, wgpu::Limits), LimitsError> {
        let features = offered_features & wgpu::Features::SHADER_F16;
        let limits = self.limits_within(offered_limits)?;
        Ok((features, limits))
    }

    /// The device limits a mirror of this config needs from `adapter`
    /// ([`GpuWorldConfig::limits_within`] its offer): what a device request asks for, with or
    /// without a window.
    pub fn limits(&self, adapter: &wgpu::Adapter) -> Result<wgpu::Limits, LimitsError> {
        self.limits_within(&adapter.limits())
    }

    /// The device limits a mirror of this config needs from an adapter offering `offered`:
    /// the defaults, with the storage-binding and buffer-size limits raised toward
    /// [`GpuWorldConfig::budget_bytes`] in one pool shard and at least toward the light
    /// store's default pool (256 MiB), and the storage buffers and sampled textures per stage
    /// raised to what the frame's shaders bind, each capped at the offer; a pool past the
    /// binding cap spreads over the shards. `Err` names the storage-buffer or sampled-texture
    /// count when the offer is below what the shaders bind.
    pub fn limits_within(&self, offered: &wgpu::Limits) -> Result<wgpu::Limits, LimitsError> {
        limits_within(offered, self.budget_bytes)
    }
}

/// The limits [`headless_device`] asks of an adapter offering `offered`: the default mirror's
/// ([`GpuWorldConfig::limits_within`]).
pub fn headless_limits(offered: &wgpu::Limits) -> Result<wgpu::Limits, LimitsError> {
    GpuWorldConfig::default().limits_within(offered)
}

/// A limit the frame's shaders need past what the adapter offers.
#[derive(Clone, Debug)]
pub struct LimitsError {
    /// The `wgpu::Limits` field.
    pub limit: &'static str,
    /// The limit the shaders need.
    pub needed: u64,
    /// The limit the adapter offers.
    pub offered: u64,
    /// The request with the limit at what the shaders need: a device request with it fails
    /// in `wgpu` on the same limit.
    pub requested: Box<wgpu::Limits>,
}

impl std::fmt::Display for LimitsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the adapter offers {} {}, the frame's shaders need {}",
            self.offered, self.limit, self.needed
        )
    }
}

impl std::error::Error for LimitsError {}

/// Storage buffers one shader stage of the frame binds at most: four pool shards
/// (`gpu_world::MAX_SHARDS`), the seven other bindings (`OTHER_STORAGE_BUFFERS`) and the probe
/// passes' two (`probes::PROBE_STORAGE_BUFFERS`).
const STORAGE_BUFFERS_NEEDED: u32 = crate::gpu_world::MAX_SHARDS
    + crate::gpu_world::OTHER_STORAGE_BUFFERS
    + crate::probes::PROBE_STORAGE_BUFFERS;

/// Sampled textures one shader stage of the frame binds at most: the world group's (the
/// blue noise, the sky's two LUTs, the near column map, the clip levels' column tiles and the
/// prefiltered store's two, the weather FallMap at slot 23, `frame::pipelines`'s `world_layout`),
/// the cloud group's two (`cloud_frame`, `cloud_sky`, ADR-0030) and the composite pass's own
/// (including `spec_in`, ADR-0128, and `skirt_in`, ADR-0142); 25, nine past `wgpu::Limits::default()`'s 16.
const SAMPLED_TEXTURES_NEEDED: u32 = 25;

/// The bytes the store's pool binds by default (`bake::DEFAULT_BAKE_POOL_BYTES`): 256 MiB.
const STORE_BINDING_BYTES: u64 = crate::bake::DEFAULT_BAKE_POOL_BYTES;

/// Limits to request from an adapter offering `offered`: the defaults, with the
/// storage-binding and buffer-size limits raised toward what a brick pool of `pool_bytes`
/// needs in one shard, and at least toward the store's pool at its default size (256 MiB),
/// and the storage buffers and sampled textures per stage raised to what the frame's shaders
/// bind, each capped at what is offered; a pool past the size cap spreads over the shards.
/// `Err` names the storage-buffer or sampled-texture count when the offer is below what the
/// shaders bind.
pub(crate) fn limits_within(
    offered: &wgpu::Limits,
    pool_bytes: u64,
) -> Result<wgpu::Limits, LimitsError> {
    let mut l = wgpu::Limits::default();
    let needed = l
        .max_storage_buffers_per_shader_stage
        .max(STORAGE_BUFFERS_NEEDED);
    let want = pool_bytes.max(STORE_BINDING_BYTES);
    l.max_storage_buffer_binding_size = offered
        .max_storage_buffer_binding_size
        .min(want.max(l.max_storage_buffer_binding_size));
    l.max_buffer_size = offered.max_buffer_size.min(want.max(l.max_buffer_size));
    l.max_storage_buffers_per_shader_stage =
        needed.min(offered.max_storage_buffers_per_shader_stage);
    let sampled = l
        .max_sampled_textures_per_shader_stage
        .max(SAMPLED_TEXTURES_NEEDED);
    l.max_sampled_textures_per_shader_stage =
        sampled.min(offered.max_sampled_textures_per_shader_stage);
    if offered.max_storage_buffers_per_shader_stage < STORAGE_BUFFERS_NEEDED {
        return Err(LimitsError {
            limit: "max_storage_buffers_per_shader_stage",
            needed: u64::from(STORAGE_BUFFERS_NEEDED),
            offered: u64::from(offered.max_storage_buffers_per_shader_stage),
            requested: Box::new(wgpu::Limits {
                max_storage_buffers_per_shader_stage: needed,
                ..l
            }),
        });
    }
    if offered.max_sampled_textures_per_shader_stage < SAMPLED_TEXTURES_NEEDED {
        return Err(LimitsError {
            limit: "max_sampled_textures_per_shader_stage",
            needed: u64::from(SAMPLED_TEXTURES_NEEDED),
            offered: u64::from(offered.max_sampled_textures_per_shader_stage),
            requested: Box::new(wgpu::Limits {
                max_sampled_textures_per_shader_stage: sampled,
                ..l
            }),
        });
    }
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(storage_buffers: u32, binding: u64) -> wgpu::Limits {
        wgpu::Limits {
            max_storage_buffers_per_shader_stage: storage_buffers,
            max_storage_buffer_binding_size: binding,
            max_buffer_size: binding,
            max_sampled_textures_per_shader_stage: 1 << 20,
            ..wgpu::Limits::default()
        }
    }

    #[test]
    fn the_limits_are_capped_at_the_offer() {
        let l = limits_within(&offer(16, 1 << 30), 4 << 30).expect("16 storage buffers");
        assert_eq!(l.max_storage_buffers_per_shader_stage, 13);
        assert_eq!(l.max_storage_buffer_binding_size, 1 << 30);
        assert_eq!(l.max_buffer_size, 1 << 30);
        let l = limits_within(&offer(13, 1 << 30), 16 << 20).expect("13 storage buffers");
        assert_eq!(l.max_storage_buffers_per_shader_stage, 13);
        assert_eq!(l.max_storage_buffer_binding_size, STORE_BINDING_BYTES);
        let l = limits_within(&offer(13, 128 << 20), 16 << 20).expect("13 storage buffers");
        assert_eq!(l.max_storage_buffer_binding_size, 128 << 20);
    }

    #[test]
    fn an_offer_below_the_shaders_bindings_is_refused_by_name() {
        let e = limits_within(&offer(8, 1 << 30), 16 << 20).expect_err("8 storage buffers");
        assert_eq!(e.limit, "max_storage_buffers_per_shader_stage");
        assert_eq!((e.needed, e.offered), (13, 8));
        assert_eq!(e.requested.max_storage_buffers_per_shader_stage, 13);
        assert_eq!(
            e.to_string(),
            "the adapter offers 8 max_storage_buffers_per_shader_stage, the frame's shaders need 13"
        );
    }

    #[test]
    fn an_offer_below_the_shaders_sampled_textures_is_refused_by_name() {
        let l = limits_within(&offer(16, 1 << 30), 16 << 20).expect("1 << 20 sampled textures");
        assert_eq!(l.max_sampled_textures_per_shader_stage, 25);
        let e = limits_within(
            &wgpu::Limits {
                max_sampled_textures_per_shader_stage: 24,
                ..offer(16, 1 << 30)
            },
            16 << 20,
        )
        .expect_err("24 sampled textures");
        assert_eq!(e.limit, "max_sampled_textures_per_shader_stage");
        assert_eq!((e.needed, e.offered), (25, 24));
        assert_eq!(e.requested.max_sampled_textures_per_shader_stage, 25);
    }

    #[test]
    fn device_health_prefers_lost_over_uncaptured_error() {
        let health = DeviceHealth::default();
        assert!(health.is_healthy());
        assert_eq!(health.fault(), None);

        let _ = health.uncaptured.set("bad copy".to_owned());
        assert!(!health.is_healthy());
        assert_eq!(
            health.fault(),
            Some(DeviceFault::UncapturedError {
                message: "bad copy".to_owned(),
            })
        );

        let text = format_device_lost(wgpu::DeviceLostReason::Destroyed, "driver reset");
        let _ = health.lost.set(text.clone());
        assert_eq!(health.fault(), Some(DeviceFault::Lost { reason: text }));
    }

    #[test]
    fn device_request_within_pairs_shader_f16_with_limits_within() {
        let cfg = GpuWorldConfig {
            budget_bytes: 512 << 20,
            ..GpuWorldConfig::default()
        };
        let offered = offer(16, 1 << 30);
        let want_limits = cfg.limits_within(&offered).expect("16 storage buffers");

        let (feat_f16, lim_f16) = cfg
            .device_request_within(
                wgpu::Features::SHADER_F16 | wgpu::Features::TIMESTAMP_QUERY,
                &offered,
            )
            .expect("capable offer with f16");
        assert_eq!(feat_f16, wgpu::Features::SHADER_F16);
        assert_eq!(lim_f16, want_limits);

        let (feat_none, lim_none) = cfg
            .device_request_within(wgpu::Features::TIMESTAMP_QUERY, &offered)
            .expect("capable offer without f16");
        assert_eq!(feat_none, wgpu::Features::empty());
        assert_eq!(lim_none, want_limits);

        let err = cfg
            .device_request_within(wgpu::Features::SHADER_F16, &offer(8, 1 << 30))
            .expect_err("insufficient storage buffers");
        assert_eq!(err.limit, "max_storage_buffers_per_shader_stage");
    }
}
