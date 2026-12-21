//! Metric scaling constructors for [`ControllerSettings`] and [`SurfaceSettings`].
//!
//! Lives in its own module so the integer simulation paths in `controller.rs`, `surface.rs`,
//! `sweep.rs`, `arc.rs` and `body.rs` stay completely float-free (`check-determinism.mjs`).

use svet_world::World;

use crate::controller::ControllerSettings;
use crate::surface::SurfaceSettings;

fn scale_factor(voxel_size: f32) -> f64 {
    assert!(
        voxel_size.is_finite() && voxel_size > 0.0,
        "a voxel size of {voxel_size} m"
    );
    f64::from(World::DEFAULT_VOXEL_SIZE) / f64::from(voxel_size)
}

fn scale_pos(v: i64, scale: f64) -> i64 {
    let rounded = ((v as f64) * scale).round();
    if rounded < 1.0 {
        1
    } else if rounded >= i64::MAX as f64 {
        i64::MAX
    } else {
        rounded as i64
    }
}

impl ControllerSettings {
    /// Body size and motion limits for a world whose voxels are `voxel_size` metres on an edge
    /// (same physical body, step, climb, jump and fall as [`ControllerSettings::default`] at
    /// `0.10 m`). Equals [`ControllerSettings::default`] bit-for-bit at
    /// [`World::DEFAULT_VOXEL_SIZE`].
    ///
    /// # Panics
    ///
    /// If `voxel_size` is not finite and positive.
    pub fn for_voxel_size(voxel_size: f32) -> Self {
        let scale = scale_factor(voxel_size);
        let d = Self::default();
        if voxel_size == World::DEFAULT_VOXEL_SIZE {
            return d;
        }
        Self {
            radius: scale_pos(d.radius, scale),
            height: scale_pos(d.height, scale),
            step_height: scale_pos(d.step_height, scale),
            climb_height: scale_pos(d.climb_height, scale),
            climb_speed: scale_pos(d.climb_speed, scale),
            gravity: -scale_pos(-d.gravity, scale),
            max_fall: scale_pos(d.max_fall, scale),
            jump_speed: scale_pos(d.jump_speed, scale),
            ground_probe: scale_pos(d.ground_probe, scale),
        }
    }
}

impl SurfaceSettings {
    /// Sphere size and motion limits for a world whose voxels are `voxel_size` metres on an edge
    /// (same physical radius, attach reach, speed and fall as [`SurfaceSettings::default`] at
    /// `0.10 m`). Equals [`SurfaceSettings::default`] bit-for-bit at
    /// [`World::DEFAULT_VOXEL_SIZE`].
    ///
    /// # Panics
    ///
    /// If `voxel_size` is not finite and positive.
    pub fn for_voxel_size(voxel_size: f32) -> Self {
        let scale = scale_factor(voxel_size);
        let d = Self::default();
        if voxel_size == World::DEFAULT_VOXEL_SIZE {
            return d;
        }
        Self {
            radius: scale_pos(d.radius, scale),
            attach_reach: scale_pos(d.attach_reach, scale),
            speed_max: scale_pos(d.speed_max, scale),
            gravity: -scale_pos(-d.gravity, scale),
            max_fall: scale_pos(d.max_fall, scale),
            smooth: d.smooth,
        }
    }
}
