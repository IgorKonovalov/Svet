// `gpu_bake`'s glass pane tests (a pane over a lit block: no brightening, the filter by path
// length), included by `gpu_bake.rs` (kept apart for the file-size cap).

/// A pane of opacity 0.6 and a dark albedo, one voxel thick, 2.5 voxels ahead of
/// [`small_box`]'s eye, over the block lit by its ore plate: with the lamp off (the headlamp's
/// parameters set, as the window's frames pass them), every pixel and channel reads no brighter
/// than the larger of the block alone and the pane drawn opaque (its own lit face). One rig: the
/// block alone, then the pane dug in as translucent glass, then the same box's glass replaced by its
/// opaque twin, each dig re-baking its ring as the window's frame does.
#[test]
fn a_glass_pane_does_not_brighten_what_it_covers() {
    let mut t = cave_table();
    let rock = t.get(ROCK).expect("rock").clone();
    for translucent in [true, false] {
        let flags = if translucent {
            rock.flags | svet_world::MaterialFlags::TRANSLUCENT
        } else {
            rock.flags
        };
        t.push(svet_world::Material {
            name: format!("pane {}", if translucent { "glass" } else { "opaque" }),
            albedo: [0.10, 0.10, 0.14],
            emission: [0.0; 3],
            opacity: 0.6,
            flags,
            ..rock.clone()
        });
    }
    let (glass_id, opaque_id) = (
        (t.len() - 2) as svet_world::MaterialId,
        (t.len() - 1) as svet_world::MaterialId,
    );
    let (_, camera) = small_box();
    let (mut writer, _residency) = air_world([2, 2, 2], &t).into_writer();
    fill(&mut writer, [40, 40, 40], [56, 56, 56], ROCK);
    fill(&mut writer, [42, 42, 72], [54, 54, 74], ORE);
    let Some(mut rig) = rig_on(writer, [64, 36], None) else {
        return;
    };
    let settings = test_counts(1024);
    rig.bake(&settings);
    let frame_of = |rig: &mut Rig, name: &str| -> (Vec<u8>, usize) {
        for _ in 0..16 {
            rig.step(&camera);
        }
        let info = debug::read_rgba16u(&rig.device, &rig.queue, debug::hit_records(&rig.frame));
        let covered = info.iter().filter(|r| r[3] & 4 != 0).count();
        println!("{name}: {covered} pixels behind a translucent voxel");
        (rig.display(), covered)
    };
    let pane = |mode: Mode| {
        EditOp::box_(
            Fixed3([33, 16, 40].map(|v: i64| v * FIXED_ONE)),
            Fixed3([34, 72, 80].map(|v: i64| v * FIXED_ONE)),
            mode,
        )
    };
    let (wall, _) = frame_of(&mut rig, "the block alone");
    rig.dig(&pane(Mode::Fill(glass_id)), &settings);
    let (glass, covered) = frame_of(&mut rig, "the glass pane");
    rig.dig(
        &pane(Mode::Replace {
            from: glass_id,
            to: opaque_id,
        }),
        &settings,
    );
    let (opaque, _) = frame_of(&mut rig, "the opaque pane");
    assert!(covered > 1000, "{covered} pixels behind the pane");
    let lit = wall.chunks(4).filter(|p| p[..3] != [0, 0, 0]).count();
    assert!(lit > 100, "{lit} lit pixels of the block alone");
    let mut over = 0;
    let mut first = None;
    for (i, ((g, w), o)) in glass
        .chunks(4)
        .zip(wall.chunks(4))
        .zip(opaque.chunks(4))
        .enumerate()
    {
        for k in 0..3 {
            if g[k] > w[k].max(o[k]) {
                over += 1;
                first.get_or_insert((i, k, g[k], w[k], o[k]));
            }
        }
    }
    assert_eq!(
        over, 0,
        "channels brighter behind the pane than the block alone and the pane's own face; the first (pixel, channel, pane, block, own face): {first:?}"
    );
}

/// The composite's radiance of each pixel's hit before the display and before any translucent
/// solid in front of it (pre-exposed): `albedo * E / PI` plus the emission at exposure `ex`, `E`
/// the irradiance the composite reads (the filter's rgb, or with the filter off the light pass's
/// rgb plus its lamp's white). 0 on a miss.
fn hit_radiance(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &Frame,
    mats: &MaterialTable,
    ex: f32,
) -> Vec<[f32; 3]> {
    let filter = frame.lighting().filter;
    let info = debug::read_rgba16u(device, queue, debug::hit_records(frame));
    let lit_tex = if filter {
        debug::filtered(frame)
    } else {
        debug::irradiance(frame)
    };
    let lit = debug::read_float(device, queue, lit_tex);
    info.iter()
        .zip(&lit)
        .map(|(r, l)| {
            if r[3] & 1 == 0 {
                return [0.0; 3];
            }
            let m = mats.get(r[2]).expect("a material");
            let s = frame.emission_scale(r[2]);
            let w = if filter { 0.0 } else { l[3] };
            [0, 1, 2]
                .map(|k| m.albedo[k] * (l[k] + w) / std::f32::consts::PI + m.emission[k] * s * ex)
        })
        .collect()
}

/// `common.wgsl::hash_u32`: per-voxel antique glass density hash (`hit.wgsl`).
fn hash_u32(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h
}

/// `hit.wgsl::translucent_march`'s per-voxel antique glass density multiplier in shaded view.
fn antique_scale(v: [i32; 3]) -> f64 {
    let hv = hash_u32((v[0] as u32) ^ hash_u32((v[1] as u32) ^ hash_u32(v[2] as u32)));
    0.84 + (1.18 - 0.84) * (f64::from(hv >> 8) / 16_777_216.0)
}

/// The geometric length `L` and shaded antique-weighted length `eff_L` of `o + d s`,
/// `0 <= s < s_end`, inside the boxes `[min, max)` (disjoint).
fn path_in_boxes(
    o: [f64; 3],
    d: [f64; 3],
    s_end: f64,
    boxes: &[([i32; 3], [i32; 3])],
) -> (f64, f64) {
    let mut sum = 0.0;
    let mut eff = 0.0;
    for (min, max) in boxes {
        let (mut a, mut b) = (0.0f64, s_end);
        for k in 0..3 {
            let (lo, hi) = (f64::from(min[k]), f64::from(max[k]));
            if d[k] == 0.0 {
                if o[k] < lo || o[k] >= hi {
                    b = a;
                }
                continue;
            }
            let (p, q) = ((lo - o[k]) / d[k], (hi - o[k]) / d[k]);
            a = a.max(p.min(q));
            b = b.min(p.max(q));
        }
        if b <= a {
            continue;
        }
        sum += b - a;
        let mut cuts = vec![a, b];
        for k in 0..3 {
            if d[k] == 0.0 {
                continue;
            }
            for plane in (min[k] + 1)..max[k] {
                let s = (f64::from(plane) - o[k]) / d[k];
                if s > a && s < b {
                    cuts.push(s);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        for w in cuts.windows(2) {
            let seg = w[1] - w[0];
            if seg <= 0.0 {
                continue;
            }
            let mid = 0.5 * (w[0] + w[1]);
            let v =
                [0, 1, 2].map(|k| ((o[k] + d[k] * mid).floor() as i32).clamp(min[k], max[k] - 1));
            eff += seg * antique_scale(v);
        }
    }
    (sum, eff)
}

/// ADR-0047 and ADR-0121's filter (lavapipe, a 64 x 36 frame, lamp off, exposure 8). A wall lit
/// by an ore strip on its own side, behind a pane 1 voxel thick on one half and 2 on the other;
/// no emitter sees the pane's camera-side faces, so their records are 0 and each pixel is
/// `T(eff_L)` of what it showed before the pane: `L` the exact path through the glass boxes along
/// the pixel's ray, `eff_L` weighted by `hit.wgsl`'s per-voxel antique density hash in shaded
/// view, `T = tint^eff_L` per channel, `tint = pow(clamp(albedo, 0.02, 0.98), mix(0.25, 1.25,
/// opacity))` (ADR-0121). Within 2 levels, head on (the halves at `L` near 1 and 2) and at 30
/// degrees of yaw (`L` near 2.3 through the 2-voxel half). Then a pane lit from the camera's side
/// over a black wall: each pixel's reflected and rough-scattered light before exposure (the layer
/// target's rgb) is `(R + (1 - R) * 0.28 * opacity * albedo) * E / PI`, `R` Schlick's Fresnel at
/// F0 0.04 at its angle and `E` the brick level's value of its entry face ([`brick_value`] of the
/// store's records, times the ore's emission scale), above 0 and within 10 %, and the pixel shows
/// it. With the ore strip carved away (its ring re-baked), the same pixels reflect 0. The
/// per-layer composite fails the first.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one rig read four ways (each pane, the carve, the composite) against one baked store"
)]
fn a_glass_pane_filters_by_path_length() {
    let mut t = cave_table();
    let rock = t.get(ROCK).expect("rock").clone();
    let albedo = [0.25, 0.35, 0.85];
    let opacity = 0.6f32;
    t.push(svet_world::Material {
        name: "glass".to_owned(),
        albedo,
        emission: [0.0; 3],
        opacity,
        flags: rock.flags | svet_world::MaterialFlags::TRANSLUCENT,
        ..rock.clone()
    });
    let glass_id = (t.len() - 1) as svet_world::MaterialId;
    t.push(svet_world::Material {
        name: "black".to_owned(),
        albedo: [0.0; 3],
        emission: [0.0; 3],
        ..rock.clone()
    });
    let black_id = (t.len() - 1) as svet_world::MaterialId;
    let mats = t.clone();
    let (mut writer, _residency) = air_world([2, 2, 2], &t).into_writer();
    // The wall and its ore strip above, out of the views.
    fill(&mut writer, [40, 52, 22], [41, 100, 40], ROCK);
    fill(&mut writer, [34, 52, 42], [36, 100, 44], ORE);
    // The lit pane's black wall and its ore strip, on the camera's side of the pane.
    fill(&mut writer, [84, 54, 92], [85, 88, 118], black_id);
    fill(&mut writer, [100, 56, 114], [104, 84, 116], ORE);
    let halves: [([i32; 3], [i32; 3]); 2] =
        [([30, 56, 20], [31, 70, 42]), ([30, 70, 20], [32, 86, 42])];
    let lit_pane = ([96, 56, 96], [98, 84, 112]);
    let size = [64u32, 36];
    let Some(mut rig) = rig_on(writer, size, None) else {
        return;
    };
    let settings = test_counts(1024);
    rig.bake(&settings);
    let ex = 8.0f32;
    let head_on = Camera {
        position: [20.0, 70.0, 31.0].into(),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 30f32.to_radians(),
    };
    let oblique = Camera {
        position: [31.0 - 8.66, 72.0, 31.0].into(),
        yaw: 30f32.to_radians(),
        ..head_on
    };
    let lit_view = Camera {
        position: [108.0, 70.0, 104.0].into(),
        yaw: 180f32.to_radians(),
        ..head_on
    };
    let lighting = rig.frame.lighting();
    let level = |c: [f32; 3]| {
        let b = tone_bytes([c[0], c[1], c[2], 1.0], &lighting);
        0.2126 * f32::from(b[0]) + 0.7152 * f32::from(b[1]) + 0.0722 * f32::from(b[2])
    };
    let settle = |rig: &mut Rig, camera: &Camera| {
        for _ in 0..8 {
            rig.step(camera);
        }
    };
    let mut before = Vec::new();
    for camera in [&head_on, &oblique] {
        settle(&mut rig, camera);
        before.push(hit_radiance(&rig.device, &rig.queue, &rig.frame, &mats, ex));
    }
    for (min, max) in halves.iter().chain([&lit_pane]) {
        rig.dig(
            &EditOp::box_(
                Fixed3(min.map(|v| i64::from(v) * FIXED_ONE)),
                Fixed3(max.map(|v| i64::from(v) * FIXED_ONE)),
                Mode::Fill(glass_id),
            ),
            &settings,
        );
    }
    let density = f64::from(0.25 + (1.25 - 0.25) * opacity);
    let tint = albedo.map(|a| f64::from(a.clamp(0.02, 0.98)).powf(density));
    for (camera, c0, name) in [
        (&head_on, &before[0], "head on"),
        (&oblique, &before[1], "30 degrees"),
    ] {
        settle(&mut rig, camera);
        let shown = luma(&rig.display());
        let info = debug::read_rgba16u(&rig.device, &rig.queue, debug::hit_records(&rig.frame));
        let pos = debug::read_float(&rig.device, &rig.queue, debug::hit_positions(&rig.frame));
        let eye = camera.position.to_array().map(f64::from);
        let (mut worst, mut n) = (0f32, 0usize);
        let mut by_half: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        for i in 0..info.len() {
            if info[i][3] & 1 == 0 || info[i][3] & 4 == 0 {
                continue;
            }
            let to = [0, 1, 2].map(|k| f64::from(pos[i][k]) - eye[k]);
            let s_end = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
            let d = to.map(|v| v / s_end);
            let segs = halves.map(|b| path_in_boxes(eye, d, s_end, &[b]));
            let l = segs[0].0 + segs[1].0;
            let eff_l = segs[0].1 + segs[1].1;
            let tr = tint.map(|x| x.powf(eff_l) as f32);
            let want = level([0, 1, 2].map(|k| tr[k] * c0[i][k]));
            let off = (shown[i] - want).abs();
            if off > worst {
                worst = off;
            }
            n += 1;
            if segs[1].0 == 0.0 {
                by_half[0].push(l);
            } else if segs[0].0 == 0.0 {
                by_half[1].push(l);
            }
        }
        let median = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied().unwrap_or(0.0)
        };
        let mut records = BTreeMap::new();
        for r in &info {
            *records.entry((r[3], r[2])).or_insert(0usize) += 1;
        }
        println!("{name} records (flags, material): count {records:?}");
        let (n1, n2) = (by_half[0].len(), by_half[1].len());
        let (l1, l2) = (median(&mut by_half[0]), median(&mut by_half[1]));
        println!(
            "{name}: {n} pane pixels; L median {l1:.3} over {n1} (1 voxel), {l2:.3} over {n2} (2 voxels); worst |pixel - T(L) behind| {worst:.2} levels"
        );
        assert!(n > 1000, "{name}: {n} pixels behind the pane");
        assert!(
            worst <= 2.0,
            "{name}: a pixel {worst:.2} levels from T(L) of what it showed before the pane"
        );
        if camera.yaw == 0.0 {
            assert!(n1 > 300 && n2 > 300, "{name}: halves {n1} and {n2}");
            assert!(
                (1.0..1.1).contains(&l1) && (2.0..2.2).contains(&l2),
                "{l1} {l2}"
            );
        } else {
            assert!(
                n2 > 300 && (2.25..2.4).contains(&l2),
                "{name}: {n2} at {l2}"
            );
        }
    }
    // The lit pane over the black wall: its reflected share from its +x face's brick record.
    settle(&mut rig, &lit_view);
    let shown = luma(&rig.display());
    let info = debug::read_rgba16u(&rig.device, &rig.queue, debug::hit_records(&rig.frame));
    let pos = debug::read_float(&rig.device, &rig.queue, debug::hit_positions(&rig.frame));
    let layer = debug::read_float(&rig.device, &rig.queue, debug::layers(&rig.frame));
    let cells = rig.cells();
    let scale = rig.frame.emission_scale(ORE);
    let eye = lit_view.position.to_array().map(f64::from);
    let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let (mut lit, mut dark, mut worst, mut worst_shown) = (Vec::new(), 0usize, 0f32, 0f32);
    for i in 0..info.len() {
        if info[i][3] & 1 == 0 || info[i][3] & 4 == 0 || info[i][2] != black_id {
            continue;
        }
        let to = [0, 1, 2].map(|k| f64::from(pos[i][k]) - eye[k]);
        let len = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
        let d = to.map(|v| v / len);
        // The entry: the plane x = 98, the pane's +x face; its voxel is x = 97.
        let s = (98.0 - eye[0]) / d[0];
        let p = [0, 1, 2].map(|k| eye[k] + d[k] * s);
        let v = [97, p[1].floor() as i32, p[2].floor() as i32];
        let Some(e) = brick_value(&cells, v, 1) else {
            panic!("no record at the pane's face {v:?}");
        };
        let c = (1.0 - d[0].abs()) as f32;
        let r = 0.04 + 0.96 * c.powi(5);
        let scatter = (1.0 - r) * 0.28 * opacity;
        let want = [0, 1, 2].map(|k| (r + scatter * albedo[k]) * e[k] * scale / std::f32::consts::PI);
        let got = [layer[i][0], layer[i][1], layer[i][2]];
        if lum(want) <= 0.0 {
            dark += 1;
            continue;
        }
        lit.push(i);
        worst = worst.max((lum(got) / lum(want) - 1.0).abs());
        worst_shown = worst_shown.max((shown[i] - level(got.map(|x| x * ex))).abs());
    }
    println!(
        "lit pane: {} pixels over the black wall, {dark} with E 0; worst |reflected / (R E / PI) - 1| {worst:.4}; worst |pixel - display(reflected)| {worst_shown:.2} levels",
        lit.len()
    );
    // What the lit view's hit records hold, by (flags, material): the selection above takes
    // flags with bits 0 and 2 over the black wall's material only.
    let mut records = BTreeMap::new();
    for r in &info {
        *records.entry((r[3], r[2])).or_insert(0usize) += 1;
    }
    println!(
        "lit view records (flags, material): count {records:?}; glass {glass_id}, black {black_id}"
    );
    assert!(lit.len() > 1000, "{} lit pane pixels", lit.len());
    assert_eq!(dark, 0, "pane pixels whose entry face's record reads 0");
    assert!(worst <= 0.10, "reflected light {worst:.4} off R E / PI");
    assert!(
        worst_shown <= 2.0,
        "a pixel {worst_shown:.2} levels off its reflected light"
    );
    // The control: no emitter sees the pane, so the same pixels reflect nothing.
    rig.dig(
        &EditOp::box_(
            Fixed3([100, 56, 114].map(|v| v * FIXED_ONE)),
            Fixed3([104, 84, 116].map(|v| v * FIXED_ONE)),
            Mode::Carve,
        ),
        &settings,
    );
    settle(&mut rig, &lit_view);
    let layer = debug::read_float(&rig.device, &rig.queue, debug::layers(&rig.frame));
    let unlit = lit
        .iter()
        .filter(|&&i| layer[i][0] != 0.0 || layer[i][1] != 0.0 || layer[i][2] != 0.0)
        .count();
    println!("no emitter: {unlit} of {} pane pixels reflect", lit.len());
    assert_eq!(unlit, 0, "pane pixels reflecting with no emitter");
}
