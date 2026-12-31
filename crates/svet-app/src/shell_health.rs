//! Lock-free `wgpu` device-health latch and `CurrentSurfaceTexture::Validation` episode tracker
//! for `svet-app` (`Plan 0220` Phase 2).

use std::sync::{Arc, OnceLock};

/// Lock-free latch for `wgpu::Device::on_uncaptured_error` and `set_device_lost_callback` inside
/// the shell.
#[derive(Debug, Default)]
pub(crate) struct ShellDeviceHealth {
    lost: OnceLock<String>,
    uncaptured: OnceLock<String>,
}

impl ShellDeviceHealth {
    pub(crate) fn register(device: &wgpu::Device) -> Arc<Self> {
        let health = Arc::new(Self::default());
        let on_err = Arc::clone(&health);
        device.on_uncaptured_error(Arc::new(move |err: wgpu::Error| {
            let msg = err.to_string();
            if on_err.uncaptured.set(msg.clone()).is_ok() {
                log::error!("wgpu uncaptured error: {msg}");
            }
        }));
        let on_lost = Arc::clone(&health);
        device.set_device_lost_callback(move |reason, message| {
            let trimmed = message.trim();
            let text = if trimmed.is_empty() {
                format!("{reason:?}")
            } else {
                format!("{reason:?}: {trimmed}")
            };
            if on_lost.lost.set(text.clone()).is_ok() {
                log::error!("wgpu device lost: {text}");
            }
        });
        health
    }

    pub(crate) fn lost_reason(&self) -> Option<&str> {
        self.lost.get().map(String::as_str)
    }

    pub(crate) fn fault_summary(&self) -> Option<String> {
        if let Some(lost) = self.lost.get() {
            return Some(format!("device lost ({lost})"));
        }
        self.uncaptured
            .get()
            .map(|msg| format!("uncaptured error ({msg})"))
    }
}

/// Action taken when `Surface::get_current_texture` returns `CurrentSurfaceTexture::Validation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValidationAction {
    /// First `Validation` in this episode on a live device: log once and reconfigure swapchain.
    LogAndReconfigure,
    /// First `Validation` in this episode on an already-lost device: log once and exit cleanly.
    LogAndExit,
    /// Repeat `Validation` after reconfigure failed to recover: exit without duplicate log spam.
    ExitQuietly,
}

/// Tracks `CurrentSurfaceTexture::Validation` episodes so each episode logs once and either
/// recovers via swapchain reconfigure or exits cleanly without spinning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ValidationEpisode {
    active: bool,
}

impl ValidationEpisode {
    pub(crate) fn on_acquired(&mut self) {
        self.active = false;
    }

    pub(crate) fn on_validation(&mut self, device_lost: bool) -> ValidationAction {
        if !self.active {
            self.active = true;
            if device_lost {
                ValidationAction::LogAndExit
            } else {
                ValidationAction::LogAndReconfigure
            }
        } else {
            ValidationAction::ExitQuietly
        }
    }
}
