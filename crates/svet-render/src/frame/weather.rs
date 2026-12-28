//! Frame-side GPU uniform and lazy `FallMap` state for cosmetic weather (`ADR-0031`, `Plan 0036`).

use std::sync::Mutex;

use super::*;
use crate::fall_map::{
    FALL_CELL_M, FALL_MAP_RES, FALL_SPAN_M, FallMapPlan, FallMapPrepare, FallMapState, FallMapStats,
};
use crate::precip::{PrecipPlan, PrecipPrepare, PrecipState};
use crate::weather::{
    WEATHER_FLAG_ACTIVE, WEATHER_FLAG_FALL_MAP, WEATHER_FLAG_FLASH, WEATHER_FLAG_PRECIP,
    WEATHER_FLAG_STORM_FRONT, Weather, WeatherQuality, WeatherUniform,
};

pub(crate) const WEATHER_WGSL: &str = include_str!("../shaders/weather.wgsl");
pub(crate) const FALL_MAP_WGSL: &str = include_str!("../shaders/fall_map.wgsl");

/// Per-frame weather state owned by [`Frame`].
pub(super) struct WeatherStateGpu {
    pub(super) quality: WeatherQuality,
    pub(super) weather: Weather,
    pub(super) uniform: wgpu::Buffer,
    pub(super) fall_map: FallMapState,
    pub(super) precip: PrecipState,
    /// Previous frame's flash luminance for `fsr2/input.wgsl` reactive delta (Phase 2).
    prev_flash_luma: Mutex<f32>,
}

impl WeatherStateGpu {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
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
            fall_map: FallMapState::new(device, queue),
            precip: PrecipState::new(device),
            prev_flash_luma: Mutex::new(0.0),
        }
    }

    /// Bytes occupied by weather resources (`0 B` while clear / `WeatherQuality::Off`).
    pub(super) fn bytes(&self) -> u64 {
        self.fall_map.bytes()
    }

    pub(super) fn is_active(&self) -> bool {
        self.quality != WeatherQuality::Off && !self.weather.is_clear()
    }

    pub(super) fn needs_fall_map(&self) -> bool {
        if self.quality == WeatherQuality::Off {
            return false;
        }
        let st = self.weather.state();
        let m = self.weather.moisture();
        st.rain > 0.0 || st.snow > 0.0 || !m.is_dry() || self.weather.flash_intensity() > 0.0
    }

    pub(super) fn has_haze(&self) -> bool {
        self.quality != WeatherQuality::Off && self.weather.state().haze > 0.0
    }

    pub(super) fn reset_temporal(&self) {
        *self
            .prev_flash_luma
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = 0.0;
        self.fall_map.reset();
    }

    pub(super) fn fall_map_texture(&self) -> Option<wgpu::Texture> {
        self.fall_map.active_texture()
    }

    pub(super) fn fall_map_stats(&self) -> FallMapStats {
        self.fall_map.stats()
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
            self.weather.fall_map.release();
        }
    }

    /// Prepares the dirty-tile `FallMap` batch for this frame (`None` when clear or cutaway).
    pub(super) fn prepare_fall_map(
        &self,
        world: &GpuWorld,
        cam_origin_vox: [f32; 3],
        boxes: &[[[i32; 3]; 2]],
    ) -> Option<FallMapPlan> {
        let active = self.weather.needs_fall_map() && !self.state.look.cutaway;
        self.weather.fall_map.prepare(FallMapPrepare {
            device: &self.device,
            queue: &self.queue,
            binds: &self.binds,
            layouts: [
                self.pipes.layout(P_FALL_MAP_TRACE),
                self.pipes.layout(P_FALL_MAP_CLOSE),
                self.pipes.layout(P_FALL_MAP_SCATTER),
            ],
            world,
            cam_origin_vox,
            boxes,
            wind_m_s: self.weather.weather.state().wind_m_s,
            quality: self.weather.quality,
            active,
        })
    }

    /// Builds the `"fall map"` pass dispatches (`trace` -> `close` -> `scatter`) for the frame.
    pub(super) fn fall_map_dispatches<'a>(
        &'a self,
        binds: &'a super::encode::Binds<'a>,
    ) -> Dispatches<'a> {
        let mut out = Dispatches::default();
        if let (Some(plan), Some(world_no_fall)) = (&binds.fall_map, &binds.world_bind_no_fall)
            && plan.tile_count > 0
        {
            let device = &self.device;
            let wgs = [plan.tile_count, 4, 4];
            if let Some(b) = &plan.trace_bind {
                out.push(super::encode::frame_pass_3d(
                    world_no_fall,
                    self.pipes.pipeline(device, P_FALL_MAP_TRACE),
                    b,
                    2,
                    wgs,
                ));
            }
            if let Some(b) = &plan.close_bind {
                out.push(super::encode::frame_pass_3d(
                    world_no_fall,
                    self.pipes.pipeline(device, P_FALL_MAP_CLOSE),
                    b,
                    2,
                    wgs,
                ));
            }
            if let Some(b) = &plan.scatter_bind {
                out.push(super::encode::frame_pass_3d(
                    world_no_fall,
                    self.pipes.pipeline(device, P_FALL_MAP_SCATTER),
                    b,
                    2,
                    wgs,
                ));
            }
        }
        out
    }

    /// Prepares the post-FSR 2 precipitation render pass (`None` when clear, dry, or non-shaded).
    pub(super) fn prepare_precip(
        &self,
        world: &GpuWorld,
        params: &Params,
        fall_map: Option<&FallMapPlan>,
        liquid_active: bool,
    ) -> Option<PrecipPlan> {
        let active =
            self.weather.is_active() && !self.state.look.cutaway && self.state.look.view.shades();
        let output_size = [self.targets.output.width(), self.targets.output.height()];
        let internal_size = [self.targets.width, self.targets.height];
        let sky_ambient = match self.sky.sky.as_ref() {
            Some(s) => match s.key_light() {
                Some((_, b)) => {
                    let elev = b.direction[2].clamp(0.05, 1.0);
                    [
                        (0.35 + 0.55 * elev) * b.illuminance[0].clamp(0.45, 1.5),
                        (0.38 + 0.52 * elev) * b.illuminance[1].clamp(0.48, 1.5),
                        (0.44 + 0.48 * elev) * b.illuminance[2].clamp(0.54, 1.5),
                    ]
                }
                None => [0.55, 0.60, 0.68],
            },
            None => [0.45, 0.48, 0.55],
        };
        self.weather.precip.prepare(PrecipPrepare {
            device: &self.device,
            queue: &self.queue,
            binds: &self.binds,
            world,
            params,
            weather: &self.weather.weather,
            quality: self.weather.quality,
            fall_map,
            fall_sentinel: self.weather.fall_map.sentinel(),
            hit_pos: &self.targets.hit_pos[self.cur],
            liquid_mul: self.liquid.composite_inputs(liquid_active)[1],
            liquid_active,
            sky_ambient,
            output_size,
            internal_size,
            active,
        })
    }

    /// Records the post-FSR 2 instanced precipitation pass onto `targets.output`.
    pub(super) fn encode_precip(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        plan: &PrecipPlan,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        self.weather.precip.encode(
            &self.device,
            encoder,
            &self.targets.output_view,
            plan,
            timestamp_writes,
        );
    }

    /// Writes `WeatherUniform` for the current encode. When clear or `WeatherQuality::Off`,
    /// writes all zeros (`WEATHER_FLAG_ACTIVE == 0`) so shaders skip every weather branch.
    pub(super) fn write_weather_uniform(&self, fall: Option<&FallMapPlan>, keep: Keep) {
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
        if fall.is_some() {
            flags |= WEATHER_FLAG_FALL_MAP;
        }
        if flash_luma > 0.0 || prev_luma > 0.0 {
            flags |= WEATHER_FLAG_FLASH;
        }
        if st.rain > 0.0 || st.snow > 0.0 {
            flags |= WEATHER_FLAG_PRECIP;
        }
        let front_sample = w.storm_sample();
        let (storm_axis, storm_timing, curtain_weight, gust, cloud_travel_m) = match front_sample {
            Some(s) if s.weight > 0.0 || s.front > 0.0 => {
                flags |= WEATHER_FLAG_STORM_FRONT;
                (
                    [
                        s.axis_xy[0],
                        s.axis_xy[1],
                        s.origin_xy_m[0],
                        s.origin_xy_m[1],
                    ],
                    [s.phase, s.weight, s.twist, s.scale],
                    s.front,
                    s.gust,
                    s.cloud_travel_m,
                )
            }
            _ => ([0.0; 4], [0.0; 4], 0.0, 0.0, 0.0),
        };
        let bow_weight = w.rainbow();
        let (origin_m, slant, ceiling_z_m) = match fall {
            Some(f) => (f.active_origin_m, f.active_slant, f.ceiling_z_m),
            None => ([0.0, 0.0], [0.0, 0.0], 64.0),
        };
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
            fall_origin: [origin_m[0], origin_m[1], FALL_CELL_M, FALL_MAP_RES as f32],
            fall_slant: [slant[0], slant[1], ceiling_z_m, 1.0 / FALL_SPAN_M],
            precip_params: [
                self.weather.quality.particle_scale(),
                flash_luma,
                adv[0],
                adv[1],
            ],
            storm_axis,
            storm_timing,
            curtain_bow: [curtain_weight, bow_weight, gust, cloud_travel_m],
        };
        self.queue
            .write_buffer(&self.weather.uniform, 0, bytemuck::bytes_of(&u));
    }
}
