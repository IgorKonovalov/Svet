//! The headlamp reads the voxel edge from the world it lights, on the CPU: its offsets and its
//! reach are metres turned into voxels at [`World::voxel_size`], not at an assumed 10 cm.

use glam::Vec3;
use svet_render::{Camera, Light, LightSettings};
use svet_world::{ChunkExtent, FnSource, MaterialTable, World};

fn world(voxel_size: f32) -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|_| svet_world::AIR),
        &MaterialTable::new(),
    )
    .with_voxel_size(voxel_size)
}

/// The slot-0 light the frame shades for `lamp` on a camera at the origin looking along +x.
fn shaded(lamp: &LightSettings) -> Light {
    let camera = Camera {
        position: Vec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    Light::headlamp(&camera, lamp)
}

#[test]
fn the_scale_is_read_not_assumed() {
    let coarse = LightSettings::headlamp_for(&world(0.1));
    let fine = LightSettings::headlamp_for(&world(0.05));

    // At the default scale the lamp is the default lamp, bit for bit, so every golden lit by
    // it renders as before.
    assert_eq!(coarse, LightSettings::default());

    // The numbers the lamp had at its fixed 10 voxels per metre, exactly.
    assert_eq!(coarse.offset_right, 0.25 * 10.0);
    assert_eq!(coarse.offset_down, 0.15 * 10.0);
    assert_eq!(coarse.intensity, LightSettings::at_eye().intensity);

    // The same 0.25 m and 0.15 m offsets are twice the voxels at 5 cm.
    let near = |x: f32, want: f32| (x - want).abs() < 1e-5;
    assert!(near(fine.offset_right, 5.0), "{}", fine.offset_right);
    assert!(near(fine.offset_down, 3.0), "{}", fine.offset_down);

    // The lamp's reach in voxels at any light floor doubles: the same metres lit.
    let (a, b) = (shaded(&coarse), shaded(&fine));
    for floor in [0.01, 0.1, 1.0] {
        let (ra, rb) = (a.reach(floor), b.reach(floor));
        assert!(
            (rb / ra - 2.0).abs() < 1e-6,
            "floor {floor}: reach {ra} voxels at 0.1 m, {rb} at 0.05 m"
        );
    }
    // The lamp sits at the offsets: 0.25 m right of the eye (the camera's right is -y here).
    for (got, want) in [(a.pos, [0.0, -2.5, -1.5]), (b.pos, [0.0, -5.0, -3.0])] {
        assert!(
            (0..3).all(|k| near(got[k], want[k])),
            "{got:?} for {want:?}"
        );
    }
}

#[test]
fn probe_spacing_and_lamp_reach_scale_metrically() {
    use svet_render::debug::ProbeVolume;
    let s10 = ProbeVolume::default_spacing_for(0.1);
    let s5 = ProbeVolume::default_spacing_for(0.05);
    let r10 = ProbeVolume::default_lamp_reach_for(0.1);
    let r5 = ProbeVolume::default_lamp_reach_for(0.05);
    assert_eq!(s10, svet_render::RenderSettings::DEFAULT_PROBE_SPACING);
    assert_eq!(s5, s10 * 2);
    assert_eq!(r10, svet_render::settings::Lighting::default().lamp_reach);
    assert_eq!(r5, r10 * 2.0);
    assert!(((s10 as f32 * 0.1) - (s5 as f32 * 0.05)).abs() < 1e-6);
    assert!(((r10 * 0.1) - (r5 * 0.05)).abs() < 1e-6);
}
