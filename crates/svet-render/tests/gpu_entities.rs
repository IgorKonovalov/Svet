//! Entity mirror GPU parity and ghost-instance tests (Plan 0190 Phase 3).

mod support;

use std::sync::Arc;
use support::device;
use svet_entity::{EntitySet, Model, Part, Pose, Quat};
use svet_render::glam::Vec3;
use svet_render::internals::shader_sources;
use svet_render::{
    Camera, EntityMirror, Frame, GpuWorld, LightSettings, SHADER_MODULES, View, wgpu,
};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::*;

fn materials() -> MaterialTable {
    let mut table = MaterialTable::new();
    table.push(Material::named("rock"));
    table.push(Material::named("iron"));
    table
}

/// Hollow 12x12x12 body with an empty interior 4x4x4 block and solid shell corners plus a 4x4x4
/// cap so both empty-block (`slot < 0`, 4-voxel step) and occupied-block (`slot >= 0`, 1-voxel
/// step) paths execute on every view.
fn multi_part_model() -> Arc<Model> {
    let mut vox = vec![AIR; 12 * 12 * 12];
    for z in 0..12 {
        for y in 0..12 {
            for x in 0..12 {
                let on_shell = (x == 0 || x == 11) && !(4..8).contains(&y)
                    || (z == 0 || z == 11) && !(4..8).contains(&x);
                if on_shell {
                    vox[x + 12 * (y + 12 * z)] = if (x + y + z) % 2 == 0 { 1 } else { 2 };
                }
            }
        }
    }
    let one = FIXED_ONE as i32;
    let body = Part {
        volume: Arc::new(Prefab::new([12, 12, 12], vox, None)),
        parent: None,
        pivot: [6 * one, 6 * one, 6 * one],
        detail: 1,
        coarse: 1,
    };
    let cap = Part {
        volume: Arc::new(Prefab::new([4, 4, 4], vec![2; 64], None)),
        parent: Some(0),
        pivot: [2 * one, 2 * one, 2 * one],
        detail: 1,
        coarse: 1,
    };
    Arc::new(Model::new(vec![body, cap]).expect("valid 2-part model"))
}

/// Builds a standalone compute probe around `entity_wgsl` using the prelude constants from the
/// compiled `"hit"` pass, binding `entity_data`, input ray pairs `(origin, dir)`, and per-ray
/// `[found, instance, material, bitcast<u32>(t)]` + `[nx, ny, nz, 0]` outputs.
fn entity_probe_source(entity_wgsl: &str) -> String {
    let hit_src = shader_sources()
        .into_iter()
        .find(|s| s.label == "hit")
        .expect("hit shader listed")
        .source;
    let consts: String = hit_src
        .lines()
        .filter(|l| l.starts_with("const ENTITY_") && !entity_wgsl.contains(l))
        .map(|l| format!("{l}\n"))
        .collect();
    assert!(!consts.is_empty(), "hit prelude defines ENTITY_* constants");
    format!(
        r#"
{consts}
const ENTITIES: bool = true;
const BIG: f32 = 3.0e38;
const HIT_FOUND: u32 = 1u;
const HIT_ENTITY: u32 = 2u;
const HIT_AXIS_SHIFT: u32 = 3u;
const HIT_INSTANCE_SHIFT: u32 = 6u;

struct HitRecord {{
    entity: bool,
    instance: u32,
}};

fn octa16_encode(n: vec3<f32>) -> vec2<u32> {{
    return vec2<u32>(0u, 0u);
}}

@group(0) @binding(0) var<storage, read> entity_data: array<u32>;
@group(0) @binding(1) var<storage, read> rays: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> out: array<vec4<u32>>;

fn axis_mask(k: i32) -> vec3<bool> {{
    return vec3<bool>(k == 0, k == 1, k == 2);
}}

fn entity_f(w: u32) -> f32 {{
    return bitcast<f32>(entity_data[w]);
}}

fn entity_xform(w: u32, p: vec3<f32>, one: f32) -> vec3<f32> {{
    let q = vec4<f32>(p, one);
    return vec3<f32>(
        dot(vec4<f32>(entity_f(w), entity_f(w + 1u), entity_f(w + 2u), entity_f(w + 3u)), q),
        dot(vec4<f32>(entity_f(w + 4u), entity_f(w + 5u), entity_f(w + 6u), entity_f(w + 7u)), q),
        dot(vec4<f32>(entity_f(w + 8u), entity_f(w + 9u), entity_f(w + 10u), entity_f(w + 11u)), q),
    );
}}

{entity_wgsl}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {{
    let idx = gid.x;
    let count = arrayLength(&rays) / 2u;
    if (idx >= count) {{
        return;
    }}
    let o = rays[2u * idx].xyz;
    let d = rays[2u * idx + 1u].xyz;
    let h = entity_march(o, d, 200.0);
    out[2u * idx] = vec4<u32>(
        u32(h.found),
        h.instance,
        h.material,
        bitcast<u32>(h.t),
    );
    out[2u * idx + 1u] = vec4<u32>(
        bitcast<u32>(h.n.x),
        bitcast<u32>(h.n.y),
        bitcast<u32>(h.n.z),
        0u,
    );
}}
"#
    )
}

fn dispatch_probe(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    entity_buf: &wgpu::Buffer,
    rays: &[[f32; 4]],
    wgsl: &str,
) -> Vec<u32> {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("entity probe"),
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    });
    let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("entity probe"),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let ray_bytes: &[u8] = bytemuck::cast_slice(rays);
    let ray_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("entity probe rays"),
        size: ray_bytes.len() as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&ray_buf, 0, ray_bytes);

    let ray_count = rays.len() / 2;
    let out_words = ray_count * 8;
    let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("entity probe out"),
        size: (out_words * 4) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("entity probe bg"),
        layout: &pipe.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: entity_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: ray_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: out_buf.as_entire_binding(),
            },
        ],
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(&pipe);
        pass.set_bind_group(0, &bg, &[]);
        pass.dispatch_workgroups((ray_count as u32).div_ceil(64), 1, 1);
    }
    queue.submit([enc.finish()]);
    let bytes = svet_render::debug::read_buffer(device, queue, &out_buf, 0, (out_words * 4) as u64);
    bytemuck::pod_collect_to_vec(&bytes)
}

/// Plan 0190 Phase 3: front-to-back BVH traversal, cached `4^3` block occupancy, and bitwise
/// `& -4` stepping in `entity.wgsl` produce bit-identical hits (`found`, `instance`, `material`,
/// `t`, and `n`) across positive (`d[axis] > 0`) and negative (`d[axis] < 0`) ray directions
/// compared against the un-ordered, `(v / s) * s` reference walk.
#[test]
fn entity_bvh_and_dda_match_across_positive_and_negative_ray_directions() {
    let Some((device, queue)) = device() else {
        return;
    };
    let table = materials();
    let model = multi_part_model();
    let mut mirror = EntityMirror::new(&device, &queue, 4 << 20);
    let handle = mirror.upload_model(&model, &table).expect("upload model");

    // 18 non-overlapping 2-part entities arranged in a 3x3x2 grid (18-voxel spacing).
    let mut set = EntitySet::new();
    let mut list = Vec::new();
    let one = FIXED_ONE as i32;
    for iz in 0..2 {
        for iy in 0..3 {
            for ix in 0..3 {
                let mut pose = Pose::rest(&model);
                pose.root = Fixed3([
                    (16 + ix * 18) * FIXED_ONE,
                    (16 + iy * 18) * FIXED_ONE,
                    (18 + iz * 18) * FIXED_ONE,
                ]);
                pose.root_q = Quat::IDENTITY;
                pose.parts[1].t = [2 * one, 0, 7 * one];
                let id = set.insert(Arc::clone(&model), pose).expect("pose fits");
                list.push((id, handle));
            }
        }
    }
    mirror.set_entities(&set, &list);

    // Six views covering positive and negative ray directions on every axis (`+x/-x`, `+y/-y`, `+z/-z`).
    let views: [(Vec3, Vec3, Vec3); 6] = [
        (Vec3::new(0.0, 34.0, 27.0), Vec3::X, Vec3::Z),
        (Vec3::new(72.0, 34.0, 27.0), -Vec3::X, Vec3::Z),
        (Vec3::new(34.0, 0.0, 27.0), Vec3::Y, Vec3::Z),
        (Vec3::new(34.0, 72.0, 27.0), -Vec3::Y, Vec3::Z),
        (Vec3::new(34.0, 34.0, 0.0), Vec3::Z, Vec3::Y),
        (Vec3::new(34.0, 34.0, 64.0), -Vec3::Z, Vec3::Y),
    ];
    let mut rays: Vec<[f32; 4]> = Vec::new();
    for (origin, fwd, up) in views {
        let right = fwd.cross(up).normalize();
        let u = right.cross(fwd).normalize();
        for iy in 0..24 {
            let v = ((iy as f32 + 0.5) / 24.0 - 0.5) * 1.4;
            for ix in 0..24 {
                let h = ((ix as f32 + 0.5) / 24.0 - 0.5) * 1.4;
                let dir = (fwd + right * h + u * v).normalize();
                rays.push([origin.x, origin.y, origin.z, 0.0]);
                rays.push([dir.x, dir.y, dir.z, 0.0]);
            }
        }
    }

    let builtin = SHADER_MODULES
        .iter()
        .find(|(n, _)| *n == "entity.wgsl")
        .expect("entity.wgsl listed")
        .1;
    let fast_step = "let cmin = select(v, v & vec3<i32>(-4), empty);";
    let fast_push = "if (ta <= tb) {";
    assert_eq!(builtin.matches(fast_step).count(), 1);
    assert_eq!(builtin.matches(fast_push).count(), 1);
    let ref_wgsl = builtin
        .replacen(fast_step, "let cmin = (v / s) * s;", 1)
        .replacen(fast_push, "if (false) {", 1);

    let fast = dispatch_probe(
        &device,
        &queue,
        mirror.buffer(),
        &rays,
        &entity_probe_source(builtin),
    );
    let reference = dispatch_probe(
        &device,
        &queue,
        mirror.buffer(),
        &rays,
        &entity_probe_source(&ref_wgsl),
    );

    let ray_count = rays.len() / 2;
    let hits: usize = (0..ray_count).filter(|&i| fast[i * 8] != 0).count();
    assert!(
        hits > 1000,
        "views must exercise many entity hits (got {hits} / {ray_count})"
    );
    assert_eq!(
        fast, reference,
        "fast entity.wgsl must match reference walk bit-identically across all 6 directions"
    );
}

/// Plan 0190 Phase 3: when only `ENTITY_GHOST` instances exist, `walks_entities()` is `false`
/// (keeping `light` on `ENTITIES = false`) while `parts_drawn() > 0` so `hit` still renders
/// the ghost; removing a ghost leaves no departed shadow leaf.
#[test]
fn walks_entities_is_false_when_only_ghost_instances_exist() {
    let Some((device, queue)) = device() else {
        return;
    };
    let table = materials();
    let model = multi_part_model();
    let mut mirror = EntityMirror::new(&device, &queue, 4 << 20);
    let handle = mirror.upload_model(&model, &table).expect("upload model");

    let mut set = EntitySet::new();
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 32 * FIXED_ONE]);
    let ghost_id = set.insert(Arc::clone(&model), pose).expect("pose fits");

    mirror.set_ghosts(&[(ghost_id, [0.2, 0.8, 1.0, 0.5])]);
    mirror.set_entities(&set, &[(ghost_id, handle)]);
    assert_eq!(mirror.parts_drawn(), 2);
    assert!(
        !mirror.walks_entities(),
        "ENTITY_GHOST-only scene must keep walks_entities() == false"
    );

    // Removing a ghost-only entity leaves no shadow-invalidation ghost leaf.
    mirror.set_entities(&set, &[]);
    assert_eq!(mirror.parts_drawn(), 0);
    assert!(
        !mirror.walks_entities(),
        "departed ENTITY_GHOST must not trigger walks_entities()"
    );

    // Clearing ghost style makes the entity opaque: walks_entities() flips to true.
    mirror.set_ghosts(&[]);
    mirror.set_entities(&set, &[(ghost_id, handle)]);
    assert_eq!(mirror.parts_drawn(), 2);
    assert!(
        mirror.walks_entities(),
        "opaque entity must set walks_entities() == true"
    );
}

const HIT_FOUND: u16 = 1;
const HIT_ENTITY: u16 = 32;

/// 1-chunk world `[0, 64)^3` with rock (material 1) below z = 32 and air above.
fn half_rock_world(table: &MaterialTable) -> World {
    struct HalfRock;
    impl WorldSource for HalfRock {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            let base = coord.min_voxel().0;
            for slot in 0..CHUNK_BRICKS {
                let b = brick_of_slot(slot);
                out.set_brick(
                    slot,
                    Brick::from_fn(|l| u16::from(base[2] + b[2] * BRICK_EDGE + l[2] < 32)),
                );
            }
        }
    }
    World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &HalfRock, table)
}

fn render_hit_views(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    gpu: &GpuWorld,
    frame: &mut Frame,
    views: &[View],
    cam: &Camera,
) -> (Vec<[u16; 4]>, Vec<[f32; 4]>) {
    let light = LightSettings::default();
    frame.advance();
    let input = frame.params_for(gpu, views, cam, &light);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    frame.encode(&mut enc, gpu, &input, None);
    queue.submit([enc.finish()]);
    let info =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));
    let pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(frame));
    (info, pos)
}

fn place_single_cube(
    frame: &mut Frame,
    cube_model: &Arc<Model>,
    handle: svet_render::ModelHandle,
    center: [i64; 3],
) {
    let mut set = EntitySet::new();
    let mut pose = Pose::rest(cube_model);
    pose.root = Fixed3(center.map(|c| c * FIXED_ONE));
    pose.root_q = Quat::IDENTITY;
    let id = set.insert(Arc::clone(cube_model), pose).expect("pose fits");
    frame.set_entities(&set, &[(id, handle)]);
}

fn assert_narrow_inset_and_zero_fov(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    gpu: &GpuWorld,
    frame: &mut Frame,
    w: u32,
    h: u32,
) {
    let cam_hit = Camera {
        position: Vec3::new(28.0, 32.0, 44.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 0.6,
    };
    let cam_away = Camera {
        position: Vec3::new(28.0, 32.0, 44.0),
        yaw: std::f32::consts::PI,
        pitch: 0.0,
        vfov: 0.6,
    };

    // Reference single-view `[2, 2, 4, 4]` vs two 2-view layouts where `[2, 2, 4, 4]` lies
    // strictly inside tile (0, 0) while all 4 corners (0,0),(7,0),(0,7),(7,7) belong to `cam_away`.
    let inset = View::of_camera(&cam_hit, [2, 2, 4, 4]);
    let (ref_info, ref_pos) = render_hit_views(device, queue, gpu, frame, &[inset], &cam_hit);
    for py in 2..6usize {
        for px in 2..6usize {
            let idx = py * w as usize + px;
            assert_eq!(
                ref_info[idx][3] & (HIT_FOUND | HIT_ENTITY),
                HIT_FOUND | HIT_ENTITY,
                "reference inset pixel ({px},{py}) must hit entity"
            );
            assert_eq!(ref_info[idx][2], 2, "entity material 2");
        }
    }

    // Layout 1: narrow inset is view 0, full-screen background (owning all 4 corners) is view 1.
    let (info_a1, pos_a1) = render_hit_views(
        device,
        queue,
        gpu,
        frame,
        &[inset, View::of_camera(&cam_away, [0, 0, w, h])],
        &cam_away,
    );
    // Layout 2: disjoint view 0 `[8, 0, 8, 16]` owns all 4 corners of tile (0,0) via fallback 0,
    // while narrow inset is view 1 `[2, 2, 4, 4]`.
    let (info_a2, pos_a2) = render_hit_views(
        device,
        queue,
        gpu,
        frame,
        &[View::of_camera(&cam_away, [8, 0, 8, h]), inset],
        &cam_away,
    );
    for (label, info, pos) in [
        ("inset=v0", &info_a1, &pos_a1),
        ("inset=v1", &info_a2, &pos_a2),
    ] {
        for py in 2..6usize {
            for px in 2..6usize {
                let idx = py * w as usize + px;
                assert_eq!(
                    info[idx], ref_info[idx],
                    "{label}: inset pixel ({px},{py}) hit_info must match single-view reference"
                );
                assert_eq!(
                    pos[idx], ref_pos[idx],
                    "{label}: inset pixel ({px},{py}) hit_pos must match single-view reference"
                );
            }
        }
        for (px, py) in [(0usize, 0usize), (7, 0), (0, 7), (7, 7)] {
            let idx = py * w as usize + px;
            assert_eq!(
                info[idx][3] & HIT_ENTITY,
                0,
                "{label}: corner ({px},{py}) looks away from entity"
            );
        }
    }

    // Degenerate zero-FOV view: all 4 tile corner rays coincide so cross products are zero;
    // `safe_unit` must keep the box conservatively with zero NaNs.
    let (fwd, right, up) = cam_hit.basis();
    let zero_fov = View {
        origin: cam_hit.position.to_array(),
        right: right.to_array(),
        up: up.to_array(),
        fwd: fwd.to_array(),
        rect: [0, 0, w, h],
        aspect: 1.0,
        ..View::default()
    };
    let (z_info, z_pos) = render_hit_views(device, queue, gpu, frame, &[zero_fov], &cam_hit);
    assert!(
        z_pos.iter().flatten().all(|v| v.is_finite()),
        "zero-FOV view must produce finite hit_pos"
    );
    assert_eq!(
        z_info[0][3] & (HIT_FOUND | HIT_ENTITY),
        HIT_FOUND | HIT_ENTITY,
        "zero-FOV ray straight at cube must hit entity"
    );
}

/// Plan 0190 close-review regression: the `8x8` cooperative tile-frustum entity culler in
/// `hit.wgsl` must (a) preserve entity hits inside a narrow `< 7 px` inset `View` whose enclosing
/// `8x8` tile's 4 corners all belong to another view looking away, (b) avoid `NaN` on a
/// degenerate zero-FOV view, and (c) keep entity hits in an `8x8` tile when sibling pixels in
/// that tile start on an integer window plane with `d < 0.0` (`t0 == -0.0`) and immediately hit
/// solid rock.
#[test]
fn tile_entity_culler_handles_narrow_inset_views_and_window_plane_origin() {
    let Some((device, queue)) = device() else {
        return;
    };
    let table = materials();
    let world = half_rock_world(&table);
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    support::sync_now(&mut gpu, &world).expect("sync world");

    let one = FIXED_ONE as i32;
    let cube_model = Arc::new(
        Model::new(vec![Part {
            volume: Arc::new(Prefab::new([8, 8, 8], vec![2; 512], None)),
            parent: None,
            pivot: [4 * one, 4 * one, 4 * one],
            detail: 1,
            coarse: 1,
        }])
        .expect("valid cube model"),
    );

    let (w, h) = (16u32, 16u32);
    let mut frame = Frame::new(&device, &queue, w, h);
    let handle = frame
        .entity_mirror_mut()
        .upload_model(&cube_model, &table)
        .expect("upload cube");

    place_single_cube(&mut frame, &cube_model, handle, [40, 32, 44]);
    assert_narrow_inset_and_zero_fov(&device, &queue, &gpu, &mut frame, w, h);

    // Camera on an integer window boundary plane (`x = 64.0` window-max and `x = 0.0`
    // window-min) with negative ray direction `d.x < 0.0` (`enter_window` `t0 == -0.0`), tilted
    // so tile `wgid.y = 0` (`y in 0..8`) mixes rock hits at `t = 0.0 / -0.0` (lower rows) with
    // entity hits (upper rows).
    for (label, cam_pos, cube_center) in [
        (
            "window_max_neg_d",
            Vec3::new(64.0, 32.0, 32.0),
            [40, 32, 37],
        ),
        (
            "window_min_neg_d",
            Vec3::new(0.0, 32.0, 32.0),
            [-24, 32, 37],
        ),
    ] {
        place_single_cube(&mut frame, &cube_model, handle, cube_center);
        let cam = Camera {
            position: cam_pos,
            yaw: std::f32::consts::PI,
            pitch: -0.25,
            vfov: 1.2,
        };
        let (info, pos) = render_hit_views(
            &device,
            &queue,
            &gpu,
            &mut frame,
            &[View::of_camera(&cam, [0, 0, w, h])],
            &cam,
        );
        let mut tile0_zero_rock = 0usize;
        let mut tile0_entity = 0usize;
        for py in 0..8usize {
            for px in 0..w as usize {
                let idx = py * w as usize + px;
                let flags = info[idx][3];
                let mat = info[idx][2];
                let t = pos[idx][3];
                if (flags & HIT_FOUND) != 0 && (flags & HIT_ENTITY) == 0 && mat == 1 && t == 0.0 {
                    tile0_zero_rock += 1;
                }
                if (flags & (HIT_FOUND | HIT_ENTITY)) == (HIT_FOUND | HIT_ENTITY) && mat == 2 {
                    assert!(
                        t.is_finite() && t > 0.0,
                        "{label}: finite positive entity t"
                    );
                    tile0_entity += 1;
                }
            }
        }
        assert!(
            tile0_zero_rock > 0,
            "{label}: top tile row must include t == 0 world rock hits (got {tile0_zero_rock})"
        );
        assert!(
            tile0_entity > 0,
            "{label}: top tile row must still hit entity alongside t == -0.0 rock pixels (got {tile0_entity})"
        );
    }
}
