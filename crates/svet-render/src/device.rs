//! The one device helper the library offers: a device and queue with no window.
//!
//! The adapter is chosen by what `wgpu` is asked for (the backends an instance enumerates, the
//! fallback flag, the power preference), never by reading the adapter's backend or vendor back.

use crate::{LimitsError, gpu_world::DEFAULT_BUDGET_BYTES, limits_for};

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

/// A device and queue with no window, on the adapter `prefer` names, with the frame's limits
/// ([`limits_for`] a mirror of [`DEFAULT_BUDGET_BYTES`], capped at what the adapter offers)
/// and no optional features: what a tool, a test or a server renders offscreen with. A
/// windowed application asks for its device through its shell instead, with the same limits.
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
    let desc = wgpu::DeviceDescriptor {
        required_limits: limits_for(&adapter, DEFAULT_BUDGET_BYTES).map_err(DeviceError::Limits)?,
        ..Default::default()
    };
    pollster::block_on(adapter.request_device(&desc)).map_err(DeviceError::Request)
}
