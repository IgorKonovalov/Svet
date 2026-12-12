//! The loaded light (ADR-0046, Plan 0059): a bake's brick records and the frames that read them, headless on
//! the software adapter. The readings on a named adapter (lane rule 9c: the live queue's digs,
//! the resolution cut, the budgets at rest) are the `bake` example's, over the rigs of
//! `support::bake`.
//!
//! Every world here is a hand-built box of under 2000 faces at test counts: nothing bakes a whole
//! world in a test.

mod support;

use std::collections::{BTreeMap, HashMap};
use svet_render::debug;
use svet_render::test_support::{FrameSetters, LightSetters};

use flythrough::cave::{ORE, ROCK};
use support::bake::{
    Rig, StairArm, StairFrame, air_world, brick_value, by_normal, cells_of, fill, hit_face, luma,
    new_frame, rgb, rig_on, sky_cells_of, stair_cameras, stair_frame, staircase, test_counts,
    within,
};
use support::cave_table;
use support::rigs::tone_bytes;
use svet_render::BakeSettings;
use svet_render::settings::LightingResolution;
use svet_render::{Camera, Frame, exposure::Exposure, settings::Lighting, wgpu};
use svet_world::{
    ChunkCoord, ChunkExtent, EditOp, FIXED_ONE, Fixed3, MaterialTable, Mode, World, WorldWriter,
};

/// A rock block under an ore plate over chunks `[0, 2)^3`: about 1700 faces, three of the block's
/// sides in the camera's view, with a 64 x 36 frame looking at it.
fn small_box() -> (WorldWriter, Camera) {
    let (mut writer, _residency) = air_world([2, 2, 2], &cave_table()).into_writer();
    fill(&mut writer, [40, 40, 40], [56, 56, 56], ROCK);
    fill(&mut writer, [42, 42, 72], [54, 54, 74], ORE);
    let camera = Camera {
        position: [30.5, 28.5, 70.5].into(),
        yaw: 45f32.to_radians(),
        pitch: (-35f32).to_radians(),
        vfov: 70f32.to_radians(),
    };
    (writer, camera)
}

/// The bake's emissive words take no sky term (Plan 0032 Phase 5, ADR-0027): the brick records'
/// emissive values and tails after a bake of the small box are equal with no sky and with a
/// noon sky set, the sun at the zenith; with no sky every record's two sky visibility words
/// (ADR-0070) are zero, and with the sky every record carries them.
#[test]
fn a_baked_face_ignores_the_sky() {
    let (writer, _) = small_box();
    let Some(mut rig) = rig_on(writer, [16, 16], None) else {
        return;
    };
    let counts = test_counts(256);
    rig.bake(&counts);
    let none = rig.cells();
    let (vis, raw) = sky_cells_of(&rig.blocks());
    assert!(!raw.is_empty());
    assert!(
        raw.iter().all(|w| *w == [0, 0]),
        "visibility words with no sky"
    );
    assert!(vis.values().all(Option::is_none));
    let sun = svet_render::sky::Body::sun([0.0, 0.0, 1.0]);
    let moon = svet_render::sky::Body::moon([0.0, 0.0, -1.0]);
    rig.frame
        .set_sky(Some(svet_render::sky::Sky::new(sun, moon)));
    rig.bake(&counts);
    assert_eq!(rig.cells(), none, "a noon sky changed the emissive words");
    let (vis, _) = sky_cells_of(&rig.blocks());
    assert!(
        vis.values().all(Option::is_some),
        "a record with no visibility under a sky"
    );
}

/// Plan 0033 Phase 1 bars 3 and 7 (brief 0): the far field takes no part in the bake. The
/// small box baked after a frame of the far field with level 1 placed, from two eyes 40
/// chunks apart, and with no clip levels: the stores are byte-equal, and so are the bakes'
/// chunk, face and sample counts (a clip chunk takes no job) and the notes the bake half's
/// `Shadow` takes from the mirror (no clip chunk enters it). About 56 s on lavapipe: soak.
#[test]
#[ignore = "soak"]
fn a_baked_face_is_the_same_with_the_far_field_on_and_off() {
    use support::SyncNow;
    use svet_render::test_support::FrameOnce;
    use svet_render::{GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow};
    use svet_world::lod::{MipRule, PlaneBoxSource};
    let mut bakes = Vec::new();
    for (levels, x) in [(1u8, 30.5f32), (1, 30.5 + 40.0 * 64.0), (0, 30.5)] {
        let (writer, mut camera) = small_box();
        camera.position = [x, 28.5, 70.5].into();
        let world = std::sync::Arc::clone(writer.world());
        if levels > 0 {
            let source =
                PlaneBoxSource::new(ROCK).with_box([1500, -100, 0], [1600, 100, 200], ROCK);
            let extent = ChunkExtent::new([-8, -8, -2], [48, 8, 2]);
            world.generate_clip(1, extent, MipRule::Half, &source, 4);
        }
        let Some((device, queue)) = support::software_device(128 << 20) else {
            return;
        };
        let cfg = GpuWorldConfig {
            budget_bytes: 128 << 20,
            clip_window: 32,
            clip_records: 512,
            clip_quads: 1 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        };
        let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
        gpu.set_focus(svet_world::VoxelCoord([x as i32, 28, 70]));
        gpu.set_far(levels, [96.0, f32::MAX, f32::MAX, 1.0e9]);
        for _ in 0..2 {
            gpu.sync_now(&world, &device, &queue)
                .expect("the mirror fits");
        }
        let far = svet_render::debug::far_stats(&gpu);
        let held = far
            .as_ref()
            .is_some_and(|s| s.cells[0] > 0 && s.pending == 0);
        assert!(levels == 0 || held, "{far:?}");
        let mut frame = new_frame(&device, &queue, [16, 16]);
        frame.set_far_field(true, [96.0, f32::MAX, f32::MAX, 1.0e9]);
        frame.render(&gpu, &camera, &LightSettings::at_eye());
        let report = frame
            .light_mut()
            .bake_until(
                &mut gpu,
                &world,
                world.extent(),
                &test_counts(256),
                &mut |_| {},
            )
            .expect("the box fits the pool");
        let blocks = support::bake::frame_blocks(&frame, world.extent());
        let shadow = svet_render::debug::shadow_notes(&gpu);
        bakes.push((
            (report.chunks, report.faces, report.samples),
            blocks,
            shadow,
        ));
    }
    assert!(!bakes[2].1.is_empty());
    assert_eq!(bakes[0], bakes[2], "the far field on against off");
    assert_eq!(
        bakes[1], bakes[2],
        "the far field on, 40 chunks on, against off"
    );
}

/// Every brick record of `blocks` in block and slot order, as its words.
fn records(blocks: &BTreeMap<[i32; 3], Vec<u32>>) -> Vec<Vec<u32>> {
    let w = svet_render::internals::BRICK_WORDS;
    let mut out = Vec::new();
    for block in blocks.values() {
        for &dir in &block[..512] {
            if dir != 0 {
                out.push(block[(dir >> 11) as usize - w..(dir >> 11) as usize].to_vec());
            }
        }
    }
    out
}

/// A sky over the small box whose sun is at elevation `el` degrees (the moon under the
/// horizon): no key light at a negative `el`.
fn sun_sky(el: f32) -> svet_render::sky::Sky {
    let e = el.to_radians();
    svet_render::sky::Sky::new(
        svet_render::sky::Body::sun([0.3 * e.cos(), -(0.91f32).sqrt() * e.cos(), e.sin()]),
        svet_render::sky::Body::moon([0.0, 0.0, -1.0]),
    )
}

/// Plan 0095 Phase 1 bar 3 (ADR-0046's identity rule for the key words, ADR-0079): the small box
/// under a sun at elevation 40, under `key far baked` (the key words' one reader, which alone
/// bakes them: Plan 0133 Phase 4): every record carries the key words (`KEY_BAKED`), and a
/// second bake and one in batches of 7 faces read byte-equal blocks.
#[test]
fn the_key_words_bake_identically() {
    let (writer, _) = small_box();
    let Some(mut rig) = rig_on(writer, [16, 16], None) else {
        return;
    };
    let counts = test_counts(256);
    rig.frame.set_lighting(Lighting {
        key_far: svet_render::settings::KeyFar::Baked,
        ..rig.frame.lighting()
    });
    rig.frame.set_sky(Some(sun_sky(40.0)));
    rig.bake(&counts);
    let lit = rig.blocks();
    let lit_records = records(&lit);
    assert!(!lit_records.is_empty());
    assert!(
        lit_records.iter().all(|r| r[10] & (1 << 16) != 0),
        "a record with no KEY_BAKED under a sun"
    );
    rig.bake(&counts);
    assert_eq!(rig.blocks(), lit, "a second bake");
    rig.bake(&BakeSettings {
        batch_faces: 7,
        ..counts.clone()
    });
    assert_eq!(rig.blocks(), lit, "batches of 7 faces");
}

/// Plan 0095 Phase 1 bar 3 (ADR-0070's no-sky form): the small box under the same sky with both
/// bodies below the horizon (no key light): every record's emissive, tail and sky words equal
/// those of the bake under the sun at elevation 40, and its two key words are zero.
#[test]
fn a_bake_with_no_key_light_leaves_the_other_words() {
    let (writer, _) = small_box();
    let Some(mut rig) = rig_on(writer, [16, 16], None) else {
        return;
    };
    let counts = test_counts(256);
    rig.frame.set_sky(Some(sun_sky(40.0)));
    rig.bake(&counts);
    let lit = records(&rig.blocks());
    rig.frame.set_sky(Some(sun_sky(-10.0)));
    rig.bake(&counts);
    let night = records(&rig.blocks());
    assert_eq!(night.len(), lit.len());
    assert!(!lit.is_empty());
    for (n, l) in night.iter().zip(&lit) {
        assert_eq!(
            n[..9],
            l[..9],
            "the emissive, tail and sky words with no key light"
        );
        assert_eq!(n[9..], [0, 0], "the key words with no key light");
    }
}

/// The records depend on each face's own samples alone: one batch, batches of 7 faces and the
/// jobs reversed read bit-identical; and [`four_ways`].
#[test]
#[ignore = "soak"]
fn a_bake_does_not_depend_on_its_slicing_or_order() {
    let (writer, _) = small_box();
    let Some(mut rig) = rig_on(writer, [16, 16], None) else {
        return;
    };
    // Under a sky, so the records' sky visibility words (ADR-0070) are compared too.
    rig.frame.set_sky(Some(svet_render::sky::Sky::uniform(1.0)));
    let one = BakeSettings {
        batch_faces: 65_536,
        ..test_counts(1024)
    };
    let report = rig.bake(&one);
    assert!(report.faces > 1000, "{} faces", report.faces);
    assert!(report.faces < 2000, "{} faces", report.faces);
    let first = rig.blocks();
    let held = cells_of(&first);
    let lit = held.values().filter(|c| c[0] != 0).count();
    println!("{} held directions, {lit} lit", held.len());
    // The rock's four top bricks face the ore plate: their +z directions are lit.
    for (x, y) in [(5, 5), (5, 6), (6, 5), (6, 6)] {
        let up = held.get(&([x, y, 6], 5)).map_or(0, |c| c[0]);
        assert_ne!(up, 0, "brick ({x}, {y}, 6) +z unlit");
    }
    rig.bake(&BakeSettings {
        batch_faces: 7,
        ..one.clone()
    });
    assert_eq!(rig.blocks(), first, "batches of 7 faces");
    rig.bake(&BakeSettings {
        probe: svet_render::bake::BakeProbe {
            reversed: true,
            ..Default::default()
        },
        ..one.clone()
    });
    assert_eq!(rig.blocks(), first, "the jobs reversed");
    four_ways(&mut rig);
}

/// Bakes `rig` at 4096 samples a brick direction, rounds of 64, four ways: several rounds a
/// submit with every job in one submit, one round a submit, each job alone, and each job alone at
/// one round a submit; asserts bit-identical records and samples a face.
fn four_ways(rig: &mut Rig) {
    let stop = BakeSettings {
        probe: svet_render::bake::BakeProbe {
            keep_faces: true,
            ..Default::default()
        },
        ..test_counts(4096)
    };
    let samples_of = |r: &svet_render::bake::BakeReport| -> HashMap<([i32; 3], u8), u32> {
        r.outcomes
            .iter()
            .map(|o| ((o.voxel, o.face), o.samples))
            .collect()
    };
    let several = rig.bake(&stop);
    let spent = samples_of(&several);
    let counts: std::collections::BTreeSet<u32> = spent.values().copied().collect();
    println!(
        "{} jobs, {} faces, {} samples, {} wasted, {} submits, most rounds a submit {}, ends at {} counts from {:?} to {:?}",
        several.chunks,
        several.faces,
        several.samples,
        several.wasted,
        several.submits,
        several.max_rounds_in_submit,
        counts.len(),
        counts.first(),
        counts.last()
    );
    assert!(several.chunks > 1, "{} jobs", several.chunks);
    assert_eq!(
        several.max_jobs_in_submit, several.chunks,
        "every job in one submit"
    );
    assert_eq!(spent.len() as u64, several.faces);
    assert!(counts.len() > 2, "faces of different shares: {counts:?}");
    assert!(
        several.max_rounds_in_submit > 1,
        "several rounds a submit: {}",
        several.max_rounds_in_submit
    );
    let stopped = rig.blocks();
    let one_round = rig.bake(&BakeSettings {
        submit_rounds: 1,
        ..stop.clone()
    });
    assert_eq!(one_round.max_rounds_in_submit, 1);
    assert_eq!(
        one_round.wasted, 0,
        "one round a submit throws nothing away"
    );
    assert_eq!(rig.blocks(), stopped, "one round a submit");
    assert_eq!(samples_of(&one_round), spent, "one round a submit");
    let alone = rig.bake(&BakeSettings {
        jobs_alone: true,
        ..stop.clone()
    });
    assert_eq!(alone.max_jobs_in_submit, 1);
    assert!(alone.max_rounds_in_submit > 1);
    assert_eq!(rig.blocks(), stopped, "each job alone");
    assert_eq!(samples_of(&alone), spent, "each job alone");
    let alone_one = rig.bake(&BakeSettings {
        jobs_alone: true,
        submit_rounds: 1,
        ..stop
    });
    assert_eq!(alone_one.max_jobs_in_submit, 1);
    assert_eq!(alone_one.max_rounds_in_submit, 1);
    assert_eq!(rig.blocks(), stopped, "each job alone, one round a submit");
    assert_eq!(
        samples_of(&alone_one),
        spent,
        "each job alone, one round a submit"
    );
    for r in [&one_round, &alone, &alone_one] {
        assert_eq!(r.samples, several.samples);
    }
}

/// After the bake the first frame is the final one: frame 1 and frame 64 are bit-identical, its
/// emissive part is the brick level's value ([`brick_value`]) times the exposure within one half
/// step, the light pass drew nothing, and no face misses the store.
#[test]
fn a_baked_view_is_final_on_its_first_frame() {
    let (writer, camera) = small_box();
    let Some(mut rig) = rig_on(writer, [64, 36], None) else {
        return;
    };
    rig.bake(&test_counts(1024));
    let cells = rig.cells();
    rig.frame.light_mut().set_count_store(true);
    rig.step(&camera);
    let first = rig.display();
    let accum = debug::read_float(&rig.device, &rig.queue, debug::accumulated(&rig.frame));
    let pos = debug::read_float(&rig.device, &rig.queue, debug::hit_positions(&rig.frame));
    let info = debug::read_rgba16u(&rig.device, &rig.queue, debug::hit_records(&rig.frame));
    let light = debug::read_float(&rig.device, &rig.queue, debug::irradiance(&rig.frame));
    let stats = rig.frame.light().read_store_stats();
    assert_eq!(stats.missing, 0, "store_missing");
    let eye = camera.position.to_array();
    let (mut checked, mut lit) = (0, 0);
    for i in 0..pos.len() {
        let Some(key) = hit_face(eye, pos[i], info[i]) else {
            continue;
        };
        assert_eq!(
            [light[i][0], light[i][1], light[i][2]],
            [0.0; 3],
            "the light pass's emissive sample at pixel {i}"
        );
        let value =
            brick_value(&cells, key.0, key.1).expect("the face's brick holds its direction");
        let want = value.map(|v| v * 8.0);
        for k in 0..3 {
            let step = (want[k].abs() / 1024.0).max(1.0 / 16384.0);
            assert!(
                (accum[i][k] - want[k]).abs() <= step,
                "pixel {i} channel {k}: {} against {}",
                accum[i][k],
                want[k]
            );
        }
        checked += 1;
        lit += usize::from(value.iter().any(|&v| v > 0.0));
    }
    assert!(checked > 200, "{checked} pixels with a face");
    assert!(lit > 100, "{lit} lit pixels");
    for _ in 1..64 {
        rig.step(&camera);
    }
    assert_eq!(rig.display(), first, "frame 64 against frame 1");
}

/// The store's read counters on a fixed frame: a box of two chunks whose emitter lies in the
/// one-chunk piece that is baked, seen from above, so its cube-face hits split between brick reads
/// (the piece) and no value (the chunk outside, no block). With the counting pipeline
/// (`svet_render::LightStoreMut::set_count_store`) the three counts equal the ones the temporal pass wrote into the
/// store's own words before the counters had a buffer of their own (read at 486a53e through the
/// same `read_store_stats`); with it off the temporal pass writes nothing, so the counter buffer,
/// cleared at the frame's start, still reads zero after it.
#[test]
fn the_store_counters_count_with_the_override_on() {
    let mut t = MaterialTable::new();
    for (id, row) in flythrough::cave_materials()
        .rows()
        .iter()
        .enumerate()
        .skip(1)
    {
        let mut m = row.clone();
        if id == usize::from(ORE) {
            m.emission = [0.05, 0.05, 0.05];
        }
        assert_eq!(usize::from(t.push(m)), id);
    }
    let (mut writer, _residency) = air_world([2, 1, 1], &t).into_writer();
    fill(&mut writer, [40, 16, 20], [88, 48, 21], ROCK);
    fill(&mut writer, [60, 30, 21], [61, 31, 22], ORE);
    let Some(mut rig) = rig_on(writer, [64, 36], None) else {
        return;
    };
    rig.frame
        .light_mut()
        .bake_until(
            &mut rig.gpu,
            &rig.world,
            ChunkExtent::new([1, 0, 0], [2, 1, 1]),
            &dig_counts(),
            &mut |_| {},
        )
        .expect("the piece fits");
    let camera = Camera {
        position: [64.0, 32.0, 40.0].into(),
        yaw: 0.0,
        pitch: (-80f32).to_radians(),
        vfov: 90f32.to_radians(),
    };
    let counts = |s: svet_render::bake::StoreStats| [s.missing, s.brick_reads, s.coarse_reads];
    rig.frame.light_mut().set_count_store(true);
    rig.step(&camera);
    let on = counts(rig.frame.light().read_store_stats());
    println!("counting: missing, brick reads, coarse reads {on:?}");
    assert_eq!(on, [366, 658, 0], "the counts against the start commit's");
    rig.frame.light_mut().set_count_store(false);
    rig.step(&camera);
    let off = counts(rig.frame.light().read_store_stats());
    assert_eq!(off, [0; 3], "the counters with the override off");
}

/// ADR-0053's rig: chunks A1 (0,0,0) and A2 (0,0,1) baked, each with its own ore emitter over a
/// rock floor (A2's larger), and the blockless floors B (1,0,0), C (1,1,0) and D (4,0,0), under a
/// frame at `size`. z is up; four chunks tall, so the eye above the floors lies inside the
/// mirrored world.
fn fallback_rig(size: [u32; 2]) -> Option<Rig> {
    let (mut writer, _residency) = air_world([5, 2, 4], &cave_table()).into_writer();
    // Floors 4 voxels thick, their top faces at z 8 (layer 0) or 72 (layer 1), inset from the
    // chunk's sides so each floor is its own chunk's.
    let mut floor = |c: [i64; 3]| {
        let o = c.map(|v| v * 64);
        fill(
            &mut writer,
            [o[0] + 4, o[1] + 4, o[2] + 4],
            [o[0] + 60, o[1] + 60, o[2] + 8],
            ROCK,
        );
    };
    for c in [[0, 0, 0], [0, 0, 1], [1, 0, 0], [1, 1, 0], [4, 0, 0]] {
        floor(c);
    }
    fill(&mut writer, [28, 28, 20], [36, 36, 22], ORE);
    fill(&mut writer, [20, 20, 84], [44, 44, 88], ORE);
    let mut rig = rig_on(writer, size, None)?;
    rig.frame
        .light_mut()
        .bake_until(
            &mut rig.gpu,
            &rig.world,
            ChunkExtent::new([0, 0, 0], [1, 1, 2]),
            &dig_counts(),
            &mut |_| {},
        )
        .expect("the piece fits");
    Some(rig)
}

/// The fallback rig's camera: above the floors, looking down.
fn fallback_camera() -> Camera {
    Camera {
        position: [160.0, 64.0, 220.0].into(),
        yaw: 0.0,
        pitch: (-85f32).to_radians(),
        vfov: 90f32.to_radians(),
    }
}

/// ADR-0053's read chain on the GPU. Chunks A1 (0,0,0) and A2 (0,0,1) are baked, each with its
/// own ore emitter over a rock floor (A2's larger), inside level-1 cell (0,0,0); B (1,0,0) is
/// face-adjacent to A1 alone and C (1,1,0) to neither, both blockless floors in the same cell; D
/// (4,0,0) is a blockless floor in a level-2 cell with no block. Seen from above, lamp off, each
/// floor's top face (+z) reads: under `chain` B's stored term A1's summary within one `rgb9e5`
/// step, C's the mean of A1's and A2's (their level-1 record), D's 0; under `parent` B reads that
/// mean; under `neighbor` C reads 0; under `black` B, C and D read 0. Every pixel with no brick
/// value reads the CPU's chain (`LightSummaries::chain`) for its chunk and face; `store_missing`
/// is the same in every mode, and the fallback and still-black counters split it as the chain
/// does (under `chain` B's and C's lit faces are fallback, D's still black). The pool's summary
/// words are the CPU's.
#[test]
fn a_missing_brick_reads_its_neighbor_then_its_parent() {
    use svet_render::settings::MissingLight;
    let Some(mut rig) = fallback_rig([128, 72]) else {
        return;
    };
    let light = rig.frame.light().store().light().clone();
    let (a1, a2) = (
        *light.summary([0, 0, 0]).expect("A1 is lit"),
        *light.summary([0, 0, 1]).expect("A2 is lit"),
    );
    // The floors' top faces, +z.
    let top = 5;
    assert_ne!(
        a1[top], a2[top],
        "the two emitters light their floors apart"
    );
    let p1 = *light
        .parent(1, [0, 0, 0])
        .expect("A1 and A2's level-1 cell");
    for (c, s) in [([0, 0, 0], a1), ([0, 0, 1], a2)] {
        let block = rig
            .frame
            .light()
            .read_store_block(ChunkCoord(c))
            .expect("a baked block");
        let at = svet_render::internals::SUMMARY_AT as usize;
        assert_eq!(
            block[at..at + svet_render::internals::BRICK_WORDS],
            s,
            "{c:?}'s pool summary"
        );
    }
    for c in [[1, 0, 0], [1, 1, 0], [4, 0, 0]] {
        assert!(
            rig.frame.light().store().block(ChunkCoord(c)).is_none(),
            "{c:?} is blockless"
        );
    }
    let cells = rig.cells();
    let camera = fallback_camera();
    let eye = camera.position.to_array();
    rig.frame.light_mut().set_count_store(true);
    let mut missing = None;
    for mode in MissingLight::ALL {
        rig.frame.light_mut().set_missing_light(mode);
        rig.step(&camera);
        let accum = rig.accum();
        let pos = debug::read_float(&rig.device, &rig.queue, debug::hit_positions(&rig.frame));
        let info = debug::read_rgba16u(&rig.device, &rig.queue, debug::hit_records(&rig.frame));
        let stats = rig.frame.light().read_store_stats();
        assert_eq!(
            *missing.get_or_insert(stats.missing),
            stats.missing,
            "{mode:?}: store_missing"
        );
        let (mut fallback, mut black) = (0u32, 0u32);
        // Lit +y pixels of B, C and D, and the value each read.
        let mut tops: HashMap<[i32; 3], Vec<[f32; 3]>> = HashMap::new();
        for i in 0..pos.len() {
            let Some((v, f)) = hit_face(eye, pos[i], info[i]) else {
                continue;
            };
            if brick_value(&cells, v, f).is_some() {
                continue;
            }
            let c = v.map(|x| x.div_euclid(64));
            let want = light
                .chain(c, mode)
                .filter(|r| r[6] >> (16 + u32::from(f)) & 1 != 0)
                .map_or([0.0; 3], |r| {
                    svet_render::internals::rgb9e5_unpack(r[usize::from(f)])
                });
            if want.iter().any(|&x| x > 0.0) {
                fallback += 1;
            } else {
                black += 1;
            }
            let got = [accum[i][0], accum[i][1], accum[i][2]];
            for k in 0..3 {
                let w = want[k] * 8.0;
                let step = (w.abs() / 1024.0).max(1.0 / 16384.0);
                assert!(
                    (got[k] - w).abs() <= step,
                    "{mode:?}: pixel {i} of chunk {c:?} face {f}, channel {k}: {} against {w}",
                    got[k]
                );
            }
            if usize::from(f) == top {
                tops.entry(c).or_default().push(got.map(|x| x / 8.0));
            }
        }
        assert_eq!(
            [stats.fallback, stats.still_black],
            [fallback, black],
            "{mode:?}: the fallback and still-black counters"
        );
        assert_eq!(
            fallback + black,
            stats.missing,
            "{mode:?}: they split the missing"
        );
        let reads = |c: [i32; 3]| -> &Vec<[f32; 3]> {
            let t = tops.get(&c).unwrap_or_else(|| {
                let seen: BTreeMap<_, _> = tops.iter().map(|(k, v)| (*k, v.len())).collect();
                panic!("{mode:?}: no top pixel of {c:?}; seen {seen:?}")
            });
            assert!(t.len() > 20, "{mode:?}: {} top pixels of {c:?}", t.len());
            t
        };
        let all_near = |c: [i32; 3], w: u32| {
            let want = svet_render::internals::rgb9e5_unpack(w);
            let step = 2f32.powi((w >> 27) as i32 - 24);
            reads(c)
                .iter()
                .all(|g| (0..3).all(|k| (g[k] - want[k]).abs() <= step * 1.01 + want[k] / 1024.0))
        };
        let all_zero = |c: [i32; 3]| reads(c).iter().all(|g| *g == [0.0; 3]);
        match mode {
            MissingLight::Chain => {
                assert!(all_near([1, 0, 0], a1[top]), "chain: B reads A1's summary");
                assert!(
                    all_near([1, 1, 0], p1[top]),
                    "chain: C reads A1's and A2's mean"
                );
                assert!(all_zero([4, 0, 0]), "chain: D reads 0");
            }
            MissingLight::Parent => {
                assert!(all_near([1, 0, 0], p1[top]), "parent: B reads the mean");
                assert!(all_zero([4, 0, 0]), "parent: D reads 0");
            }
            MissingLight::Neighbor => {
                assert!(
                    all_near([1, 0, 0], a1[top]),
                    "neighbour: B reads A1's summary"
                );
                assert!(all_zero([1, 1, 0]), "neighbour: C reads 0");
            }
            MissingLight::Black => {
                for c in [[1, 0, 0], [1, 1, 0], [4, 0, 0]] {
                    assert!(all_zero(c), "black: {c:?} reads 0");
                }
                assert_eq!(stats.fallback, 0, "black: no fallback");
            }
        }
        println!(
            "{mode:?}: missing {}, fallback {}, still black {}",
            stats.missing, stats.fallback, stats.still_black
        );
    }
}

/// The missing light's golden (Plan 0067 Phase 7): the fallback rig at the golden size under the
/// default mode, which the owner picked as `chain` (2026-11-12), lamp off, its first frame after
/// the bake: B lit by A1's summary, C by A1's and A2's level-1 mean, D black. The default is
/// asserted first, so the image is the shipped look.
#[test]
fn the_missing_light_golden() {
    let Some(mut rig) = fallback_rig([support::WIDTH, support::HEIGHT]) else {
        return;
    };
    assert_eq!(
        rig.frame.settings().missing_light,
        svet_render::settings::MissingLight::Chain,
        "the default missing light"
    );
    rig.step(&fallback_camera());
    support::assert_golden("missing_light_chain.png", &rig.display());
}

/// The baked light with the filter off (`Lighting::filter`, the fly-through's `--filter off`): on
/// the small box after its bake, lamp off, the mean display luma over the pixels whose cube face
/// holds a lit brick value is within 2 % of the same frame's with the filter on.
#[test]
fn the_baked_light_shows_with_the_filter_off() {
    let (writer, camera) = small_box();
    let Some(mut rig) = rig_on(writer, [64, 36], None) else {
        return;
    };
    rig.bake(&test_counts(1024));
    let cells = rig.cells();
    let frames = |rig: &mut Rig, filter: bool| {
        rig.frame.set_lighting(Lighting {
            filter,
            ..rig.frame.lighting()
        });
        rig.frame.reset_history();
        for _ in 0..4 {
            rig.step(&camera);
        }
        rig.display()
    };
    let on = frames(&mut rig, true);
    let pos = debug::read_float(&rig.device, &rig.queue, debug::hit_positions(&rig.frame));
    let info = debug::read_rgba16u(&rig.device, &rig.queue, debug::hit_records(&rig.frame));
    let off = frames(&mut rig, false);
    let eye = camera.position.to_array();
    let lit: Vec<usize> = (0..pos.len())
        .filter(|&i| {
            hit_face(eye, pos[i], info[i])
                .and_then(|(v, f)| brick_value(&cells, v, f))
                .is_some_and(|value| value.iter().any(|&c| c > 0.0))
        })
        .collect();
    let mean = |img: &[u8]| {
        let l = luma(img);
        lit.iter().map(|&i| f64::from(l[i])).sum::<f64>() / lit.len() as f64
    };
    let (m_on, m_off) = (mean(&on), mean(&off));
    println!(
        "{} lit pixels: mean luma {m_on:.3} filter on, {m_off:.3} off",
        lit.len()
    );
    assert!(lit.len() > 100, "{} lit pixels", lit.len());
    assert!(m_on > 10.0, "the lit face's luma {m_on}");
    assert!(
        (m_off - m_on).abs() <= 0.02 * m_on,
        "filter off {m_off} against on {m_on}"
    );
}

/// The owner's "moving fast" as a property: a frame reached by a 90 degree yaw in 2 frames reads
/// what a fresh frame at that pose reads, on every pixel with a face.
#[test]
fn a_moving_camera_reads_what_a_still_one_reads() {
    let (writer, turned) = small_box();
    let camera = Camera {
        yaw: turned.yaw - 90f32.to_radians(),
        ..turned
    };
    let half = Camera {
        yaw: turned.yaw - 45f32.to_radians(),
        ..turned
    };
    let Some(mut rig) = rig_on(writer, [64, 36], None) else {
        return;
    };
    rig.bake(&test_counts(1024));
    let faced = |rig: &Rig, cam: &Camera, img: &[u8]| -> Vec<(usize, [u8; 4])> {
        let pos = debug::read_float(&rig.device, &rig.queue, debug::hit_positions(&rig.frame));
        let info = debug::read_rgba16u(&rig.device, &rig.queue, debug::hit_records(&rig.frame));
        (0..pos.len())
            .filter(|&i| hit_face(cam.position.to_array(), pos[i], info[i]).is_some())
            .map(|i| {
                (
                    i,
                    [img[4 * i], img[4 * i + 1], img[4 * i + 2], img[4 * i + 3]],
                )
            })
            .collect()
    };
    rig.step(&camera);
    rig.step(&half);
    rig.step(&turned);
    let moved = rig.display();
    let moved = faced(&rig, &turned, &moved);
    assert!(moved.len() > 100, "{} pixels with a face", moved.len());

    let mut fresh = new_frame(&rig.device, &rig.queue, [64, 36]);
    let extent = rig.world.extent();
    fresh
        .light_mut()
        .bake_until(
            &mut rig.gpu,
            &rig.world,
            extent,
            &test_counts(1024),
            &mut |_| {},
        )
        .expect("the box fits the pool");
    std::mem::swap(&mut rig.frame, &mut fresh);
    rig.step(&turned);
    let still = rig.display();
    let still = faced(&rig, &turned, &still);
    assert_eq!(moved, still, "the moved frame against the fresh one");
}

// ---- The dig, the scale, the lamp, the file and the piece (Phase 2) ----

/// A dig's settings beside a bake's: the test counts, the dig's `n_max` the same.
fn dig_counts() -> BakeSettings {
    test_counts(1024)
}

fn sphere(c: [i64; 3], r: i64, mode: Mode) -> EditOp {
    EditOp::sphere(Fixed3(c.map(|v| v * FIXED_ONE)), r * FIXED_ONE, mode)
}

fn box_op(min: [i64; 3], max: [i64; 3], mode: Mode) -> EditOp {
    EditOp::box_(
        Fixed3(min.map(|v| v * FIXED_ONE)),
        Fixed3(max.map(|v| v * FIXED_ONE)),
        mode,
    )
}

/// The directions of `cells` ([`cells_of`]) whose brick is one of `ring`.
fn in_ring(
    cells: &HashMap<([i32; 3], u8), [u32; 2]>,
    ring: &BTreeMap<[i32; 3], Vec<u16>>,
) -> BTreeMap<([i32; 3], u8), [u32; 2]> {
    cells
        .iter()
        .filter(|((g, _), _)| {
            let c = g.map(|x| x.div_euclid(8));
            let b = g.map(|x| x.rem_euclid(8));
            ring.get(&c)
                .is_some_and(|s| s.contains(&(svet_world::layout::brick_slot(b) as u16)))
        })
        .map(|(k, v)| (*k, *v))
        .collect()
}

/// A lit wall, a radius 3 carve: on the first frame the hole is on screen, every record of the
/// ring is bit-identical to a fresh bake of the edited world (the same counts), every record
/// beyond it is as before, and that frame and frame +64 are bit-identical.
#[test]
fn a_dug_hole_is_final_on_its_first_frame() {
    let (writer, camera) = small_box();
    let Some(mut rig) = rig_on(writer, [64, 36], None) else {
        return;
    };
    rig.bake(&dig_counts());
    let before = rig.cells();
    let (dig, aabb) = rig.dig(&sphere([48, 48, 56], 3, Mode::Carve), &dig_counts());
    assert!(dig.bake.faces > 0, "the dig baked no face");
    let piece = rig.world.extent();
    let ring = svet_render::internals::dig_ring(&[aabb], piece);
    let after = rig.cells();
    let fresh = rig.fresh_cells(piece, &dig_counts());
    let (a, f) = (in_ring(&after, &ring), in_ring(&fresh, &ring));
    println!("{} directions in the ring of {}", a.len(), after.len());
    // The ring reaches every brick of the box: its 12 bricks hold over 40 directions.
    assert!(a.len() > 40, "{} directions in the ring", a.len());
    assert_eq!(a, f, "the ring against a fresh bake");
    for (k, v) in &after {
        if !a.contains_key(k) {
            assert_eq!(before.get(k), Some(v), "{k:?} beyond the ring moved");
        }
    }
    // The hole's new faces: directions of bricks within the carve's reach that held none before.
    let new: Vec<_> = after.keys().filter(|k| !before.contains_key(k)).collect();
    assert!(!new.is_empty(), "the carve exposed no face");
    rig.frame.light_mut().set_count_store(true);
    rig.step(&camera);
    let first = rig.display();
    let pos = debug::read_float(&rig.device, &rig.queue, debug::hit_positions(&rig.frame));
    let info = debug::read_rgba16u(&rig.device, &rig.queue, debug::hit_records(&rig.frame));
    let eye = camera.position.to_array();
    let on_screen = (0..pos.len())
        .filter_map(|i| hit_face(eye, pos[i], info[i]))
        .filter(|(v, f)| !before.contains_key(&(v.map(|x| x.div_euclid(8)), *f)))
        .count();
    println!(
        "dig: {} chunks, {} faces, {} samples; {} new faces, {} hole pixels",
        dig.bake.chunks,
        dig.bake.faces,
        dig.bake.samples,
        new.len(),
        on_screen
    );
    assert!(on_screen > 0, "the hole is on screen");
    let stats = rig.frame.light().read_store_stats();
    assert_eq!(stats.missing, 0, "store_missing");
    for _ in 0..64 {
        rig.step(&camera);
    }
    assert_eq!(rig.display(), first, "frame +64 against the dig's frame");
}

/// Carving the box's one emitter brings every record of the ring to exactly 0 on that frame,
/// bit-identical to a fresh bake.
#[test]
fn a_dug_emitter_leaves_the_near_ring_at_once() {
    let (mut writer, _residency) = air_world([1, 1, 1], &cave_table()).into_writer();
    fill(&mut writer, [8, 8, 20], [40, 40, 21], ROCK);
    fill(&mut writer, [22, 22, 30], [24, 24, 32], ORE);
    let Some(mut rig) = rig_on(writer, [16, 16], None) else {
        return;
    };
    rig.bake(&dig_counts());
    let lit = rig.cells().values().filter(|c| c[0] != 0).count();
    println!("{lit} lit directions before");
    // The slab's 16 bricks face the ore with their +z.
    assert!(lit >= 16, "{lit} lit directions before");
    let (_, aabb) = rig.dig(
        &box_op([22, 22, 30], [24, 24, 32], Mode::Carve),
        &dig_counts(),
    );
    let piece = rig.world.extent();
    let ring = svet_render::internals::dig_ring(&[aabb], piece);
    let after = in_ring(&rig.cells(), &ring);
    println!("{} directions in the ring", after.len());
    // The slab's 16 bricks, each with its +z and -z.
    assert!(after.len() >= 32, "{} directions in the ring", after.len());
    let lit: Vec<_> = after.iter().filter(|(_, c)| c[0] != 0).collect();
    assert!(
        lit.is_empty(),
        "{} directions still lit, first {:?}",
        lit.len(),
        lit.first()
    );
    let fresh = in_ring(&rig.fresh_cells(piece, &dig_counts()), &ring);
    assert_eq!(after, fresh, "the ring against a fresh bake");
}

/// `Frame::set_emission_scales` at 0.5 halves a lit wall's displayed irradiance on that frame,
/// within one `rgb9e5` step, the records unchanged; a material at 0 when baked reads its light
/// when raised.
#[test]
fn a_scale_change_moves_no_bake() {
    let (writer, camera) = small_box();
    let Some(mut rig) = rig_on(writer, [64, 36], None) else {
        return;
    };
    rig.frame.set_emission_scale(ORE, 0.0);
    rig.bake(&test_counts(1024));
    let cells = rig.cells();
    rig.step(&camera);
    let dark = rig.accum();
    assert!(
        dark.iter()
            .all(|p| p[0] == 0.0 && p[1] == 0.0 && p[2] == 0.0),
        "the ore at 0 lights nothing"
    );
    rig.frame.set_emission_scale(ORE, 1.0);
    rig.step(&camera);
    let full = rig.accum();
    rig.frame.set_emission_scale(ORE, 0.5);
    rig.step(&camera);
    let half = rig.accum();
    assert_eq!(rig.cells(), cells, "the records after the scale changes");
    let mut lit = 0;
    for i in 0..full.len() {
        for k in 0..3 {
            let step = (full[i][k].abs() / 512.0).max(1.0 / 16384.0);
            assert!(
                (half[i][k] - 0.5 * full[i][k]).abs() <= step,
                "pixel {i} channel {k}: {} against half of {}",
                half[i][k],
                full[i][k]
            );
        }
        lit += usize::from(full[i][0] > 0.0);
    }
    assert!(lit > 100, "{lit} lit pixels at scale 1");
}

/// With the lamp on a frame's emissive part equals the lamp-off frame's and the records are
/// unchanged; off again, the frame is bit-identical to the first lamp-off frame once the lamp's
/// history has emptied, [`LAMP_EMPTY_FRAMES`] frames after the lamp goes off.
#[test]
fn the_lamp_adds_over_the_bake() {
    let (writer, camera) = small_box();
    let Some(mut rig) = rig_on(writer, [64, 36], None) else {
        return;
    };
    rig.bake(&test_counts(1024));
    let cells = rig.cells();
    rig.step(&camera);
    let off = rig.display();
    let off_accum = rig.accum();
    let lighting = |lamp: bool| Lighting {
        lamp,
        lamp_bounce: false,
        exposure: Exposure::Manual(8.0),
        bake_pool_bytes: 16 << 20,
        ..Lighting::default()
    };
    rig.frame.set_lighting(lighting(true));
    for _ in 0..4 {
        rig.step(&camera);
    }
    assert_ne!(rig.display(), off, "the lamp shows");
    let rgb = |a: &[[f32; 4]]| -> Vec<[f32; 3]> { a.iter().map(|p| [p[0], p[1], p[2]]).collect() };
    let differ = rgb(&rig.accum())
        .iter()
        .zip(rgb(&off_accum))
        .filter(|(a, b)| **a != *b)
        .count();
    assert_eq!(differ, 0, "pixels whose emissive part moved under the lamp");
    assert_eq!(rig.cells(), cells, "the records under the lamp");
    rig.frame.set_lighting(lighting(false));
    let mut at = None;
    for n in 1..=256 {
        rig.step(&camera);
        if rig.display() == off {
            at = Some(n);
            break;
        }
    }
    println!("lamp off: the first lamp-off frame again at +{at:?}");
    assert_eq!(
        at,
        Some(LAMP_EMPTY_FRAMES),
        "frames after the lamp goes off"
    );
}

/// Frames after the lamp goes off at which the frame is the lamp-off frame again.
const LAMP_EMPTY_FRAMES: u32 = 1;

/// A box of two chunks whose emitter lies outside a one-chunk piece: the piece's records are a
/// whole bake's, the chunk outside has no block and its hits count in `store_missing`; a carve
/// that straddles the piece's edge re-bakes only records inside it, bit-identical to a fresh piece bake
/// of the edited world, and makes no block outside.
#[test]
fn a_piece_reads_what_the_whole_world_reads() {
    let mut t = MaterialTable::new();
    for (id, row) in flythrough::cave_materials()
        .rows()
        .iter()
        .enumerate()
        .skip(1)
    {
        let mut m = row.clone();
        if id == usize::from(ORE) {
            m.emission = [0.05, 0.05, 0.05];
        }
        assert_eq!(usize::from(t.push(m)), id);
    }
    let (mut writer, _residency) = air_world([2, 1, 1], &t).into_writer();
    fill(&mut writer, [40, 16, 20], [88, 48, 21], ROCK);
    fill(&mut writer, [60, 30, 21], [61, 31, 22], ORE);
    let Some(mut rig) = rig_on(writer, [64, 36], None) else {
        return;
    };
    let settings = dig_counts();
    rig.bake(&settings);
    let whole = rig.cells();
    let piece = ChunkExtent::new([1, 0, 0], [2, 1, 1]);
    rig.frame
        .light_mut()
        .bake_until(&mut rig.gpu, &rig.world, piece, &settings, &mut |_| {})
        .expect("the piece fits");
    let blocks = rig.blocks();
    assert!(
        !blocks.contains_key(&[0, 0, 0]),
        "a block outside the piece"
    );
    let cells = cells_of(&blocks);
    let inside: BTreeMap<_, _> = whole.iter().filter(|((g, _), _)| g[0] >= 8).collect();
    let lit = cells.values().filter(|c| c[0] != 0).count();
    println!("{lit} lit directions in the piece");
    // The piece's 12 slab bricks face the ore with their +z.
    assert!(lit >= 12, "{lit} lit directions in the piece");
    assert_eq!(
        cells.iter().collect::<BTreeMap<_, _>>(),
        inside,
        "the piece against the whole bake"
    );
    let camera = Camera {
        position: [64.0, 32.0, 40.0].into(),
        yaw: 0.0,
        pitch: (-80f32).to_radians(),
        vfov: 90f32.to_radians(),
    };
    rig.frame.light_mut().set_count_store(true);
    rig.step(&camera);
    let stats = rig.frame.light().read_store_stats();
    println!("store_missing {} over the chunk outside", stats.missing);
    assert!(stats.missing > 100, "store_missing {}", stats.missing);
    let (dig, _) = rig.dig(&sphere([64, 30, 20], 3, Mode::Carve), &settings);
    assert!(dig.bake.faces > 0);
    let blocks = rig.blocks();
    assert!(
        !blocks.contains_key(&[0, 0, 0]),
        "a block outside after the dig"
    );
    let fresh = rig.fresh_cells(piece, &settings);
    assert_eq!(
        cells_of(&blocks),
        fresh,
        "the dug piece against a fresh piece bake"
    );
}

/// The staircase at 96 x 54 (Plan 0061 Phase 2 done-when 1b, at Phase 5's defaults): the
/// fly-through's far normal (`LookPreset::DEFAULT`, `[2, 6]`) gives a voxel the far normal's
/// full weight where it covers at most 2 pixels, `t >= 96 / (2 tan 35 deg) / 2 = 34.3` voxels;
/// every rock riser or tread pixel the far camera hits past `t = 36` (all of them: its hits start
/// about 125 voxels away) reads, with the fly-through's store read and weights at full light
/// resolution, ADR-0049's mix within 1 % (the CPU's `by_normal` over the bake's records), and
/// with the library's (`Face`, `Normal`) its own face's value within 1 %, risers and treads
/// both occurring. The frame at the fly-through's defaults (half light resolution) matches
/// `far_staircase_store_normal.png` at the harness's floor (at most 0.1 % of pixels over
/// 2/255; lavapipe).
#[test]
fn a_small_far_staircase_reads_the_mix_and_matches_its_golden() {
    use svet_render::settings::{LightWeights, NormalMode, StoreRead};
    const SIZE: [u32; 2] = [96, 54];
    const LINE: f32 = 36.0;
    let [camera, _] = stair_cameras(SIZE);
    let Some(mut rig) = rig_on(staircase(), SIZE, None) else {
        return;
    };
    rig.frame.set_lighting(Lighting {
        lamp: false,
        lamp_bounce: false,
        exposure: Exposure::Manual(8.0),
        bake_pool_bytes: 64 << 20,
        ..Lighting::default()
    });
    rig.bake(&test_counts(256));
    let cells = rig.cells();
    let eye = camera.position.to_array();
    let far_normal = flythrough::LookPreset::DEFAULT.far_normal;
    let arm = |read, weights, resolution| StairArm {
        read,
        weights,
        far_normal,
        mode: NormalMode::Face,
        resolution,
    };
    let on = stair_frame(
        &mut rig,
        &camera,
        &arm(
            flythrough::DEFAULT_STORE_READ,
            flythrough::DEFAULT_LIGHT_WEIGHTS,
            LightingResolution::Full,
        ),
    );
    let off = stair_frame(
        &mut rig,
        &camera,
        &arm(
            StoreRead::Face,
            LightWeights::Normal,
            LightingResolution::Full,
        ),
    );
    let (mut checked, mut bad_on, mut bad_off, mut risers, mut treads) = (0, 0, 0, 0, 0);
    for i in 0..on.pos.len() {
        let Some((v, face)) = hit_face(eye, on.pos[i], on.info[i]) else {
            continue;
        };
        if on.info[i][2] != ROCK || on.pos[i][3] < LINE || !(face == 0 || face == 5) {
            continue;
        }
        let n = support::rigs::octa16_normal(on.info[i][0], on.info[i][1]);
        let Some(want) = by_normal(&cells, v, face, n) else {
            continue;
        };
        checked += 1;
        if !within(rgb(on.accum[i]), want, 0.01) {
            bad_on += 1;
        }
        let own = brick_value(&cells, v, face).expect("a mixed face has its own value");
        if !within(rgb(off.accum[i]), own, 0.01) {
            bad_off += 1;
        }
        if face == 0 {
            risers += 1;
        } else {
            treads += 1;
        }
    }
    println!(
        "{checked} rock pixels past t {LINE}: {risers} risers, {treads} treads; {bad_on} off the mix, {bad_off} off their face's value"
    );
    assert!(risers > 0 && treads > 0, "{risers} risers, {treads} treads");
    assert_eq!((bad_on, bad_off), (0, 0), "of {checked}");
    let defaults = stair_frame(
        &mut rig,
        &camera,
        &arm(
            flythrough::DEFAULT_STORE_READ,
            flythrough::DEFAULT_LIGHT_WEIGHTS,
            LightingResolution::default(),
        ),
    );
    let path = support::golden_path("far_staircase_store_normal.png");
    if std::env::var("SVET_BLESS").as_deref() == Ok("1") {
        support::write_png(&path, &defaults.display, SIZE[0], SIZE[1]);
        println!("blessed {path:?}");
        return;
    }
    let (golden, w, h) = support::read_png(&path);
    assert_eq!([w, h], SIZE);
    let f = support::fraction_differing(&defaults.display, &golden, 2);
    println!(
        "far_staircase_store_normal.png: {:.4} % of pixels differ by more than 2/255",
        f * 100.0
    );
    assert!(f <= 0.001, "{:.4} % of pixels differ", f * 100.0);
}

/// The staircase baked for the near-face tests at `size`, lit as the staircase tests are.
fn baked_staircase(size: [u32; 2]) -> Option<Rig> {
    let mut rig = rig_on(staircase(), size, None)?;
    rig.frame.set_lighting(Lighting {
        lamp: false,
        lamp_bounce: false,
        exposure: Exposure::Manual(8.0),
        bake_pool_bytes: 64 << 20,
        ..Lighting::default()
    });
    rig.bake(&test_counts(256));
    Some(rig)
}

/// The pixels of two staircase frames whose read-backs differ: (display bytes, accumulation
/// pixels).
fn frame_diff(a: &StairFrame, b: &StairFrame) -> (usize, usize) {
    (
        a.display
            .iter()
            .zip(&b.display)
            .filter(|(x, y)| x != y)
            .count(),
        a.accum.iter().zip(&b.accum).filter(|(x, y)| x != y).count(),
    )
}

/// ADR-0049's read leaves a near face to the bit (Plan 0061 Phase 2 done-when 2). At 192 x 108
/// under `--look face` with far normal `[1, 2]` the far normal's weight is 0 where a voxel spans
/// 2 pixels or more, `t <= 192 / (2 tan 35 deg) / 2 = 68.6` voxels, so the hit's normal is its
/// face's there and the read takes the face's own value: every hit pixel of the near camera at
/// `t <= 64` holds the same accumulated (stored) value bit for bit with the store read `Normal`
/// and `Face` (full light resolution, weights `Normal`), over at least 10 000 such pixels. With
/// the far normal off the far camera's display and accumulation are bit-identical, read
/// `Normal` against `Face`. Under `gradient27` and `trilinear8` (the normal leaves the face at
/// every distance) with the read on, every stored part of the far camera's frame is finite.
#[test]
fn the_store_read_by_normal_leaves_near_faces_alone() {
    use svet_render::settings::{LightWeights, NormalMode, StoreRead};
    const SIZE: [u32; 2] = [192, 108];
    const NEAR: f32 = 64.0;
    let [camera, near_camera] = stair_cameras(SIZE);
    let Some(mut rig) = baked_staircase(SIZE) else {
        return;
    };
    let arm = |read, far_normal, mode| StairArm {
        read,
        weights: LightWeights::Normal,
        far_normal,
        mode,
        resolution: LightingResolution::Full,
    };
    let face = stair_frame(
        &mut rig,
        &near_camera,
        &arm(StoreRead::Face, [1.0, 2.0], NormalMode::Face),
    );
    let normal = stair_frame(
        &mut rig,
        &near_camera,
        &arm(StoreRead::Normal, [1.0, 2.0], NormalMode::Face),
    );
    let near: Vec<usize> = (0..normal.pos.len())
        .filter(|&i| normal.info[i][3] & 1 != 0 && normal.pos[i][3] <= NEAR)
        .collect();
    let moved = near
        .iter()
        .filter(|&&i| normal.accum[i] != face.accum[i])
        .count();
    println!(
        "near camera, far normal [1, 2]: {moved} of {} hit pixels at t <= {NEAR} differ read Normal against Face",
        near.len()
    );
    assert!(near.len() >= 10_000, "{} near hit pixels", near.len());
    assert_eq!(moved, 0, "of {}", near.len());

    let face = stair_frame(
        &mut rig,
        &camera,
        &arm(StoreRead::Face, [0.0, 0.0], NormalMode::Face),
    );
    let normal = stair_frame(
        &mut rig,
        &camera,
        &arm(StoreRead::Normal, [0.0, 0.0], NormalMode::Face),
    );
    let diff = frame_diff(&normal, &face);
    println!(
        "far camera, far normal off: read Normal against Face differs in {} display bytes, {} accumulated pixels",
        diff.0, diff.1
    );
    assert_eq!(diff, (0, 0));

    for mode in [NormalMode::Gradient27, NormalMode::Trilinear8] {
        let f = stair_frame(&mut rig, &camera, &arm(StoreRead::Normal, [1.0, 2.0], mode));
        let nonfinite = f
            .accum
            .iter()
            .filter(|p| p.iter().any(|x| !x.is_finite()))
            .count();
        println!("{mode:?}, read Normal: {nonfinite} non-finite stored parts");
        assert_eq!(nonfinite, 0, "{mode:?}");
    }
}

/// The face weights leave a frame with the far normal off to the bit (Plan 0061 Phase 2
/// done-when 2b): there every hit's normal is its face's, so the 2 x 2 upsample's and the
/// a-trous pass's weights read the same dot either way. At 96 x 54 under `--look face`, for the
/// far and the near camera, the display is bit-identical with weights `Face` against `Normal`
/// (store read `Face`) at half and at full light resolution, and with the fly-through's store
/// read and weights against the library's (`Face`, `Normal`) at half.
#[test]
fn the_face_weights_leave_near_faces_alone() {
    use svet_render::settings::{LightWeights, NormalMode, StoreRead};
    const SIZE: [u32; 2] = [96, 54];
    let Some(mut rig) = baked_staircase(SIZE) else {
        return;
    };
    let arm = |read, weights, resolution| StairArm {
        read,
        weights,
        far_normal: [0.0, 0.0],
        mode: NormalMode::Face,
        resolution,
    };
    let half = LightingResolution::Half;
    let pairs = [
        (
            "weights Face against Normal, half",
            arm(StoreRead::Face, LightWeights::Face, half),
            arm(StoreRead::Face, LightWeights::Normal, half),
        ),
        (
            "weights Face against Normal, full",
            arm(
                StoreRead::Face,
                LightWeights::Face,
                LightingResolution::Full,
            ),
            arm(
                StoreRead::Face,
                LightWeights::Normal,
                LightingResolution::Full,
            ),
        ),
        (
            "the fly-through's read and weights against the library's, half",
            arm(
                flythrough::DEFAULT_STORE_READ,
                flythrough::DEFAULT_LIGHT_WEIGHTS,
                half,
            ),
            arm(StoreRead::Face, LightWeights::Normal, half),
        ),
    ];
    for (c, camera) in stair_cameras(SIZE).iter().enumerate() {
        for (name, a, b) in &pairs {
            let fa = stair_frame(&mut rig, camera, a);
            let fb = stair_frame(&mut rig, camera, b);
            let lit = fa.display.chunks(4).filter(|p| p[..3] != [0, 0, 0]).count();
            let (bytes, _) = frame_diff(&fa, &fb);
            println!(
                "camera {c}, far normal off, {name}: {bytes} display bytes differ ({lit} lit pixels)"
            );
            assert!(lit > 0, "camera {c}, {name}: a black frame");
            assert_eq!(bytes, 0, "camera {c}, {name}");
        }
    }
}

/// Readings run by hand (`--run-ignored only -E 'test(=reading::<name>)'`): the exploration
/// phases' bars before the owner's window (Plan 0086).
/// Plan 0086 Phase 9 bar 2: an enclosed pocket longer than the sky ray's cap reads no sky. A
/// 288-voxel air cube (x, y, z 80..368) sealed in the rock of a 7 x 7 x 7-chunk world; the
/// floor's bricks of the central chunk (3, 3, 1), their `+z` direction, baked alone under
/// `Sky::uniform(1.0)` at 256 samples a brick direction. An upward ray from the floor meets the
/// ceiling 288 voxels up, past the bake's 256-voxel cap (the light radius 4), and ends under its
/// column's top (ADR-0070's amendment): every baked visibility reads 0 exactly. The same bake
/// with every end counted as sky (`LightHooks::sky_end_is_sky`) is printed.
#[test]
fn a_sealed_cavern_wider_than_the_cap_reads_no_sky() {
    let f = |p: [i32; 3]| {
        if p.iter().all(|&v| (80..368).contains(&v)) {
            svet_world::AIR
        } else {
            ROCK
        }
    };
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [7, 7, 7]),
        &svet_world::FnSource(f),
        &cave_table(),
    );
    let Some(mut rig) = rig_on(world.into_writer().0, [16, 16], None) else {
        return;
    };
    rig.frame.set_sky(Some(svet_render::sky::Sky::uniform(1.0)));
    let settings = BakeSettings {
        probe: svet_render::bake::BakeProbe {
            filter: Some(std::sync::Arc::new(|v: [i32; 3], f: u8| {
                v[0].div_euclid(64) == 3 && v[1].div_euclid(64) == 3 && v[2] == 79 && f == 5
            })),
            ..Default::default()
        },
        ..test_counts(256)
    };
    let mut read = |end_is_sky: bool| {
        rig.frame
            .light_mut()
            .set_light_hooks(svet_render::settings::LightHooks {
                sky_end_is_sky: end_is_sky,
                ..Default::default()
            });
        let report = rig.bake(&settings);
        let (vis, _) = sky_cells_of(&rig.blocks());
        let v: Vec<f32> = vis
            .iter()
            .filter(|((b, f), _)| b[2] == 9 && *f == 5)
            .map(|(_, v)| v.expect("baked under a sky"))
            .collect();
        (report.faces, v)
    };
    let (faces, rule) = read(false);
    let (_, built) = read(true);
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
    println!(
        "{faces} faces, {} floor bricks: column rule max {:?} mean {}, every end sky mean {} max {:?}",
        rule.len(),
        rule.iter().copied().reduce(f32::max),
        mean(&rule),
        mean(&built),
        built.iter().copied().reduce(f32::max),
    );
    assert_eq!(rule.len(), 64, "the floor's 64 bricks");
    assert!(rule.iter().all(|&v| v == 0.0), "{rule:?}");
}

/// The pit's four floor bricks (3..=4, 3..=4, 3) in brick order: each one's `+z` sky visibility
/// (`None` where its record holds none) and whether its record is marked stale.
fn pit_floor(rig: &Rig) -> Vec<([i32; 3], Option<f32>, bool)> {
    let blocks = rig.blocks();
    let block = &blocks[&[0, 0, 0]];
    let w = svet_render::internals::BRICK_WORDS;
    let mut out = Vec::new();
    for y in 3..=4 {
        for x in 3..=4 {
            let b = [x, y, 3];
            let dir = block[svet_world::layout::brick_slot(b)] as usize;
            assert_ne!(dir, 0, "floor brick {b:?} holds no record");
            let rec = &block[(dir >> 11) - w..dir >> 11];
            out.push((
                b,
                svet_render::internals::record_visibility(rec, 5),
                svet_render::internals::record_sky_stale(rec),
            ));
        }
    }
    out
}

/// The frame's mean luminance of `debug::filtered()` over every pixel.
fn mean_filtered(rig: &Rig) -> f32 {
    let f = debug::read_float(&rig.device, &rig.queue, debug::filtered(&rig.frame));
    f.iter()
        .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
        .sum::<f32>()
        / f.len() as f32
}

/// Plan 0086 Phase 9's claim, re-derived by Plan 0094 Phase 8: a sealed cave takes no sky light
/// through its walls, and under the defaults a seal darkens a face through the dig's re-bake of
/// its records (ADR-0046's rings, ADR-0070). One chunk: rock over x, y 0..64, z 0..48 with a pit
/// of air x, y 24..40, z 32..48, under `Sky::uniform(1.0)` (no key light), baked whole at 256
/// samples a brick direction; a 16 x 16 frame at the fly-through's default lighting, lamp off,
/// manual exposure 1, the camera 10 voxels over the floor looking straight down, 8 frames.
/// Unsealed, each floor brick's `+z` visibility reads the form factor of the pit's 16 x 16 mouth
/// 16 voxels up, 0.200 over a brick by Simpson's rule (one brick's standard deviation at 256
/// rays 0.025; asserted in 0.10 to 0.30), and the frame's filtered irradiance is over 0. Then
/// `Rig::dig` fills rock over x, y 24..40, z 44..48 (the ring reaches the floor, 12 voxels
/// under the box) and after 8 frames every floor brick reads 0 exactly with its record not
/// stale, and the frame's mean filtered luminance is at or under one sixteenth of the unsealed.
#[test]
fn a_sealed_pit_takes_no_sky_light_after_its_rebake() {
    let (mut writer, _residency) = air_world([1, 1, 1], &cave_table()).into_writer();
    fill(&mut writer, [0, 0, 0], [64, 64, 48], ROCK);
    writer
        .apply(&box_op([24, 24, 32], [40, 40, 48], Mode::Carve))
        .expect("the pit is resident");
    let Some(mut rig) = rig_on(writer, [16, 16], None) else {
        return;
    };
    rig.frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(1.0),
        bake_pool_bytes: rig.frame.lighting().bake_pool_bytes,
        ..flythrough::default_lighting()
    });
    rig.frame.set_sky(Some(svet_render::sky::Sky::uniform(1.0)));
    let counts = test_counts(256);
    rig.bake(&counts);
    let camera = Camera {
        position: [32.0, 32.0, 42.0].into(),
        yaw: 0.0,
        pitch: -std::f32::consts::FRAC_PI_2,
        vfov: 70f32.to_radians(),
    };
    let read = |rig: &mut Rig| {
        for _ in 0..8 {
            rig.step(&camera);
        }
        (pit_floor(rig), mean_filtered(rig))
    };
    let (open, open_lum) = read(&mut rig);
    println!("unsealed: floor {open:?}, filtered mean {open_lum:.4e}");
    let (dig, _) = rig.dig(
        &box_op([24, 24, 44], [40, 40, 48], Mode::Fill(ROCK)),
        &counts,
    );
    let (sealed, sealed_lum) = read(&mut rig);
    println!(
        "sealed ({} faces re-baked): floor {sealed:?}, filtered mean {sealed_lum:.4e} ({:.3} %)",
        dig.bake.faces,
        100.0 * sealed_lum / open_lum
    );
    for (b, v, _) in &open {
        assert!(
            v.is_some_and(|v| (0.10..=0.30).contains(&v)),
            "unsealed {b:?}: {v:?}"
        );
    }
    assert!(open_lum > 0.0, "the unsealed floor takes sky light");
    for (b, v, stale) in &sealed {
        assert!(
            *v == Some(0.0) && !stale,
            "sealed {b:?}: {v:?}, stale {stale}"
        );
    }
    assert!(
        sealed_lum <= open_lum / 16.0,
        "sealed {sealed_lum} against unsealed {open_lum}"
    );
}

mod reading {
    use super::*;

    /// Plan 0086 Phase 4 bar 2: the sky channel (ADR-0070) reads the open fraction. One world of
    /// chunks `[0, 4) x [0, 4) x [0, 2)` with a rock floor under z 16 holds four rigs, each
    /// brick baked alone (the bake's face filter) at 256 samples a brick direction, under
    /// `Sky::uniform(1.0)`, at the rig's default reach: the open floor's `+z` (expected 1), a
    /// wall's outward `+x` in the open (0.5 by symmetry), the floor brick centred under a 16 x 16 slab 20 voxels up (0.83
    /// by the form factor) and the floor of a closed rock box with 5-voxel walls (0). Prints
    /// each brick's visibility and the bake's sky rays.
    #[test]
    #[ignore = "reading"]
    fn the_sky_channel_reads_the_open_fraction() {
        let (mut writer, _residency) = air_world([4, 4, 2], &cave_table()).into_writer();
        fill(&mut writer, [0, 0, 0], [256, 256, 16], ROCK);
        // The wall: x 240..248 up to z 100; its +x faces at x 247 look out of the window.
        fill(&mut writer, [240, 200, 16], [248, 250, 100], ROCK);
        // The slab: 16 x 16 centred on (92, 92), its underside at z 36.
        fill(&mut writer, [84, 84, 36], [100, 100, 38], ROCK);
        // The closed box: 5-voxel walls and roof about the floor x 185..215, y 185..215.
        fill(&mut writer, [180, 180, 16], [220, 220, 60], ROCK);
        writer
            .apply(&EditOp::box_(
                Fixed3([185, 185, 16].map(|v| v * FIXED_ONE)),
                Fixed3([215, 215, 55].map(|v| v * FIXED_ONE)),
                Mode::Replace {
                    from: ROCK,
                    to: svet_world::AIR,
                },
            ))
            .expect("the box is resident");
        let rigs: [(&str, [i32; 3], u8, f32); 4] = [
            ("open floor +z", [3, 3, 1], 5, 1.0),
            ("wall +x", [30, 28, 6], 1, 0.5),
            ("under the slab +z", [11, 11, 1], 5, 0.83),
            ("closed box floor +z", [25, 25, 1], 5, 0.0),
        ];
        let Some(mut rig) = rig_on(writer, [16, 16], None) else {
            return;
        };
        rig.frame.set_sky(Some(svet_render::sky::Sky::uniform(1.0)));
        let wanted: Vec<([i32; 3], u8)> = rigs.iter().map(|r| (r.1, r.2)).collect();
        let report = rig.bake(&BakeSettings {
            probe: svet_render::bake::BakeProbe {
                filter: Some(std::sync::Arc::new(move |v: [i32; 3], f: u8| {
                    wanted.contains(&(v.map(|x| x.div_euclid(8)), f))
                })),
                ..Default::default()
            },
            ..test_counts(256)
        });
        let (vis, _) = sky_cells_of(&rig.blocks());
        println!(
            "{} faces, {} samples, {} sky rays",
            report.faces, report.samples, report.sky_rays
        );
        for (name, brick, face, expected) in rigs {
            let v = vis.get(&(brick, face)).copied().flatten();
            println!("{name:<22} brick {brick:?} face {face}: {v:?} (expected {expected})");
        }
    }
}

include!("gpu_bake/glass.rs");
