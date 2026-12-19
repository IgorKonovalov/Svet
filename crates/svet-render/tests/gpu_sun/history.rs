// `gpu_sun`'s camera helper, included by `gpu_sun.rs`.

/// A camera at `eye` looking at `at`.
fn looking(eye: [f32; 3], at: [f32; 3]) -> Camera {
    let d = Vec3::from(at) - Vec3::from(eye);
    Camera {
        position: Vec3::from(eye),
        yaw: d.y.atan2(d.x),
        pitch: (d.z / d.length()).asin(),
        vfov: 60f32.to_radians(),
    }
}
