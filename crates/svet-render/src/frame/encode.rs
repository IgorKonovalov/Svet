//! The frame's encode: its uniforms, its bind groups and the passes it records.

use super::output_binds::OutputBinds;
use super::*;

/// The frames a held dig box stays after the live queue's last dig landed: the no-ray fade's
/// FADE_F (temporal.wgsl) plus the landing's own frame.
const DIG_HOLD_FADE: u32 = 17;

/// Passes of a frame in encode order, as [`Frame::encode`] times them: pass `i` writes
/// timestamps `2 i` and `2 i + 1` of the timer it is given.
/// The eleven before the last are FSR 2's ([`crate::fsr2::FSR2_PASSES`]) with the bloom's
/// (`BLOOM_PASSES`) between its accumulate pass and RCAS, empty without FSR 2.
/// `exposure` runs last.
pub const FRAME_PASSES: [&str; 42] = [
    "sky transmittance",
    "sky multiscatter",
    "sky view",
    "cloud sky",
    "sky irradiance",
    "cloud bsm",
    "far raster",
    "fall map",
    "subvoxel fill",
    "water wave",
    "hit",
    "sky aerial",
    "far skirt",
    "froxel depth",
    "froxel scatter",
    "froxel integrate",
    "cloud march",
    "cloud reconstruct",
    "light",
    "temporal",
    "atrous",
    "probes",
    "gather",
    "liquid",
    "rubble step",
    "composite",
    "fsr2 input",
    "fsr2 spd",
    "fsr2 reconstruct",
    "fsr2 depth clip",
    "fsr2 lock",
    "fsr2 accumulate",
    "bloom threshold",
    "bloom down",
    "bloom up",
    "fsr2 rcas",
    "fsr2 tone",
    "rubble draw",
    "thermal draw",
    "lightning",
    "precip",
    "exposure",
];

/// What one frame draws: its views, lit by the headlamp of a [`LightSettings`] and read under
/// the frame's settings, at the frame's index. Built by [`Frame::params`] or
/// [`Frame::params_for`] and handed to [`Frame::encode`]; what it holds is the shaders'
/// contract and not API.
///
/// ```compile_fail
/// # fn read(frame: &svet_render::Frame, world: &svet_render::GpuWorld) {
/// let camera = svet_render::Camera {
///     position: svet_render::glam::Vec3::ZERO,
///     yaw: 0.0,
///     pitch: 0.0,
///     vfov: 1.0,
/// };
/// let light = svet_render::LightSettings::at_eye();
/// let views = frame.params(world, &camera, &light).view_count;
/// # }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct FrameInput {
    /// The uniform block, as [`Frame::encode`] writes it before the history's fields.
    pub(crate) uniform: Params,
}

/// The views `input` draws, each with the jitter the frame gives it (FSR 2's, or none): a
/// reading for the tests that reproject a pixel.
pub fn input_views(input: &FrameInput) -> &[View] {
    &input.uniform.views[..input.uniform.view_count as usize]
}

/// Whether an encode reads and advances the frame's history ([`Frame::encode`]) or draws one
/// frame alone (`FrameOnce::submit`, behind the `test-support` feature).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Keep {
    History,
    #[cfg(feature = "test-support")]
    Alone,
}

/// What an encode's uniform stage hands on: the frame's parameters as the passes read them,
/// the edit boxes it took, and the probe channel's state this frame.
pub(super) struct Uniforms<'a> {
    pub(super) p: Params,
    pub(super) boxes: Vec<[[i32; 3]; 2]>,
    pub(super) edit_overflow: bool,
    pub(super) volume: Option<&'a ProbeVolume>,
    pub(super) probe_update: bool,
    pub(super) probe_restart: bool,
    pub(super) light_window: bool,
    /// The bouncing lights that moved since the last encode: their position before (`None`
    /// for one new to its slot) and now.
    pub(super) moves: Vec<(Option<[f32; 3]>, [f32; 3])>,
    /// The bouncing lights' positions.
    pub(super) bouncing: Vec<[f32; 3]>,
}

/// The encode's bind groups.
pub(super) struct Binds<'a> {
    pub(super) world_bind: wgpu::BindGroup,
    pub(super) world_bind_no_fall: Option<wgpu::BindGroup>,
    pub(super) fall_map: Option<crate::fall_map::FallMapPlan>,
    pub(super) lightning: Option<crate::lightning::LightningPlan>,
    pub(super) precip: Option<crate::precip::PrecipPlan>,
    /// The mirror's voxel edge in metres ([`GpuWorld::voxel_size`]).
    pub(super) voxel_size: f32,
    pub(super) hit_bind: wgpu::BindGroup,
    pub(super) far_skirt_bind: Option<wgpu::BindGroup>,
    pub(super) light_bind: wgpu::BindGroup,
    pub(super) temporal_bind: wgpu::BindGroup,
    pub(super) filtering: bool,
    pub(super) variance_bind: wgpu::BindGroup,
    pub(super) atrous_binds: Vec<wgpu::BindGroup>,
    pub(super) liquid_active: bool,
    pub(super) liquid_bind: Option<wgpu::BindGroup>,
    pub(super) rubble_step: Option<crate::rubble::RubbleStepPlan>,
    pub(super) rubble_draw: Option<crate::rubble::RubbleDrawPlan>,
    pub(super) thermal_draw: Option<super::thermal::ThermalDrawPlan>,
    pub(super) water_wave: Option<super::water_wave::WaterWavePlan>,
    pub(super) subvoxel: Option<crate::subvoxel::SubvoxelDispatchPlan>,
    pub(super) clouds_bind: wgpu::BindGroup,
    pub(super) clouds_bsm_bind: wgpu::BindGroup,
    pub(super) cloud_passes: Option<CloudPassBinds>,
    pub(super) out: OutputBinds<'a>,
}

/// The chunk (64 voxels to an edge) holding `view`'s origin, the LOD walk's reference for
/// its levels (`Params::cam_chunk`).
fn cam_chunk(view: &View) -> [i32; 3] {
    view.origin.map(|c| (c.floor() as i32).div_euclid(64))
}

/// A frame pass's dispatch with the world's group 0 and its own group `group`.
pub(super) fn frame_pass<'a>(
    world: &'a wgpu::BindGroup,
    pipeline: &'a wgpu::ComputePipeline,
    bind: &'a wgpu::BindGroup,
    group: usize,
    workgroups: [u32; 2],
) -> Dispatch<'a> {
    frame_pass_3d(
        world,
        pipeline,
        bind,
        group,
        [workgroups[0], workgroups[1], 1],
    )
}

pub(super) fn frame_pass_3d<'a>(
    world: &'a wgpu::BindGroup,
    pipeline: &'a wgpu::ComputePipeline,
    bind: &'a wgpu::BindGroup,
    group: usize,
    workgroups: [u32; 3],
) -> Dispatch<'a> {
    let mut groups = [Some(world), None, None, None];
    groups[group] = Some(bind);
    Dispatch {
        pipeline,
        groups,
        workgroups,
        indirect: None,
    }
}

impl Frame {
    /// The temporal pass's pipeline: with [`LightStoreMut::set_count_store`] on, the counting
    /// variant (`COUNT_STORE = true`, `STORE_FADING = true`); otherwise `P_TEMPORAL_FADING` while
    /// any chunk in `baked.pool` carries `TABLE_FADING` (ADR-0108) and `P_TEMPORAL`
    /// (`STORE_FADING = false`, Plan 0110 Phase 1) in steady state.
    pub(super) fn temporal_pipeline(&self) -> &wgpu::ComputePipeline {
        let device = &self.device;
        let pass = if self.baked.count_store {
            P_TEMPORAL_COUNTING
        } else if self.baked.pool_head.has_fading() {
            P_TEMPORAL_FADING
        } else {
            P_TEMPORAL
        };
        self.pipes.pipeline(device, pass)
    }

    /// The light pass's pipeline (`shade`), built on its first use unless
    /// [`Frame::prepare_entities`] built it: in the steps view the one whose `COUNT_STEPS` is
    /// true, otherwise while the entity tree holds no leaf (no part drawn and no ghost of one
    /// that left) the one whose `ENTITIES` is false, which walks no entity; each of those two
    /// in its variant with the default-off arms compiled in while [`Frame::light_arms`] holds.
    pub(super) fn light_pipeline(&self) -> &wgpu::ComputePipeline {
        let device = &self.device;
        let arms = self.light_arms();
        let rich = self.state.water_reflection == WaterReflection::FullTrace;
        let pass = if self.state.look.view == ViewMode::Steps {
            P_LIGHT_STEPS
        } else if self.entities.walks_entities() {
            match (rich, arms) {
                (false, false) => P_LIGHT,
                (false, true) => P_LIGHT_ARMS,
                (true, false) => P_LIGHT_RICH,
                (true, true) => P_LIGHT_RICH_ARMS,
            }
        } else {
            match (rich, arms) {
                (false, false) => P_LIGHT_BARE,
                (false, true) => P_LIGHT_BARE_ARMS,
                (true, false) => P_LIGHT_RICH_BARE,
                (true, true) => P_LIGHT_RICH_BARE_ARMS,
            }
        };
        self.pipes.pipeline(device, pass)
    }

    /// Whether any material carries a shadow-ray style bit ([`SHADOW_AS_BRICK`] or
    /// [`SHADOW_ABSORB`]). Materials carrying only [`SMOOTH_NORMAL`] leave shadow walks unstyled.
    pub(super) fn has_shadow_styles(&self) -> bool {
        self.state
            .styles
            .iter()
            .any(|&w| w & (SHADOW_AS_BRICK | SHADOW_ABSORB) != 0)
    }

    /// Whether the light pass needs its default-off arm: some material's style word absorbs
    /// ([`SHADOW_ABSORB`]). The approach penumbra's probes are in every light pipeline.
    pub(crate) fn light_arms(&self) -> bool {
        self.state.styles.iter().any(|&w| w & SHADOW_ABSORB != 0)
    }

    /// The hit pass's pipeline, in the steps view (`count`) its counting variant, and while no
    /// entity part is drawn the one whose `ENTITIES` is false.
    pub(super) fn hit_pipeline(&self, count: bool) -> &wgpu::ComputePipeline {
        let device = &self.device;
        self.pipes.hit.get(
            device,
            &self.pipes.world_layout,
            count,
            self.entities.parts_drawn() > 0,
        )
    }

    /// The frame input for `camera` over `world`, lit by `light`: one view filling the
    /// target.
    pub fn params(&self, world: &GpuWorld, camera: &Camera, light: &LightSettings) -> FrameInput {
        let rect = [0, 0, self.targets.width, self.targets.height];
        self.params_for(world, &[View::of_camera(camera, rect)], camera, light)
    }

    /// The frame input for `views` (at most two; a pixel outside every rectangle takes the
    /// first) over `world`, lit by `light` placed relative to `camera`. Each view's jitter is
    /// FSR 2's, and none without it. [`Frame::encode`] fills in the history.
    pub fn params_for(
        &self,
        world: &GpuWorld,
        views: &[View],
        camera: &Camera,
        light: &LightSettings,
    ) -> FrameInput {
        FrameInput {
            uniform: self.uniform_for(world, views, camera, light),
        }
    }

    /// The uniform block [`Frame::params_for`] wraps.
    pub(crate) fn uniform_for(
        &self,
        world: &GpuWorld,
        views: &[View],
        camera: &Camera,
        light: &LightSettings,
    ) -> Params {
        assert!(
            (1..=MAX_VIEWS).contains(&views.len()),
            "{} views",
            views.len()
        );
        let mut vs = [View::default(); MAX_VIEWS];
        vs[..views.len()].copy_from_slice(views);
        let fsr = self
            .up
            .fsr
            .as_ref()
            .filter(|f| !f.bypassed())
            .map(Fsr2::settings);
        let jitter = if let Some(f) = self.up.fsr.as_ref().filter(|f| !f.bypassed()) {
            // FSR's sample of pixel p lies at p + 0.5 - offset (`fsr2::jitter_offset`).
            let [x, y] = jitter_at(self.state.frame, f.settings().phases());
            [-x, -y]
        } else {
            [0.0; 2]
        };
        for v in &mut vs[..views.len()] {
            v.jitter = jitter;
        }
        let e = world.window();
        Params {
            views: vs,
            view_count: views.len() as u32,
            translucent_layers: self.state.look.translucent_layers,
            window_min: e.min.0,
            voxel_size: world.voxel_size(),
            far_normal: self.state.look.far_normal,
            open_cam_1: 0.0,
            open_cam_0: 0.0,
            lighting2: self.state.lighting.flags2()
                | self.state.hooks.bits2()
                | ((self.state.water_reflection as u32) << LIGHTING2_WATER_REFL_SHIFT),
            window_size: e.size(),
            window_min_mod: {
                let sz = e.size();
                let m0 = e.min.0[0].rem_euclid(sz[0].max(1)) as u32;
                let m1 = e.min.0[1].rem_euclid(sz[1].max(1)) as u32;
                let m2 = e.min.0[2].rem_euclid(sz[2].max(1)) as u32;
                m0 | (m1 << 10) | (m2 << 20)
            },
            lamp: Light::headlamp(camera, light),
            lamp_pose: [light.offset_right, light.offset_down, light.turn],
            size: [self.targets.width, self.targets.height],
            light_floor: self.state.lighting.light_floor,
            flags: if light.shadows { FLAG_SHADOWS } else { 0 }
                | if light.masks { FLAG_MASKS } else { 0 }
                | if light.skips { FLAG_SKIPS } else { 0 }
                | self.state.look.flags()
                | self.state.color.flags(),
            units_per_shard: world.shard_layout().units_per_shard,
            store_size: [0, 0, 0, world.shard_layout().shard_magic() as i32],
            forced_level: self.state.forced_level.unwrap_or(0),
            lod1_r2: (2 * self.state.lod.r_full).pow(2),
            lod2_r2: (4 * self.state.lod.r_full).pow(2),
            exposure: self.state.lighting.manual_exposure(),
            color_cell: self.state.color.drift_cell_voxels(world.voxel_size()),
            grain: {
                let [lo, hi] = self.state.color.grain_band();
                let octave = self
                    .state
                    .color
                    .drift_octave_cell_voxels(world.voxel_size());
                [lo, hi, self.state.color.grain_cells() as f32, octave]
            },
            dither: u32::from(fsr.is_some_and(|f| f.dither)),
            output_size: if self.upscaling() {
                self.output
            } else {
                [self.targets.width, self.targets.height]
            },
            lighting: self.state.lighting.flags()
                | self.state.hooks.bits()
                | if self.has_shadow_styles() {
                    LIGHTING_SHADOW_STYLES
                } else {
                    0
                }
                | if self
                    .state
                    .emission_changed_at
                    .is_some_and(|f| self.state.frame.wrapping_sub(f) <= EMISSION_CHANGE_FRAMES)
                {
                    LIGHTING_EMISSION_CHANGED
                } else {
                    0
                },
            light_table_base: world.light_table_base(),
            candidates: DEFAULT_CANDIDATES,
            frame: self.state.frame,
            ..Params::default()
        }
    }

    /// Records the frame `input` describes over `world` into `encoder`, with history: the
    /// temporal pass reads the previous frame's hit buffer and history unless they are
    /// invalid, and takes the edit boxes collected since the last encode. With `timer` (of at
    /// least `FRAME_PASSES.len()` passes) pass `i` writes its start and end into timestamps
    /// `2 i` and `2 i + 1`; the caller resolves them.
    ///
    /// The explicit frame loop: build the input ([`Frame::params`]), `encode` it into the
    /// caller's encoder, submit, then [`Frame::advance`] once the frame is done.
    /// [`Frame::render_once`] is the same loop in one call.
    pub fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        input: &FrameInput,
        timer: Option<&PassTimer>,
    ) {
        profiling::scope!("frame encode");
        let params = &input.uniform;
        self.encode_with(encoder, world, params, timer, Keep::History);
    }

    pub(super) fn encode_with(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        params: &Params,
        timer: Option<&PassTimer>,
        keep: Keep,
    ) {
        self.binds.tick();
        let uni = self.write_uniforms(world, params, keep);
        let fall_map = self.prepare_fall_map(world, uni.p.views[0].origin, &uni.boxes);
        self.write_weather_uniform(fall_map.as_ref(), keep);
        for (slot, v) in self
            .state
            .last_flags
            .iter()
            .zip([uni.p.history, uni.p.lighting])
        {
            slot.store(v, std::sync::atomic::Ordering::Relaxed);
        }
        self.encode_far_sun(encoder, world, uni.p.views[0].origin);
        let views = &uni.p.views[..(uni.p.view_count as usize).min(MAX_VIEWS)];
        let binds = self.bind_groups(encoder, world, views, &uni, fall_map, keep);
        let size = [self.targets.width, self.targets.height];
        self.far.write(&self.queue, world, &uni.p.views[0], size);
        let raster = FRAME_PASSES.iter().position(|&n| n == "far raster");
        self.far.encode(
            &self.device,
            &self.binds,
            encoder,
            world,
            &uni.p.views[0],
            self.state.look.view == ViewMode::Steps,
            timer.zip(raster).map(|(t, i)| (t, i as u32)),
        );
        self.record(encoder, &uni, &binds, timer, keep);
    }

    fn fill_open_cam(&self, world: &GpuWorld, p: &mut Params) {
        if !((self.sky.sky.is_some() && self.sky.aerial) || self.weather.has_haze()) {
            return;
        }
        let far_levels = if self.far.on {
            world.far().map_or(0, |f| u32::from(f.levels))
        } else {
            0
        };
        p.open_cam_0 = world.open_cam_for(p.views[0].origin, far_levels);
        if p.view_count > 1 {
            p.open_cam_1 = world.open_cam_for(p.views[1].origin, far_levels);
        }
    }

    /// The encode's uniform stage: the frame's parameters with the history's fields (with
    /// [`Keep::History`]), the probe channel's state, and the edit boxes, the upscaler's
    /// tuning, the light table and the blue noise written.
    fn write_uniforms(&self, world: &GpuWorld, params: &Params, keep: Keep) -> Uniforms<'_> {
        let queue = &self.queue;
        let mut p = *params;
        p.far_seam = self.far.seam_words(world);
        self.fill_open_cam(world, &mut p);
        (p.store_origin, p.store_size) = self.baked.pool_head.params_words();
        p.store_size[3] = world.shard_layout().shard_magic() as i32;
        p.far_key = match self.sky.sky.as_ref().and_then(crate::sky::Sky::key_light) {
            Some((_, b)) => [b.direction[0], b.direction[1], b.direction[2], 1.0],
            None => [0.0; 4],
        };
        let now = self
            .state
            .lights
            .slots(params, self.state.lighting.lamp_bounce);
        if self.media.has_volumes()
            || now.count > 0
            || (self.sky.sky.is_some() && self.sky.aerial && p.open_cam_0 < 0.95)
        {
            p.lighting2 |= LIGHTING2_FROXEL_SKY_MISS;
        } else {
            p.lighting2 &= !LIGHTING2_FROXEL_SKY_MISS;
        }
        // The probe passes run in the shaded view outside the cutaway, with the
        // lamp's bounce on and a light flagged to bounce within the bounce reach of the volume
        // (or a preset volume, whose updates are off).
        let presets = self.probe.volume.get().is_some_and(|v| !v.updates());
        let indirect = self.state.lighting.lamp_bounce
            && self.state.look.view.shades()
            && !self.state.look.cutaway
            && (presets || self.bounce_reaches_the_volume(&now, params.views[0].origin));
        // The volume exists from the first encode with the channel running.
        let volume = indirect.then(|| self.probes());
        let probe_update = volume.is_some_and(ProbeVolume::updates);
        // The channel starts from zero when it was not running at the last encode or the
        // lamp's light changed: every probe's state is cleared and a window opens.
        let channel_was = self
            .probe
            .ran
            .swap(probe_update, std::sync::atomic::Ordering::Relaxed);
        let mut probe_restart = probe_update && !channel_was;
        let mut light_window = false;
        let (mut moves, mut boxes, mut edit_overflow) = (Vec::new(), Vec::new(), false);
        let mut edits: EditsUniform = bytemuck::Zeroable::zeroed();
        if keep == Keep::History {
            let mut h = self
                .state
                .history
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if h.note_world(world.id()) {
                self.restarts
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            p.prev_views = h.prev_views;
            let valid = h.valid && !h.overflow;
            // Bit 0: light history valid (far light history is always on); bit 2: frame encoded
            // with history (`mirror.wgsl::sky_ray_drawn`).
            p.history = u32::from(valid) | (1 << 2);
            // Bit 1: the upscaler's history holds this view's image.
            p.history |= u32::from(valid && !h.view_changed) << 1;
            let views = &params.views[..(params.view_count as usize).min(MAX_VIEWS)];
            p.history |= h.step_still(valid, views) << HISTORY_STILL_SHIFT;
            h.view_changed = false;
            for (i, [min, max]) in h.edits.iter().enumerate() {
                edits.boxes[2 * i] = [min[0], min[1], min[2], 0];
                edits.boxes[2 * i + 1] = [max[0], max[1], max[2], 0];
            }
            edits.count = h.edits.len() as u32;
            // The held dig boxes after the kill boxes, and `Params::history` bit 5.
            self.hold_digs(&mut h, &mut edits);
            p.history |= 1 << 5;
            boxes = std::mem::take(&mut h.edits);
            edit_overflow = h.overflow;
            h.overflow = false;
            h.last_views = params.views;
            h.encoded = true;
            let key = LightKey {
                lamp: self.state.lighting.lamp,
                params: LampKey::of(params),
            };
            let lamp_changed = h.light_key.is_some_and(|k| k.lamp_differs(&key));
            let listed = now.listed(params.lighting & LIGHTING_LAMP != 0);
            let lights_changed = lamp_changed || h.listed.as_deref().is_some_and(|l| l != listed);
            h.listed = Some(listed.to_vec());
            if lights_changed {
                p.lighting |= LIGHTING_LIGHTS_CHANGED;
            }
            if self.sky.step() {
                p.lighting |= LIGHTING_SKY_CHANGED;
            }
            self.state
                .lamp_changed
                .store(lamp_changed, std::sync::atomic::Ordering::Relaxed);
            self.state
                .lights
                .changed
                .store(lights_changed, std::sync::atomic::Ordering::Relaxed);
            // The probes see the bouncing lights alone: the lamp's switch, parameters or shadow
            // walk restart them, as does a list light's flag, presence or parameters.
            let lamp_on = params.lighting & LIGHTING_LAMP != 0;
            let bounce = super::lights::bounce_key(&now, lamp_on);
            let bounce_changed = h.bounce_key.as_ref().is_some_and(|k| *k != bounce);
            h.bounce_key = Some(bounce);
            probe_restart |= probe_update && (lamp_changed || bounce_changed);
            if probe_restart {
                h.light_window = crate::probes::WINDOW_FRAMES;
            }
            h.light_key = Some(key);
            if probe_update && h.light_window > 0 {
                light_window = true;
                h.light_window -= 1;
            }
            // The bouncing lights that moved: their position or axis changed in their slot.
            if h.last.is_some() {
                moves = super::lights::bounce_moves(&now, h.last.as_ref());
            }
            h.last = Some(now);
        } else {
            p.history = 0;
        }
        if now.count > 0 || self.sky.lights_direct(!self.state.hooks.sky_rays_off) {
            p.lighting |= LIGHTING_DIRECT;
        }
        self.state.lights.write(
            queue,
            LightsUniform::of(&now, params.lighting & LIGHTING_LAMP != 0),
        );
        queue.write_buffer(&self.state.edits, 0, bytemuck::bytes_of(&edits));
        let table = light_table(world, p.views[0].origin, &self.state.light_near);
        let used = (1 + table.count as usize) * 16;
        queue.write_buffer(
            world.light_buffer(),
            u64::from(world.light_table_base()) * crate::gpu_world::LIGHT_SAMPLE_BYTES,
            &bytemuck::bytes_of(&table)[..used],
        );
        if !self
            .state
            .blue_noise_written
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            queue.write_texture(
                self.state.blue_noise.as_image_copy(),
                BLUE_NOISE,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(128),
                    rows_per_image: Some(128),
                },
                self.state.blue_noise.size(),
            );
        }
        Uniforms {
            p,
            boxes,
            edit_overflow,
            volume,
            probe_update,
            probe_restart,
            light_window,
            moves,
            bouncing: now.bouncing().map(|(_, l)| l.pos).collect(),
        }
    }

    /// The held dig boxes: every edit box from its frame until the live queue holds no dig
    /// (with none, its frame) and DIG_HOLD_FADE frames more, written into `edits` after its
    /// kill boxes in the room left. The store holds each box's value as a record
    /// (`bake::held`); the boxes tell the shaders which faces are a dig's (`in_held_box`).
    fn hold_digs(&self, h: &mut History, edits: &mut EditsUniform) {
        let digs = self
            .baked
            .queue
            .as_ref()
            // A dig's block fading in the light pass counts until its list is applied: its
            // fade starts at the apply (ADR-0108).
            .is_some_and(|q| q.stats().digs > 0 || q.stats().digs_unapplied > 0);
        h.dig_left = if digs || !h.edits.is_empty() {
            DIG_HOLD_FADE
        } else {
            h.dig_left.saturating_sub(1)
        };
        h.dig_held.extend(h.edits.iter().copied());
        if h.dig_left == 0 {
            h.dig_held.clear();
        }
        let at = h.edits.len();
        for (i, [min, max]) in h.dig_held.iter().take(MAX_EDITS - at).enumerate() {
            edits.boxes[2 * (at + i)] = [min[0], min[1], min[2], 0];
            edits.boxes[2 * (at + i) + 1] = [max[0], max[1], max[2], 0];
        }
        edits.held = h.dig_held.len().min(MAX_EDITS - at) as u32;
    }

    /// Builds the `"light"` compute dispatch for the active frame.
    fn light_dispatch<'a>(&'a self, binds: &'a Binds<'_>, full: [u32; 2]) -> Dispatches<'a> {
        Dispatches::one(Dispatch {
            pipeline: self.light_pipeline(),
            groups: [
                Some(&binds.world_bind),
                Some(&binds.clouds_bsm_bind),
                Some(&binds.light_bind),
                None,
            ],
            workgroups: [full[0], full[1], 1],
            indirect: None,
        })
    }

    /// Builds the `liquid` and `composite` dispatches that read `@group(1)` `Group::Clouds`.
    fn liquid_and_composite<'a>(
        &'a self,
        binds: &'a Binds<'_>,
        full: [u32; 2],
    ) -> [Dispatches<'a>; 2] {
        let world = &binds.world_bind;
        let clouds = &binds.clouds_bind;
        let liquid = if let Some(b) = &binds.liquid_bind
            && self.state.look.view.shades()
        {
            Dispatches::one(Dispatch {
                pipeline: self.pipes.pipeline(&self.device, P_LIQUID),
                groups: [Some(world), Some(clouds), Some(b), None],
                workgroups: [full[0], full[1], 1],
                indirect: None,
            })
        } else {
            Dispatches::default()
        };
        let out = &binds.out;
        let composite = Dispatches::one(Dispatch {
            pipeline: out.composite,
            groups: [Some(world), Some(clouds), Some(&out.composite_bind), None],
            workgroups: [full[0], full[1], 1],
            indirect: None,
        });
        [liquid, composite]
    }

    /// Probe trace, blend and gather dispatches plus counter update for `record`.
    fn probe_dispatches<'a>(
        &'a self,
        world: &'a wgpu::BindGroup,
        probe_bind: Option<&'a wgpu::BindGroup>,
        gather_bind: Option<&'a wgpu::BindGroup>,
        updates: u32,
        full: [u32; 2],
    ) -> [Dispatches<'a>; 2] {
        let mut gather = Dispatches::default();
        let mut probes = Dispatches::default();
        if let (Some(b), Some(g)) = (probe_bind, gather_bind) {
            gather.push(Dispatch {
                pipeline: self.pipes.pipeline(&self.device, P_GATHER),
                groups: [Some(world), None, Some(g), Some(b)],
                workgroups: [full[0], full[1], 1],
                indirect: None,
            });
            if updates > 0 {
                probes.push(frame_pass(
                    world,
                    self.pipes.pipeline(&self.device, P_PROBE_TRACE),
                    b,
                    3,
                    [updates, 1],
                ));
                probes.push(frame_pass(
                    world,
                    self.pipes.pipeline(&self.device, P_PROBE_BLEND),
                    b,
                    3,
                    [updates, 1],
                ));
            }
        }
        self.probe.dispatches.store(
            (gather.len() + probes.len()) as u32,
            std::sync::atomic::Ordering::Relaxed,
        );
        [probes, gather]
    }

    /// The encode's record stage: FSR 2's inputs, the dispatches of every pass, the frame's
    /// parameters written, each pass recorded in [`FRAME_PASSES`] order, and the exposure.
    fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        uni: &Uniforms<'_>,
        binds: &Binds<'_>,
        timer: Option<&PassTimer>,
        keep: Keep,
    ) {
        let queue = &self.queue;
        let t = &self.targets;
        let c = self.cur;
        let mut p = uni.p;
        let world = &binds.world_bind;
        let full = [t.width.div_ceil(WORKGROUP), t.height.div_ceil(WORKGROUP)];
        let bloom_binds = self.bloom_frame();
        let fsr_binds = self.fsr_frame(
            encoder,
            &p,
            bloom_binds.is_some(),
            binds.voxel_size,
            binds.liquid_active,
        );
        let counting = self.state.look.view == ViewMode::Steps;
        if self.far.on && self.far.levels_view {
            p.flags |= FLAG_FAR_LEVELS;
        }
        if self.entities.any_marks() {
            p.flags |= FLAG_ANY_MARKS;
        }
        let hit_pipeline = self.hit_pipeline(counting);
        let hit = Dispatches::one(frame_pass(world, hit_pipeline, &binds.hit_bind, 1, full));
        let fall_map = self.fall_map_dispatches(binds);
        let water_wave = self.water_wave_dispatches(binds);
        let subvoxel = self.subvoxel_dispatches(binds);
        let atrous = self.filter_dispatches(binds);
        p.lighting &= !LIGHTING_INDIRECT;
        let (probe_bind, gather_bind, updates) = self.probe_binds(encoder, uni, &mut p);
        let [probes, gather] = self.probe_dispatches(
            world,
            probe_bind.as_ref(),
            gather_bind.as_ref(),
            updates,
            full,
        );
        let froxel_binds = self.froxel_binds();
        p.cam_chunk = cam_chunk(&p.views[0]);
        p.voxel_size = binds.voxel_size;
        p.lighting2 = (p.lighting2 & !(LIGHTING2_LIQUID | LIGHTING2_FROXEL))
            | if binds.liquid_active {
                LIGHTING2_LIQUID
            } else {
                0
            }
            | if froxel_binds.is_some() {
                LIGHTING2_FROXEL
            } else {
                0
            };
        let [froxel_depth, froxel_scatter, froxel_integrate] = self.froxel_dispatches(
            world,
            &binds.clouds_bsm_bind,
            froxel_binds.as_ref(),
            &p,
            !uni.boxes.is_empty(),
            keep,
        );
        queue.write_buffer(&self.state.params, 0, bytemuck::bytes_of(&p));
        let [fsr_head @ .., rcas, tone] = fsr_binds
            .as_ref()
            .map(|(f, b)| b.passes(f, world, &binds.clouds_bsm_bind))
            .unwrap_or_default();
        let bloom = match (&bloom_binds, self.bloom()) {
            (Some(b), Some(chain)) => b.passes(chain),
            _ => Default::default(),
        };
        let sky_binds = self.sky_binds([p.views[0].origin[2], binds.voxel_size], &t.hit_pos[c]);
        let ([sky_t, sky_ms, sky_v, sky_irr], aerial) = self.sky_dispatches(
            world,
            sky_binds.as_ref(),
            &binds.clouds_bind,
            &binds.clouds_bsm_bind,
        );
        let far_skirt = self.far_skirt_dispatches(
            world,
            &binds.clouds_bsm_bind,
            binds.far_skirt_bind.as_ref(),
            full,
        );
        let [cloud_sky, cloud_bsm, cloud_march, cloud_reconstruct] =
            self.cloud_dispatches(world, binds.cloud_passes.as_ref());
        let light = self.light_dispatch(binds, full);
        let [liquid, composite] = self.liquid_and_composite(binds, full);
        let rubble_step = self.rubble_step_dispatches(binds);
        let passes = [
            sky_t,
            sky_ms,
            sky_v,
            cloud_sky,
            sky_irr,
            cloud_bsm,
            Dispatches::default(),
            fall_map,
            subvoxel,
            water_wave,
            hit,
            aerial,
            far_skirt,
            froxel_depth,
            froxel_scatter,
            froxel_integrate,
            cloud_march,
            cloud_reconstruct,
            light,
            Dispatches::one(frame_pass(
                world,
                self.temporal_pipeline(),
                &binds.temporal_bind,
                2,
                full,
            )),
            atrous,
            probes,
            gather,
            liquid,
            rubble_step,
            composite,
        ]
        .into_iter()
        .chain(fsr_head)
        .chain(bloom)
        .chain([rcas, tone]);
        self.record_passes(encoder, passes, &p, binds, timer);
    }

    /// FSR 2's bind groups for the frame `p` over voxels `voxel_size` metres on an edge, its
    /// inputs prepared and its exposure copied in; `None` outside FSR mode.
    fn fsr_frame(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        p: &Params,
        bloom: bool,
        voxel_size: f32,
        liquid_active: bool,
    ) -> Option<(&Fsr2, crate::fsr2::Fsr2Binds)> {
        let device = &self.device;
        let queue = &self.queue;
        let t = &self.targets;
        let c = self.cur;
        let fsr_binds = self.up.fsr.as_ref().map(|f| {
            (
                f,
                f.prepare(
                    device,
                    queue,
                    p,
                    &crate::fsr2::FrameInputs {
                        hit_pos: &t.hit_pos[c],
                        hit_info: &t.hit_info[c],
                        layer: &t.layer,
                        edits: &self.state.edits,
                        liquid_rec: self.liquid.rec_buffer(liquid_active),
                        subvoxel_uniform: &self.subvoxel.hit_uniform,
                        output: &t.output,
                        blue_noise: &self.state.blue_noise,
                        cur: c,
                        dt: self.dt,
                        binds: &self.binds,
                        bloomed: self.bloom().filter(|_| bloom).and_then(Bloom::output),
                        voxel_size,
                    },
                ),
            )
        });
        if let Some(f) = &self.up.fsr {
            f.copy_exposure(
                encoder,
                self.exposure.state(),
                matches!(self.state.lighting.exposure, Exposure::Auto(_)),
                p.history & 2 == 0,
            );
        }
        fsr_binds
    }

    /// The filter's dispatches (the variance pass and the a-trous iterations), empty when it
    /// does not run.
    fn filter_dispatches<'a>(&'a self, binds: &'a Binds<'_>) -> Dispatches<'a> {
        let device = &self.device;
        let t = &self.targets;
        let world = &binds.world_bind;
        let full = [t.width, t.height].map(|n| n.div_ceil(WORKGROUP));
        let mut atrous = Dispatches::default();
        if binds.filtering {
            atrous.push(frame_pass(
                world,
                self.pipes.pipeline(device, P_VARIANCE),
                &binds.variance_bind,
                2,
                full,
            ));
            for b in &binds.atrous_binds {
                atrous.push(frame_pass(
                    world,
                    self.pipes.pipeline(device, P_ATROUS),
                    b,
                    2,
                    full,
                ));
            }
        }
        let iterations = if binds.filtering {
            binds.atrous_binds.len() as u32
        } else {
            0
        };
        self.state
            .atrous_dispatches
            .store(iterations, std::sync::atomic::Ordering::Relaxed);
        atrous
    }

    /// Records each pass of `passes` in [`FRAME_PASSES`] order, the composite's capture after
    /// the composite, post-FSR 2 render passes (`"rubble draw"`, `"lightning"`, `"precip"`), and
    /// the exposure pass last. Untimed encodes coalesce consecutive compute dispatches (including
    /// exposure when `"rubble draw"` and `"lightning"` are absent) into one `ComputePass`,
    /// splitting around encoder-level texture copies and before `"rubble draw"`/`"lightning"` so
    /// both read this frame's exposure state before `"exposure"` updates it; timed encodes skip
    /// 0-dispatch passes so `PassTimer::resolve` resolves only written timestamp pairs (Plan 0151
    /// Phase 5).
    fn record_passes<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        passes: impl Iterator<Item = Dispatches<'a>>,
        p: &Params,
        binds: &Binds<'_>,
        timer: Option<&PassTimer>,
    ) {
        let pass_count = if let Some(timer) = timer {
            self.record_passes_timed(encoder, passes, p, binds, timer)
        } else {
            self.record_passes_untimed(encoder, passes, p, binds)
        };
        self.state
            .compute_passes
            .store(pass_count, std::sync::atomic::Ordering::Relaxed);
    }

    fn record_passes_timed<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        passes: impl Iterator<Item = Dispatches<'a>>,
        p: &Params,
        binds: &Binds<'_>,
        timer: &PassTimer,
    ) -> u32 {
        let device = &self.device;
        let queue = &self.queue;
        let t = &self.targets;
        let rubble_draw_pass = FRAME_PASSES.len() as u32 - 5;
        let thermal_draw_pass = FRAME_PASSES.len() as u32 - 4;
        let lightning_pass = FRAME_PASSES.len() as u32 - 3;
        let precip_pass = FRAME_PASSES.len() as u32 - 2;
        let exposure_pass = FRAME_PASSES.len() as u32 - 1;
        let mut pass_count = 0u32;
        for (i, dispatches) in passes.enumerate() {
            if FRAME_PASSES[i] == BLOOM_PASSES[0] {
                self.copy_tone_input(encoder);
            }
            if dispatches.is_empty() {
                continue;
            }
            // The far raster pass wrote its own timestamps when it drew.
            if FRAME_PASSES[i] == "far raster" && self.far.recorded() {
                continue;
            }
            pass_count += 1;
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(FRAME_PASSES[i]),
                timestamp_writes: Some(timer.writes_at(i as u32)),
            });
            for d in dispatches.iter() {
                d.record(&mut pass);
            }
            drop(pass);
            if FRAME_PASSES[i] == "composite"
                && self.up.fsr.is_none()
                && let Some(capture) = &self.composite_capture
            {
                encoder.copy_texture_to_texture(
                    t.output.as_image_copy(),
                    capture.as_image_copy(),
                    capture.size(),
                );
            }
        }
        if let Some(plan) = binds.rubble_draw.as_ref() {
            self.rubble.encode_draw(
                device,
                encoder,
                &t.output_view,
                plan,
                (timer.passes() > rubble_draw_pass)
                    .then(|| timer.render_writes_at(rubble_draw_pass)),
            );
        }
        if let Some(plan) = binds.thermal_draw.as_ref() {
            self.encode_thermal_draw(
                encoder,
                plan,
                (timer.passes() > thermal_draw_pass)
                    .then(|| timer.render_writes_at(thermal_draw_pass)),
            );
        }
        if let Some(plan) = binds.lightning.as_ref() {
            self.encode_lightning(
                encoder,
                plan,
                (timer.passes() > lightning_pass).then(|| timer.render_writes_at(lightning_pass)),
            );
        }
        if let Some(plan) = binds.precip.as_ref() {
            self.encode_precip(
                encoder,
                plan,
                (timer.passes() > precip_pass).then(|| timer.render_writes_at(precip_pass)),
            );
        }
        pass_count += 1;
        self.exposure.encode(
            device,
            queue,
            encoder,
            [&t.tiles, &self.sky.irradiance],
            &self.exposure_uniform(p),
            (timer.passes() > exposure_pass).then(|| timer.writes_at(exposure_pass)),
        );
        pass_count
    }

    fn record_passes_untimed<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        passes: impl Iterator<Item = Dispatches<'a>>,
        p: &Params,
        binds: &Binds<'_>,
    ) -> u32 {
        let device = &self.device;
        let queue = &self.queue;
        let t = &self.targets;
        let mut pass_count = 0u32;
        let exp_bind = self.exposure.prepare(
            device,
            queue,
            [&t.tiles, &self.sky.irradiance],
            &self.exposure_uniform(p),
        );
        let want_tone_copy = self.up.tone_input.is_some() && self.up.fsr.is_some();
        let want_capture = self.up.fsr.is_none() && self.composite_capture.is_some();
        let mut tone_copied = false;
        let defer_exposure = binds.rubble_draw.is_some()
            || binds.thermal_draw.is_some()
            || binds.lightning.is_some();
        let mut iter = passes.enumerate().peekable();
        loop {
            let mut do_tone_copy = false;
            let mut do_capture = false;
            let mut done = false;
            {
                pass_count += 1;
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("frame compute"),
                    timestamp_writes: None,
                });
                loop {
                    let Some(&(i, _)) = iter.peek() else {
                        if !defer_exposure {
                            self.exposure.dispatch(&mut pass, &exp_bind);
                        }
                        done = true;
                        break;
                    };
                    if want_tone_copy && !tone_copied && FRAME_PASSES[i] == BLOOM_PASSES[0] {
                        do_tone_copy = true;
                        tone_copied = true;
                        break;
                    }
                    let (i, dispatches) = iter.next().expect("peeked above");
                    if dispatches.is_empty()
                        || (FRAME_PASSES[i] == "far raster" && self.far.recorded())
                    {
                        continue;
                    }
                    for d in dispatches.iter() {
                        d.record(&mut pass);
                    }
                    if want_capture && FRAME_PASSES[i] == "composite" {
                        do_capture = true;
                        break;
                    }
                }
            }
            if do_tone_copy {
                self.copy_tone_input(encoder);
            }
            if do_capture && let Some(capture) = &self.composite_capture {
                encoder.copy_texture_to_texture(
                    t.output.as_image_copy(),
                    capture.as_image_copy(),
                    capture.size(),
                );
            }
            if done {
                break;
            }
        }
        if defer_exposure {
            if let Some(plan) = binds.rubble_draw.as_ref() {
                self.rubble
                    .encode_draw(device, encoder, &t.output_view, plan, None);
            }
            if let Some(plan) = binds.thermal_draw.as_ref() {
                self.encode_thermal_draw(encoder, plan, None);
            }
            if let Some(plan) = binds.lightning.as_ref() {
                self.encode_lightning(encoder, plan, None);
            }
            if let Some(plan) = binds.precip.as_ref() {
                self.encode_precip(encoder, plan, None);
            }
            pass_count += 1;
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("exposure"),
                    timestamp_writes: None,
                });
                self.exposure.dispatch(&mut pass, &exp_bind);
            }
            self.exposure.finish(encoder);
        } else {
            self.exposure.finish(encoder);
            if let Some(plan) = binds.precip.as_ref() {
                self.encode_precip(encoder, plan, None);
            }
        }
        pass_count
    }

    /// Encodes the frame `input` describes over `world` alone, with no history, and submits
    /// the work; the frame loop's history is left as it was.
    #[cfg(feature = "test-support")]
    pub(crate) fn submit_alone(&self, world: &GpuWorld, input: &FrameInput) {
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let params = &input.uniform;
        self.encode_with(&mut enc, world, params, None, Keep::Alone);
        self.queue.submit([enc.finish()]);
    }
}
