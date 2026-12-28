//! The sky a face shows while its chunk holds no light record (ADR-0103), stepped headless on
//! the software adapter through the live queue (`support::queue`'s rigs, test counts, light
//! radius 1).
//!
//! One chunk of a 7 x 7 x 3 world (`z` -1 to 1), [`HELD`], is held back as a streamer holds a
//! chunk it owes (not resident full), so it and every chunk whose reach holds it wait, and the
//! ring of chunks two out bakes (their reach inside the world): the level-2 parent cell over
//! [`HELD`] holds records of that ring, its level-1 cell none. The floor faces of [`HELD`] read are the ones [`floor_pixels`] names, and what a frame
//! shows there is the visibility pair's mean (its r), read with a sun up so the light pass writes
//! the pair it shades with.

use flythrough::test_support as support;

use flythrough::cave::ROCK;
use std::collections::BTreeMap;

use support::queue::*;
use svet_render::debug;
use svet_render::settings::LookSettings;
use svet_render::sky::{Body, Sky};
use svet_render::test_support::FrameSetters;
use svet_world::{AIR, ChunkCoord, ChunkExtent, FnSource, World};

/// The floor's top: rock under this `z` in every column.
const FLOOR_TOP: i32 = 16;
/// The slab's underside, 12 voxels over the floor; the slab is 2 voxels thick.
const SLAB_Z: i32 = FLOOR_TOP + 12;
/// The chunk held back, the middle of the world.
const HELD: [i32; 3] = [3, 3, 0];
/// The held chunk's box in x and y, voxels.
const HELD_XY: std::ops::Range<i32> = 192..256;

fn held_out(c: ChunkCoord) -> bool {
    c.0 != HELD
}

fn every(_: ChunkCoord) -> bool {
    true
}

/// The world's extent: 7 x 7 chunks, `z` -1 to 1.
fn extent() -> ChunkExtent {
    ChunkExtent::new([0, 0, -1], [7, 7, 3])
}

/// The open slab: rock under [`FLOOR_TOP`], and a slab of rock over the held chunk alone
/// (`z` [`SLAB_Z`]..+2, x and y over [`HELD_XY`]), open on its four sides.
fn slab_world() -> World {
    World::generate(
        extent(),
        &FnSource(|p: [i32; 3]| {
            let over = HELD_XY.contains(&p[0]) && HELD_XY.contains(&p[1]);
            if p[2] < FLOOR_TOP || (over && (SLAB_Z..SLAB_Z + 2).contains(&p[2])) {
                ROCK
            } else {
                AIR
            }
        }),
        &support::cave_table(),
    )
}

/// A closed box over the floor: walls one voxel thick and the slab's roof (at [`SLAB_Z`])
/// around chunks 1 to 5 in x and y (voxels 64..384), open air outside it, rock under
/// [`FLOOR_TOP`]. [`HELD`] and the ring two out that bakes first lie inside it, so the level-2
/// parent over [`HELD`] holds records baked inside the box: its floor's and its roof's upper
/// face's, one mean by direction.
fn room_world() -> World {
    let (lo, hi) = (64, 384);
    World::generate(
        extent(),
        &FnSource(move |p: [i32; 3]| {
            let over = (lo..hi).contains(&p[0]) && (lo..hi).contains(&p[1]);
            let edge = p[0] == lo || p[0] == hi - 1 || p[1] == lo || p[1] == hi - 1;
            let wall = over && edge && (FLOOR_TOP..SLAB_Z).contains(&p[2]);
            let roof = over && (SLAB_Z..SLAB_Z + 2).contains(&p[2]);
            if p[2] < FLOOR_TOP || wall || roof {
                ROCK
            } else {
                AIR
            }
        }),
        &support::cave_table(),
    )
}

/// Steps until [`HELD`] holds a block, or the zero rule has answered it (`zeroed`: its footprint
/// buried, no block and no job), and none of `px` reads a no-record word, then 18 frames more:
/// the last frame's read.
fn landed_read(q: &mut Q, px: &[usize]) -> Vec<([f32; 4], f32, u8)> {
    for _ in 0..MAX_STEPS {
        q.step();
        let read = render_read(q);
        let done = q.target(HELD).is_some() || q.q().tracks(ChunkCoord(HELD)).contains(&"zeroed");
        if done && px.iter().all(|&i| !no_record(read[i].2)) {
            let mut read = read;
            for _ in 0..18 {
                q.step();
                read = render_read(q);
            }
            return read;
        }
    }
    panic!("the held chunk's record did not land: {:?}", q.q().stats());
}

/// `world`'s rig: the eye in the held chunk under the slab's height, looking along +x pitched
/// down onto its floor; a sun up; [`HELD`] not resident full; stepped until every chunk two out
/// of it holds a block (each ready, its reach clear of [`HELD`]) and [`HELD`] holds none.
fn held_rig(world: World) -> Option<Q> {
    let setup = Setup {
        light_radius: 1,
        ..Setup::at([200.0, 224.0, (SLAB_Z - 4) as f32])
    };
    let (writer, _residency) = world.into_writer();
    let mut q = rig(writer, &setup)?;
    q.resident = Some(held_out);
    q.frame.light_mut().set_count_store(true);
    q.lod_radius = Some(8);
    q.full_radius = Some(8);
    q.camera.pitch = -0.7;
    q.frame.set_sky(Some(Sky {
        altitude_zero_z: FLOOR_TOP as f32,
        ..Sky::new(Body::sun([0.4, 0.3, 0.866]), Body::moon([0.0, 0.0, -1.0]))
    }));
    let ring: Vec<[i32; 3]> = (1..6)
        .flat_map(|y| (1..6).map(move |x| [x, y, 0]))
        .filter(|c| (c[0] - HELD[0]).abs().max((c[1] - HELD[1]).abs()) == 2)
        .collect();
    for _ in 0..MAX_STEPS {
        q.step();
        if ring.iter().all(|c| q.target(*c).is_some()) {
            assert!(q.target(HELD).is_none(), "the held chunk baked");
            return Some(q);
        }
    }
    panic!("the ring two out did not bake: {:?}", q.q().stats());
}

/// Releases [`HELD`] as a streamer's arrival does: resident full from now on, and its chunk
/// taken out of the world and put back, so the mirror notes it changed and the queue reads its
/// reach and its neighbours' again.
fn release(q: &mut Q) {
    q.resident = Some(every);
    let chunk = q
        .world
        .store()
        .remove(ChunkCoord(HELD))
        .expect("the held chunk");
    let chunk = chunk.read().expect("the chunk's lock").clone();
    q.world.store().insert(ChunkCoord(HELD), chunk);
}

/// One frame rendered; then per lighting pixel its hit and the visibility pair's mean and the
/// moments' source word it wrote.
fn render_read(q: &mut Q) -> Vec<([f32; 4], f32, u8)> {
    q.frame
        .render_once(&q.gpu, &q.camera, &svet_render::LightSettings::default());
    let (d, qu) = (&q.device, &q.queue);
    let hits = debug::read_rgba32f(d, qu, debug::light_hit_positions(&q.frame));
    let pair = debug::read_rgba16f(d, qu, debug::visibility_pair(&q.frame));
    let m = debug::read_rgba16f(d, qu, debug::moments(&q.frame));
    hits.iter()
        .zip(&pair)
        .zip(&m)
        .map(|((h, p), m)| (*h, p[0], debug::source_word(m[3])))
        .collect()
}

/// The lighting pixels on the held chunk's floor at least 8 voxels inside its box (under the
/// slab, at least 8 voxels from its edges).
fn floor_pixels(read: &[([f32; 4], f32, u8)]) -> Vec<usize> {
    let inner = |v: f32| (HELD_XY.start + 8) as f32 <= v && v < (HELD_XY.end - 8) as f32;
    read.iter()
        .enumerate()
        .filter(|(_, (h, _, _))| {
            h[3] < 1e30 && (h[2] - FLOOR_TOP as f32).abs() < 1e-3 && inner(h[0]) && inner(h[1])
        })
        .map(|(i, _)| i)
        .collect()
}

/// The lighting pixels on the floor past the held chunk in x, at least 8 voxels clear of the
/// slab's box: open ground in a chunk whose reach holds [`HELD`], so it holds no record.
fn open_floor_pixels(read: &[([f32; 4], f32, u8)]) -> Vec<usize> {
    read.iter()
        .enumerate()
        .filter(|(_, (h, _, w))| {
            h[3] < 1e30
                && (h[2] - FLOOR_TOP as f32).abs() < 1e-3
                && h[0] >= (HELD_XY.end + 8) as f32
                && h[0] < 312.0
                && no_record(*w)
        })
        .map(|(i, _)| i)
        .collect()
}

/// The crown's sheet of [`crown_world`]: one voxel thick, 28 voxels over the floor.
const CROWN_Z: i32 = FLOOR_TOP + 28;
/// The trunk's face toward the eye, and its span in y.
const TRUNK_X: i32 = 224;
const TRUNK_Y: std::ops::Range<i32> = 216..232;

/// A trunk under a porous crown: rock under [`FLOOR_TOP`], a trunk of rock in the held chunk
/// (x from [`TRUNK_X`] 12 voxels, y over [`TRUNK_Y`]) up to the crown, and the crown a sheet
/// at [`CROWN_Z`] over chunks 2 to 4 in x and y, three voxels in four of it gaps (one voxel
/// in each 2 x 2 square is rock): each column map cell holds a voxel of it, so the map reads
/// a roof.
fn crown_world() -> World {
    World::generate(
        extent(),
        &FnSource(|p: [i32; 3]| {
            let trunk = (TRUNK_X..TRUNK_X + 12).contains(&p[0])
                && TRUNK_Y.contains(&p[1])
                && p[2] < CROWN_Z;
            let under = (128..320).contains(&p[0]) && (128..320).contains(&p[1]);
            let leaf = under && p[2] == CROWN_Z && p[0] % 16 >= 8;
            if p[2] < FLOOR_TOP || trunk || leaf {
                ROCK
            } else {
                AIR
            }
        }),
        &support::cave_table(),
    )
}

/// The lighting pixels on the trunk's face toward the eye, at least 2 voxels inside its edges,
/// the floor and the crown.
fn trunk_pixels(read: &[([f32; 4], f32, u8)]) -> Vec<usize> {
    read.iter()
        .enumerate()
        .filter(|(_, (h, _, _))| {
            h[3] < 1e30
                && (h[0] - TRUNK_X as f32).abs() < 1e-3
                && (TRUNK_Y.start + 2) as f32 <= h[1]
                && h[1] < (TRUNK_Y.end - 2) as f32
                && (FLOOR_TOP + 2) as f32 <= h[2]
                && h[2] < (CROWN_Z - 2) as f32
        })
        .map(|(i, _)| i)
        .collect()
}

/// Plan 0145 Phase 2 (ADR-0118): a trunk under a porous crown, its chunk held out, is lit
/// before its bake. The trunk's face holds no record and no parent's (the ring that baked is
/// flat ground, with no face of its direction), and its lifted point is under the crown, so
/// the held value is 0; the light pass casts the sky ray there instead, and the pair takes
/// its samples (the light history and the far normal's band on, as every profile has them:
/// the pair takes a sample only where the far normal's weight is 1). At each frame from the
/// 16th after a history reset to the 24th every read pixel's word is
/// [`debug::SOURCE_NO_VALUE`] (the ray cast), and each face's sky visibility is at least half
/// its baked record's. A face is a record's cell, 8 voxels of the trunk's face a side: its
/// read pixels' mean, against the mean of what the same pixels show once the chunk is
/// released and its record has landed 18 frames back (a pixel alone is one binary sample a
/// frame; the per-pixel count is printed).
#[test]
fn a_trunk_under_a_porous_crown_is_lit_before_its_bake() {
    let Some(mut q) = held_rig(crown_world()) else {
        return;
    };
    q.camera.pitch = 0.0;
    q.frame.set_look(LookSettings {
        far_normal: LookSettings::DEFAULT_FAR_NORMAL,
        ..LookSettings::default()
    });
    q.frame.reset_history();
    let mut frames = Vec::new();
    for _ in 0..24 {
        frames.push(render_read(&mut q));
    }
    let px = trunk_pixels(&frames[0]);
    assert!(px.len() >= 20, "rig fault: {} trunk pixels", px.len());
    release(&mut q);
    let after = landed_read(&mut q, &px);
    let mut faces: BTreeMap<[i32; 2], Vec<usize>> = BTreeMap::new();
    let mut words = [0usize; 12];
    let (mut low_px, mut least) = (0usize, f32::MAX);
    for &i in &px {
        let h = frames[0][i].0;
        faces
            .entry([h[1].floor() as i32 >> 3, h[2].floor() as i32 >> 3])
            .or_default()
            .push(i);
        assert_eq!(after[i].2, debug::SOURCE_RECORD, "pixel {i}'s landed word");
        least = least.min(after[i].1);
        for read in &frames[15..] {
            words[usize::from(read[i].2).min(11)] += 1;
            low_px += usize::from(read[i].1 < 0.5 * after[i].1);
        }
    }
    // The least face mean over its record's, with the face, the frame and both means.
    let mut worst = (f32::MAX, [0; 2], 0usize, 0.0f32, 0.0f32);
    for (cell, at) in &faces {
        let mean = |read: &[([f32; 4], f32, u8)]| {
            at.iter().map(|&i| read[i].1).sum::<f32>() / at.len() as f32
        };
        let r = mean(&after);
        for (f, read) in frames.iter().enumerate().skip(15) {
            let e = mean(read);
            if e / r < worst.0 {
                worst = (e / r, *cell, f + 1, e, r);
            }
        }
    }
    let mean16 = px.iter().map(|&i| frames[15][i].1).sum::<f32>() / px.len() as f32;
    let records = px.iter().map(|&i| after[i].1).sum::<f32>() / px.len() as f32;
    println!(
        "{} trunk pixels on {} faces, frames 16 to 24: words {words:?}; the least face over its \
         record {:.3} (face {:?}, frame {}: {:.4} against {:.4}); every pixel's mean at frame 16 \
         {mean16:.4}, the records' {records:.4}, the least record {least:.4}; {low_px} pixel \
         readings under half the pixel's record",
        px.len(),
        faces.len(),
        worst.0,
        worst.1,
        worst.2,
        worst.3,
        worst.4
    );
    assert!(least >= 0.05, "rig fault: a record reads {least}");
    assert!(
        faces.values().all(|at| at.len() >= 4),
        "rig fault: a face of under 4 pixels: {:?}",
        faces.values().map(Vec::len).collect::<Vec<_>>()
    );
    let rays = words[usize::from(debug::SOURCE_NO_VALUE)];
    assert_eq!(
        rays,
        px.len() * 9,
        "a reading's word is not the ray's: {words:?}"
    );
    assert!(
        worst.0 >= 0.5,
        "face {:?} at frame {} reads {} before its bake against its record {}",
        worst.1,
        worst.2,
        worst.3,
        worst.4
    );
}

/// Whether source word `w` names a face with no record.
fn no_record(w: u8) -> bool {
    (debug::SOURCE_OWN_SUMMARY..=debug::SOURCE_HORIZON).contains(&w)
}

/// Plan 0124 Phase 7, `gpu_no_record` bar 1: the floor under the open slab, before its chunk
/// bakes, shows a sky visibility of at least 0.05 at every read pixel. The floor is covered
/// (under its own column's top), but the rig takes no light
/// history (the library's default), so the light pass draws no sky ray there and the floor
/// holds its value (Plan 0145 Phase 2b), its word [`debug::SOURCE_LEVEL2`]: the level-2
/// parent's value under [`debug::COVER_CAP`] (the parent, baked over the open ring, holds 1.0
/// for the up direction), exactly the cap within 2/255. The open floor past the slab keeps its
/// held value and its held word. The read is the fourth frame after a history reset, the queue
/// not stepped.
#[test]
fn a_floor_under_a_slab_shows_sky_before_its_chunk_bakes() {
    let Some(mut q) = held_rig(slab_world()) else {
        return;
    };
    q.frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    q.frame.reset_history();
    let mut read = Vec::new();
    for _ in 0..4 {
        read = render_read(&mut q);
    }
    let px = floor_pixels(&read);
    assert!(px.len() >= 20, "rig fault: {} floor pixels", px.len());
    let e: Vec<f32> = px.iter().map(|&i| read[i].1).collect();
    let words: Vec<u8> = px.iter().map(|&i| read[i].2).collect();
    let (lo, hi) = e
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    println!(
        "held: {} floor pixels, e {lo:.4} to {hi:.4}, words {:?}",
        px.len(),
        words.iter().fold([0usize; 12], |mut n, &w| {
            n[usize::from(w).min(11)] += 1;
            n
        })
    );
    assert!(
        words.iter().all(|&w| no_record(w)),
        "a read pixel holds a record: {words:?}"
    );
    // ADR-0118: a face in the open keeps its held value and casts no ray.
    let open = open_floor_pixels(&read);
    assert!(open.len() >= 20, "rig fault: {} open pixels", open.len());
    let bits = open.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &i| {
        (h ^ u64::from(read[i].1.to_bits())).wrapping_mul(0x0100_0000_01b3)
    });
    println!(
        "{} open floor pixels with no record, their values' hash {bits:016x}",
        open.len()
    );
    for &i in &open {
        assert!(
            (debug::SOURCE_LEVEL1..=debug::SOURCE_HORIZON).contains(&read[i].2),
            "an open floor pixel's word {} is not a held one",
            read[i].2
        );
    }
    for (e, w) in e.into_iter().zip(words) {
        assert_eq!(
            w,
            debug::SOURCE_LEVEL2,
            "the held value's word under cover with no ray drawn"
        );
        assert!(
            (e - debug::COVER_CAP).abs() <= 2.0 / 255.0,
            "a covered floor pixel reads {e}, not the cover cap {}",
            debug::COVER_CAP
        );
    }
    assert!(lo >= 0.05, "the least floor visibility {lo}");
}

/// The far normal's band of [`a_near_covered_face_casts_its_sky_ray`], pixels a voxel spans:
/// every floor pixel this rig reads is nearer than the band (`far_normal_weight == 0.0`).
const NEAR_BAND: [f32; 2] = [0.1, 0.2];

/// Plan 0145 Phase 8: a near covered no-record face casts and accumulates its sky ray under
/// `light_history_far`, even where `far_normal_weight == 0.0` (under [`NEAR_BAND`]). Checked on
/// both [`slab_world`] (all covered floor pixels carry `vis.a != 0`, [`debug::SOURCE_NO_VALUE`],
/// median within 0.15 of its baked record ~0.129, and values spanning above and below
/// [`debug::COVER_CAP`] rather than held flat at 0.15) and [`crown_world`] (close trunk pixels
/// under a porous crown carry `vis.a != 0`, [`debug::SOURCE_NO_VALUE`], and median above
/// [`debug::COVER_CAP`] and within 0.15 of their baked record ~0.19).
#[test]
fn a_near_covered_face_casts_its_sky_ray() {
    let Some(mut q) = held_rig(slab_world()) else {
        return;
    };
    q.frame.set_look(LookSettings {
        far_normal: NEAR_BAND,
        ..LookSettings::default()
    });
    q.frame.reset_history();
    let mut read = Vec::new();
    for _ in 0..16 {
        read = render_read(&mut q);
    }
    let samples = debug::read_rgba8(&q.device, &q.queue, debug::visibility_samples(&q.frame));
    let px = floor_pixels(&read);
    assert!(px.len() >= 20, "rig fault: {} floor pixels", px.len());
    let words = px.iter().fold([0usize; 12], |mut n, &i| {
        n[usize::from(read[i].2).min(11)] += 1;
        n
    });
    let flagged = px.iter().filter(|&&i| samples[4 * i + 3] != 0).count();
    let mut unbaked: Vec<f32> = px.iter().map(|&i| read[i].1).collect();
    unbaked.sort_by(f32::total_cmp);
    let med_unbaked = unbaked[unbaked.len() / 2];
    release(&mut q);
    let after = landed_read(&mut q, &px);
    let mut baked: Vec<f32> = px.iter().map(|&i| after[i].1).collect();
    baked.sort_by(f32::total_cmp);
    let med_baked = baked[baked.len() / 2];
    println!(
        "slab: {} near covered floor pixels at frame 16: words {words:?}, {flagged} with vis.a != 0, \
         unbaked median {med_unbaked:.4} (range {:.4}..{:.4}), baked median {med_baked:.4} \
         (|diff| {:.4})",
        px.len(),
        unbaked[0],
        unbaked[unbaked.len() - 1],
        (med_unbaked - med_baked).abs()
    );
    for &i in &px {
        assert_ne!(samples[4 * i + 3], 0, "slab pixel {i}'s sample flag");
        assert_eq!(read[i].2, debug::SOURCE_NO_VALUE, "slab pixel {i}'s word");
        assert_eq!(
            after[i].2,
            debug::SOURCE_RECORD,
            "slab pixel {i}'s landed word"
        );
    }
    assert!(
        unbaked[unbaked.len() - 1] > debug::COVER_CAP + 0.05
            && unbaked[0] < debug::COVER_CAP - 0.05,
        "slab floor values {:.4}..{:.4} appear held near COVER_CAP {}",
        unbaked[0],
        unbaked[unbaked.len() - 1],
        debug::COVER_CAP
    );
    assert!(
        (med_unbaked - med_baked).abs() <= 0.15,
        "slab median unbaked visibility {med_unbaked:.4} differs from baked {med_baked:.4} by over 0.15"
    );

    // Close covered trunk under a porous crown with far_normal_weight == 0.0: held fallback is
    // 0.0 (pitch black), while traced sky visibility converges above COVER_CAP and near baked.
    let Some(mut cq) = held_rig(crown_world()) else {
        return;
    };
    cq.camera.pitch = 0.0;
    cq.frame.set_look(LookSettings {
        far_normal: NEAR_BAND,
        ..LookSettings::default()
    });
    cq.frame.reset_history();
    let mut cread = Vec::new();
    for _ in 0..16 {
        cread = render_read(&mut cq);
    }
    let csamples = debug::read_rgba8(&cq.device, &cq.queue, debug::visibility_samples(&cq.frame));
    let cpx = trunk_pixels(&cread);
    assert!(cpx.len() >= 20, "rig fault: {} trunk pixels", cpx.len());
    let cwords = cpx.iter().fold([0usize; 12], |mut n, &i| {
        n[usize::from(cread[i].2).min(11)] += 1;
        n
    });
    let cflagged = cpx.iter().filter(|&&i| csamples[4 * i + 3] != 0).count();
    let mut cunbaked: Vec<f32> = cpx.iter().map(|&i| cread[i].1).collect();
    cunbaked.sort_by(f32::total_cmp);
    let cmed_unbaked = cunbaked[cunbaked.len() / 2];
    release(&mut cq);
    let cafter = landed_read(&mut cq, &cpx);
    let mut cbaked: Vec<f32> = cpx.iter().map(|&i| cafter[i].1).collect();
    cbaked.sort_by(f32::total_cmp);
    let cmed_baked = cbaked[cbaked.len() / 2];
    println!(
        "crown: {} near trunk pixels at frame 16: words {cwords:?}, {cflagged} with vis.a != 0, \
         unbaked median {cmed_unbaked:.4} (range {:.4}..{:.4}), baked median {cmed_baked:.4} \
         (|diff| {:.4})",
        cpx.len(),
        cunbaked[0],
        cunbaked[cunbaked.len() - 1],
        (cmed_unbaked - cmed_baked).abs()
    );
    for &i in &cpx {
        assert_ne!(csamples[4 * i + 3], 0, "trunk pixel {i}'s sample flag");
        assert_eq!(cread[i].2, debug::SOURCE_NO_VALUE, "trunk pixel {i}'s word");
        assert_eq!(
            cafter[i].2,
            debug::SOURCE_RECORD,
            "trunk pixel {i}'s landed word"
        );
    }
    assert!(
        cmed_unbaked > debug::COVER_CAP,
        "trunk median unbaked visibility {cmed_unbaked:.4} is not above COVER_CAP {}",
        debug::COVER_CAP
    );
    assert!(
        (cmed_unbaked - cmed_baked).abs() <= 0.15,
        "trunk median unbaked visibility {cmed_unbaked:.4} differs from baked {cmed_baked:.4} by over 0.15"
    );
}

/// The start point's move inside a landing, in visibility (Plan 0124 Phase 7; the landing
/// bar itself is Plan 0131's): the floor's changes over +0..+15 may sum past `|before - r|` by
/// this. Read on this rig (lavapipe, 2026-12-05): see the readings log.
const START_MOVE: f32 = 2.0 / 255.0;

/// Plan 0124 Phase 7, `gpu_no_record` bar 2 (as amended after the still-hit re-read): the held
/// chunk is released and the queue steps a frame a frame, the camera still. Frame +0 is the
/// first whose read pixels name their record. Under the picked arm every floor pixel reaches
/// its record by +16: its value at +15 is within 2/255 of `r` (its value at +18), each change
/// at +16..+18 is at most 2/255, and its changes over +0..+15 sum to at most
/// `|before - r|` + [`START_MOVE`], `before` its value the frame before +0.
#[test]
fn a_landing_reaches_its_record_by_frame_16() {
    let Some(mut q) = held_rig(slab_world()) else {
        return;
    };
    q.frame.reset_history();
    let mut read = Vec::new();
    for _ in 0..4 {
        read = render_read(&mut q);
    }
    let px = floor_pixels(&read);
    assert!(px.len() >= 20, "rig fault: {} floor pixels", px.len());
    release(&mut q);
    let mut shown: Vec<Vec<f32>> = vec![px.iter().map(|&i| read[i].1).collect()];
    let mut landed = None;
    for step in 0..MAX_STEPS {
        q.step();
        let read = render_read(&mut q);
        let words: Vec<u8> = px.iter().map(|&i| read[i].2).collect();
        shown.push(px.iter().map(|&i| read[i].1).collect());
        if landed.is_none() && words.iter().all(|&w| w == debug::SOURCE_RECORD) {
            landed = Some(shown.len() - 1);
        } else if landed.is_none() {
            assert!(
                words
                    .iter()
                    .all(|&w| no_record(w) || w == debug::SOURCE_RECORD),
                "step {step}: {words:?}"
            );
        }
        if landed.is_some_and(|l| shown.len() > l + 18) {
            break;
        }
    }
    let l = landed.expect("the floor's record landed");
    let mut worst = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for (k, _) in px.iter().enumerate() {
        let v = |f: usize| shown[f][k];
        let (before, r) = (v(l - 1), v(l + 18));
        let fade: f32 = (l..=l + 15).map(|f| (v(f) - v(f - 1)).abs()).sum();
        let tail = (l + 16..=l + 18)
            .map(|f| (v(f) - v(f - 1)).abs())
            .fold(0.0f32, f32::max);
        let at15 = (v(l + 15) - r).abs();
        worst.0 = worst.0.max(fade - (before - r).abs());
        worst.1 = worst.1.max(tail);
        worst.2 = worst.2.max(at15);
        worst.3 = worst.3.max((before - r).abs());
        assert!(
            at15 <= 2.0 / 255.0,
            "pixel {k}: +15 {} against r {r}",
            v(l + 15)
        );
        assert!(
            tail <= 2.0 / 255.0,
            "pixel {k}: a change of {tail} at +16..+18"
        );
        assert!(
            fade <= (before - r).abs() + START_MOVE,
            "pixel {k}: changes over +0..+15 sum to {fade}, before {before}, r {r}"
        );
    }
    println!(
        "{} floor pixels landed at frame {l} after the release; the largest: |before - r| {:.4}, \
         sum of changes over +0..+15 past it {:.5}, change at +16..+18 {:.5}, |+15 - r| {:.5}",
        px.len(),
        worst.3,
        worst.0,
        worst.1,
        worst.2
    );
}

/// Plan 0124 Phase 7, `gpu_no_record` bar 3: a closed box's inner floor, its chunk unbaked,
/// shows at most its record + [`debug::COVER_CAP`] + 2/255 under the picked arm (the default)
/// at every read pixel, each pixel's word [`debug::SOURCE_LEVEL2`]: the floor is covered, but
/// the rig takes no light history, so no sky ray is drawn there and the floor holds the
/// parent's value (its mean over the box's floor and roof reads about 0.5) under the cap
/// (Plan 0145 Phase 2b). The record is what the same pixel
/// shows once the held chunk is released and its record has landed 18 frames back. The box is
/// [`room_world`]'s.
#[test]
fn a_closed_box_s_unbaked_floor_reads_at_most_its_record_and_the_cover_cap() {
    let Some(mut q) = held_rig(room_world()) else {
        return;
    };
    q.frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    q.frame.reset_history();
    let mut read = Vec::new();
    for _ in 0..4 {
        read = render_read(&mut q);
    }
    let px = floor_pixels(&read);
    assert!(px.len() >= 20, "rig fault: {} floor pixels", px.len());
    let unbaked: Vec<u8> = px.iter().map(|&i| read[i].2).collect();
    assert!(
        unbaked.iter().all(|&w| w == debug::SOURCE_LEVEL2),
        "an unbaked floor pixel's word is not the held parent's: {unbaked:?}"
    );
    let e: Vec<f32> = px.iter().map(|&i| read[i].1).collect();
    release(&mut q);
    let after = landed_read(&mut q, &px);
    let over: Vec<f32> = px
        .iter()
        .enumerate()
        .map(|(k, &i)| e[k] - after[i].1)
        .collect();
    let worst = over.iter().copied().fold(f32::MIN, f32::max);
    let (elo, ehi) = e
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    let rhi = px.iter().map(|&i| after[i].1).fold(f32::MIN, f32::max);
    let words = px.iter().fold([0usize; 12], |mut n, &i| {
        n[usize::from(after[i].2).min(11)] += 1;
        n
    });
    println!(
        "{} inner floor pixels: unbaked {elo:.4} to {ehi:.4}, words {:?}; landed up to {rhi:.4}, words {words:?}, tracks {:?}; the largest unbaked value over its record {worst:.4}",
        px.len(),
        px.iter().fold([0usize; 12], |mut n, &i| {
            n[usize::from(read[i].2).min(11)] += 1;
            n
        }),
        q.q().tracks(ChunkCoord(HELD))
    );
    assert!(
        worst <= debug::COVER_CAP + 2.0 / 255.0,
        "{} pixels: an unbaked value {worst} over its record",
        px.len()
    );
}

const CANYON_FLOOR_Z: i32 = -560;
const CANYON_WALL_X: i32 = 176;
const CANYON_WALL_TOP: i32 = -514;
const CANYON_HELD: [i32; 3] = [3, 3, -9];

fn canyon_held_out(c: ChunkCoord) -> bool {
    c.0 != CANYON_HELD
}

/// Builds a negative-`z` open canyon rig with `clip_window > 0`, a west wall shadowing the floor
/// of [`CANYON_HELD`], and the live queue started before `GpuWorld::set_far`.
fn negative_z_canyon_rig() -> Option<Q> {
    let ext = ChunkExtent::new([0, 0, -10], [7, 7, 3]);
    let world = World::generate(
        ext,
        &FnSource(|p: [i32; 3]| {
            if p[2] < CANYON_FLOOR_Z || (p[0] < CANYON_WALL_X && p[2] < CANYON_WALL_TOP) {
                ROCK
            } else {
                AIR
            }
        }),
        &support::cave_table(),
    );
    let (writer, _residency) = world.into_writer();
    let (device, queue) = support::software_device(64 << 20)?;
    let eye = [224.0f32, 224.0, (CANYON_FLOOR_Z + 40) as f32];
    let world_arc = std::sync::Arc::clone(writer.world());
    let cfg = svet_render::GpuWorldConfig {
        budget_bytes: 64 << 20,
        light_radius: 1,
        clip_window: 2,
        clip_records: 128,
        clip_quads: 1 << 16,
        ..svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(ext))
    };
    let mut gpu = svet_render::GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(svet_world::VoxelCoord(eye.map(|v| v.floor() as i32)));
    support::sync_now(&mut gpu, &world_arc).expect("mirror fits");
    let setup = Setup {
        light_radius: 1,
        ..Setup::at(eye)
    };
    let mut frame = new_frame(&device, &queue, setup.pool_bytes);
    frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        lamp_bounce: false,
        exposure: svet_render::exposure::Exposure::Manual(0.01),
        bake_pool_bytes: setup.pool_bytes,
        ..svet_render::settings::Lighting::default()
    });
    frame
        .light_mut()
        .start_bake_queue(&gpu, setup.counts.clone(), setup.slice);
    frame.light_mut().set_count_store(true);
    frame.set_sky(Some(Sky {
        altitude_zero_z: CANYON_FLOOR_Z as f32,
        ..Sky::new(Body::sun([-0.866, 0.0, 0.5]), Body::moon([0.0, 0.0, -1.0]))
    }));
    let mut cam = camera_at(eye);
    cam.pitch = -1.3;
    Some(Q {
        device,
        queue,
        gpu,
        world: world_arc,
        writer,
        frame,
        cfg,
        camera: cam,
        counts: setup.counts,
        samples: None,
        last_step_ms: 0.0,
        resident: Some(canyon_held_out),
        full_radius: Some(8),
        lod_radius: Some(8),
        focal_px: None,
    })
}

/// Regression test for negative-`z` open canyon floors baked or rendered after `GpuWorld::set_far`
/// replaces `level_columns`:
/// 1. `Frame::bake_queue_step` must bind the live `level_columns` texture through `BindCache`
///    instead of holding a stale pre-`set_far` `1 x 1 x 3` sentinel whose zero texel acted as a
///    `z = 0` ceiling over negative-`z` worlds (`z <= -512` baked to 0.0 sky / `#000000`).
/// 2. Newly created `level_columns` textures must initialize to `COLUMN_NONE` (`i32::MIN`) rather
///    than `0` so unflushed tiles never shadow negative-`z` worlds before their first flush.
#[test]
fn a_negative_z_open_canyon_keeps_sky_after_far_field_enables() {
    let Some(mut q) = negative_z_canyon_rig() else {
        return;
    };

    // Phase 1: pre-roll a chunk before `set_far` so `BakeQueue`'s world bind group is warm.
    let pre_roll_chunk = [5, 3, -9];
    for _ in 0..MAX_STEPS {
        q.step();
        if q.target(pre_roll_chunk).is_some() {
            break;
        }
    }
    assert!(
        q.target(pre_roll_chunk).is_some(),
        "pre-roll neighbor chunk did not bake: {:?}",
        q.q().stats()
    );
    assert!(
        q.target(CANYON_HELD).is_none(),
        "held canyon chunk must remain unbaked during pre-roll"
    );

    // Phase 2: enable far field after pre-roll (replaces `level_columns`) and verify the unbaked
    // sun-shadowed open floor inside `switch_t[0]` receives sky light even before tiles flush.
    let switch_t = [200.0, 400.0, 800.0, f32::MAX, f32::MAX, 1600.0];
    q.gpu.set_far(1, switch_t);
    q.frame.set_far_field(true, switch_t);
    q.frame.reset_history();
    let before = render_read(&mut q);
    let canyon_px: Vec<usize> = before
        .iter()
        .enumerate()
        .filter(|(_, (h, _, _))| {
            h[3] < 1e30
                && (h[2] - CANYON_FLOOR_Z as f32).abs() < 1e-3
                && (196.0..252.0).contains(&h[0])
                && (196.0..252.0).contains(&h[1])
        })
        .map(|(i, _)| i)
        .collect();
    assert!(
        canyon_px.len() >= 20,
        "rig fault: only {} canyon floor pixels in held chunk",
        canyon_px.len()
    );
    let before_min = canyon_px
        .iter()
        .map(|&i| before[i].1)
        .fold(f32::MAX, f32::min);
    assert!(
        before_min >= 0.35,
        "unbaked negative-z canyon floor inside switch_t[0] collapsed to vis {before_min:.4}"
    );

    // Phase 3: release the held chunk and bake it after `set_far` replaced `level_columns`.
    q.resident = Some(every);
    let chunk = q
        .world
        .store()
        .remove(ChunkCoord(CANYON_HELD))
        .expect("held canyon chunk");
    let chunk = chunk.read().expect("chunk lock").clone();
    q.world.store().insert(ChunkCoord(CANYON_HELD), chunk);

    let mut after = Vec::new();
    let mut landed = false;
    for _ in 0..MAX_STEPS {
        q.step();
        if q.target(CANYON_HELD).is_some() {
            q.frame.reset_history();
            let read = render_read(&mut q);
            if canyon_px.iter().all(|&i| read[i].2 == debug::SOURCE_RECORD) {
                after = read;
                landed = true;
                break;
            }
        }
    }
    assert!(
        landed,
        "held canyon chunk did not land after set_far: {:?}",
        q.q().stats()
    );

    let pair = debug::read_rgba16f(&q.device, &q.queue, debug::visibility_pair(&q.frame));
    let rgba = debug::read_rgba8(&q.device, &q.queue, q.frame.target());
    let mut min_vis = f32::MAX;
    let mut max_sun = 0.0f32;
    let mut min_rgb = u8::MAX;
    for &i in &canyon_px {
        assert_eq!(
            after[i].2,
            debug::SOURCE_RECORD,
            "canyon floor pixel {i} must read its post-set_far baked record"
        );
        min_vis = min_vis.min(after[i].1);
        max_sun = max_sun.max(pair[i][1]);
        let peak = rgba[4 * i].max(rgba[4 * i + 1]).max(rgba[4 * i + 2]);
        min_rgb = min_rgb.min(peak);
    }
    println!(
        "negative-z canyon ({} shadowed floor px): unbaked min vis {before_min:.4}, post-set_far baked min vis {min_vis:.4}, max sun vis {max_sun:.4}, min shaded rgb peak {min_rgb}",
        canyon_px.len()
    );
    assert!(
        max_sun < 0.01,
        "rig fault: shadowed canyon floor received direct sun ({max_sun:.4})"
    );
    assert!(
        min_vis >= 0.35,
        "post-set_far baked negative-z canyon floor collapsed to vis {min_vis:.4}"
    );
    assert!(
        min_rgb >= 8,
        "post-set_far baked negative-z canyon floor rendered pitch black (rgb peak {min_rgb})"
    );
}
