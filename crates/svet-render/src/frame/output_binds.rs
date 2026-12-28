//! The encode's filter and output bind groups: the a-trous passes' and the composite's.

use super::*;

/// The composite's pipeline and bind group.
pub(super) struct OutputBinds<'a> {
    pub(super) composite: &'a wgpu::ComputePipeline,
    pub(super) composite_bind: wgpu::BindGroup,
}

impl Frame {
    /// The filter's bind groups: whether it runs, the variance pass's and each a-trous
    /// iteration's.
    pub(super) fn filter_binds(&self) -> (bool, wgpu::BindGroup, Vec<wgpu::BindGroup>) {
        let device = &self.device;
        let t = &self.targets;
        let c = self.cur;
        let filtering = self.state.lighting.filter && self.state.look.view.shades();
        let variance_bind = self.binds.io_at(
            device,
            self.pipes.layout(P_VARIANCE),
            &[0, 1, 2, 3, 4, 9, 10, 11, 12],
            &[
                Res::Tex(&t.hit_pos[c]),
                Res::Tex(&t.hit_info[c]),
                Res::Tex(&t.accum[c]),
                Res::Tex(&t.moments[c]),
                Res::Tex(&t.filter[0]),
                Res::Tex(&t.direct_accum[c]),
                Res::Tex(&t.vis),
                Res::Tex(&t.pair[c]),
                Res::Buf(&self.sky.irradiance),
            ],
        );
        let n = self.state.lighting.atrous_count();
        let atrous_binds: Vec<wgpu::BindGroup> = (0..n)
            .map(|i| {
                self.binds.io_at(
                    device,
                    self.pipes.layout(P_ATROUS),
                    &[0, 1, 2, 5, 6, 7, 8, 10],
                    &[
                        Res::Tex(&t.hit_pos[c]),
                        Res::Tex(&t.hit_info[c]),
                        Res::Tex(&t.filter[i % 2]),
                        Res::Tex(&t.filter[(i + 1) % 2]),
                        Res::Buf(&self.state.atrous_steps[i][usize::from(i + 1 == n)]),
                        Res::Tex(&t.accum[c]),
                        Res::Tex(&t.moments[c]),
                        Res::Tex(&t.vis),
                    ],
                )
            })
            .collect();
        (filtering, variance_bind, atrous_binds)
    }

    /// The bind group of the composite (and its pipeline, FSR 2's variant in FSR mode).
    pub(super) fn output_binds(
        &self,
        filtering: bool,
        liquid_active: bool,
        skirt_tex: &wgpu::Texture,
    ) -> OutputBinds<'_> {
        let device = &self.device;
        let t = &self.targets;
        let c = self.cur;
        let lit = if filtering {
            &t.filter[self.state.lighting.atrous_count() % 2]
        } else {
            &t.accum[c]
        };
        // In FSR mode the composite writes FSR's colour input at the internal size.
        let composite_out = self.up.fsr.as_ref().map_or(&t.output, Fsr2::color);
        // FSR 2's composite stores linear radiance (`composite_hdr`).
        let (composite_layout, composite) = self
            .up
            .composite_hdr
            .as_ref()
            .filter(|_| self.up.fsr.is_some())
            .map_or(
                (
                    self.pipes.layout(P_COMPOSITE),
                    self.pipes.pipeline(device, P_COMPOSITE),
                ),
                |(l, p)| (l, p),
            );
        if self.froxel_active() {
            let _ = self.media.ensure(device);
        }
        let [liquid_add, liquid_mul] = self.liquid.composite_inputs(liquid_active);
        let composite_bind = self.binds.io(
            device,
            composite_layout,
            &[
                Res::Tex(&t.hit_pos[c]),
                Res::Tex(&t.hit_info[c]),
                Res::Tex(&t.layer),
                Res::Tex(lit),
                Res::Tex(composite_out),
                Res::Tex(liquid_add),
                Res::Tex(liquid_mul),
                Res::Tex(&t.indirect),
                Res::Buf(&t.tiles),
                Res::Tex(&t.transmit),
                Res::Tex(&t.direct_accum[c]),
                Res::Tex(&t.vis),
                Res::Tex(&t.pair[c]),
                Res::Buf(&self.sky.irradiance),
                Res::Buf(self.entities.marks_buffer()),
                Res::Tex(self.sky.bound_aerial()),
                Res::Tex(self.media.bound_acc()),
                Res::Buf(self.night.data_buffer()),
                Res::Tex(&t.spec),
                Res::Tex(skirt_tex),
            ],
        );
        OutputBinds {
            composite,
            composite_bind,
        }
    }
}
