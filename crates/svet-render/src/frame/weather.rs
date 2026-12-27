//! Frame-side GPU uniform and lazy `FallMap` state for cosmetic weather (`ADR-0031`, `Plan 0036`).

use std::sync::Mutex;

use super::*;
use crate::weather::{
    WEATHER_FLAG_ACTIVE, WEATHER_FLAG_FLASH, WEATHER_FLAG_PRECIP, Weather, WeatherQuality,
    WeatherUniform,
};

pub(crate) const WEATHER_WGSL: &str = include_str!("../shaders/weather.wgsl");

/// Per-frame weather state owned by [`Frame`].
pub(super) struct WeatherStateGpu {
    pub(super) quality: WeatherQuality,
    pub(super) weather: Weather,
    pub(super) uniform: wgpu::Buffer,
    /// Previous frame's flash luminance for `fsr2/input.wgsl` reactive delta (Phase 2).
    prev_flash_luma: Mutex<f32>,
}

impl WeatherStateGpu {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("weather uniform"),
            size: size_of::<WeatherUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            quality: WeatherQuality::Medium,
            weather: Weather::default(),
            uniform,
            prev_flash_luma: Mutex::new(0.0),
        }
    }

    /// Bytes occupied by weather resources (`0 B` while clear / `WeatherQuality::Off`).
    pub(super) fn bytes(&self) -> u64 {
        0
    }

    pub(super) fn is_active(&self) -> bool {
        self.quality != WeatherQuality::Off && !self.weather.is_clear()
    }

    pub(super) fn has_haze(&self) -> bool {
        self.quality != WeatherQuality::Off && self.weather.state().haze > 0.0
    }

    pub(super) fn reset_temporal(&self) {
        *self
            .prev_flash_luma
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = 0.0;
    }
}

impl Frame {
    /// Sets the per-frame cosmetic weather state (`ADR-0031`). Listed in
    /// [`crate::RenderSettings::NOT_SETTINGS`].
    pub fn set_weather(&mut self, weather: &Weather) {
        self.weather.weather = weather.clone();
    }

    /// Sets the weather quality tier (`RenderSettings::weather`, `ApplyClass::Live`).
    pub(crate) fn set_weather_quality(&mut self, quality: WeatherQuality) {
        if quality == self.weather.quality {
            return;
        }
        self.weather.quality = quality;
        if quality == WeatherQuality::Off {
            self.weather.reset_temporal();
        }
    }

    /// Writes `WeatherUniform` for the current encode. When clear or `WeatherQuality::Off`,
    /// writes all zeros (`WEATHER_FLAG_ACTIVE == 0`) so shaders skip every weather branch.
    pub(super) fn write_weather_uniform(&self, keep: Keep) {
        let mut prev_slot = self
            .weather
            .prev_flash_luma
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let prev_luma = if keep == Keep::History {
            *prev_slot
        } else {
            0.0
        };
        if !self.weather.is_active() || self.state.look.cutaway {
            if keep == Keep::History {
                *prev_slot = 0.0;
            }
            drop(prev_slot);
            let zero = WeatherUniform::default();
            self.queue
                .write_buffer(&self.weather.uniform, 0, bytemuck::bytes_of(&zero));
            return;
        }
        let w = &self.weather.weather;
        let st = w.state();
        let m = w.moisture();
        let flash_rgb = w.flash_radiance();
        let flash_luma = 0.2126 * flash_rgb[0] + 0.7152 * flash_rgb[1] + 0.0722 * flash_rgb[2];
        if keep == Keep::History {
            *prev_slot = flash_luma;
        }
        drop(prev_slot);

        let mut flags = WEATHER_FLAG_ACTIVE;
        if flash_luma > 0.0 || prev_luma > 0.0 {
            flags |= WEATHER_FLAG_FLASH;
        }
        if st.rain > 0.0 || st.snow > 0.0 {
            flags |= WEATHER_FLAG_PRECIP;
        }
        let adv = w.wind_advect_m();
        let u = WeatherUniform {
            info: [
                flags,
                self.weather.quality as u32,
                w.seed() as u32,
                w.tick() as u32,
            ],
            precip: [st.rain, st.snow, st.cloud_coverage, st.haze],
            moisture: [m.wetness, m.leaf_water, m.puddles, m.snow_cover],
            wind_wash: [
                st.wind_m_s[0],
                st.wind_m_s[1],
                m.aerosol_washout,
                w.time_s(),
            ],
            flash: [flash_rgb[0], flash_rgb[1], flash_rgb[2], prev_luma],
            fall_origin: [0.0, 0.0, 0.2, 1024.0],
            fall_slant: [0.0, 0.0, 0.0, 1.0 / 204.8],
            precip_params: [
                self.weather.quality.particle_scale(),
                flash_luma,
                adv[0],
                adv[1],
            ],
        };
        self.queue
            .write_buffer(&self.weather.uniform, 0, bytemuck::bytes_of(&u));
    }
}
