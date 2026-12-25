//! Entity mirror GPU parity and ghost-instance tests (Plan 0190 Phase 3).

mod support;

use std::sync::Arc;
use support::device;
use svet_entity::{Alternate, EntityId, EntitySet, Model, Part, Pose, Quat, Variant};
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

fn expected_world_normal(p: &Pose, part: u8, face: Face) -> Vec3 {
    let local = match face {
        Face::NegX => Vec3::NEG_X,
        Face::PosX => Vec3::X,
        Face::NegY => Vec3::NEG_Y,
        Face::PosY => Vec3::Y,
        Face::NegZ => Vec3::NEG_Z,
        Face::PosZ => Vec3::Z,
    };
    let r0 = p.root_q.normalized() * p.parts[0].q;
    let q = if part == 0 {
        r0
    } else {
        r0 * p.parts[usize::from(part)].q
    }
    .0;
    let gq = svet_render::glam::Quat::from_xyzw(q[1] as f32, q[2] as f32, q[3] as f32, q[0] as f32)
        .normalize();
    (gq * local).normalize()
}

fn part_pivot_world(pose: &Pose, model: &Model, part: usize) -> Vec3 {
    let composed = pose.compose(model).expect("compose");
    Vec3::from_array(
        composed
            .part_point(part, model.parts()[part].pivot)
            .expect("pivot")
            .0
            .map(|v| v as f32 / 256.0),
    )
}

struct ProbeCtx<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    wgsl: &'a str,
}

impl ProbeCtx<'_> {
    fn check_grid(
        &self,
        label: &str,
        (cam_o, target, spread): (Vec3, Vec3, f32),
        pose: &Pose,
        set: &EntitySet,
        mirror: &EntityMirror,
    ) -> ([usize; 2], Vec<u32>) {
        let fwd = (target - cam_o).normalize();
        let right = fwd.cross(Vec3::Z).normalize();
        let up = right.cross(fwd).normalize();
        let mut grid_rays: Vec<[f32; 4]> = Vec::new();
        let mut cpu_dirs: Vec<[i64; 3]> = Vec::new();
        for iy in 0..8 {
            let v = ((iy as f32 + 0.5) / 8.0 - 0.5) * spread;
            for ix in 0..8 {
                let h = ((ix as f32 + 0.5) / 8.0 - 0.5) * spread;
                let dir = (fwd + right * h + up * v).normalize();
                let di = dir.to_array().map(|c| (c * 4096.0).round() as i64);
                let df = Vec3::from_array(di.map(|c| c as f32 / 4096.0)).normalize();
                grid_rays.push([cam_o.x, cam_o.y, cam_o.z, 0.0]);
                grid_rays.push([df.x, df.y, df.z, 0.0]);
                cpu_dirs.push(di);
            }
        }
        let gpu_out = dispatch_probe(
            self.device,
            self.queue,
            mirror.buffer(),
            &grid_rays,
            self.wgsl,
        );
        let cpu_o = Fixed3(cam_o.to_array().map(|c| (c * 256.0).round() as i64));
        let mut part_hits = [0usize; 2];
        let mut mismatches = 0usize;
        for (i, &di) in cpu_dirs.iter().enumerate() {
            let gpu_found = gpu_out[i * 8] != 0;
            let gpu_mat = gpu_out[i * 8 + 2];
            let gpu_t = f32::from_bits(gpu_out[i * 8 + 3]);
            let gpu_n = Vec3::new(
                f32::from_bits(gpu_out[i * 8 + 4]),
                f32::from_bits(gpu_out[i * 8 + 5]),
                f32::from_bits(gpu_out[i * 8 + 6]),
            );
            match (gpu_found, set.raycast(cpu_o, di, 1 << 20)) {
                (true, Some(ch)) => {
                    part_hits[usize::from(ch.part)] += 1;
                    let dlen = (di.iter().map(|&c| (c as f64).powi(2)).sum::<f64>()).sqrt();
                    let cpu_t = (ch.t as f64 * dlen / 65536.0) as f32;
                    let n_len = gpu_n.length();
                    assert!(
                        (n_len - 1.0).abs() < 1e-3,
                        "{label} ray {i}: non-unit world normal {gpu_n:?} (len {n_len})"
                    );
                    if let Some(face) = ch.face {
                        let exp_n = expected_world_normal(pose, ch.part, face);
                        let dot = gpu_n.dot(exp_n);
                        assert!(
                            dot > 0.999,
                            "{label} ray {i} (part {}): world normal {gpu_n:?} vs expected {exp_n:?} (dot {dot})",
                            ch.part
                        );
                    }
                    if gpu_mat != u32::from(ch.material) || (gpu_t - cpu_t).abs() > 0.1 {
                        mismatches += 1;
                    }
                }
                (false, None) => {}
                _ => mismatches += 1,
            }
        }
        assert_eq!(
            mismatches, 0,
            "{label}: 0 solid-hit mismatches required across 8x8 interior grid"
        );
        (part_hits, gpu_out)
    }
}

/// Plan 0082 Phase 2: `SCALE_ONE` gives zero pixel diff, tilted non-uniformly scaled fine and
/// coarse parts agree 100% over an `8 x 8` interior grid with `EntitySet::raycast` with unit
/// world normals (`|len - 1| < 1e-3`), `EntityMirror::bytes()` stays `33_849_344 B`, and
/// changing only `PartPose::s` marks `INSTANCE_MOVED`.
#[test]
fn scaled_parts_match_cpu_raycast_unit_normals_and_instance_moved() {
    let Some((device, queue)) = device() else {
        return;
    };
    let table = materials();
    let default_mirror = EntityMirror::new(&device, &queue, 32 << 20);
    assert_eq!(
        default_mirror.bytes(),
        33_849_344,
        "EntityMirror::bytes() must stay unchanged (+0 B)"
    );

    let one = FIXED_ONE as i32;
    let fine = Part {
        volume: Arc::new(Prefab::new([12, 12, 12], vec![1; 12 * 12 * 12], None)),
        parent: None,
        pivot: [6 * one; 3],
        detail: 2,
        coarse: 1,
    };
    let coarse = Part {
        volume: Arc::new(Prefab::new([4, 4, 4], vec![2; 64], None)),
        parent: Some(0),
        pivot: [2 * one; 3],
        detail: 1,
        coarse: 2,
    };
    let model = Arc::new(Model::new(vec![fine, coarse]).expect("valid 2-part model"));
    let mut mirror = EntityMirror::new(&device, &queue, 4 << 20);
    let handle = mirror.upload_model(&model, &table).expect("upload");

    let builtin = SHADER_MODULES
        .iter()
        .find(|(n, _)| *n == "entity.wgsl")
        .expect("entity.wgsl")
        .1;
    let probe_wgsl = entity_probe_source(builtin);
    let ctx = ProbeCtx {
        device: &device,
        queue: &queue,
        wgsl: &probe_wgsl,
    };
    let probe = |label, cam, target, spread, pose: &Pose, set: &EntitySet, m: &EntityMirror| {
        ctx.check_grid(label, (cam, target, spread), pose, set, m)
    };

    // 1. Non-tautological SCALE_ONE parity across both detail=2 (part 0) and coarse=2 (part 1).
    let mut set_a = EntitySet::new();
    let mut pose_a = Pose::rest(&model);
    pose_a.root = Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 32 * FIXED_ONE]);
    pose_a.root_q = Quat([15137, 0, 0, 6270]);
    pose_a.parts[1].t = [8 * one, 0, 0];
    let id_a = set_a
        .insert(Arc::clone(&model), pose_a.clone())
        .expect("fits");
    mirror.set_entities(&set_a, &[(id_a, handle)]);

    let rest_c0 = part_pivot_world(&pose_a, &model, 0);
    let rest_c1 = part_pivot_world(&pose_a, &model, 1);
    let rest_cam0 = rest_c0 + Vec3::new(-24.0, -4.0, 3.0);
    let rest_cam1 = rest_c1 + (rest_c1 - rest_c0).normalize() * 24.0 + Vec3::new(0.0, 2.0, 4.0);
    let (rest_hits0, rest_out0) = probe(
        "scale_one_part0",
        rest_cam0,
        rest_c0,
        0.16,
        &pose_a,
        &set_a,
        &mirror,
    );
    let (rest_hits1, rest_out1) = probe(
        "scale_one_part1",
        rest_cam1,
        rest_c1,
        0.20,
        &pose_a,
        &set_a,
        &mirror,
    );
    assert!(rest_hits0[0] >= 32, "SCALE_ONE part 0 ({})", rest_hits0[0]);
    assert!(rest_hits1[1] >= 32, "SCALE_ONE part 1 ({})", rest_hits1[1]);

    // 2. Non-uniformly scaled tilted parts: INSTANCE_MOVED marks on scale-only change.
    let mut scaled_pose = pose_a.clone();
    scaled_pose.root_q = Quat([15137, 0, 0, 6270]) * Quat([15826, 4240, 0, 0]);
    scaled_pose.parts[0].s = [384, 160, 512];
    scaled_pose.parts[1].s = [128, 384, 192];
    set_a.set_pose(id_a, scaled_pose.clone()).expect("fits");
    mirror.set_entities(&set_a, &[(id_a, handle)]);
    assert!(mirror.entities_moved(), "pose change marks moved");
    mirror.set_entities(&set_a, &[(id_a, handle)]);
    assert!(!mirror.entities_moved(), "stationary frame clears moved");
    scaled_pose.parts[0].s = [400, 160, 512];
    set_a.set_pose(id_a, scaled_pose.clone()).expect("fits");
    mirror.set_entities(&set_a, &[(id_a, handle)]);
    assert!(
        mirror.entities_moved(),
        "changing only PartPose::s must mark INSTANCE_MOVED"
    );

    // 3. Two 8x8 interior grids (part 0 detail=2 and child part 1 coarse=2) against CPU raycast.
    let center0 = part_pivot_world(&scaled_pose, &model, 0);
    let center1 = part_pivot_world(&scaled_pose, &model, 1);
    let cam0 = center0 + Vec3::new(-24.0, -4.0, 3.0);
    let cam1 = center1 + (center1 - center0).normalize() * 24.0 + Vec3::new(0.0, 2.0, 4.0);
    let (hits0, _) = probe(
        "scaled_part0",
        cam0,
        center0,
        0.22,
        &scaled_pose,
        &set_a,
        &mirror,
    );
    let (hits1, _) = probe(
        "scaled_part1",
        cam1,
        center1,
        0.16,
        &scaled_pose,
        &set_a,
        &mirror,
    );
    assert!(hits0[0] >= 32, "scaled part 0 ({}/64)", hits0[0]);
    assert!(hits1[1] >= 32, "scaled part 1 ({}/64)", hits1[1]);

    // Restoring SCALE_ONE pose reproduces exact SCALE_ONE GPU output.
    set_a.set_pose(id_a, pose_a.clone()).expect("fits");
    mirror.set_entities(&set_a, &[(id_a, handle)]);
    let (_, rest_out0_after) = probe(
        "scale_one_part0_after",
        rest_cam0,
        rest_c0,
        0.16,
        &pose_a,
        &set_a,
        &mirror,
    );
    let (_, rest_out1_after) = probe(
        "scale_one_part1_after",
        rest_cam1,
        rest_c1,
        0.20,
        &pose_a,
        &set_a,
        &mirror,
    );
    assert_eq!(rest_out0, rest_out0_after, "zero diff at SCALE_ONE part 0");
    assert_eq!(rest_out1, rest_out1_after, "zero diff at SCALE_ONE part 1");
}

/// Plan 0082 Phase 2: a thin squashed `detail = 4` part (`s_z = 64` -> 1/16 world voxel thick)
/// under `EntitySunShadow::Hard` renders acne-free on its sun-facing top and casts a clean
/// shadow on the floor beneath it from frame `0` after `Frame::reset_history()`.
#[test]
fn squashed_detail4_part_casts_acne_free_sun_shadow_from_frame_zero() {
    use svet_render::settings::{EntitySunShadow, LightHooks, Lighting};
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
    use svet_render::test_support::FrameSetters;

    let Some((device, queue)) = device() else {
        return;
    };
    let table = materials();
    let world = half_rock_world(&table);
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    support::sync_now(&mut gpu, &world).expect("sync world");

    let one = FIXED_ONE as i32;
    // 16 x 16 x 4 voxels at detail = 4 -> unscaled 4 x 4 x 1 world voxels;
    // squashed by s = [384, 384, 64] -> 6 x 6 x 0.25 world voxels (1/16 voxel per layer!).
    let slab = Arc::new(
        Model::new(vec![Part {
            volume: Arc::new(Prefab::new([16, 16, 4], vec![2; 16 * 16 * 4], None)),
            parent: None,
            pivot: [8 * one, 8 * one, 2 * one],
            detail: 4,
            coarse: 1,
        }])
        .expect("slab model"),
    );

    let (w, h) = (64u32, 64u32);
    let mut frame = Frame::new(&device, &queue, w, h);
    let handle = frame
        .entity_mirror_mut()
        .upload_model(&slab, &table)
        .expect("upload slab");
    let mut set = EntitySet::new();
    let mut pose = Pose::rest(&slab);
    pose.root = Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 36 * FIXED_ONE]);
    pose.parts[0].s = [384, 384, 64];
    let id = set.insert(Arc::clone(&slab), pose).expect("fits");
    frame.set_entities(&set, &[(id, handle)]);

    // Sun from +X/+Y/+Z so the slab's shadow falls in front of it (`x in [26, 32]`), fully
    // visible from the camera at `x = 20`.
    let sun_dir = Vec3::new(0.6, 0.2, 0.774_596_7).normalize().to_array();
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    frame.set_sky(Some(Sky {
        altitude_zero_z: 32.0,
        ..Sky::new(body(sun_dir, [1.0; 3]), body([0.0, 0.0, -1.0], [0.0; 3]))
    }));
    frame.light_mut().set_light_hooks(LightHooks {
        key_no_jitter: true,
        sky_rays_off: true,
        ..Default::default()
    });
    let cam = Camera {
        position: Vec3::new(20.0, 32.0, 44.0),
        yaw: 0.0,
        pitch: -0.65,
        vfov: 1.0,
    };

    let render_with = |frame: &mut Frame, mode: EntitySunShadow| -> (Vec<[u16; 4]>, Vec<[u8; 4]>) {
        frame.set_lighting(Lighting {
            lamp: false,
            lamp_bounce: false,
            exposure: svet_render::exposure::Exposure::Manual(1.0),
            filter: false,
            entity_sun_shadow: mode,
            ..Default::default()
        });
        frame.reset_history();
        let light = LightSettings::default();
        frame.advance();
        let input = frame.params_for(&gpu, &[View::of_camera(&cam, [0, 0, w, h])], &cam, &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, &input, None);
        queue.submit([enc.finish()]);
        let info = svet_render::debug::read_rgba16u(
            &device,
            &queue,
            svet_render::debug::hit_records(frame),
        );
        let rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());
        let px = rgba
            .chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
        (info, px)
    };

    let (info_hard, px_hard) = render_with(&mut frame, EntitySunShadow::Hard);
    let (_info_off, px_off) = render_with(&mut frame, EntitySunShadow::Off);

    // Every sun-facing pixel of the squashed slab (lit when EntitySunShadow::Off) must stay
    // equally lit under EntitySunShadow::Hard (zero self-shadow acne), and floor pixels under
    // the slab must darken noticeably when EntitySunShadow::Hard is on.
    let mut lit_slab_lums = Vec::new();
    let mut shadowed_floor = 0usize;
    for i in 0..(w * h) as usize {
        let flags = info_hard[i][3];
        let lum_hard =
            u32::from(px_hard[i][0]) + u32::from(px_hard[i][1]) + u32::from(px_hard[i][2]);
        let lum_off = u32::from(px_off[i][0]) + u32::from(px_off[i][1]) + u32::from(px_off[i][2]);
        if (flags & (HIT_FOUND | HIT_ENTITY)) == (HIT_FOUND | HIT_ENTITY) {
            if lum_off > 20 {
                lit_slab_lums.push((lum_hard, lum_off));
            }
        } else if (flags & HIT_FOUND) != 0 && lum_off > lum_hard + 30 {
            shadowed_floor += 1;
        }
    }
    assert!(
        lit_slab_lums.len() >= 16,
        "squashed slab must cover >= 16 sun-lit pixels (got {})",
        lit_slab_lums.len()
    );
    let acne_px = lit_slab_lums
        .iter()
        .filter(|&&(hard, off)| hard * 2 < off)
        .count();
    assert_eq!(
        acne_px, 0,
        "squashed detail=4 slab must have zero self-shadow acne pixels on frame 0"
    );
    assert!(
        shadowed_floor >= 16,
        "squashed slab must cast sun shadow on floor on frame 0 (got {shadowed_floor} pixels)"
    );
}

/// Shared 2-part variant test fixture: part 0 (6x6x6) + part 1 (6x6x6 at +12 x), alternate 0
/// (10x4x4 bar with shifted pivot), variant 1 (hide part 1, swap part 0 -> alt 0, remap
/// shell -> emissive glow), variant 2 (remap shell -> dull).
fn variant_fixture() -> (MaterialTable, Arc<Model>, EntitySet, EntityId, MaterialId) {
    let mut table = MaterialTable::new();
    let _rock = table.push(Material {
        albedo: [0.55, 0.55, 0.55],
        ..Material::named("rock")
    });
    let shell = table.push(Material {
        albedo: [0.15, 0.2, 0.85],
        ..Material::named("shell")
    });
    let glow = table.push(Material {
        albedo: [1.0, 0.6, 0.1],
        emission: [8.0, 4.0, 0.5],
        ..Material::named("glow")
    });
    let dull = table.push(Material {
        albedo: [0.25, 0.25, 0.25],
        ..Material::named("dull")
    });
    let one = FIXED_ONE as i32;
    let body_vol = Arc::new(Prefab::new([6, 6, 6], vec![shell; 6 * 6 * 6], None));
    let wing_vol = Arc::new(Prefab::new([6, 6, 6], vec![shell; 6 * 6 * 6], None));
    let alt_vol = Arc::new(Prefab::new([10, 4, 4], vec![shell; 10 * 4 * 4], None));
    let mut v1 = Variant {
        hidden: 1 << 1,
        remap: vec![(shell, glow)],
        ..Variant::default()
    };
    v1.volume[0] = 1;
    let v2 = Variant {
        remap: vec![(shell, dull)],
        ..Variant::default()
    };
    let model = Arc::new(
        Model::new(vec![
            Part {
                volume: body_vol,
                parent: None,
                pivot: [3 * one; 3],
                detail: 1,
                coarse: 1,
            },
            Part {
                volume: wing_vol,
                parent: Some(0),
                pivot: [3 * one; 3],
                detail: 1,
                coarse: 1,
            },
        ])
        .unwrap()
        .with_variants(
            vec![Alternate {
                volume: alt_vol,
                pivot: [5 * one, 2 * one, 2 * one],
            }],
            vec![v1, v2],
        )
        .unwrap(),
    );
    let mut set = EntitySet::new();
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([28 * FIXED_ONE, 32 * FIXED_ONE, 38 * FIXED_ONE]);
    pose.parts[1].t = [12 * one, 0, 0];
    let id = set.insert(Arc::clone(&model), pose).expect("fits");
    (table, model, set, id, glow)
}

/// Plan 0085 Phase 2: `EntityMirror::bytes()` is unchanged (`33_849_344 B`), variant switches set
/// `INSTANCE_MOVED` for one frame, swapped alternate volumes (distinct size & pivot) and remapped
/// materials match `EntitySet::raycast` across an `8 x 8` grid, and `free_model` reclaims all
/// alternate and variant palette words.
#[test]
fn entity_variants_grid_parity_moved_and_reclaim_on_gpu() {
    use svet_render::settings::BuildSettings;

    let Some((device, queue)) = device() else {
        return;
    };
    let (table, model, mut set, id, glow) = variant_fixture();

    let mut mirror = EntityMirror::new(&device, &queue, BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
    assert_eq!(mirror.bytes(), 33_849_344);
    let handle = mirror.upload_model(&model, &table).expect("upload");
    assert!(mirror.pool_used_bytes() > 0);

    mirror.set_entities(&set, &[(id, handle)]);
    assert!(!mirror.entities_moved(), "first frame is fresh");
    set.set_variant(id, 1).expect("variant 1");
    mirror.set_entities(&set, &[(id, handle)]);
    assert!(
        mirror.entities_moved(),
        "variant switch must set INSTANCE_MOVED"
    );
    mirror.set_entities(&set, &[(id, handle)]);
    assert!(
        !mirror.entities_moved(),
        "stationary frame after switch clears INSTANCE_MOVED"
    );

    let builtin = SHADER_MODULES
        .iter()
        .find(|(n, _)| *n == "entity.wgsl")
        .expect("entity.wgsl")
        .1;
    let probe_wgsl = entity_probe_source(builtin);
    let cam_o = Vec3::new(34.0, 12.0, 38.0);
    let mut grid_rays: Vec<[f32; 4]> = Vec::new();
    let mut cpu_dirs: Vec<[i64; 3]> = Vec::new();
    for iy in 0..8 {
        let v = ((iy as f32 + 0.5) / 8.0 - 0.5) * 0.6;
        for ix in 0..8 {
            let h = ((ix as f32 + 0.5) / 8.0 - 0.5) * 1.4;
            let dir = (Vec3::Y + Vec3::X * h + Vec3::Z * v).normalize();
            let di = dir.to_array().map(|c| (c * 4096.0).round() as i64);
            let df = Vec3::from_array(di.map(|c| c as f32 / 4096.0)).normalize();
            grid_rays.push([cam_o.x, cam_o.y, cam_o.z, 0.0]);
            grid_rays.push([df.x, df.y, df.z, 0.0]);
            cpu_dirs.push(di);
        }
    }
    let gpu_out = dispatch_probe(&device, &queue, mirror.buffer(), &grid_rays, &probe_wgsl);
    let cpu_o = Fixed3(cam_o.to_array().map(|c| (c * 256.0).round() as i64));
    let mut swapped_hits = 0usize;
    let mut mismatches = 0usize;
    for (i, &di) in cpu_dirs.iter().enumerate() {
        let gpu_found = gpu_out[i * 8] != 0;
        let gpu_mat = gpu_out[i * 8 + 2];
        let gpu_t = f32::from_bits(gpu_out[i * 8 + 3]);
        let cpu_hit = set.raycast(cpu_o, di, 1 << 20);
        match (gpu_found, cpu_hit) {
            (true, Some(ch)) => {
                swapped_hits += 1;
                assert_eq!(ch.part, 0, "hidden part 1 must never be hit");
                assert_eq!(ch.material, glow, "CPU hit must report remapped material");
                let dlen = (di.iter().map(|&c| (c as f64).powi(2)).sum::<f64>()).sqrt();
                let cpu_t = (ch.t as f64 * dlen / 65536.0) as f32;
                if gpu_mat != u32::from(ch.material) || (gpu_t - cpu_t).abs() > 0.1 {
                    mismatches += 1;
                }
            }
            (false, None) => {}
            _ => mismatches += 1,
        }
    }
    assert!(
        swapped_hits >= 6,
        "8x8 grid must hit swapped variant part 0 (got {swapped_hits}/64)"
    );
    assert_eq!(
        mismatches, 0,
        "0 mismatches required across 8x8 grid on swapped/hidden/remapped variant"
    );

    let freed = mirror.free_model(handle).expect("free");
    assert!(freed.0 > 0);
    assert_eq!(mirror.pool_used_bytes(), 0);
}

/// Plan 0085 Phase 2: hidden parts vanish from primary and sun-shadow rays, remapped emissive and
/// dull albedos render distinctly, and visible variant parts cast sun shadows on frame `0` after
/// `Frame::reset_history`.
#[test]
fn entity_variants_hide_remap_and_cast_sun_shadow_on_frame_zero() {
    use svet_render::settings::{EntitySunShadow, LightHooks, Lighting};
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
    use svet_render::test_support::FrameSetters;

    let Some((device, queue)) = device() else {
        return;
    };
    let (table, model, mut set, id, _) = variant_fixture();
    let world = half_rock_world(&table);
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    support::sync_now(&mut gpu, &world).expect("sync world");
    let (w, h) = (64u32, 64u32);
    let mut frame = Frame::new(&device, &queue, w, h);
    let fh = frame
        .entity_mirror_mut()
        .upload_model(&model, &table)
        .expect("upload");
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let sun_dir = Vec3::new(0.0, 0.5, 0.866_025_4).normalize().to_array();
    frame.set_sky(Some(Sky {
        altitude_zero_z: 32.0,
        ..Sky::new(body(sun_dir, [1.0; 3]), body([0.0, 0.0, -1.0], [0.0; 3]))
    }));
    frame.set_lighting(Lighting {
        exposure: svet_render::exposure::Exposure::Manual(1.0),
        lamp: false,
        lamp_bounce: false,
        filter: false,
        entity_sun_shadow: EntitySunShadow::Hard,
        ..Default::default()
    });
    frame.light_mut().set_light_hooks(LightHooks {
        key_no_jitter: true,
        sky_rays_off: true,
        ..Default::default()
    });
    let cam = Camera {
        position: Vec3::new(34.0, 12.0, 46.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.55,
        vfov: 1.0,
    };
    let mut render_variant = |var: u8| -> (Vec<[u16; 4]>, Vec<[u8; 4]>) {
        set.set_variant(id, var).expect("variant");
        frame.set_entities(&set, &[(id, fh)]);
        frame.reset_history();
        let light = LightSettings::default();
        frame.advance();
        let input = frame.params_for(&gpu, &[View::of_camera(&cam, [0, 0, w, h])], &cam, &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, &input, None);
        queue.submit([enc.finish()]);
        let info = svet_render::debug::read_rgba16u(
            &device,
            &queue,
            svet_render::debug::hit_records(&frame),
        );
        let rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());
        let px = rgba
            .chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
        (info, px)
    };

    let (info0, px0) = render_variant(0);
    let (info1, px1) = render_variant(1);
    let (info2, px2) = render_variant(2);

    let (mut right_v0, mut right_v1, mut right_unshadowed, mut left_shadowed) = (0, 0, 0, 0);
    let (mut v1_r, mut v1_n, mut v2_r, mut v2_n) = (0u64, 0u64, 0u64, 0u64);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let ent0 = (info0[i][3] & (HIT_FOUND | HIT_ENTITY)) == (HIT_FOUND | HIT_ENTITY);
            let ent1 = (info1[i][3] & (HIT_FOUND | HIT_ENTITY)) == (HIT_FOUND | HIT_ENTITY);
            let ent2 = (info2[i][3] & (HIT_FOUND | HIT_ENTITY)) == (HIT_FOUND | HIT_ENTITY);
            let lum0 = u32::from(px0[i][0]) + u32::from(px0[i][1]) + u32::from(px0[i][2]);
            let lum1 = u32::from(px1[i][0]) + u32::from(px1[i][1]) + u32::from(px1[i][2]);
            if x >= w / 2 {
                right_v0 += usize::from(ent0);
                right_v1 += usize::from(ent1);
                if !ent0 && !ent1 && (info0[i][3] & HIT_FOUND) != 0 && lum1 > lum0 + 40 {
                    right_unshadowed += 1;
                }
            } else {
                if ent1 {
                    v1_r += u64::from(px1[i][0]);
                    v1_n += 1;
                }
                if ent2 {
                    v2_r += u64::from(px2[i][0]);
                    v2_n += 1;
                }
                if !ent1 && (info1[i][3] & HIT_FOUND) != 0 && lum1 < 40 {
                    left_shadowed += 1;
                }
            }
        }
    }
    assert!(right_v0 >= 12, "base variant draws part 1 ({right_v0} px)");
    assert_eq!(right_v1, 0, "hidden part 1 vanishes from primary rays");
    assert!(
        right_unshadowed >= 8,
        "hidden part 1 vanishes from sun shadow ({right_unshadowed} px)"
    );
    assert!(
        left_shadowed >= 8,
        "visible swapped part 0 casts sun shadow on frame 0 ({left_shadowed} px)"
    );
    assert!(v1_n >= 12 && v2_n >= 12);
    assert!(
        v1_r / v1_n > v2_r / v2_n + 40,
        "emissive glow remap ({}) must outshine dull remap ({})",
        v1_r / v1_n,
        v2_r / v2_n
    );
}
