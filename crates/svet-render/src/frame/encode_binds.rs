//! Bind group assembly and probe/exposure uniform preparation for [`Frame::encode`].

use super::encode::{Binds, Uniforms, frame_pass};
use super::*;

impl Frame {
    /// Builds the `"water wave"` pass dispatches for the active frame (empty on dry worlds).
    pub(super) fn water_wave_dispatches<'a>(&'a self, binds: &'a Binds<'a>) -> Dispatches<'a> {
        let mut out = Dispatches::default();
        if let Some(plan) = &binds.water_wave {
            let device = &self.device;
            let world = &binds.world_bind;
            let wave_wgs = [
                WATER_WAVE_RES.div_ceil(WORKGROUP),
                WATER_WAVE_RES.div_ceil(WORKGROUP),
            ];
            if let Some(b) = &plan.bathy_bind {
                out.push(frame_pass(
                    world,
                    self.pipes.pipeline(device, P_WATER_BATHY),
                    b,
                    2,
                    wave_wgs,
                ));
            }
            let step_pipe = self.pipes.pipeline(device, P_WATER_WAVE);
            for b in &plan.step_binds {
                out.push(frame_pass(world, step_pipe, b, 2, wave_wgs));
            }
        }
        out
    }

    /// Builds the `"rubble step"` compute dispatch for the active frame (empty while idle).
    pub(super) fn rubble_step_dispatches<'a>(&'a self, binds: &'a Binds<'_>) -> Dispatches<'a> {
        let Some(plan) = &binds.rubble_step else {
            return Dispatches::default();
        };
        Dispatches::one(frame_pass(
            &binds.world_bind,
            self.pipes.pipeline(&self.device, P_RUBBLE_STEP),
            &plan.bind,
            2,
            [plan.workgroups, 1],
        ))
    }
    /// The encode's bind groups of the hit, light and temporal passes, of the filter and of
    /// the output passes. Clears the store's counters.
    pub(super) fn bind_groups(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        views: &[View],
        uni: &Uniforms<'_>,
        fall_map: Option<crate::fall_map::FallMapPlan>,
        keep: Keep,
    ) -> Binds<'_> {
        let device = &self.device;
        let t = &self.targets;
        let (world_bind, world_bind_no_fall) = self.world_binds_for_fall(world, fall_map.as_ref());
        let (c, q) = (self.cur, self.cur ^ 1);
        let rec = &t.hit_info[c];
        let liquid_active = world.liquid_visible_in(views);
        let liquid_targets = liquid_active.then(|| self.liquid.ensure(device, [t.width, t.height]));
        let water_wave = self.liquid.waves.prepare(
            device,
            &self.queue,
            &self.binds,
            self.pipes.layout(P_WATER_BATHY),
            self.pipes.layout(P_WATER_WAVE),
            world,
            views[0].origin,
            &uni.boxes,
            self.dt,
            self.liquid.params(),
        );
        self.liquid
            .sync_wave_uniform(&self.queue, water_wave.as_ref());
        let subvoxel = self.prepare_subvoxel(
            encoder,
            world,
            views[0].origin,
            &uni.boxes,
            uni.edit_overflow,
        );
        let hit_waves = self.liquid.hit_wave_inputs(water_wave.as_ref());
        let hit_bind = self.binds.io_at(
            device,
            &self.pipes.hit.out_layout,
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
            &[
                Res::Tex(&t.hit_pos[c]),
                Res::Tex(rec),
                Res::Tex(&t.layer),
                Res::Buf(self.liquid.rec_buffer(liquid_active)),
                Res::Buf(self.liquid.uniform()),
                Res::Tex(&t.transmit),
                Res::Buf(&self.baked.pool),
                Res::Tex(self.far.hit_inputs()[0]),
                Res::Tex(self.far.hit_inputs()[1]),
                Res::Buf(&self.sky.irradiance),
                Res::Tex(hit_waves[0]),
                Res::Tex(hit_waves[1]),
                Res::Buf(&self.subvoxel.hit_uniform),
                Res::Buf(self.subvoxel.hit_data_buffer()),
                Res::Tex(self.subvoxel.hit_push_texture()),
            ],
        );
        // Clear the store's counters only while `COUNT_STORE` is enabled, or once when turned off.
        if self.baked.count_store {
            encoder.clear_buffer(&self.baked.counters, 0, None);
            self.baked
                .counters_dirty
                .store(true, std::sync::atomic::Ordering::Relaxed);
        } else if self
            .baked
            .counters_dirty
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            encoder.clear_buffer(&self.baked.counters, 0, None);
        }
        let light_bind = self.binds.io(
            device,
            self.pipes.layout(P_LIGHT),
            &[
                Res::Tex(&t.hit_pos[c]),
                Res::Tex(&t.hit_info[c]),
                Res::Tex(&t.irradiance),
                Res::Tex(&t.direct),
                Res::Buf(&self.baked.pool),
                Res::Tex(&t.vis),
                Res::Tex(&t.spec),
                Res::Buf(&self.sky.irradiance),
                Res::Buf(&self.subvoxel.hit_uniform),
                Res::Buf(self.subvoxel.hit_data_buffer()),
            ],
        );
        let temporal_bind = self.binds.io(
            device,
            self.pipes.layout(P_TEMPORAL),
            &[
                Res::Tex(&t.hit_pos[c]),
                Res::Tex(&t.hit_info[c]),
                Res::Tex(&t.hit_pos[q]),
                Res::Tex(&t.hit_info[q]),
                Res::Tex(&t.irradiance),
                Res::Tex(&t.accum[q]),
                Res::Tex(&t.moments[q]),
                Res::Tex(&t.accum[c]),
                Res::Tex(&t.moments[c]),
                Res::Buf(&self.state.edits),
                Res::Buf(&self.baked.pool),
                Res::Buf(&self.baked.counters),
                Res::Tex(&t.direct),
                Res::Tex(&t.direct_accum[q]),
                Res::Tex(&t.direct_accum[c]),
                Res::Buf(&self.sky.irradiance),
                Res::Tex(&t.vis),
                Res::Tex(&t.pair[q]),
                Res::Tex(&t.pair[c]),
            ],
        );
        // The filter runs in the shaded view unless switched off; the variance pass
        // writes `filter[0]` and the iterations ping-pong, ending in `filter[n % 2]`.
        let (filtering, variance_bind, atrous_binds) = self.filter_binds();
        let lit = if filtering {
            &t.filter[self.state.lighting.atrous_count() % 2]
        } else {
            &t.accum[c]
        };
        let (far_skirt_bind, skirt_tex) = self.prepare_far_skirt(world);
        let (clouds_bind, clouds_bsm_bind, cloud_passes) =
            self.prepare_clouds(encoder, &uni.p, skirt_tex, keep);
        let liquid_bind =
            liquid_targets.map(|lt| self.build_liquid_bind(world, lt, lit, hit_waves));
        let (rubble_step, rubble_draw) = self.prepare_rubble(world, uni);
        let thermal_draw = self.prepare_thermal_draw(world, &uni.p, keep);
        let lightning = self.prepare_lightning(world, &uni.p, liquid_active);
        let precip = self.prepare_precip(world, &uni.p, fall_map.as_ref(), liquid_active);
        let out = self.output_binds(filtering, liquid_active, skirt_tex);
        Binds {
            world_bind,
            world_bind_no_fall,
            fall_map,
            lightning,
            precip,
            voxel_size: world.voxel_size(),
            hit_bind,
            far_skirt_bind,
            light_bind,
            temporal_bind,
            filtering,
            variance_bind,
            atrous_binds,
            liquid_active,
            liquid_bind,
            rubble_step,
            rubble_draw,
            thermal_draw,
            water_wave,
            subvoxel,
            clouds_bind,
            clouds_bsm_bind,
            cloud_passes,
            out,
        }
    }

    fn prepare_rubble(
        &self,
        world: &GpuWorld,
        uni: &Uniforms<'_>,
    ) -> (
        Option<crate::rubble::RubbleStepPlan>,
        Option<crate::rubble::RubbleDrawPlan>,
    ) {
        let t = &self.targets;
        let step = self.rubble.prepare_step(crate::rubble::RubbleStepArgs {
            device: &self.device,
            queue: &self.queue,
            binds: &self.binds,
            step_layout: self.pipes.layout(P_RUBBLE_STEP),
            world,
            dt: self.dt,
            frame: uni.p.frame,
            wake_boxes: &uni.boxes,
            wake_overflow: uni.edit_overflow,
        });
        let draw = self.rubble.prepare_draw(crate::rubble::RubbleDrawArgs {
            device: &self.device,
            queue: &self.queue,
            binds: &self.binds,
            world,
            params: &uni.p,
            sky: self.sky.sky.as_ref(),
            exposure_state: self.exposure.state_uniform(),
            emission_scale: &self.state.emission_scale,
            store_pool: &self.baked.pool,
            hit_pos: &t.hit_pos[self.cur],
            sky_e: &self.sky.irradiance,
            output_size: [t.output.width(), t.output.height()],
            internal_size: [t.width, t.height],
            active: self.state.look.view.shades() && !self.state.look.cutaway,
        });
        (step, draw)
    }

    pub(super) fn world_binds_for_fall(
        &self,
        world: &GpuWorld,
        fall_map: Option<&crate::fall_map::FallMapPlan>,
    ) -> (wgpu::BindGroup, Option<wgpu::BindGroup>) {
        let sentinel = self.weather.fall_map.sentinel();
        let active_fall_tex = fall_map.map_or(sentinel, |f| &f.gpu.maps[f.active_idx]);
        let world_bind = self.world_bind_with(world, active_fall_tex);
        let world_bind_no_fall = fall_map
            .filter(|f| f.tile_count > 0)
            .map(|_| self.world_bind_with(world, sentinel));
        (world_bind, world_bind_no_fall)
    }

    fn build_liquid_bind(
        &self,
        world: &GpuWorld,
        lt: &super::liquid::LiquidTargets,
        lit: &wgpu::Texture,
        hit_waves: [&wgpu::Texture; 2],
    ) -> wgpu::BindGroup {
        let t = &self.targets;
        let c = self.cur;
        let tints = world
            .water_tints()
            .unwrap_or_else(|| self.liquid.placeholder_tints());
        let level_mats = world
            .level_materials()
            .unwrap_or_else(|| self.liquid.placeholder_level_mats());
        self.binds.io_at(
            &self.device,
            self.pipes.layout(P_LIQUID),
            &[
                0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18,
            ],
            &[
                Res::Tex(&t.hit_pos[c]),
                Res::Tex(&t.hit_info[c]),
                Res::Buf(&lt.rec),
                Res::Tex(lit),
                Res::Tex(&t.direct_accum[c]),
                Res::Tex(&t.vis),
                Res::Tex(&t.pair[c]),
                Res::Tex(&t.indirect),
                Res::Buf(&self.sky.irradiance),
                Res::Tex(&lt.add),
                Res::Tex(&lt.mul),
                Res::Tex(tints),
                Res::Buf(&self.baked.pool),
                Res::Tex(level_mats),
                Res::Tex(self.clouds.bsm_tex_or_placeholder(c)),
                Res::Tex(hit_waves[0]),
                Res::Tex(hit_waves[1]),
                Res::Buf(self.night.data_buffer()),
                Res::Buf(self.liquid.uniform()),
            ],
        )
    }

    /// The probe passes' bind groups (the volume's, and the gather's) when the channel runs,
    /// with the update list and the probe uniform written, and the update list's length.
    pub(super) fn probe_binds(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        uni: &Uniforms<'_>,
        p: &mut Params,
    ) -> (Option<wgpu::BindGroup>, Option<wgpu::BindGroup>, u32) {
        let device = &self.device;
        let queue = &self.queue;
        let t = &self.targets;
        let c = self.cur;
        let Uniforms {
            volume,
            probe_update,
            probe_restart,
            light_window,
            ref moves,
            ref bouncing,
            ref boxes,
            ..
        } = *uni;
        let mut updates = 0;
        self.probe
            .traced_rays
            .store(0, std::sync::atomic::Ordering::Relaxed);
        self.probe
            .light_window
            .store(light_window, std::sync::atomic::Ordering::Relaxed);
        let probe_bind = volume.map(|volume| {
            p.lighting |= LIGHTING_INDIRECT;
            if probe_update {
                let slices = if light_window {
                    crate::probes::WINDOW_SLICES
                } else {
                    crate::probes::SLICES
                };
                let origin = volume.origin_for(p.views[0].origin);
                let touched: Vec<[i32; 3]> = boxes
                    .iter()
                    .flat_map(|&[min, max]| volume.touched(origin, min, max))
                    .collect();
                if probe_restart {
                    let base = u64::from(volume.state_base()) * 4;
                    encoder.clear_buffer(volume.data(), base, Some(volume.state_bytes()));
                    volume.forget_reach();
                }
                let reach = self.state.lighting.lamp_reach;
                let near = |w: [i32; 3], at: [f32; 3]| {
                    let q = volume.probe_position(w);
                    let d2: f32 = (0..3).map(|k| (q[k] - at[k]).powi(2)).sum();
                    reach <= 0.0 || d2 <= reach * reach
                };
                // A probe is marked moved when a bouncing light that moved lies within the
                // bounce reach of it, before or after the move; it is listed while a bouncing
                // light lies within the reach.
                let moved = |w: [i32; 3]| {
                    moves
                        .iter()
                        .any(|&(was, at)| near(w, at) || was.is_some_and(|b| near(w, b)))
                };
                let list = volume.update_list(origin, p.frame, slices, &touched, moved, |w| {
                    bouncing.iter().any(|&at| near(w, at))
                });
                queue.write_buffer(volume.scratch(), 0, bytemuck::cast_slice(&list));
                updates = list.len() as u32;
            }
            self.probe.traced_rays.store(
                u64::from(updates) * u64::from(crate::probes::RAYS_PER_PROBE),
                std::sync::atomic::Ordering::Relaxed,
            );
            self.write_probe_uniform(volume, p, updates);
            self.binds.io(
                device,
                &self.pipes.probe_layout,
                &[
                    Res::Buf(volume.data()),
                    Res::Buf(volume.scratch()),
                    Res::Buf(volume.uniform()),
                ],
            )
        });
        let gather_bind = probe_bind.is_some().then(|| {
            self.binds.io(
                device,
                self.pipes.layout(P_GATHER),
                &[
                    Res::Tex(&t.hit_pos[c]),
                    Res::Tex(&t.hit_info[c]),
                    Res::Tex(&t.indirect),
                ],
            )
        });
        (probe_bind, gather_bind, updates)
    }

    /// The exposure pass's parameters for the frame `p`.
    pub(super) fn exposure_uniform(&self, p: &Params) -> ExposureUniform {
        let metering = match self.state.lighting.exposure {
            Exposure::Auto(a) => a.metering,
            Exposure::Manual(_) => self.metering,
        };
        let (strength, sigma) = metering.params();
        let meter = self.state.look.view.shades();
        let mut mode = if meter { EX_METER } else { 0 };
        if let Exposure::Auto(_) = self.state.lighting.exposure {
            mode |= EX_AUTO;
            if meter
                && self
                    .reset_exposure
                    .swap(false, std::sync::atomic::Ordering::Relaxed)
            {
                mode |= EX_RESET;
            }
        }
        let mut rects = [[0.0; 4]; 2];
        for (r, v) in rects.iter_mut().zip(&p.views) {
            *r = v.rect.map(|x| x as f32);
        }
        let mut u = ExposureUniform {
            tiles: self.targets.tile_counts(),
            view_count: p.view_count,
            mode,
            rects,
            manual: self.state.lighting.manual_exposure(),
            strength,
            sigma,
            dt: self.dt,
            ..ExposureUniform::default()
        };
        if let Exposure::Auto(a) = &self.state.lighting.exposure {
            u.set_auto(a, self.sky.sky.is_some());
        }
        u
    }
}
