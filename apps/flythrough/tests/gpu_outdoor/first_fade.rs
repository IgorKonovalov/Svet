// `gpu_outdoor`'s first-landing reading (Plan 0131 Phase 3), included by `gpu_outdoor.rs`
// (kept apart for the file-size cap).

mod first_fade {
    mod reading {
        use super::super::flicker::reading::{INTERNAL, OUT, flicker_frame_at};
        use super::super::support;
        use support::defects::{Stepper, grid_of, queue_step};
        use svet_render::test_support::LightSetters;

        /// Plan 0131 Phase 3 (exploration, no bar): the pixels beside a first landing that have
        /// no record of their own, by rule 3's classes, per `bake.fade` arm. The scene of
        /// `SVET_FADE_SCENE` (`hills`, the default, or `tunnel`, its inward view) with an empty
        /// store, the exposure pinned, the arm of `SVET_FADE_ARM` (`cpu`, `shader`, the
        /// default, or `shader-parents`), the queue stepped as the window steps it until it
        /// drains (at most `SVET_FADE_FRAMES`, 1200). An event is a frame in which a chunk
        /// takes its first block; its region the pixels whose hit lies in a chunk within one
        /// chunk of it that holds no block from 8 frames before the event to `F + 16` after
        /// (a face the missing-light chain answers the whole trace). Each region's traces are
        /// classed (`trace_classes`, `T_FADE`, `F`) and summed. Prints the events, the pixels,
        /// the classes and the queue's held third links. `SVET_TEST_ADAPTER` picks the adapter.
        #[test]
        #[ignore = "reading"]
        fn first_landing_parents() {
            use std::collections::{BTreeSet, VecDeque};
            use support::rules::{F, MEAN_FRAMES, T_FADE, TraceClass, trace_classes};
            use svet_render::bake::BakeFade;
            let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
            let scene = env("SVET_FADE_SCENE", "hills");
            let arm: BakeFade = env("SVET_FADE_ARM", "shader").parse().expect("a bake.fade arm");
            let frames: usize = env("SVET_FADE_FRAMES", "1200").parse().expect("a count");
            let rigged = match scene.as_str() {
                "tunnel" => support::terms::tunnel_rig().map(|(r, [_, (_, cam)])| (r, cam)),
                _ => support::terms::hills_rig(),
            };
            let Some((mut rig, cam)) = rigged else {
                return;
            };
            let noon = flythrough::daylight::Clock::default().sky(flythrough::outdoor::BASE_Z as f32);
            let leaf = flythrough::LeafShadow::Voxel;
            let f = flicker_frame_at(&rig, noon, Some(8.0), false, leaf, [INTERNAL, OUT]);
            let mut s = Stepper::new(&rig, f);
            s.wait = true;
            s.frame.light_mut().set_bake_fade(arm);
            let extent = rig.world.extent();
            let chunks: Vec<[i32; 3]> = extent.coords().iter().map(|c| c.0).collect();
            let held = |s: &Stepper| -> BTreeSet<[i32; 3]> {
                let store = s.frame.light().store();
                let has = |c: &&[i32; 3]| store.block(svet_world::ChunkCoord(**c)).is_some();
                chunks.iter().filter(has).copied().collect()
            };
            let n_px = (OUT[0] * OUT[1]) as usize;
            let span = MEAN_FRAMES + F + 16;
            // The last `span` frames: the display, the hits' chunks and the blocks held.
            type Seen = (Vec<u8>, Vec<Option<[i32; 3]>>, BTreeSet<[i32; 3]>);
            let mut ring: VecDeque<Seen> = VecDeque::new();
            let (mut events, mut pixels, mut classes) = (0usize, 0usize, [0usize; 5]);
            let mut last = None;
            let mut drained = None;
            for k in 0..frames {
                let st = queue_step(&mut rig, &mut s.frame, &cam);
                let shot = s.step(&rig, &cam);
                let hits = shot
                    .hits
                    .iter()
                    .map(|h| (h[3] < 1e30).then(|| [0, 1, 2].map(|a| (h[a] / 64.0).floor() as i32)))
                    .collect();
                ring.push_back((shot.display, hits, held(&s)));
                if ring.len() > span {
                    ring.pop_front();
                }
                if ring.len() == span {
                    // The event's frame is index MEAN_FRAMES of the ring.
                    let (before, at) = (&ring[MEAN_FRAMES - 1].2, &ring[MEAN_FRAMES].2);
                    let landed: Vec<[i32; 3]> = at.difference(before).copied().collect();
                    let bare = &ring[span - 1].2;
                    if !landed.is_empty() {
                        let (_, hits, _) = &ring[MEAN_FRAMES];
                        let gw = ((hits.len() as f64 * f64::from(INTERNAL[0])
                            / f64::from(INTERNAL[1]))
                        .sqrt()
                        .round() as usize)
                            .max(1);
                        let beside = |c: &[i32; 3]| {
                            landed.iter().any(|l| (0..3).all(|a| (l[a] - c[a]).abs() <= 1))
                        };
                        let region: Vec<bool> = (0..n_px)
                            .map(|i| {
                                let g = grid_of(i, OUT[0] as usize, OUT[1] as usize, gw, hits.len());
                                hits[g].is_some_and(|c| !bare.contains(&c) && beside(&c))
                            })
                            .collect();
                        let px = region.iter().filter(|r| **r).count();
                        if px > 0 {
                            let refs: Vec<&[u8]> = ring.iter().map(|r| r.0.as_slice()).collect();
                            let c = trace_classes(&refs, &region, T_FADE, F);
                            for (sum, c) in classes.iter_mut().zip(c) {
                                *sum += c;
                            }
                            events += 1;
                            pixels += px;
                        }
                    }
                }
                let empty = s.frame.light().bake_queue().is_some_and(|q| q.empty());
                last = Some(st);
                if empty && drained.is_none() {
                    drained = Some(k);
                }
                if drained.is_some_and(|d| k >= d + span) {
                    break;
                }
            }
            let st = last.expect("a frame");
            let cls: Vec<String> = TraceClass::ALL
                .iter()
                .map(|t| format!("{t:?} {}", classes[t.index()]))
                .collect();
            let other: usize = classes[1..].iter().sum();
            println!(
                "reading: first landing parents, {scene}, fade {} ({}): drained at frame {drained:?}; \
                 {events} events with a no-record pixel beside them, {pixels} pixel traces, not Fade {other} \
                 ({:.3} %), classes [{}]; landings {:?}, third links held {}, flattened {}",
                arm.name(),
                rig.adapter,
                100.0 * other as f64 / pixels.max(1) as f64,
                cls.join(", "),
                st.landings,
                st.fade_held,
                st.fade_flattened,
            );
        }
    }
}
