// Plan 0163 Phase 2 GPU tests (ADR-0123): 28-part per-part AABB culling and socketed child
// entity hits, outlines (ADR-0074) and sun shadows (ADR-0117), included by `gpu_entities.rs`.

const CW: u32 = 128;
const CH: u32 = 72;

fn cull_pixel_of(c: &Camera, p: [f32; 3]) -> usize {
    let (f, r, u) = c.basis();
    let d = Vec3::from(p) - c.position;
    let z = d.dot(f);
    let t = (c.vfov * 0.5).tan();
    let a = CW as f32 / CH as f32;
    let x = d.dot(r) / z / (t * a);
    let y = d.dot(u) / z / t;
    let px = ((x + 1.0) * 0.5 * CW as f32) as usize;
    let py = ((1.0 - y) * 0.5 * CH as f32) as usize;
    py * CW as usize + px
}

fn cull_pixel_dir(c: &Camera, i: usize) -> Vec3 {
    let (f, r, u) = c.basis();
    let t = (c.vfov * 0.5).tan();
    let a = CW as f32 / CH as f32;
    let (px, py) = ((i % CW as usize) as f32, (i / CW as usize) as f32);
    let nx = (px + 0.5) / CW as f32 * 2.0 - 1.0;
    let ny = (py + 0.5) / CH as f32 * 2.0 - 1.0;
    (f + r * (nx * t * a) - u * (ny * t)).normalize()
}

fn cull_sun_rig() -> Option<(Rig, MaterialId)> {
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
    let (t, red) = table();
    let floor = svet_world::FnSource(|p: [i32; 3]| if p[2] < 2 { ROCK } else { svet_world::AIR });
    let (writer, _residency) =
        World::generate(ChunkExtent::new([0, 0, 0], [2, 1, 1]), &floor, &t).into_writer();
    let mut rig = rig_on(writer, [CW, CH], None)?;
    rig.frame.set_lighting(svet_render::settings::Lighting {
        filter: false,
        ..support::lights::box_lighting()
    });
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    rig.frame.set_sky(Some(Sky {
        altitude_zero_z: 2.0,
        ..Sky::new(body(SUN, [1.0; 3]), body([0.0, 0.0, -1.0], [0.0; 3]))
    }));
    rig.frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            key_no_jitter: true,
            sky_rays_off: true,
            ..Default::default()
        });
    Some((rig, red))
}

/// Builds a 28-part articulated model with spread limbs so rays entering its leaf box intersect
/// only a small fraction of parts, plus a rest pose centred at `root`.
fn twenty_eight_part_rig(
    m_body: MaterialId,
    m_limb: MaterialId,
    root: [f32; 3],
) -> (Arc<Model>, Pose) {
    let core = Arc::new(Prefab::new([4, 4, 4], vec![m_body; 64], None));
    let limb = Arc::new(Prefab::new([2, 2, 2], vec![m_limb; 8], None));
    let mut parts = Vec::with_capacity(28);
    parts.push(Part {
        volume: core,
        parent: None,
        pivot: [2 * 256; 3],
        detail: 1,
        coarse: 1,
    });
    for _i in 1..28u8 {
        parts.push(Part {
            volume: limb.clone(),
            parent: Some(0),
            pivot: [256; 3],
            detail: 1,
            coarse: 1,
        });
    }
    let model = Arc::new(Model::new(parts).expect("28 parts"));
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3(root.map(|v| (v * 256.0).round() as i64));
    for (i, pp) in pose.parts.iter_mut().enumerate().skip(1) {
        let idx = (i as i32) - 1;
        let col = (idx % 5) - 2;
        let row = ((idx / 5) % 3) - 1;
        let tier = idx / 15;
        pp.t = [col * 4 * 256, row * 5 * 256, (tier * 5 - 2) * 256];
        pp.q = entities::turn(i % 3, 0.25 * (i as f32 % 4.0));
    }
    (model, pose)
}

/// CPU slab test matching `entity.wgsl::entity_hits_box` (`o + d t` through `[lo, hi]`).
fn aabb_hits(o: [f32; 3], d: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> bool {
    let mut t0 = f32::NEG_INFINITY;
    let mut t1 = f32::INFINITY;
    for k in 0..3 {
        if d[k] == 0.0 {
            if o[k] < lo[k] || o[k] > hi[k] {
                return false;
            }
            continue;
        }
        let inv = 1.0 / d[k];
        let a = (lo[k] - o[k]) * inv;
        let b = (hi[k] - o[k]) * inv;
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
    }
    t0 <= t1 && t1 >= 0.0
}

fn assert_part_aabb_skip_rate(rig: &Rig, camera: &Camera, parent_id: EntityId) -> u16 {
    let (p_first, p_count) = rig
        .frame
        .entity_mirror()
        .instances()
        .run_of(parent_id)
        .unwrap();
    assert_eq!(p_count, 28);
    let leaf_box = rig
        .frame
        .entity_mirror()
        .instances()
        .leaves()
        .find(|&(_, f, _)| f == u32::from(p_first))
        .expect("parent leaf")
        .0;
    let leaf_ext = [0, 1, 2].map(|a| (leaf_box[1][a] - leaf_box[0][a]) * (1.0 / 65535.0));
    let inst_words = rig.frame.entity_mirror().instances().instance_words();
    let part_boxes: Vec<[[f32; 3]; 2]> = (0..28usize)
        .map(|k| {
            let base = (usize::from(p_first) + k) * 32;
            let mut b = [[0.0f32; 3]; 2];
            for a in 0..3 {
                let w = inst_words[base + 29 + a];
                b[0][a] = leaf_box[0][a] + leaf_ext[a] * (w & 0xFFFF) as f32;
                b[1][a] = leaf_box[0][a] + leaf_ext[a] * (w >> 16) as f32;
            }
            b
        })
        .collect();
    let (mut leaf_rays, mut part_tests, mut part_skips) = (0usize, 0usize, 0usize);
    let cam_o = camera.position.to_array();
    for i in 0..(CW * CH) as usize {
        let d = cull_pixel_dir(camera, i).to_array();
        if aabb_hits(cam_o, d, leaf_box[0], leaf_box[1]) {
            leaf_rays += 1;
            for b in &part_boxes {
                part_tests += 1;
                if !aabb_hits(cam_o, d, b[0], b[1]) {
                    part_skips += 1;
                }
            }
        }
    }
    let skip_rate = part_skips as f32 / part_tests.max(1) as f32;
    println!(
        "28-part AABB cull: {leaf_rays} leaf rays, {part_skips}/{part_tests} part transforms skipped ({:.1}%)",
        skip_rate * 100.0
    );
    assert!(leaf_rays > 200, "too few leaf rays: {leaf_rays}");
    assert!(
        skip_rate > 0.80,
        "expected >80% part transform skips, got {:.1}%",
        skip_rate * 100.0
    );
    p_first
}

fn assert_entity_outlines(
    culled_rec: &[[u16; 4]],
    culled_img: &[u8],
    p_first: u16,
    c_first: u16,
    blue_color: [f32; 3],
    orange_color: [f32; 3],
) {
    let mut parent_parts_hit = [false; 28];
    let mut child_pixels = 0usize;
    let mut parent_pixels = 0usize;
    for i in 0..culled_rec.len() {
        if let Some(inst) = instance_at(culled_rec, i) {
            let slot = inst & 511;
            if slot >= p_first && slot < p_first + 28 {
                parent_parts_hit[usize::from(slot - p_first)] = true;
                parent_pixels += 1;
            } else if slot == c_first {
                child_pixels += 1;
            }
        }
    }
    let distinct_parts = parent_parts_hit.iter().filter(|&&v| v).count();
    println!(
        "culled render: {parent_pixels} parent px ({distinct_parts}/28 parts), {child_pixels} socketed child px"
    );
    assert!(distinct_parts >= 18, "only {distinct_parts} parts visible");
    assert!(
        child_pixels >= 16,
        "only {child_pixels} child pixels visible"
    );

    let blue_u = unorm(blue_color);
    let orange_u = unorm(orange_color);
    let is_near_color = |px: [u8; 3], want: [u8; 3]| (0..3).all(|k| px[k].abs_diff(want[k]) <= 24);
    let (mut blue_edge_px, mut orange_edge_px) = (0usize, 0usize);
    for y in 1..CH as usize - 1 {
        for x in 1..CW as usize - 1 {
            let i = y * CW as usize + x;
            let Some(inst) = instance_at(culled_rec, i) else {
                continue;
            };
            let slot = inst & 511;
            let is_parent = slot >= p_first && slot < p_first + 28;
            let is_child = slot == c_first;
            let nbs = [i - 1, i + 1, i - CW as usize, i + CW as usize];
            let on_boundary = nbs.iter().any(|&j| {
                let ns = instance_at(culled_rec, j).map(|v| v & 511);
                if is_parent {
                    !ns.is_some_and(|s| s >= p_first && s < p_first + 28)
                } else {
                    ns != Some(c_first)
                }
            });
            if on_boundary {
                let c = rgb(culled_img, i);
                if is_parent && is_near_color(c, blue_u) {
                    blue_edge_px += 1;
                } else if is_child && is_near_color(c, orange_u) {
                    orange_edge_px += 1;
                }
            }
        }
    }
    println!(
        "outlines: {blue_edge_px} blue parent edge px, {orange_edge_px} orange child edge px"
    );
    assert!(
        blue_edge_px >= 20,
        "parent blue outline missing: {blue_edge_px}"
    );
    assert!(
        orange_edge_px >= 8,
        "child orange outline missing: {orange_edge_px}"
    );
}

fn build_unculled_reference(
    rig: &mut Rig,
    parent_model: &Model,
    parent_pose: &Pose,
    child_model: &Arc<Model>,
    resolved_child_pose: Pose,
    h_child: ModelHandle,
) -> (EntitySet, Vec<(EntityId, ModelHandle)>, EntityId) {
    let mut ref_set = EntitySet::new();
    let mut ref_list = Vec::with_capacity(29);
    let parent_parts = parent_model.parts();
    for (k, p) in parent_parts.iter().enumerate() {
        let mut solo_part = p.clone();
        solo_part.parent = None;
        let sm = Arc::new(Model::new(vec![solo_part]).expect("1 part"));
        let h = rig
            .frame
            .entity_mirror_mut()
            .upload_model(&sm, &rig.world.materials())
            .expect("pool room");
        let mut ancestors = Vec::new();
        let mut cur = parent_parts[k].parent;
        while let Some(par) = cur {
            ancestors.push(usize::from(par));
            cur = parent_parts[usize::from(par)].parent;
        }
        let mut par_q = parent_pose.root_q.normalized();
        let mut par_p = parent_pose.root.0;
        for &idx in ancestors.iter().rev() {
            let off = par_q.rotate_vector(parent_pose.parts[idx].t.map(i64::from));
            par_p = [0, 1, 2].map(|a| par_p[a] + off[a]);
            par_q = par_q * parent_pose.parts[idx].q;
        }
        let mut sp = Pose::rest(&sm);
        sp.root = Fixed3(par_p);
        sp.root_q = par_q;
        sp.parts[0] = parent_pose.parts[k];
        let eid = ref_set.insert(sm, sp).expect("fits");
        ref_list.push((eid, h));
    }
    let r_child = ref_set
        .insert(child_model.clone(), resolved_child_pose)
        .expect("fits");
    ref_list.push((r_child, h_child));
    (ref_set, ref_list, r_child)
}

struct FrameSnapshot {
    sun: Vec<f32>,
    pos: Vec<[f32; 4]>,
    rec: Vec<[u16; 4]>,
    img: Vec<u8>,
}

fn capture_snapshot(rig: &mut Rig, camera: &Camera) -> FrameSnapshot {
    rig.frame.reset_history();
    rig.frame.set_frame_index(0);
    rig.step(camera);
    FrameSnapshot {
        sun: direct_acc(&rig.device, &rig.queue, &rig.frame),
        pos: svet_render::debug::read_rgba32f(
            &rig.device,
            &rig.queue,
            svet_render::debug::hit_positions(&rig.frame),
        ),
        rec: svet_render::debug::read_rgba16u(
            &rig.device,
            &rig.queue,
            svet_render::debug::hit_records(&rig.frame),
        ),
        img: rig.display(),
    }
}

fn assert_culled_matches_reference(
    culled: &FrameSnapshot,
    reference: &FrameSnapshot,
    rc_first: u16,
) {
    let mut shadow_pixels = 0usize;
    for i in 0..culled.rec.len() {
        assert_eq!(
            culled.rec[i][3] & 33,
            reference.rec[i][3] & 33,
            "pixel {i}: hit/entity flag mismatch"
        );
        assert_eq!(
            culled.rec[i][2], reference.rec[i][2],
            "pixel {i}: material mismatch"
        );
        assert_eq!(
            culled.rec[i][0], reference.rec[i][0],
            "pixel {i}: normal x mismatch"
        );
        assert_eq!(
            culled.rec[i][1], reference.rec[i][1],
            "pixel {i}: normal y mismatch"
        );
        assert!(
            (culled.pos[i][3] - reference.pos[i][3]).abs() <= 1e-4,
            "pixel {i}: hit t {} vs {}",
            culled.pos[i][3],
            reference.pos[i][3]
        );
        assert_eq!(
            culled.sun[i].to_bits(),
            reference.sun[i].to_bits(),
            "pixel {i}: sun shadow mismatch {} vs {}",
            culled.sun[i],
            reference.sun[i]
        );
        if world_hit(&culled.rec[i])
            && on_floor([culled.pos[i][0], culled.pos[i][1], culled.pos[i][2]])
            && culled.sun[i] == 0.0
        {
            shadow_pixels += 1;
        }
        if instance_at(&reference.rec, i).map(|v| v & 511) == Some(rc_first) {
            assert_eq!(
                rgb(&culled.img, i),
                rgb(&reference.img, i),
                "pixel {i}: socketed child pixel/outline mismatch"
            );
        }
    }
    println!("identical hits/shadows verified: {shadow_pixels} shadowed floor pixels");
    assert!(
        shadow_pixels >= 60,
        "expected >= 60 shadowed floor px, got {shadow_pixels}"
    );
}

/// Plan 0163 Phase 2 done-when: in `gpu_entities`, a 28-part model and a socketed child entity
/// render identical hits, outlines (`ADR-0074`) and sun shadows (`ADR-0117`) to an unculled
/// 29-single-part reference while skipping non-intersected part transforms, and rotating the
/// parent limb moves the socketed child's hits and sun shadow in lockstep with `EntitySet::raycast`.
#[test]
fn twenty_eight_part_and_socket_match_unculled_hits_outlines_and_sun_shadows() {
    use svet_entity::{PartPose, Socket};
    use svet_render::Mark;

    let Some((mut rig, red)) = cull_sun_rig() else {
        return;
    };
    let camera = Camera {
        position: [30.0, 32.0, 18.0].into(),
        yaw: 0.0,
        pitch: -0.25,
        vfov: 1.2,
    };
    let (parent_model, mut parent_pose) = twenty_eight_part_rig(ROCK, red, [62.0, 32.0, 12.0]);
    let child_model = block([4, 4, 4], red, 1);

    let h_parent = rig
        .frame
        .entity_mirror_mut()
        .upload_model(&parent_model, &rig.world.materials())
        .expect("pool room");
    let h_child = rig
        .frame
        .entity_mirror_mut()
        .upload_model(&child_model, &rig.world.materials())
        .expect("pool room");

    let mut set = EntitySet::new();
    let parent_id = set
        .insert(parent_model.clone(), parent_pose.clone())
        .expect("fits");
    let child_id = set
        .insert(child_model.clone(), Pose::rest(&child_model))
        .expect("fits");
    set.set_socket(
        child_id,
        Some(Socket {
            parent: parent_id,
            part: 27,
            local: PartPose {
                t: [0, 0, 5 * 256],
                q: Quat::IDENTITY,
                ..PartPose::default()
            },
        }),
    )
    .expect("socket");

    let blue_mark = Mark {
        color: [0.35, 0.65, 1.0],
        outline: true,
        tint: 0.0,
    };
    let orange_mark = Mark {
        color: [1.0, 0.55, 0.15],
        outline: true,
        tint: 0.0,
    };
    let list = vec![(parent_id, h_parent), (child_id, h_child)];
    rig.frame.set_entities(&set, &list);
    rig.frame
        .entity_mirror_mut()
        .set_marks(&[(parent_id, blue_mark), (child_id, orange_mark)]);

    let p_first = assert_part_aabb_skip_rate(&rig, &camera, parent_id);
    let (c_first, _) = rig
        .frame
        .entity_mirror()
        .instances()
        .run_of(child_id)
        .unwrap();
    let culled = capture_snapshot(&mut rig, &camera);
    assert_entity_outlines(
        &culled.rec,
        &culled.img,
        p_first,
        c_first,
        blue_mark.color,
        orange_mark.color,
    );

    let resolved_child_pose = set.get(child_id).unwrap().1.clone();
    let (ref_set, ref_list, r_child) = build_unculled_reference(
        &mut rig,
        &parent_model,
        &parent_pose,
        &child_model,
        resolved_child_pose,
        h_child,
    );
    rig.frame.set_entities(&ref_set, &ref_list);
    rig.frame
        .entity_mirror_mut()
        .set_marks(&[(r_child, orange_mark)]);
    let reference = capture_snapshot(&mut rig, &camera);
    let (rc_first, _) = rig
        .frame
        .entity_mirror()
        .instances()
        .run_of(r_child)
        .unwrap();
    assert_culled_matches_reference(&culled, &reference, rc_first);

    // Rotate parent limb 27 by 45 degrees about x and verify socketed child moves cleanly in
    // unobstructed view in both GPU and CPU raycasts, shifting its sun shadow.
    parent_pose.parts[27].q = entities::turn(0, std::f32::consts::FRAC_PI_4);
    set.set_pose(parent_id, parent_pose).expect("fits");
    rig.frame.set_entities(&set, &list);
    rig.frame
        .entity_mirror_mut()
        .set_marks(&[(parent_id, blue_mark), (child_id, orange_mark)]);
    rig.step(&camera);
    let moved_sun = direct_acc(&rig.device, &rig.queue, &rig.frame);
    let moved_rec = svet_render::debug::read_rgba16u(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_records(&rig.frame),
    );
    let (new_c_first, _) = rig
        .frame
        .entity_mirror()
        .instances()
        .run_of(child_id)
        .unwrap();
    let new_child_root = set
        .get(child_id)
        .unwrap()
        .1
        .root
        .0
        .map(|v| v as f32 / 256.0);
    let probe_pt = [new_child_root[0], new_child_root[1], new_child_root[2] + 1.0];
    let probe_px = cull_pixel_of(&camera, probe_pt);
    assert_eq!(
        instance_at(&moved_rec, probe_px).map(|v| v & 511),
        Some(new_c_first),
        "rotated socketed child not hit at {probe_pt:?}"
    );
    let cpu_origin = Fixed3(
        camera
            .position
            .to_array()
            .map(|v| (v * 256.0).round() as i64),
    );
    let cpu_dir = cull_pixel_dir(&camera, probe_px)
        .to_array()
        .map(|v| (v * 4096.0).round() as i64);
    let cpu_hit = set.raycast(cpu_origin, cpu_dir, 1 << 20).expect("cpu hit");
    assert_eq!(
        cpu_hit.entity, child_id,
        "CPU raycast agrees on rotated socketed child"
    );
    assert_ne!(
        moved_sun, culled.sun,
        "rotating parent limb with socketed child must move the sun shadow"
    );
}
