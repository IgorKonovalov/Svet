//! Plan 0116 Phase 6: the planted forms' stillness and cost near, a reading. The hills of seed 1
//! at `--trees forest` in each form `SVET_PLANTED` names (`classic,grown` unset), the chunks
//! within 8 of the forest spawn's (2 down, 3 up), the fly-through's frame (the `default` arm). At
//! the spawn's camera: 120 frames with the queue stepping, the shared settle until the census is
//! whole, the exposure pinned at what it reads, 32 still frames, then a slow pan: a yaw to the
//! left at `PAN_DEG` a frame over `PAN` frames (15 degrees a second at 60 Hz). Per segment and
//! class (near under 6 m, mid, far over 15 m; [`classes_at`] of each frame) the mean share of
//! display pixels whose luma moved by over 4 levels against the frame before, and the mean
//! |dY|. The pan's change is the raw frame-to-frame change: it carries the motion itself, so it
//! compares forms on one path, not against a still. The hit pass's ms (the pass timer, where
//! the adapter has timestamps) over the pan's frames: median and p90; the frame's sum likewise.
//! The first and last pan frames go under `live/planted/<form>/`. Nothing is asserted.

use super::*;
use svet_render::test_support::FrameSetters;

/// The still strip's frames, the pan's frames and its yaw a frame in degrees.
const STILL: usize = 32;
const PAN: usize = 240;
const PAN_DEG: f32 = 0.25;

/// The forest of seed 1 in `form` (`classic` or `grown`), the chunks within `r` of the forest
/// spawn's in x and y (2 down, 3 up), and the spawn's camera.
fn planted_rig(form: &str, r: i32) -> Option<(Rig, Camera)> {
    use flythrough::outdoor::{OutdoorSource, Spawn};
    use flythrough::trees::{ForestSource, LEAF_FILL, TreeDensity};
    use svet_world::{ChunkExtent, World};
    let hills = OutdoorSource::new(1);
    let t = std::time::Instant::now();
    let source = match form {
        "classic" => ForestSource::new(hills, TreeDensity::Forest, LEAF_FILL),
        "grown" => {
            let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(4));
            ForestSource::grown(hills, TreeDensity::Forest, threads, Vec::new())
        }
        other => panic!("unknown form {other}: classic or grown"),
    };
    let (eye, facing) = source.base().spawn(Spawn::Forest);
    let c = eye.chunk().0;
    let extent = ChunkExtent::new(
        [c[0] - r, c[1] - r, c[2] - 2],
        [c[0] + r + 1, c[1] + r + 1, c[2] + 3],
    );
    let world = World::generate(extent, &source, &flythrough::outdoor_materials());
    println!(
        "{form} forest r {r}: built and generated in {:.1} s",
        t.elapsed().as_secs_f64()
    );
    let rig = support::terms::mirrored(world, eye)?;
    let p = eye.0.map(|v| v as f32 + 0.5);
    let d = facing.map(|v| v as f32);
    let cam = flythrough::camera_looking_at(p, [p[0] + d[0], p[1] + d[1], p[2] + d[2]]);
    Some((rig, cam))
}

/// The median and the 90th percentile of `v` (NaN when empty).
fn median_p90(v: &mut [f64]) -> (f64, f64) {
    if v.is_empty() {
        return (f64::NAN, f64::NAN);
    }
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    (at(0.5), at(0.9))
}

/// A segment's frames at `cams`, each against the one before: the mean per class of
/// [`change_by_class`] at 4 levels, and the hit pass's and the frame's ms per frame.
fn segment(
    rig: &mut Rig,
    s: &mut Stepper,
    cams: &[Camera],
    dir: &Path,
    name: &str,
) -> ([(f64, f64); 5], Vec<f64>, Vec<f64>) {
    let hit_slot = svet_render::FRAME_PASSES
        .iter()
        .position(|&n| n == "hit")
        .expect("a hit pass");
    let out = OUT;
    let mut prev: Option<Vec<u8>> = None;
    let mut sum = [(0.0, 0.0); 5];
    let (mut hit, mut total) = (Vec::new(), Vec::new());
    let mut pairs = 0usize;
    for (i, cam) in cams.iter().enumerate() {
        queue_step(rig, &mut s.frame, cam);
        let shot = s.step(rig, cam);
        if let Some(&ms) = shot.passes.get(hit_slot) {
            hit.push(ms);
            total.push(shot.passes.iter().sum());
        }
        let gw = svet_render::debug::light_hit_positions(&s.frame).width() as usize;
        let cls = classes_at(&shot.hits, &shot.source, gw, cam.position.to_array(), out);
        let y = lumas(&shot.display);
        if let Some(p) = &prev {
            let c = change_by_class(p, &y, &cls, 4);
            for k in 0..5 {
                sum[k].0 += c[k].0;
                sum[k].1 += c[k].1;
            }
            pairs += 1;
        }
        if i == 0 || i + 1 == cams.len() {
            support::write_png(
                &dir.join(format!("{name}-{i:03}.png")),
                &shot.display,
                out[0],
                out[1],
            );
        }
        prev = Some(y);
    }
    let n = pairs.max(1) as f64;
    (sum.map(|(a, b)| (a / n, b / n)), hit, total)
}

pub(super) mod reading {
    use super::*;

    /// The module's protocol over each form of `SVET_PLANTED`; `SVET_TEST_ADAPTER` picks the
    /// adapter.
    #[test]
    #[ignore = "reading"]
    fn planted_pan() {
        let forms = std::env::var("SVET_PLANTED").unwrap_or_else(|_| "classic,grown".into());
        let arm = Arm::from_spec("default");
        let mut rows = Vec::new();
        for form in forms.split(',') {
            let Some((mut rig, cam0)) = planted_rig(form, 8) else {
                return;
            };
            let rig = &mut rig;
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../live/planted")
                .join(form);
            std::fs::create_dir_all(&dir).unwrap();
            let f = frame_for(rig, &arm);
            let mut s = Stepper::new(rig, f);
            for _ in 0..SETTLE {
                queue_step(rig, &mut s.frame, &cam0);
                s.run(rig, &cam0);
            }
            let settled = support::baked::settle(rig, &mut s.frame, &cam0, 0, form);
            if let svet_render::exposure::Exposure::Auto(_) = s.frame.lighting().exposure {
                let e = s
                    .frame
                    .exposure_readout(&rig.device)
                    .map(|r| r.exposure)
                    .expect("a read-back");
                s.frame.set_lighting(svet_render::settings::Lighting {
                    exposure: svet_render::exposure::Exposure::Manual(e),
                    ..s.frame.lighting()
                });
            }
            let still: Vec<Camera> = vec![cam0; STILL];
            let (c_still, _, _) = segment(rig, &mut s, &still, &dir, "still");
            let pan: Vec<Camera> = (1..=PAN)
                .map(|k| yawed(&cam0, PAN_DEG * k as f32))
                .collect();
            let (c_pan, mut hit, mut total) = segment(rig, &mut s, &pan, &dir, "pan");
            let (hit_med, hit_p90) = median_p90(&mut hit);
            let (tot_med, tot_p90) = median_p90(&mut total);
            let row = format!(
                "{form} on {}: settle {} frames; still: {}; pan: {}; hit ms median {hit_med:.3} p90 {hit_p90:.3}; frame ms median {tot_med:.3} p90 {tot_p90:.3}",
                rig.adapter,
                settled.frames,
                fmt_classes(&c_still),
                fmt_classes(&c_pan),
            );
            println!("{row}");
            rows.push(row);
        }
        println!("planted pan, change over 4 levels a frame (share / mean |dY|) by class:");
        for r in rows {
            println!("  {r}");
        }
    }
}
