// Plan 0172 Phase 4 (ADR-0127): sparse `4^3`-block `VolumePool` (`< 25 %` of dense bytes on a
// hollow `64^3` frame), `512` bodies / `2048` parts (`12`-bit `rgba16uint` `hit_info` packing)
// matching hits, ADR-0074 outlines, `prev_world` motion vectors and ADR-0117 sun shadows
// bit-identically across slots `>= 1024` and generation bit flips.

/// A hollow `64^3` wireframe prefab (12 one-voxel edges of `m`), leaving 95.7 % of its `4^3`
/// blocks empty.
fn hollow_64_frame(m: MaterialId) -> Arc<Prefab> {
    Arc::new(Prefab::from_fn([64; 3], |[x, y, z]| {
        let on_x = x == 0 || x == 63;
        let on_y = y == 0 || y == 63;
        let on_z = z == 0 || z == 63;
        let edges = u8::from(on_x) + u8::from(on_y) + u8::from(on_z);
        (edges >= 2).then_some(m)
    }))
}

/// A 4-part sparse test model: part 0 is a hollow `16^3` cage (2x2x2 interior empty `4^3`
/// blocks, outer shell occupied) and parts 1..4 are `4^3` corner cubes, exercising both
/// empty-block skipping and multi-part instance runs.
fn sparse_four_part_model(m: MaterialId) -> Arc<Model> {
    let cage = Arc::new(Prefab::from_fn([16; 3], |[x, y, z]| {
        let shell = !(2..14).contains(&x) || !(2..14).contains(&y) || !(2..14).contains(&z);
        shell.then_some(m)
    }));
    let corner = Arc::new(Prefab::new([4; 3], vec![m; 64], None));
    let parts = vec![
        Part {
            volume: cage,
            parent: None,
            pivot: [8 * 256; 3],
            detail: 2,
            coarse: 1,
        },
        Part {
            volume: corner.clone(),
            parent: Some(0),
            pivot: [2 * 256; 3],
            detail: 1,
            coarse: 1,
        },
        Part {
            volume: corner.clone(),
            parent: Some(0),
            pivot: [2 * 256; 3],
            detail: 1,
            coarse: 1,
        },
        Part {
            volume: corner,
            parent: Some(0),
            pivot: [2 * 256; 3],
            detail: 1,
            coarse: 1,
        },
    ];
    Arc::new(Model::new(parts).expect("4 parts"))
}

fn posed_four_part(model: &Model, at: [f32; 3], q: Quat) -> Pose {
    let mut pose = posed(model, at, q);
    pose.parts[1].t = [-5 * 256, 0, 0];
    pose.parts[2].t = [5 * 256, 0, 0];
    pose.parts[3].t = [0, 0, 5 * 256];
    pose
}

struct SparseRefRender {
    pos: Vec<[f32; 4]>,
    rec: Vec<[u16; 4]>,
    disp_0: Vec<u8>,
    disp_1: Vec<u8>,
    dir: Vec<f32>,
}

fn assert_hollow_64_sparse_budget(rig: &mut Rig, red: MaterialId) {
    assert_eq!(
        svet_render::debug::hit_records(&rig.frame).format(),
        svet_render::wgpu::TextureFormat::Rgba16Uint
    );
    let frame_prefab = hollow_64_frame(red);
    let dense_64_bytes: u64 = 296_480;
    let sparse_64_bytes = EntityMirror::volume_bytes(&frame_prefab);
    assert!(
        sparse_64_bytes * 4 < dense_64_bytes,
        "hollow 64^3 frame took {sparse_64_bytes} B (dense {dense_64_bytes} B)"
    );
    let frame_model = Arc::new(
        Model::new(vec![Part {
            volume: frame_prefab,
            parent: None,
            pivot: [32 * 256; 3],
            detail: 1,
            coarse: 1,
        }])
        .expect("1 part"),
    );
    let h_frame = rig
        .frame
        .entity_mirror_mut()
        .upload_model(&frame_model, &rig.world.materials())
        .expect("hollow 64^3 fits");
    assert_eq!(rig.frame.entity_mirror().pool_used_bytes(), sparse_64_bytes);
    rig.frame
        .entity_mirror_mut()
        .free_model(h_frame)
        .expect("frees");
    assert_eq!(rig.frame.entity_mirror().pool_used_bytes(), 0);
}

fn render_sparse_reference(
    rig: &mut Rig,
    model: &Arc<Model>,
    camera: &Camera,
    mark: svet_render::Mark,
    hero_pose_0: &Pose,
    hero_pose_1: &Pose,
) -> SparseRefRender {
    let h_ref = rig
        .frame
        .entity_mirror_mut()
        .upload_model(model, &rig.world.materials())
        .expect("model fits");
    let mut set_ref = EntitySet::new();
    let hero_ref = set_ref
        .insert(model.clone(), hero_pose_0.clone())
        .expect("fits");
    let list_ref = vec![(hero_ref, h_ref)];
    rig.frame
        .entity_mirror_mut()
        .set_marks(&[(hero_ref, mark)]);
    rig.frame.set_entities(&set_ref, &list_ref);
    rig.frame.reset_history();
    rig.frame.set_frame_index(0);
    rig.step(camera);

    let pos = svet_render::debug::read_float(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_positions(&rig.frame),
    );
    let rec = svet_render::debug::read_rgba16u(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_records(&rig.frame),
    );
    let disp_0 = rig.display();
    let dir = direct(rig);

    set_ref
        .set_pose(hero_ref, hero_pose_1.clone())
        .expect("fits");
    rig.frame.set_entities(&set_ref, &list_ref);
    rig.step(camera);
    SparseRefRender {
        pos,
        rec,
        disp_0,
        disp_1: rig.display(),
        dir,
    }
}

fn assert_high_slot_matches_reference(rig: &Rig, r: &SparseRefRender) {
    let pos_many = svet_render::debug::read_float(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_positions(&rig.frame),
    );
    let rec_many = svet_render::debug::read_rgba16u(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_records(&rig.frame),
    );
    let mut hero_pixels = 0usize;
    for i in 0..pos_many.len() {
        assert_eq!(
            pos_many[i].map(f32::to_bits),
            r.pos[i].map(f32::to_bits),
            "hit_pos mismatch at pixel {i}"
        );
        assert_eq!(
            &rec_many[i][..3],
            &r.rec[i][..3],
            "hit normal/material mismatch at pixel {i}"
        );
        if let Some(inst_ref) = instance_at(&r.rec, i) {
            let inst_many = instance_at(&rec_many, i).expect("entity hit in 300-body render");
            assert_eq!(inst_many, 1196 + inst_ref, "high-slot instance at pixel {i}");
            // Slot >= 1024 sets bit 3 of `info.w` (`HIT_AXIS_SHIFT`), while gen bit 0 is 0.
            assert_ne!(rec_many[i][3] & (1 << 3), 0);
            hero_pixels += 1;
        } else {
            assert_eq!(rec_many[i][3], r.rec[i][3], "world flags mismatch at {i}");
        }
    }
    assert!(
        hero_pixels > 50,
        "expected hero pixels on screen, got {hero_pixels}"
    );
    assert_eq!(
        rig.display(),
        r.disp_0,
        "ADR-0074 outline/tint + sunlit display differs at high slots >= 1024"
    );
    let dir_many = direct(rig);
    assert_eq!(
        dir_many.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        r.dir.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        "ADR-0117 sun shadow direct luminance differs at 300 sparse bodies"
    );
    let shadowed_floor = pos_many
        .iter()
        .enumerate()
        .filter(|&(i, p)| {
            rec_many[i][3] & 1 != 0
                && rec_many[i][3] & 32 == 0
                && (p[2] - 2.0).abs() < 0.05
                && dir_many[i] < 0.05
        })
        .count();
    assert!(
        shadowed_floor > 20,
        "expected ADR-0117 sun shadow on floor, got {shadowed_floor} dark floor pixels"
    );
}

/// Plan 0172 Phase 4 done-when:
/// - `hit_info` stays `Rgba16Uint`;
/// - a hollow `64^3` frame allocates `< 25 %` of dense `VolumePool` bytes (`296_480 B`);
/// - `300` posed sparse bodies (`> 64` bodies, `1200 > 512` parts, with the hero body occupying
///   slots `1196..1200 >= 1024`) match a single-body slot-0 reference bit-identically on
///   primary hits, ADR-0074 outlines/tints, `prev_world` motion vectors and ADR-0117 sun
///   shadows, and flip bit 11 (generation bit in `info.w` bit 4) on slot reuse.
#[test]
fn sparse_300_bodies_match_reference_hits_outlines_motion_and_sun_shadows() {
    let Some((mut rig, red)) =
        sun_rig(|l| l.entity_sun_shadow = svet_render::settings::EntitySunShadow::Hard)
    else {
        return;
    };
    assert_hollow_64_sparse_budget(&mut rig, red);

    let model = sparse_four_part_model(red);
    let camera = Camera {
        position: [34.0, 32.0, 18.0].into(),
        yaw: 0.0,
        pitch: -0.22,
        vfov: 1.1,
    };
    let mark = svet_render::Mark {
        color: svet_render::entities::MARK_COLORS[0],
        outline: true,
        tint: 0.35,
    };
    let hero_pose_0 = posed_four_part(&model, SUN_BLOCK, Quat::IDENTITY);
    let moved_pos = [SUN_BLOCK[0] + 2.0, SUN_BLOCK[1] + 1.0, SUN_BLOCK[2]];
    let hero_pose_1 = posed_four_part(&model, moved_pos, Quat::IDENTITY);

    let ref_render =
        render_sparse_reference(&mut rig, &model, &camera, mark, &hero_pose_0, &hero_pose_1);

    // Fresh EntityMirror on the same device/frame with 300 posed 4-part sparse bodies
    // (300 > 64 bodies, 1200 > 512 parts; hero occupies slots 1196..1200 >= 1024).
    rig.frame.set_entity_mirror(EntityMirror::new(
        &rig.device,
        &rig.queue,
        svet_render::settings::BuildSettings::DEFAULT_ENTITY_POOL_BYTES,
    ));
    let h_many = rig
        .frame
        .entity_mirror_mut()
        .upload_model(&model, &rig.world.materials())
        .expect("model fits");
    let mut set_many = EntitySet::new();
    let mut list_many = Vec::with_capacity(300);
    for i in 0..299u32 {
        let gx = (i % 15) as f32;
        let gy = (i / 15) as f32;
        let p = posed_four_part(
            &model,
            [-200.0 - gx * 12.0, -200.0 - gy * 12.0, 12.0],
            Quat::IDENTITY,
        );
        let id = set_many.insert(model.clone(), p).expect("fits");
        list_many.push((id, h_many));
    }
    let hero_many = set_many
        .insert(model.clone(), hero_pose_0)
        .expect("fits");
    list_many.push((hero_many, h_many));

    rig.frame
        .entity_mirror_mut()
        .set_marks(&[(hero_many, mark)]);
    rig.frame.set_entities(&set_many, &list_many);
    assert_eq!(rig.frame.entity_mirror().entities_drawn(), 300);
    assert_eq!(rig.frame.entity_mirror().parts_drawn(), 1200);
    assert_eq!(rig.frame.entity_mirror().entities_over_cap(), 0);
    assert_eq!(
        rig.frame.entity_mirror().instances().run_of(hero_many),
        Some((1196, 4))
    );
    rig.frame.reset_history();
    rig.frame.set_frame_index(0);
    rig.step(&camera);
    assert_high_slot_matches_reference(&rig, &ref_render);

    // `prev_world` motion vectors on moving high-slot body match reference bit-identically.
    set_many.set_pose(hero_many, hero_pose_1).expect("fits");
    rig.frame.set_entities(&set_many, &list_many);
    rig.step(&camera);
    assert_eq!(
        rig.display(),
        ref_render.disp_1,
        "prev_world motion vector / temporal reprojection differs at slot >= 1024"
    );

    // Reuse slot >= 1024 on the next frame: generation bit flips to 1 (bit 4 of `info.w`
    // set alongside bit 3 for slot bit 10).
    set_many.remove(hero_many);
    list_many.pop();
    let replacement = set_many
        .insert(
            model.clone(),
            posed_four_part(&model, SUN_BLOCK, Quat::IDENTITY),
        )
        .expect("fits");
    list_many.push((replacement, h_many));
    rig.frame.set_entities(&set_many, &list_many);
    assert_eq!(
        rig.frame
            .entity_mirror()
            .instances()
            .run_of(replacement),
        Some((1196, 4))
    );
    rig.step(&camera);
    let rec_reused = svet_render::debug::read_rgba16u(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_records(&rig.frame),
    );
    let gen_flipped = rec_reused
        .iter()
        .enumerate()
        .filter(|&(i, r)| {
            instance_at(&rec_reused, i)
                .is_some_and(|inst| (inst & 2047) >= 1196 && (inst >> 11) == 1)
                && (r[3] & (3 << 3)) == (3 << 3)
        })
        .count();
    assert!(
        gen_flipped > 50,
        "expected reused high-slot pixels with both bit 3 (slot>=1024) and bit 4 (gen=1) set, got {gen_flipped}"
    );
}
