//! [`Frame`] integration for the near-camera toroidal sub-voxel vegetation ring (`ADR-0129`).

use super::encode::{Binds, frame_pass, frame_pass_3d};
use super::*;

impl Frame {
    /// Sets the active cosmetic near-camera sub-voxel meadow grass mode (`ADR-0129`, `Plan 0127`).
    pub(crate) fn set_grass(&mut self, grass: crate::settings::Grass) {
        self.subvoxel.set_grass(grass);
    }

    /// Sets the active cosmetic near-camera sub-voxel canopy foliage fringes, hanging vines and
    /// `Rich` shadow dapple mode (`ADR-0129`, `Plan 0174`).
    pub(crate) fn set_foliage_detail(&mut self, foliage: crate::settings::FoliageDetail) {
        self.subvoxel.set_foliage_detail(foliage);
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

    /// Registers host `MaterialId`s that sprout cosmetic near-camera sub-voxel canopy leaf fringes
    /// (6-face `broad` clusters, `needle` conifer sprays, `willow` droops) and downward hanging
    /// vine/moss strands beneath `vine_hosts` overhangs (`ADR-0129`, `Plan 0174`).
    pub fn set_foliage_materials(
        &mut self,
        broad: &[svet_world::MaterialId],
        needle: &[svet_world::MaterialId],
        willow: &[svet_world::MaterialId],
        vine_hosts: &[svet_world::MaterialId],
    ) {
        self.subvoxel
            .set_foliage_materials(broad, needle, willow, vine_hosts);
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
            },
            self.entities.drawn_entity_boxes(),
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
        if let Some((near_bind, [nx, ny, nz])) = &plan.near_fill
            && *nx > 0
            && *ny > 0
            && *nz > 0
        {
            out.push(frame_pass_3d(
                world,
                self.pipes.pipeline(device, P_SUBVOXEL_FILL),
                near_bind,
                2,
                [*nx, *ny, *nz],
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

    /// Reads back the sub-voxel allocator header, free-stack and directory words for pool audits.
    pub(crate) fn subvoxel_pool_audit(
        &self,
    ) -> (crate::subvoxel::SubvoxelStats, Vec<u32>, Vec<u32>) {
        self.subvoxel.read_pool_audit(&self.device, &self.queue)
    }

    /// Seeds `sv_buf.free_top`, runs `subvoxel_clamp` on the pool buffer, and returns the clamped
    /// `free_top` (`Plan 0218 Phase 1`).
    pub(crate) fn subvoxel_run_clamp(&self, world: &GpuWorld, seed_free_top: i32) -> i32 {
        let (world_bind, _) = self.world_binds_for_fall(world, None);
        let clear_bind = self.subvoxel.seed_free_top_for_clamp(
            &self.device,
            &self.queue,
            &self.binds,
            self.pipes.layout(P_SUBVOXEL_CLAMP),
            seed_free_top,
        );
        let pipe = self.pipes.pipeline(&self.device, P_SUBVOXEL_CLAMP);
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("subvoxel clamp test"),
            });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("subvoxel clamp test"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &world_bind, &[]);
            pass.set_bind_group(2, &clear_bind, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        self.queue.submit([enc.finish()]);
        self.subvoxel.read_stats(&self.device, &self.queue).free_top
    }
}
