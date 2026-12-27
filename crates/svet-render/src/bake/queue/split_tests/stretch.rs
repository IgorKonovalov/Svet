//! The ring-1 stretch (`ring1_cap`, Plan 0099 Phase 2e): a submit whose ring-1
//! dig jobs have more samples left than the cap, and at most the stretch times it, plans them
//! whole and nothing else.

use super::step::ring1_cap;
use super::*;
use crate::bake::job_loop::JobCtx;

const ROUND: u32 = 1000;
const CAP: u64 = 200_000;
const OTHER: [i32; 3] = [2, 0, 0];

/// A job of `faces` faces (four directions a brick), each drawing 2 000 samples.
fn job(c: [i32; 3], faces: u16) -> Job {
    let faces =
        ChunkFaces::from_bricks((0..faces / 4).map(|b| (b, (0..4u16).collect())), Vec::new());
    let samples = faces.faces() as u64 * 2000;
    Job {
        coord: ChunkCoord(c),
        faces,
        first_word: 0,
        kept_bricks: KeptBricks::default(),
        samples,
        brick_samples: None,
        tier: 0,
        class: JobClass::Other,
        in_view: true,
    }
}

/// Ring-1 jobs of `ring1` samples each (chunks `[0, 0, 0]`, `[1, 0, 0]`, ...) open ahead of an
/// open job that is not a dig's with 4 000 000 left, planned by one dispatch at `stretch` over
/// [`CAP`]: the cap sent, whether it stretched, each ring-1 job's planned samples and the other
/// job's.
fn plan(ring1: &[u64], stretch: f64) -> (u64, bool, Vec<u64>, u64) {
    let mut rig = Rig::new(None);
    rig.queue.settings.round = ROUND;
    rig.queue.settings.brick_samples = 2000;
    let settings = rig.queue.settings.clone();
    let run = BakeRun {
        mirror: &rig.shadow,
        world: &rig.world,
        sky: 0,
    };
    let ctx = JobCtx {
        run: &run,
        settings: &settings,
        round: ROUND,
        rounds_cap: 0,
    };
    let mut open = Vec::new();
    for (i, &n) in ring1.iter().enumerate() {
        let c = [i as i32, 0, 0];
        let mut j = job(c, (n / 2000) as u16);
        assert_eq!(j.samples, n);
        j.class = JobClass::Ring1;
        let id = rig.queue.lp.alloc_job_id();
        open.push(ctx.open(j, i + 1, id));
        rig.queue.dig_open.insert(
            c,
            DigChunk {
                near: true,
                ..DigChunk::default()
            },
        );
    }
    let other = job(OTHER, 2000);
    assert_eq!(other.samples, 4_000_000);
    let id = rig.queue.lp.alloc_job_id();
    open.push(ctx.open(other, 0, id));
    rig.queue.lp.open = open;
    rig.queue.lp.free.clear();
    rig.queue.lp.pending.clear();
    let chunks = rig.queue.ring1_chunks();
    let (cap, stretched) = ring1_cap(&rig.queue.lp, stretch, CAP, &chunks);
    rig.queue.lp.dispatch(
        &run,
        &mut rig.half,
        &mut rig.store,
        &settings,
        cap,
        &mut |_: &mut Store, _, _, _, _| {},
        &mut |_| {},
    );
    let drawn = |c: [i32; 3]| {
        rig.queue
            .lp
            .open
            .iter()
            .find(|j| j.coord.0 == c)
            .map_or(0, |j| j.states.iter().map(|s| u64::from(s.queued)).sum())
    };
    let ring = (0..ring1.len()).map(|i| drawn([i as i32, 0, 0])).collect();
    (cap, stretched, ring, drawn(OTHER))
}

/// Done when (1) of Plan 0099 Phase 2e. A ring-1 job of 240 000 samples ahead of an open job
/// that is not a dig's with 4 000 000 left, a cap of 200 000: at 1.0 and at 1.125 (225 000)
/// the submit plans 200 000 of ring 1, at most one round over, and none of the other job; at
/// 1.5 (300 000) all 240 000 and none of the other. Two ring-1 jobs of 160 000 and 96 000 at
/// 1.5: both whole, 256 000. A ring-1 job with 144 000 left at 1.5: the cap stays 200 000 and
/// the other job takes 56 000, at most one round over.
#[test]
fn ring_one_within_the_stretch_goes_whole() {
    let round = u64::from(ROUND);
    for stretch in [1.0, 1.125] {
        let (cap, stretched, ring, other) = plan(&[240_000], stretch);
        assert_eq!((cap, stretched), (CAP, false), "{stretch}: the priced cap");
        assert!(
            (CAP..=CAP + round).contains(&ring[0]),
            "{stretch}: ring 1 planned {}",
            ring[0]
        );
        assert_eq!(other, 0, "{stretch}: the other job takes no round");
    }
    let (cap, stretched, ring, other) = plan(&[240_000], 1.5);
    assert_eq!(
        (cap, stretched),
        (240_000, true),
        "1.5: the cap is ring 1's"
    );
    assert_eq!((ring[0], other), (240_000, 0), "1.5: ring 1 whole, alone");

    let (cap, stretched, ring, other) = plan(&[160_000, 96_000], 1.5);
    assert_eq!(
        (cap, stretched),
        (256_000, true),
        "two jobs: the cap is both"
    );
    assert_eq!((ring, other), (vec![160_000, 96_000], 0), "two jobs whole");

    let (cap, stretched, ring, other) = plan(&[144_000], 1.5);
    assert_eq!((cap, stretched), (CAP, false), "under the cap: no stretch");
    assert_eq!(ring[0], 144_000, "ring 1 whole under the cap");
    assert!(
        (CAP - 144_000..=CAP - 144_000 + round).contains(&other),
        "the other job takes the rest of the cap: {other}"
    );
}
