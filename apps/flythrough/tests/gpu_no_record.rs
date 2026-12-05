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

mod support;

use flythrough::cave::ROCK;
use support::queue::*;
use svet_render::debug;
use svet_render::settings::{Lighting, NoRecordHold, NoRecordSky};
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

/// Sets the no-record arm and hold, keeping the rest of the frame's lighting.
fn set_arm(q: &mut Q, sky: NoRecordSky, hold: NoRecordHold) {
    let l = q.frame.lighting();
    q.frame.set_lighting(Lighting {
        no_record_sky: sky,
        no_record_hold: hold,
        ..l
    });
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

/// Whether source word `w` names a face with no record.
fn no_record(w: u8) -> bool {
    (debug::SOURCE_OWN_SUMMARY..=debug::SOURCE_HORIZON).contains(&w)
}

/// Plan 0124 Phase 7, `gpu_no_record` bar 1: the floor under the open slab, before its chunk
/// bakes, shows a sky visibility of at least 0.05 at every read pixel under the picked arm,
/// the default (`parents held`). Exactly [`debug::COVER_CAP`] within 2/255, word level 2: the
/// level-2 parent, baked over the open ring, holds 1.0 for the up direction, and the floor is
/// covered (under its own column's top), so the cap holds it. Under
/// `binary` (the column test: the slab is the top of every column over the floor) it reads 0,
/// with the value held (no sky ray) so the column's answer is what the pair holds. Each read
/// is the fourth frame after a history reset, the queue not stepped.
#[test]
fn a_floor_under_a_slab_shows_sky_before_its_chunk_bakes() {
    let d = Lighting::default();
    assert_eq!(
        (d.no_record_sky, d.no_record_hold),
        (NoRecordSky::Parents, NoRecordHold::Held),
        "the picked arm is the default"
    );
    let Some(mut q) = held_rig(slab_world()) else {
        return;
    };
    let mut seen = Vec::new();
    let mut parents = Vec::new();
    for (sky, hold) in [
        (NoRecordSky::Parents, NoRecordHold::Held),
        (NoRecordSky::Binary, NoRecordHold::Held),
    ] {
        set_arm(&mut q, sky, hold);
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
            "{} {}: {} floor pixels, e {lo:.4} to {hi:.4}, words {:?}",
            sky.name(),
            hold.name(),
            px.len(),
            words.iter().fold([0usize; 12], |mut n, &w| {
                n[usize::from(w).min(11)] += 1;
                n
            })
        );
        assert!(
            words.iter().all(|&w| no_record(w)),
            "{}: a read pixel holds a record: {words:?}",
            sky.name()
        );
        seen.push((lo, hi));
        if sky == NoRecordSky::Parents {
            parents = e.into_iter().zip(words).collect();
        }
    }
    for (e, w) in parents {
        assert_eq!(w, debug::SOURCE_LEVEL2, "the picked arm's word");
        assert!(
            (e - debug::COVER_CAP).abs() <= 2.0 / 255.0,
            "a covered floor pixel reads {e}, not the cover cap {}",
            debug::COVER_CAP
        );
    }
    assert!(
        seen[0].0 >= 0.05,
        "the picked arm's least floor visibility {}",
        seen[0].0
    );
    assert_eq!(seen[1], (0.0, 0.0), "binary's floor visibility");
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
/// at every read pixel, each pixel's word level 2: the parent is there (its mean over the box's
/// floor and roof reads about 0.5) and the cap holds it. The record is what the same pixel
/// shows once the held chunk is released and its record has landed 18 frames back. The box is
/// [`room_world`]'s.
#[test]
fn a_closed_box_s_unbaked_floor_reads_at_most_its_record_and_the_cover_cap() {
    let Some(mut q) = held_rig(room_world()) else {
        return;
    };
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
        "an unbaked floor pixel's word is not level 2: {unbaked:?}"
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
