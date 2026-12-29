//! [`Frame`] integration for the near-camera toroidal sub-voxel vegetation ring (`ADR-0129`).

use super::encode::{Binds, frame_pass, frame_pass_3d};
use super::*;

impl Frame {
    /// Sets the active cosmetic near-camera sub-voxel meadow grass grain (`ADR-0129`,
    /// `Plan 0127`).
    pub(crate) fn set_grass(&mut self, grass: crate::settings::Grass) {
        self.subvoxel.set_grass(grass);
    }

    /// Registers which `MaterialId`s sprout cosmetic sub-voxel grass on exposed top faces
    /// (`ADR-0129`; empty slice disables sprouting on scenes without grass surfaces).
    pub fn set_grass_materials(&mut self, materials: &[svet_world::MaterialId]) {
        self.subvoxel.set_grass_materials(materials);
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
