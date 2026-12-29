//! [`Frame`] integration for the near-camera toroidal sub-voxel vegetation ring (`ADR-0129`).

use super::encode::{Binds, frame_pass, frame_pass_3d};
use super::*;

impl Frame {
    /// Sets the active cosmetic near-camera sub-voxel meadow grass mode (`ADR-0129`, `Plan 0127`).
    pub(crate) fn set_grass(&mut self, grass: crate::settings::Grass) {
        self.subvoxel.set_grass(grass);
    }

    /// Sets the stateless directional gust wind for cosmetic near-camera vegetation (`ADR-0129`).
    pub(crate) fn set_wind(&mut self, wind: crate::settings::Wind) {
        self.subvoxel.set_wind(wind);
    }

    /// Registers which `MaterialId`s sprout cosmetic sub-voxel grass on exposed top faces
    /// (`ADR-0129`; empty slice disables sprouting on scenes without grass surfaces).
    pub fn set_grass_materials(&mut self, materials: &[svet_world::MaterialId]) {
        self.subvoxel.set_grass_materials(materials);
    }

    /// Prepares the per-frame sub-voxel ring dispatch plan and entity push texture upload.
    pub(super) fn prepare_subvoxel(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        eye_vox: [f32; 3],
        boxes: &[[[i32; 3]; 2]],
        edit_overflow: bool,
    ) -> Option<crate::subvoxel::SubvoxelDispatchPlan> {
        let entity_boxes: Vec<[[f32; 3]; 2]> = self.entities.drawn_entity_boxes().collect();
        self.subvoxel.prepare(
            crate::subvoxel::SubvoxelPrepareArgs {
                device: &self.device,
                queue: &self.queue,
                binds: &self.binds,
                fill_layout: self.pipes.layout(P_SUBVOXEL_CLAMP),
                world,
                eye_vox,
                dt_s: self.dt,
                boxes,
                edit_overflow,
                entity_boxes: &entity_boxes,
            },
            encoder,
        )
    }

    /// Builds the `"subvoxel fill"` compute dispatches (clamp/clear/fill) for the active frame
    /// (`0` dispatches when disabled or idle).
    pub(super) fn subvoxel_dispatches<'a>(&'a self, binds: &'a Binds<'a>) -> Dispatches<'a> {
        let Some(plan) = &binds.subvoxel else {
            return Dispatches::default();
        };
        let device = &self.device;
        let world = &binds.world_bind;
        let mut out = Dispatches::default();
        if let Some((clear_bind, wgs)) = &plan.clear_bind {
            if plan.need_clamp {
                out.push(frame_pass(
                    world,
                    self.pipes.pipeline(device, P_SUBVOXEL_CLAMP),
                    clear_bind,
                    2,
                    [1, 1],
                ));
            }
            out.push(frame_pass(
                world,
                self.pipes.pipeline(device, P_SUBVOXEL_CLEAR),
                clear_bind,
                2,
                [*wgs, 1],
            ));
        }
        let [fx, fy, fz] = plan.fill_workgroups;
        if fx > 0 && fy > 0 && fz > 0 {
            out.push(frame_pass_3d(
                world,
                self.pipes.pipeline(device, P_SUBVOXEL_FILL),
                &plan.fill_bind,
                2,
                [fx, fy, fz],
            ));
        }
        out
    }
}
