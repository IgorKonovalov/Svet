//! The frame: the hit pass ([`Marcher`], `hit.wgsl` over the walk), the light pass (`light.wgsl`), the
//! probe volume's passes (`probe_gather.wgsl`, ADR-0023) and the composite (`composite.wgsl`),
//! each a compute dispatch over the internal target (ADR-0018).

use crate::camera::{Camera, View};
use crate::exposure::{
    EX_AUTO, EX_METER, EX_RESET, Exposure, ExposurePass, ExposureReadout, ExposureUniform,
    METER_TILE, METER_TILE_BYTES, Metering,
};
use crate::fsr2::{Fsr2, UpscalerKind};
use crate::gpu_util::*;
use crate::gpu_world::GpuWorld;
use crate::internals::{
    ATROUS_WGSL, COMPOSITE_WGSL, KEY_HORIZON_WGSL, LIGHT_WGSL, PAIR_WGSL, PROBE_GATHER_WGSL,
    PROBE_UPDATE_WGSL, STORE_READ_WGSL, TEMPORAL_WGSL,
};
use crate::light::LightSettings;
use crate::probes::{DEFAULT_PROBE_SPACING, ProbeUniform, ProbeVolume};
use svet_world::ChunkCoord;

mod apply;
mod bake_thread;
mod baked;
mod bloom;
mod clouds;
mod compose;
mod dispatch;
mod encode;
mod encode_binds;
pub(crate) mod far_field;
pub(crate) mod far_skirt;
pub(crate) mod far_sun;
pub use self::far_sun::SunTermRun;
mod light_store;
mod lights;
mod liquid;
mod marcher;
mod media;
mod night;
mod output_binds;
mod pass_specs;
mod pipelines;
mod probe_channel;
mod readback_ring;
pub(crate) mod readings;
mod record;
mod reload;
mod settings;
mod sky;
mod state;
mod subvoxel;
mod targets;
pub(crate) mod thermal;
mod timer;
pub use far_field::{RasterDrawn, far_raster_pipeline, haze_walk};
mod upscale;
mod water_wave;
mod weather;

use self::baked::*;
pub use self::bloom::*;
pub(crate) use self::clouds::{
    CLOUD_BSM_WGSL, CLOUD_MARCH_WGSL, CLOUD_NOISE_WGSL, CLOUD_RECONSTRUCT_WGSL, CLOUD_SKY_WGSL,
    CLOUDS_COMMON_WGSL,
};
use self::clouds::{
    CloudPassBinds, CloudState, clouds_bsm_layout, clouds_layout, clouds_uniform_layout,
};
pub use self::compose::*;
pub(crate) use self::dispatch::*;
pub use self::encode::*;
use self::far_skirt::{FAR_SKIRT_WGSL, FarSkirtState};
pub use self::light_store::{LightStore, LightStoreMut};
pub use self::lights::*;
use self::liquid::*;
pub use self::liquid::{LiquidParams, Wave};
#[cfg(test)]
pub(crate) use self::liquid::{LiquidUniform, LiquidWaveGpu};
pub(crate) use self::marcher::*;
use self::media::MediaState;
pub(crate) use self::media::{FROXEL_COMMON_WGSL, FROXEL_INTEGRATE_WGSL, FROXEL_WGSL};
#[cfg(test)]
pub(crate) use self::media::{FroxelEditBox, FroxelUniform};
pub(crate) use self::night::NIGHT_WGSL;
use self::night::NightState;
pub(crate) use self::pass_specs::*;
pub use self::pipelines::FrameWarmup;
pub(crate) use self::pipelines::*;
use self::probe_channel::*;
use self::readback_ring::*;
pub use self::reload::{Reloaded, ShaderError};
pub use self::settings::*;
use self::sky::SkyState;
pub use self::sky::media_probe_source;
pub(crate) use self::sky::{SKY_AERIAL_WGSL, SKY_ATMOSPHERE_WGSL, SKY_PASSES, SKY_WGSL};
pub(crate) use self::state::*;
use self::targets::*;
pub use self::timer::*;
pub(crate) use self::upscale::*;
#[cfg(test)]
pub(crate) use self::water_wave::WaterWaveUniform;
pub use self::water_wave::{MAX_WATER_IMPULSES, WATER_WAVE_RES, WATER_WAVE_TEXEL_M, WaveImpulse};
use self::weather::WeatherStateGpu;
pub(crate) use self::weather::{FALL_MAP_WGSL, WEATHER_WGSL};

/// One frame of the renderer: the hit pass (`Marcher`), the light pass, the temporal pass
/// and the composite, with their targets at one internal resolution. [`Frame::target`] is the
/// `rgba8unorm` image the presenter draws.
///
/// The hit buffer and the history are kept twice, this frame's and the last: [`Frame::encode`]
/// writes one copy and reads the other, and [`Frame::advance`] swaps them. History holds while
/// frames are encoded with `encode` and advanced; `FrameOnce::render` (test support) draws one frame alone,
/// with no history.
pub struct Frame {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipes: Pipelines,
    /// The passes' bind groups, built again only when what they bind changes.
    binds: BindCache,
    state: FrameState,
    up: UpscaleState,
    baked: BakeLink,
    probe: ProbeChannel,
    targets: Targets,
    /// The copy of the double-buffered targets the next `encode` writes.
    cur: usize,
    /// The output size the frame's image is presented at; the targets are at the internal
    /// size.
    output: [u32; 2],
    /// The exposure pass, its state and its read-back ring (ADR-0033).
    exposure: ExposurePass,
    metering: Metering,
    /// The exposure pass's step in seconds ([`Frame::set_dt`]).
    dt: f32,
    /// The next encode's exposure pass jumps the adapted level to the meter.
    reset_exposure: std::sync::atomic::AtomicBool,
    /// A copy of the composite's image at the internal size, taken right after the composite
    /// pass ([`Frame::set_composite_capture`]); `None` unless a test or tool asked for it.
    composite_capture: Option<wgpu::Texture>,
    /// The entities' pool, instances and tree (ADR-0050), group 0's binding 15.
    entities: crate::entities::EntityMirror,
    /// The scale [`Frame::apply_settings`] last applied; [`Frame::settings`] reads it while
    /// the sizes still match it.
    scale: RenderScale,
    /// The `Rebuild` values the caller last built with ([`Frame::built_with`]).
    build: crate::settings::BuildSettings,
    output_hint: Option<[u32; 2]>,
    /// [`Frame::history_restarts`].
    restarts: std::sync::atomic::AtomicU64,
    /// The sky, its uniform and LUTs ([`Frame::set_sky`]).
    sky: SkyState,
    /// Night sky uniform, catalogue and sky bodies ([`Frame::set_night`], ADR-0032).
    night: NightState,
    /// [`Frame::with_threads`]: the start-up's pipeline threads and the bake's listers.
    threads: crate::ThreadPlan,
    /// The far field's uniform and raster pass ([`Frame::set_far_field`]).
    far: far_field::FarField,
    /// Lazy Tier 2 toroidal heightfield far-skirt pass (`ADR-0142`, `Plan 0202`).
    far_skirt: FarSkirtState,
    /// The sun term's pass (ADR-0112, [`Frame::drain_sun_terms`]).
    far_sun: far_sun::FarSun,
    /// Lazy optical liquid targets and dry-world placeholders (ADR-0029).
    liquid: LiquidState,
    /// Local participating media emitters and 3D froxel targets (ADR-0133).
    media: MediaState,
    /// Volumetric clouds, cirrus and lazy 3D noise volumes (ADR-0030).
    clouds: CloudState,
    /// Cosmetic weather state, uniform and lazy `FallMap` (ADR-0031).
    weather: WeatherStateGpu,
    /// Lazy Tier 3 GPU micro-rubble LRU ring (ADR-0138).
    rubble: crate::rubble::RubbleState,
    /// Near-camera toroidal sub-voxel vegetation ring (ADR-0129, Plan 0127).
    subvoxel: crate::subvoxel::SubvoxelState,
}

impl Frame {
    /// A frame drawing into a `width` × `height` target, presented at that size. It keeps
    /// clones of `device` and `queue`, which every later call uses (ADR-0105).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32) -> Self {
        Self::with_sizes(device, queue, [width, height], [width, height])
    }

    /// The last far raster pass's view and ring bounds, for [`GpuWorld::far_unmirrored_in_view`].
    pub(crate) fn last_far_view(&self) -> Option<far_field::RasterView> {
        *self
            .far
            .last_view
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A frame for an image presented at `output` pixels that renders at `internal` pixels
    /// under FSR 2; without FSR 2 it renders at `output`. Its
    /// start-up pipelines build on the calling thread, and it lists on this machine's default
    /// [`crate::ThreadPlan`]'s listers.
    pub fn with_sizes(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        internal: [u32; 2],
        output: [u32; 2],
    ) -> Self {
        let threads = crate::ThreadPlan {
            pipelines: 1,
            ..crate::ThreadPlan::here(None)
        };
        Self::with_threads(device, queue, internal, output, threads)
    }

    /// [`Frame::with_sizes`] on `threads`: its start-up pipelines (the frame's own here, then
    /// [`Frame::prepare_entities`]'s and [`Frame::prepare_light_arms`]'s) created on
    /// `threads.pipelines` scoped threads, 1 to 8 (clamped; 1 builds on the calling thread),
    /// and the bake thread's listing pool started on `threads.listers` ([`Frame::threads`]).
    /// A consumer that picks its stream workers builds `threads` from that count
    /// ([`crate::ThreadPlan::here`]). Each pipeline is built once whatever the count;
    /// [`crate::debug::pipeline_build_times`] reads their times.
    pub fn with_threads(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        internal: [u32; 2],
        output: [u32; 2],
        threads: crate::ThreadPlan,
    ) -> Self {
        let internal = internal.map(|n| n.max(1));
        let output = output.map(|n| n.max(1));
        let [width, height] = output;
        Self {
            threads,
            pipes: Pipelines::new(device, threads.pipelines),
            binds: BindCache::default(),
            targets: Targets::new(device, width, height, None),
            baked: BakeLink::new(device),
            state: FrameState::new(device),
            up: UpscaleState::new(internal),
            probe: ProbeChannel::new(),
            cur: 0,
            output,
            device: device.clone(),
            queue: queue.clone(),
            exposure: ExposurePass::new(device),
            metering: Metering::default(),
            dt: 1.0 / 60.0,
            reset_exposure: std::sync::atomic::AtomicBool::new(true),
            composite_capture: None,
            entities: crate::entities::EntityMirror::new(
                device,
                queue,
                crate::entities::DEFAULT_ENTITY_POOL_BYTES,
            ),
            scale: RenderScale::One,
            build: crate::settings::BuildSettings::default(),
            output_hint: None,
            restarts: std::sync::atomic::AtomicU64::new(0),
            sky: SkyState::new(device),
            night: NightState::new(device),
            far: far_field::FarField::new(device),
            far_skirt: FarSkirtState::new(device, queue),
            far_sun: far_sun::FarSun::new(device),
            liquid: LiquidState::new(device, queue),
            media: MediaState::new(device, queue),
            clouds: CloudState::new(device, queue),
            weather: WeatherStateGpu::new(device, queue),
            rubble: crate::rubble::RubbleState::new(device),
            subvoxel: crate::subvoxel::SubvoxelState::new(device),
        }
    }

    /// Queues Tier 3 GPU micro-rubble spawns to enter the lazy profile-sized chip ring on the
    /// next encoded frame (`ADR-0138`). Empty slices allocate `0 B` and dispatch `0` passes.
    pub fn push_rubble(&mut self, spawns: &[crate::GpuRubbleSpawn]) {
        self.rubble.push(spawns);
    }

    /// Clears all live and pending Tier 3 GPU micro-rubble chips in `O(1)` while retaining
    /// any allocated ring buffer (`ADR-0138`, `Plan 0226` Phase 1).
    pub fn clear_rubble(&mut self) {
        self.rubble.clear();
    }

    /// Profile-derived chip ring capacity (`16,384` on `Portable`, `65,536` on `Floor`/`Rich`).
    pub(super) fn rubble_capacity(&self) -> u32 {
        if self.weather.quality == crate::WeatherQuality::Low
            && self.clouds.quality == crate::CloudQuality::Low
            && self.media.quality == crate::VolumetricQuality::Low
        {
            crate::rubble::RUBBLE_CAPACITY_PORTABLE
        } else {
            crate::rubble::RUBBLE_CAPACITY_FULL
        }
    }

    /// Sets the per-frame metric Gerstner wave parameters driven by the app clock (ADR-0029).
    pub fn set_liquid(&mut self, params: &LiquidParams) {
        self.liquid.set_params(&self.queue, params);
    }

    /// Queues up to [`MAX_WATER_IMPULSES`] surface wave impulses for the next encoded frame's
    /// `"water wave"` shallow-water heightfield step (ADR-0135); overflow coalesces into nearby
    /// impulses and dry worlds ignore them at zero GPU cost.
    pub fn push_wave_impulses(&mut self, impulses: &[WaveImpulse]) {
        self.liquid.push_wave_impulses(impulses);
    }

    /// Sets the optical liquid reflection tier (`RenderSettings::water_reflection`, ADR-0029).
    pub(crate) fn set_water_reflection(&mut self, mode: WaterReflection) {
        self.state.water_reflection = mode;
    }

    /// Sets the coastal surf foam / whitecap / beach swash multiplier (`0.0..=2.0`, ADR-0146).
    pub(crate) fn set_water_foam(&mut self, foam: f32) {
        let v = if foam.is_finite() {
            foam.clamp(0.0, 2.0)
        } else {
            1.0
        };
        self.state.water_foam = v;
        self.liquid.set_foam_scale(&self.queue, v);
    }

    /// Sets the seabed caustics / submerged sun-shaft multiplier (`0.0..=2.0`, ADR-0146).
    pub(crate) fn set_water_caustics(&mut self, caustics: f32) {
        let v = if caustics.is_finite() {
            caustics.clamp(0.0, 2.0)
        } else {
            1.0
        };
        self.state.water_caustics = v;
        self.liquid.set_caustics_scale(&self.queue, v);
    }

    /// Sets the frame's step in seconds (1/60 by default): the time the exposure pass's
    /// adapted level moves over in each encoded frame, and FSR 2's `delta_time`. A negative or
    /// non-finite `dt` is 0, which holds the exposure.
    pub fn set_dt(&mut self, seconds: f32) {
        self.dt = if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
    }

    /// The frame's step in seconds ([`Frame::set_dt`]).
    pub fn dt(&self) -> f32 {
        self.dt
    }

    /// Makes the next frame's exposure pass that meters jump the adapted level to the meter
    /// (a new frame starts so).
    pub fn reset_exposure(&mut self) {
        self.reset_exposure
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Puts the frame's temporal state back as a new frame holds it, for tests that compare
    /// several settings rendered from one frame: the history whole (its validity, and the
    /// last light list, light and bounce keys, light-change window and held dig boxes that
    /// [`Frame::reset_history`] keeps), the frame index, and the exposure (the pass's state,
    /// the exposure the next frame's passes use, with [`Frame::reset_exposure`]'s jump). [`Frame::reset_history`] and
    /// [`Frame::reset_exposure`] alone leave two renders from one frame differing by what
    /// rendered before them: the exposure's jump lands at the end of the
    /// next frame, whose passes use the exposure the frames before left. The lamp channel's
    /// probes are the caller's (a frame with the channel off restarts them).
    #[cfg(feature = "test-support")]
    pub fn restart_as_new(&mut self) {
        self.restarts
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        *self.history() = History::default();
        self.state.frame = 0;
        self.liquid.waves.reset_state();
        self.exposure.restore_initial(&self.queue);
        self.media.restore_initial();
        self.clouds.reset_temporal();
        self.weather.reset_temporal();
        self.rubble.reset();
        self.reset_exposure();
    }

    /// Sets how the exposure pass weights the meter's tiles under a manual exposure
    /// (centre-weighted by default); in auto, [`crate::exposure::AutoExposure::metering`] does.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_metering(&mut self, metering: Metering) {
        self.metering = metering;
    }

    /// The exposure state as last read back, without waiting: a non-blocking poll of the
    /// frame's device, then the newest of the read-back ring's slots that has finished mapping
    /// (two or three frames late), else the last one read; `None` until the first. Each
    /// encode's commands must be submitted before the next encode or this call.
    pub fn exposure_readout(&self) -> Option<ExposureReadout> {
        self.exposure.readout(&self.device)
    }

    /// The size the hit pass and the lighting passes render at.
    pub fn internal_size(&self) -> [u32; 2] {
        [self.targets.width, self.targets.height]
    }

    /// The size the frame's image is presented at.
    pub fn output_size(&self) -> [u32; 2] {
        self.output
    }

    /// Sets the frame counter the jitter phase and the frame-stamped passes read.
    pub fn set_frame_index(&mut self, frame: u32) {
        self.state.frame = frame;
    }

    fn history(&mut self) -> &mut History {
        self.state
            .history
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Ends the frame last encoded: the next frame index, its hit buffer and history become
    /// the previous frame's, and the double-buffered targets swap. Call once per frame, after
    /// [`Frame::encode`].
    pub fn advance(&mut self) {
        self.state.frame = self.state.frame.wrapping_add(1);
        let h = self.history();
        h.prev_views = h.last_views;
        h.prev_still = h.last_still;
        h.valid = h.encoded;
        h.encoded = false;
        self.cur ^= 1;
    }

    /// Kills the history of every pixel whose hit lies in the voxels `min ..= max` dilated by
    /// one voxel, in the next encoded frame: an edit's `EditResult::aabb`. More than
    /// `MAX_EDITS` boxes in one frame flush all history. With the lamp channel running, the
    /// next encoded frame also restarts every probe within the lamp's reach whose cell the box
    /// touches ([`ProbeVolume::touched`]): it blends at hysteresis 0, its age at 1; boxes past
    /// `MAX_EDITS` touch no probe, which then refresh in their slices.
    /// A store holding a piece also keeps the box for [`LightStoreMut::rebake_digs`]; under the live
    /// queue the box goes to the queue instead, which re-bakes its rings over its slices.
    pub fn invalidate(
        &mut self,
        min: impl Into<svet_world::VoxelCoord>,
        max: impl Into<svet_world::VoxelCoord>,
    ) {
        let (min, max) = (min.into().0, max.into().0);
        if self.baked.store.piece().is_some() && !self.queue_running() {
            self.baked.dig_boxes.push([min, max]);
        }
        if self.queue_running() {
            self.baked.inbox.push_box(min, max);
        }
        let h = self.history();
        if h.edits.len() == MAX_EDITS {
            h.overflow = true;
        } else {
            h.edits.push([min, max]);
        }
    }

    /// Invalidates temporal history, lamp probes and the light-store dig inbox over
    /// `edit.aabb` when the edit changed at least one voxel (`None` is a no-op).
    pub fn invalidate_edit(&mut self, edit: &svet_world::EditResult) {
        if let Some((min, max)) = edit.aabb {
            self.invalidate(min, max);
        }
    }

    /// Drops all history: the next encoded frame starts every pixel afresh.
    pub fn reset_history(&mut self) {
        self.restarts
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let h = self.history();
        h.valid = false;
        h.encoded = false;
        self.media.reset_temporal();
        self.clouds.reset_temporal();
        self.weather.reset_temporal();
    }

    /// Encodes and submits one frame of `camera` over `world` with history, after advancing
    /// from the frame before: the simple frame loop, one call a frame. The explicit loop,
    /// [`Frame::encode`] into the caller's encoder then [`Frame::advance`], records the frame
    /// beside the caller's own work and takes a pass timer.
    pub fn render_once(&mut self, world: &GpuWorld, camera: &Camera, light: &LightSettings) {
        self.advance();
        let params = self.params(world, camera, light);
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.encode(&mut enc, world, &params, None);
        self.queue.submit([enc.finish()]);
    }

    /// Scales material `material`'s emission by `scale` from the next frame on, in the
    /// pixels' light (and the probe rows, see [`Frame::set_emission_scales`]): a visual knob that leaves the world untouched
    /// (an authoritative change is a `Replace` op).
    pub fn set_emission_scale(&mut self, material: u16, scale: f32) {
        self.set_emission_scales(material, scale, scale);
    }

    /// The render-side style word of each material id (`styles[m]` for material `m`, 0 for the
    /// ids past its end; bits: [`SHADOW_AS_BRICK`], [`SHADOW_ABSORB`] with its sigma,
    /// [`SMOOTH_NORMAL`]), from the
    /// next frame on: how the renderer treats the material, leaving the world untouched. Writes
    /// only when the words change.
    pub fn set_material_styles(&mut self, styles: &[u32]) {
        let len = styles.iter().rposition(|&w| w != 0).map_or(0, |i| i + 1);
        let styles = &styles[..len.min(EMISSION_ROWS)];
        if styles == self.state.styles.as_slice() {
            return;
        }
        let rows = styles.len().max(self.state.styles.len());
        let words: Vec<f32> = (0..rows)
            .map(|i| styles.get(i).map_or(0.0, |&w| w as f32))
            .collect();
        self.queue.write_buffer(
            &self.state.emission_scale,
            (2 * EMISSION_ROWS * 4) as u64,
            bytemuck::cast_slice(&words),
        );
        self.state.styles = styles.to_vec();
    }

    /// The colour rows (`crate::color`, ADR-0090) from the next frame on: each a material id
    /// and its row, the ids not listed zero (the albedo as it is); a later row for an id
    /// replaces an earlier one. The rows follow the style words in the emission-scale buffer,
    /// which is re-created when the table outgrows it. Writes only when the rows change.
    pub fn set_material_colors(&mut self, rows: &[(u16, crate::color::MaterialColor)]) {
        let table = crate::color::ColorTable::new(rows);
        if table == self.state.colors {
            return;
        }
        let base = (3 * EMISSION_ROWS * 4) as u64;
        if table.len() > self.state.color_capacity {
            let mut words = self.state.emission_cpu.clone();
            words.extend(
                (0..EMISSION_ROWS).map(|i| self.state.styles.get(i).map_or(0.0, |&w| w as f32)),
            );
            words.extend(table.words(table.len()));
            self.state.emission_scale = wgpu::util::DeviceExt::create_buffer_init(
                &self.device,
                &wgpu::util::BufferInitDescriptor {
                    label: Some("emission scale"),
                    contents: bytemuck::cast_slice(&words),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                },
            );
            self.state.color_capacity = table.len();
        } else {
            self.queue.write_buffer(
                &self.state.emission_scale,
                base,
                bytemuck::cast_slice(&table.words(self.state.color_capacity)),
            );
        }
        self.state.colors = table;
    }

    /// The colour layers drawn from the next frame on (`RenderSettings::color`): each draws
    /// for the materials whose row ([`Frame::set_material_colors`]) gives it an amplitude.
    pub(crate) fn set_color(&mut self, layers: crate::color::ColorLayers) {
        self.state.color = layers;
    }

    /// Scales material `material`'s emission by `pixels` in the light the frame's pixels
    /// sample (the light pass, the composite) and by `probes` in the light the probe rays
    /// sample. An emitter that varies over time passes its current scale and its time
    /// average. The probe rows are kept for a per-source bounce channel; the lamp channel
    /// (ADR-0043) reads none of them, so `probes` changes nothing a frame shows.
    pub fn set_emission_scales(&mut self, material: u16, pixels: f32, probes: f32) {
        let i = usize::from(material);
        for (row, scale) in [(i, pixels), (EMISSION_ROWS + i, probes)] {
            if self.state.emission_cpu[row] != scale {
                self.state.emission_cpu[row] = scale;
                if row == i {
                    self.state.emission_changed_at = Some(self.state.frame);
                }
                self.queue.write_buffer(
                    &self.state.emission_scale,
                    row as u64 * 4,
                    bytemuck::bytes_of(&scale),
                );
            }
        }
    }

    /// Material `material`'s emission scale in the pixels' light.
    pub fn emission_scale(&self, material: u16) -> f32 {
        self.state.emission_cpu[usize::from(material)]
    }

    /// Sets how LOD-only chunks pick their mip level.
    pub(crate) fn set_lod(&mut self, lod: LodSettings) {
        self.state.lod = lod;
    }

    /// Sets the surface look: normal mode and view. A change of view drops the
    /// upscaler's history (not the lighting's).
    pub(crate) fn set_look(&mut self, look: LookSettings) {
        if look.view != self.state.look.view {
            self.reset_upscaler_history();
        }
        self.state.look = look;
    }

    /// Draws the far field the mirror holds ([`GpuWorld::set_far`]) when `on`, rasterised,
    /// its levels starting at `switch_t`'s first five distances along a ray (voxels) and ending
    /// at its sixth (ADR-0028, ADR-0095, ADR-0142). The raster keeps its targets at the internal
    /// size.
    pub fn set_far_field(&mut self, on: bool, switch_t: [f32; 6]) {
        self.far.on = on;
        self.far.switch_t = switch_t;
        let size = [self.targets.width, self.targets.height];
        self.far.fit(&self.device, size);
        self.binds.clear();
    }

    /// What the last raster pass drew, with the fragments it shaded under the steps view (its
    /// counting pipeline) read back at once.
    pub fn far_raster_reading(&self) -> RasterDrawn {
        let b = crate::readback::read_buffer(&self.device, &self.queue, &self.far.counter, 0, 4);
        RasterDrawn {
            fragments: u64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            ..*self
                .far
                .drawn
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }
    }

    /// Sets the lighting knobs; a change of [`Lighting::bake_pool_bytes`] rebuilds an allocated
    /// store empty.
    pub(crate) fn set_lighting(&mut self, lighting: Lighting) {
        self.state.lighting = lighting;
        self.fit_store(false);
        self.rebuild_probes();
    }

    /// The frame's `rgba8unorm` image: the composite's output, or with the upscaler (see
    /// [`Frame::upscaling`]) FSR 2's image at the output size, which RCAS or FSR 2's tone pass
    /// writes whole; the composite then writes linear radiance to its own target, not this one.
    pub fn target(&self) -> &wgpu::Texture {
        &self.targets.output
    }

    /// The pixels of [`Frame::target`] as the last submitted frame left them: `rgba8unorm`,
    /// tightly packed, rows top to bottom. Waits for the device to finish the work queued so
    /// far. [`crate::debug::read_rgba8`] reads any such texture.
    pub fn read_rgba8(&self) -> Vec<u8> {
        crate::readback::read_rgba8(&self.device, &self.queue, &self.targets.output)
    }

    /// Turns the composite capture on or off: while on, every encode copies the composite's
    /// image (rgba8unorm, display-encoded, at the internal size) into
    /// `Frame::composite_capture` right after the composite pass, before the upscaler
    /// overwrites the target. For tests and tools that read the composite apart from the
    /// upscaled display; it costs one copy a frame and is not counted in
    /// [`Frame::frame_bytes`]. Under FSR 2 the composite writes FSR's linear input instead
    /// ([`Fsr2::color_in`]), and nothing is captured.
    pub fn set_composite_capture(&mut self, on: bool) {
        self.composite_capture =
            on.then(|| composite_capture_texture(&self.device, self.internal_size()));
    }

    /// The entity mirror the frame draws (ADR-0050): its pool takes models
    /// ([`crate::EntityMirror::upload_model`]).
    pub fn entity_mirror(&self) -> &crate::EntityMirror {
        &self.entities
    }

    /// The entity mirror the frame draws, to upload and free models.
    pub fn entity_mirror_mut(&mut self) -> &mut crate::EntityMirror {
        &mut self.entities
    }

    /// Builds every pipeline a frame that draws entities uses (the hit pass's and the light
    /// pass's entity variants, the no-entity light pass, and — when
    /// `WaterReflection::FullTrace` / `Profile::Rich` is set — `P_LIGHT_RICH` and
    /// `P_LIGHT_RICH_BARE`, ADR-0128), so the first frame builds none: a driver may take
    /// seconds over the entity or rich-reflection walk. Call it once, during start-up, after
    /// creating the frame and applying start settings; without it each is built on the first
    /// frame that uses it.
    pub fn prepare_entities(&self) {
        let rich = self.state.water_reflection == settings::WaterReflection::FullTrace;
        let froxels = self.media.quality != crate::media::VolumetricQuality::Off
            && ((self.sky.sky.is_some() && self.sky.aerial)
                || self.media.has_volumes()
                || self.weather.has_haze());
        self.pipes.prepare_entities(&self.device, rich, froxels);
    }

    /// The threads the frame's start-up pipelines are created on, its plan's clamped to 1 to 8
    /// ([`Frame::with_threads`]).
    pub fn build_threads(&self) -> usize {
        self.pipes.threads
    }

    /// The thread plan the frame was made on ([`Frame::with_threads`]).
    pub fn threads(&self) -> crate::ThreadPlan {
        self.threads
    }

    /// Builds the light pass's pipelines with the default-off arms compiled in (the ones
    /// `Frame::light_arms` picks), with entities and without (and their `Profile::Rich`
    /// counterparts when `WaterReflection::FullTrace` is active), unless they are built: a
    /// caller that knows an arm is picked at start builds them here, ahead of the first frame
    /// that draws with them, which otherwise builds them itself.
    pub fn prepare_light_arms(&self) {
        let rich = self.state.water_reflection == settings::WaterReflection::FullTrace;
        self.pipes.prepare_light_arms(&self.device, rich);
    }

    /// Replaces the entity mirror (a pool of another size); the next frames draw no entity
    /// until [`Frame::set_entities`].
    pub fn set_entity_mirror(&mut self, mirror: crate::EntityMirror) {
        self.entities = mirror;
    }

    /// The entities the next frames draw: one instance a part of each entity of `list` as
    /// `set` poses it, within the caps ([`crate::EntityMirror::set_entities`]). Call at most
    /// once a frame (the hit record holds one bit of a slot's generation, so two calls between
    /// frames can hide a slot's new occupant), and every frame while anything moves: the
    /// transforms of the call before are the frame before's. An entity left out of `list`
    /// stays in the tree as a ghost leaf until the next call, so make one more call after the
    /// list last changed ([`crate::EntityMirror::walks_entities`] is true until then).
    pub fn set_entities(
        &mut self,
        set: &svet_entity::EntitySet,
        list: &[(svet_entity::EntityId, crate::ModelHandle)],
    ) {
        self.entities.set_entities(set, list);
    }

    /// [`Frame::set_entities`] with each entity's parts placed by a [`crate::DisplayPose`]
    /// (between two ticks, say) in place of a pose in a set
    /// ([`crate::EntityMirror::set_entity_displays`]), under the same call rules.
    pub fn set_entity_displays<'a>(
        &mut self,
        list: impl IntoIterator<
            Item = (
                svet_entity::EntityId,
                crate::ModelHandle,
                &'a crate::DisplayPose,
            ),
        >,
    ) {
        self.entities.set_entity_displays(list);
    }

    /// Whether any part the last [`Frame::set_entities`] drew moved since the call before: its
    /// transform differs, so its pixels and the pixels whose shadow rays cross its entity's box
    /// are fresh ([`crate::debug::irradiance`]).
    pub fn entities_moved(&self) -> bool {
        self.entities.entities_moved()
    }

    /// Bytes the frame's targets, its probe volume (once built), FSR 2's resources, the bloom's
    /// chain (once made), the store's pool (once allocated) and the entity mirror ([`crate::EntityMirror::bytes`]) occupy.
    pub fn frame_bytes(&self) -> u64 {
        self.targets.bytes()
            + self.far.bytes()
            + self.far_skirt.bytes()
            + self.entities.bytes()
            + crate::entities::MARK_BUFFER_BYTES
            + self.probe.volume.get().map_or(0, ProbeVolume::bytes)
            + self.exposure.bytes()
            + self.sky.bytes()
            + self.night.bytes()
            + self.liquid.bytes()
            + self.media.bytes()
            + self.clouds.bytes()
            + self.weather.bytes()
            + self.rubble.bytes()
            + self.up.fsr.as_ref().map_or(0, Fsr2::bytes)
            + self.bloom().map_or(0, Bloom::bytes)
            + if self.baked.store.capacity() > crate::bake::MINIMAL_POOL_BYTES {
                self.baked.store.capacity()
            } else {
                0
            }
    }

    /// Replaces the targets with ones of `width` × `height`, presented at that size, and
    /// drops the history; the pipelines are kept.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.set_sizes([width, height], [width, height]);
    }

    /// Resizes the presentation target to `output` pixels while preserving the active
    /// [`crate::RenderSettings::scale`] under FSR 2 (`1` without FSR 2). Calling with the current
    /// output and active internal sizes is a no-op that preserves temporal history and
    /// [`crate::debug::history_restarts`].
    pub fn resize_output(&mut self, output: [u32; 2]) {
        let output = output.map(|n| n.max(1));
        let scale = self.settings().scale;
        let internal = scale.internal(output);
        let active_internal = if self.up.fsr.is_some() {
            internal
        } else {
            output
        };
        if self.output == output
            && self.internal_size() == active_internal
            && self.up.requested == internal
        {
            return;
        }
        self.scale = scale;
        self.set_sizes(internal, output);
    }

    /// Replaces the targets with ones for an image presented at `output` pixels and drops
    /// the history; the pipelines are kept. Under FSR 2 the frame renders at `internal`
    /// pixels; without it at `output`, and `internal` is kept for FSR 2.
    pub fn set_sizes(&mut self, internal: [u32; 2], output: [u32; 2]) {
        let internal = internal.map(|n| n.max(1));
        let output = output.map(|n| n.max(1));
        let device = &self.device.clone();
        self.output = output;
        self.up.requested = internal;
        let fsr = self.up.fsr.is_some();
        let [w, h] = if fsr { internal } else { output };
        self.targets = Targets::new(device, w, h, fsr.then_some(output));
        if let Some(f) = self.up.fsr.as_mut() {
            f.resize(device, internal, output);
        }
        self.sync_bloom();
        self.far.fit(device, [w, h]);
        self.far_skirt.clear_target();
        self.liquid.clear_targets();
        self.clouds.clear_targets();
        self.rubble.clear_depth();
        if self.composite_capture.is_some() {
            self.composite_capture = Some(composite_capture_texture(device, [w, h]));
        }
        self.binds.clear();
        self.reset_history();
    }
}
