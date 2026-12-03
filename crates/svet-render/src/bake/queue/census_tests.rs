//! The view census's exact speedups against the census they replace: the reach-bound test over
//! the reach's front, and the sample count with the band read once.

use super::open::{ReachTest, is_reach_bound};
use super::order::{Cand, cand_of};
use super::*;
use crate::bake::summary::{reach_extent, reach_offsets};

/// A seeded generator over `0..m`.
fn rng(mut seed: u64) -> impl FnMut(u64) -> u64 {
    move |m: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % m
    }
}

/// The samples `c` still needs as the census read them before the band was read once: its
/// count through [`BakeQueue::count_for`], which reads the band again.
fn need_samples_twice(q: &BakeQueue, c: [i32; 3], class: u8, eye: [i32; 3]) -> u64 {
    let dirs = q
        .prepared
        .get(&c)
        .map_or(svet_world::layout::CHUNK_BRICKS as u64 * 6, |m| {
            m.masks.dirs_bound()
        });
    let want = q.want(c);
    let first = q.count_for(c, class, eye).0;
    let per = u64::from(want) + if first < want { u64::from(first) } else { 0 };
    dirs * per
}

/// The view census as one loop with the reach walk over every offset (the oracle).
fn view_census_one_loop(
    q: &mut BakeQueue,
    eye: [i32; 3],
    view: &QueueView,
    cands: &[Cand],
    jobs: &[([i32; 3], u8, bool)],
    lr: i32,
) {
    let mut waiting = [[0u64; 2]; 3];
    let mut reach_bound = [0u64; 2];
    let mut census = [[[0u32; 4]; 4]; 2];
    let mut cone_only = 0u64;
    let mut waiting_all: Vec<([i32; 3], u8, bool, u64)> = Vec::new();
    let mut lens: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    let (offsets, extent): (Vec<[i32; 3]>, f64) = if view.full_radius.is_some() {
        (reach_offsets(lr).collect(), reach_extent(lr))
    } else {
        (Vec::new(), 0.0)
    };
    for &Cand {
        d2,
        c,
        a,
        class: has,
        coarse,
        ..
    } in cands
    {
        if has == 1 && !coarse {
            continue;
        }
        let o = [0, 1, 2].map(|k| c[k] - eye[k]);
        let class = if in_near_shell(o, q.near) {
            VIEW_SHELL
        } else if a <= 0.0 {
            VIEW_IN
        } else {
            VIEW_OUT
        };
        let len = (d2 as f32).sqrt();
        waiting[class][usize::from(coarse)] += 1;
        census[usize::from(coarse)][distance_band(len)][angle_band(a)] += 1;
        if class != VIEW_OUT {
            waiting_all.push((c, has, coarse, need_samples_twice(q, c, has, eye)));
        }
        if class == VIEW_IN {
            if view
                .full_radius
                .is_some_and(|r| is_reach_bound(o, &offsets, extent, r))
            {
                reach_bound[usize::from(q.band_of(c) != Band::Near)] += 1;
            }
            lens[usize::from(coarse)].push(len);
            if view
                .frustum
                .is_some_and(|f| !in_widened_frustum(o, view.forward, f))
            {
                cone_only += 1;
            }
        }
        if class != VIEW_OUT && !q.entered.contains_key(&c) {
            q.entered.insert(c, (q.steps, coarse));
            if coarse {
                q.ages_first.push(0);
            }
        }
    }
    q.stats.view_waiting = waiting;
    q.stats.reach_bound = reach_bound;
    q.stats.weight_census = census;
    for &(c, has, coarse) in jobs {
        waiting_all.push((c, has, coarse, need_samples_twice(q, c, has, eye)));
    }
    q.stats.cone_only = cone_only;
    q.stats.in_view = in_view_census(view, q.near, q.far_normal, waiting_all);
    q.stats.view_median = lens.map(|mut l| {
        l.sort_unstable_by(f32::total_cmp);
        l.get(l.len() / 2).copied().unwrap_or(0.0)
    });
}

/// Plan 0117 Phase 6c: [`ReachTest`] answers as [`is_reach_bound`] at light reaches 2, 3 and 4
/// and full radii 4 to 20, over 6 000 seeded offsets each reach in the cube 2 chunks past the
/// radius: both answers, and the band where neither bound answers, each at least a few hundred
/// times.
#[test]
fn the_reach_front_answers_as_the_walk_over_every_offset() {
    let mut rand = rng(0x0117_6C00);
    for lr in [2, 3, 4] {
        let offsets: Vec<[i32; 3]> = reach_offsets(lr).collect();
        let extent = reach_extent(lr);
        let test = ReachTest::new(&offsets, extent);
        let (mut bound, mut walked) = (0, 0);
        for _ in 0..6_000 {
            let r = 4 + rand(17) as i32;
            let o = [0; 3].map(|_| rand(2 * r as u64 + 5) as i32 - r - 2);
            let want = is_reach_bound(o, &offsets, extent, r);
            assert_eq!(test.bound(o, r), want, "lr {lr} r {r} o {o:?}");
            bound += u32::from(want);
            let len = o.iter().map(|&d| f64::from(d).powi(2)).sum::<f64>().sqrt();
            walked += u32::from((len - f64::from(r)).abs() < extent);
        }
        assert!(
            bound > 300 && 6_000 - bound > 300 && walked > 500,
            "lr {lr}: {bound} bound, {walked} in the band"
        );
    }
}

/// Plan 0117 Phase 6c: over a seeded queue of 5 000 candidates and 40 eye moves (the eye a
/// chunk or two along a turning path, the forward turning with it), the census in passes with
/// the exact speedups (the reach's front, the band read once, the masks' directions kept)
/// writes every counter the one-loop census writes (`view_waiting`,
/// `in_view`, `weight_census`, the medians, the `entered` ages, `reach_bound`, `cone_only`) at
/// every move.
#[test]
fn the_census_in_passes_counts_as_the_one_loop() {
    let mut rand = rng(0x0117_6C01);
    let new_queue = || {
        let mut q = BakeQueue::new(BakeSettings::default(), 1.0);
        q.full_first = Some(3);
        q
    };
    let (mut fast, mut slow) = (new_queue(), new_queue());
    // Prepared masks for a third of the candidates (rock or air), whose sample count reads
    // the masks' directions: kept on the masks, against the walk the one loop makes.
    let mut classes = vec![0u8; 1 << 16];
    classes[1] = 1;
    let kinds: Vec<Arc<PreparedMasks>> = [1u16, 0]
        .map(|m| {
            let masks = crate::bake::faces::ChunkMasks::of(
                &svet_world::layout::Chunk::uniform(m),
                &classes,
            );
            Arc::new(PreparedMasks {
                classes: Arc::new(classes.clone()),
                dirs: masks.dirs_bound(),
                masks,
                ns: 0,
                seal_ns: 0,
                verdicts: Vec::new(),
                shells: Default::default(),
            })
        })
        .into();
    let cands_at: Vec<([i32; 3], u8, bool)> = (0..5_000)
        .map(|_| {
            let c = [0; 3].map(|_| rand(61) as i32 - 30);
            let class = rand(2) as u8;
            (c, class, class == 1 && rand(3) > 0)
        })
        .collect();
    for &(c, ..) in cands_at.iter().step_by(3) {
        let m = kinds[rand(2) as usize].clone();
        fast.prepared.insert(c, m.clone());
        slow.prepared.insert(c, m);
    }
    let jobs: Vec<([i32; 3], u8, bool)> = (0..300)
        .map(|_| {
            let c = [0; 3].map(|_| rand(41) as i32 - 20);
            let has = rand(2) as u8;
            (c, has, has == 1)
        })
        .collect();
    let mut eye = [0i32; 3];
    let (mut reach, mut in_view, mut entered) = (0u64, 0u64, 0usize);
    for step in 0..40u64 {
        eye[0] += 1 + i32::from(step % 3 == 0);
        eye[1] += i32::from(step % 5 == 0) - i32::from(step % 7 == 0);
        let turn = step as f32 * 0.2;
        let view = QueueView {
            eye: eye.map(|v| v as f32 * 64.0 + 32.0),
            forward: [turn.cos(), turn.sin(), -0.1],
            resident: None,
            samples: None,
            interval_s: 1.0 / 60.0,
            hold: None,
            half_angle: 0.8,
            frustum: Some([0.7, 0.45]),
            full_radius: Some(16),
            lod_radius: Some(24),
            focal_px: Some(1_000.0),
        };
        for q in [&mut fast, &mut slow] {
            q.steps = step;
            q.eye_c = view.eye;
            q.bands = Some(Bands {
                focal_px: 1_000.0,
                lo: q.far_normal[0],
                hi: q.far_normal[1],
            });
        }
        let cands: Vec<Cand> = cands_at
            .iter()
            .map(|&(c, class, coarse)| {
                cand_of(
                    c,
                    class,
                    coarse,
                    eye,
                    &view,
                    QueueOrder::default(),
                    fast.near,
                )
            })
            .collect();
        fast.view_census(eye, &view, &cands, &jobs, 4);
        view_census_one_loop(&mut slow, eye, &view, &cands, &jobs, 4);
        let (a, b) = (&fast.stats, &slow.stats);
        assert_eq!(a.view_waiting, b.view_waiting, "move {step}");
        assert_eq!(a.in_view, b.in_view, "move {step}");
        assert_eq!(a.weight_census, b.weight_census, "move {step}");
        assert_eq!(
            a.view_median.map(f32::to_bits),
            b.view_median.map(f32::to_bits),
            "move {step}"
        );
        assert_eq!(a.reach_bound, b.reach_bound, "move {step}");
        assert_eq!(a.cone_only, b.cone_only, "move {step}");
        assert_eq!(fast.entered, slow.entered, "move {step}");
        assert_eq!(fast.ages_first, slow.ages_first, "move {step}");
        reach += a.reach_bound.iter().sum::<u64>();
        in_view += a.in_view.total();
        entered = fast.entered.len();
    }
    assert!(
        reach > 0 && in_view > 0 && entered > 0,
        "{reach} reach-bound, {in_view} in view, {entered} entered"
    );
}
