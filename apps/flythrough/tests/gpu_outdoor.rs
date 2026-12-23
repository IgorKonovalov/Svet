//! The outdoor source's bars that open a device: the in-process source switch leaves nothing
//! of the outdoor world behind (headless runs of the fly-through binary on lavapipe), and a
//! tree's shadow travels with the sun. The readings in `mod reading` run by hand.
#![allow(
    clippy::disallowed_methods,
    reason = "the runs are bounded by wall-clock time"
)]

use flythrough::test_support as support;

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The stdout of a headless run on lavapipe at 320 x 180 with the live queue's pre-roll at its
/// smallest, the residency at 6 and 8 chunks (the spawn's block of 2 inside it) and `extra`
/// arguments, or `None` with a printed skip when there is no such adapter (asked before the
/// spawn, failed under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`). Panics past `bound` or on a failed
/// exit, with both streams.
fn run(extra: &[&str], bound: Duration) -> Option<String> {
    if !support::has_software_adapter() {
        return None;
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_flythrough"))
        .args([
            "--headless",
            "--adapter",
            "llvmpipe",
            "--render",
            "320x180",
            "--near",
            "0",
            "--coarse",
            "0",
            "--residency",
            "6,8",
        ])
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the fly-through starts");
    // Both pipes drain while the child runs: a child whose output fills a pipe's buffer
    // blocks on its next write until the guard kills it.
    let read_all = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = r.read_to_string(&mut s);
            s
        })
    };
    let out_reader = read_all(Box::new(child.stdout.take().expect("stdout is piped")));
    let err_reader = read_all(Box::new(child.stderr.take().expect("stderr is piped")));
    let t = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("waits") {
            break status;
        }
        if t.elapsed() > bound {
            let _ = child.kill();
            break child.wait().expect("the killed run's status");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    println!(
        "the headless fly-through ran {:.1} s of its {bound:?} guard",
        t.elapsed().as_secs_f64()
    );
    let stdout = out_reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    assert!(
        status.success() && t.elapsed() <= bound,
        "the run failed or ran over {bound:?}; stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    Some(stdout)
}

/// The last line of `out` that starts with `prefix`.
fn last_line<'a>(out: &'a str, prefix: &str) -> &'a str {
    out.lines()
        .rev()
        .find(|l| l.starts_with(prefix))
        .unwrap_or_else(|| panic!("no `{prefix}` line in:\n{out}"))
}

/// A run that starts on `--source outdoor` and switches at frame `at` to the cave, named by
/// `--switch-to` (not the list's next source, so a source added to the list leaves the claim
/// alone), ends, at frame `frames`, with the voxel hash of the chunks within 2 of
/// the cave's spawn chunk equal to a fresh `--source cave` run's, none of their voxels of the
/// outdoor rows' ids, and the new server's op log empty at the switch. Both runs take
/// `--ore-kinds one`: the cave's three kinds compose its dim and beacon rows at ids 5 and 6,
/// the outdoor rows' ids, so with one kind a voxel of those ids is the outdoor's alone. Both
/// take `--far-field off`: the claim is the near world's, and lavapipe draws the outdoor's far
/// field, on screen from the load, at about 1 s a frame at 320 x 180.
fn switch_leaves_nothing_behind(at: u32, frames: u32) {
    // A kill guard, not a claim: ten times the slowest child read loaded (39.5 s, a switched
    // run of the 600-frame test, six test runs on lavapipe beside a looping quick tier),
    // 400 / 39.5 = 10.1.
    let bound = Duration::from_secs(400);
    let (frames, at) = (frames.to_string(), at.to_string());
    let common = [
        "--frames",
        frames.as_str(),
        "--spawn-hash",
        "--ore-kinds",
        "one",
        "--far-field",
        "off",
    ];
    let Some(switched) = run(
        &[
            &common[..],
            &[
                "--source",
                "outdoor",
                "--switch-at",
                &at,
                "--switch-to",
                "cave",
            ],
        ]
        .concat(),
        bound,
    ) else {
        return;
    };
    let fresh = run(&[&common[..], &["--source", "cave"]].concat(), bound)
        .expect("the adapter of the first run");
    // Frames 0 to `at` were drawn on the outdoor source.
    let drawn = at.parse::<u32>().expect("a frame") + 1;
    assert_eq!(
        last_line(&switched, "switch: "),
        format!("switch: source outdoor to cave after {drawn} frames, op log 0")
    );
    let hash = last_line(&switched, "spawn hash");
    assert!(hash.starts_with("spawn hash 0x"), "{hash}");
    assert!(hash.ends_with(", 0 voxels of ids 5 and 6"), "{hash}");
    assert_eq!(hash, last_line(&fresh, "spawn hash"));
}

/// Plan 0032 Phase 3 bar 6: the switch at frame 200 of 600.
#[test]
#[ignore = "soak"]
fn a_source_switch_leaves_nothing_behind() {
    switch_leaves_nothing_behind(200, 600);
}

/// The smaller variant: the switch at frame 20 of 60. Three world loads (outdoor, the
/// switched cave and a fresh cave) dominate its time, over the soak line on lavapipe.
#[test]
#[ignore = "soak"]
fn a_source_switch_leaves_nothing_behind_in_60_frames() {
    switch_leaves_nothing_behind(20, 60);
}

/// Plan 0086 Phase 9 bar 3: the underground eye reads nothing. [`reading::underground_eye`] at
/// `r` 7 (the owner's run-12 eye in a closed cavern at noon, the world generated and mirrored
/// whole, the store baked whole): the near-eye baked visibility's mean per face is under 0.001 in
/// every direction, and at both sky-ray counts the stored and direct parts' mean luminance at
/// exposure 1 are under 0.02 in the six views, with the surface reference's within 5 % of
/// 184.86 and 1345. The stored reference is the reading under the default smoothed sky normal
/// (`SkyNormal::Smoothed`) with the bake's sky ray drawn as the frame's, about the face's
/// 27-count gradient normal and lifted a voxel (Plan 0033 brief 11g, `33344db6`): 184.86 on
/// lavapipe from that commit to Plan 0142's merge, at both sky-ray counts and at both lighting
/// resolutions; it read 157.49 before it (`docs/plans/logs/chore-soak-green.md`). The direct
/// reference is the diagnosis's (`2fe4598c`).
#[test]
#[ignore = "soak"]
fn the_underground_eye_reads_no_sky() {
    let Some(u) = reading::underground_eye(7) else {
        return;
    };
    for (f, v) in u.near_vis.iter().enumerate() {
        assert!(*v < 0.001, "face {f}: near-eye visibility {v}");
    }
    for (rays, name, stored, direct) in &u.parts {
        if name == "surface ref" {
            if *rays == 1 {
                assert!(
                    (stored / 184.86 - 1.0).abs() <= 0.05,
                    "surface stored {stored}"
                );
                assert!(
                    (direct / 1345.0 - 1.0).abs() <= 0.05,
                    "surface direct {direct}"
                );
            }
            continue;
        }
        assert!(*stored < 0.02, "rays {rays} {name}: stored {stored}");
        assert!(*direct < 0.02, "rays {rays} {name}: direct {direct}");
    }
}

/// Plan 0086 Phase 10 bar 1 & Plan 0165 Phase 3: the young visibility pair forgets the leak.
/// [`reading::underground_streamed`] at full radius 6 and one sky ray (the run-12 eye underground
/// at noon, reached as by a jump) under the column wait's default, off (Phase 18 bar 4: a chunk
/// may bake provisionally before its columns are final). The outer `(6, 8)` ball is held behind
/// a causal arrival gate until frame 5 so frames `1..5` render the unbaked `(1, 1)` spawn arrival
/// with nonzero sky gating/leak before release; after release, the hit pixels' mean direct part
/// reads under 0.05 by frame 60 and under 0.02 at frame 240 with zero leak.
#[test]
#[ignore = "soak"]
fn the_underground_eye_streamed() {
    const RELEASE_AT: u32 = 5;
    let frames: Vec<u32> = (1..=30).chain([60, 240]).collect();
    let reads = reading::underground_streamed(6, 1, &frames, true, Some(RELEASE_AT));
    let Some(last) = reads.last() else {
        return;
    };
    let at = |f: u32| reads.iter().find(|r| r.frame == f).expect("read");
    let early: Vec<String> = (1..=30).map(|f| format!("{:.4}", at(f).direct)).collect();
    let pre_max_direct = reads
        .iter()
        .filter(|r| r.frame < RELEASE_AT)
        .map(|r| r.direct)
        .fold(0.0f64, f64::max);
    let pre_max_open = reads
        .iter()
        .filter(|r| r.frame < RELEASE_AT)
        .map(|r| r.sky_open)
        .fold(0.0f64, f64::max);
    let pre_max_cast = reads
        .iter()
        .filter(|r| r.frame < RELEASE_AT)
        .map(|r| r.sky_cast)
        .max()
        .unwrap_or(0);
    let pre_max_unbaked = reads
        .iter()
        .filter(|r| r.frame < RELEASE_AT)
        .map(|r| r.hit_unbaked)
        .max()
        .unwrap_or(0);
    println!(
        "pre-release (frames 1..{RELEASE_AT}): max direct {pre_max_direct:.4}, max sky_open {pre_max_open:.4}, max sky_cast {pre_max_cast}, max hit_unbaked {pre_max_unbaked}"
    );
    println!(
        "direct at frames 1 to 30 [{}], 60 {:.4}, 240 {:.4}",
        early.join(", "),
        at(60).direct,
        last.direct
    );
    assert!(
        pre_max_unbaked > 0 && pre_max_cast > 0 && pre_max_open > 0.01,
        "gated unbaked arrival before frame {RELEASE_AT} must exercise sky gating: hit_unbaked {pre_max_unbaked}, sky_cast {pre_max_cast}, sky_open {pre_max_open:.4}, direct {pre_max_direct:.4}"
    );
    assert!(at(60).direct < 0.05, "frame 60: {}", at(60).direct);
    assert!(at(240).direct < 0.02, "frame 240: {}", at(240).direct);
    assert!(
        last.sky_open == 0.0,
        "frame 240 must have zero sky leak: sky_open {:.4}",
        last.sky_open
    );
}

mod reading {
    use super::support;
    use support::terms::*;
    use svet_render::test_support::FrameSetters;
    use svet_render::{
        Frame, LightSettings,
        exposure::{AutoExposure, Exposure},
        settings::Lighting,
    };

    /// The lighting grid's hit pixels of `f`'s last frame: their count, the mean luminance of
    /// the accumulated stored part, and the mean luminance of the accumulated direct part.
    fn hit_parts(
        device: &svet_render::wgpu::Device,
        queue: &svet_render::wgpu::Queue,
        f: &Frame,
    ) -> (usize, f64, f64) {
        let hits = svet_render::debug::read_rgba32f(
            device,
            queue,
            svet_render::debug::light_hit_positions(f),
        );
        let acc =
            svet_render::debug::read_rgba16f(device, queue, svet_render::debug::accumulated(f));
        let dir = svet_render::debug::read_rgba16f(
            device,
            queue,
            svet_render::debug::direct_accumulated(f),
        );
        let lum = |p: &[f32; 4]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        let (mut n, mut a, mut d) = (0usize, 0.0f64, 0.0f64);
        for i in 0..hits.len() {
            if hits[i][3] < 1.0e30 {
                n += 1;
                a += f64::from(lum(&acc[i]));
                d += f64::from(dir[i][3]);
            }
        }
        let k = n.max(1) as f64;
        (n, a / k, d / k)
    }

    /// Plan 0086 Phase 8 diagnosis: the owner's run-12 eye underground (743, 131, 14.7; seed 1,
    /// no trees, caverns closed to the sky). The world generated whole over chunks
    /// `x, y` within `SVET_UNDER_R` (default 3) of the eye's chunk and `z` -3..9 (over the
    /// surface at about 501), mirrored whole. Per view (six axes and a
    /// reference over the surface looking down): the sky ray's hit rate (`hit_rates`); then the
    /// store baked whole under the noon sky and the baked visibility of every brick face within
    /// 6 bricks of the eye's brick; then the noon frame at manual exposure 1 with the bake, at
    /// `sky_rays` 1 and 0, the mean luminance of the accumulated stored part and direct part at
    /// the hits. Printed. `SVET_TEST_ADAPTER` picks the adapter (unset: lavapipe).
    #[test]
    #[ignore = "reading"]
    fn the_underground_eye() {
        underground_eye(3);
    }

    /// What [`underground_eye`] read: the near-eye baked visibility's mean per face (within 6
    /// bricks of the eye's brick), and per sky-ray count (1, then 0) and view (the six axes,
    /// then the surface reference) the stored and direct parts' mean luminance at the hits.
    pub(super) struct UnderEye {
        pub(super) near_vis: [f64; 6],
        pub(super) parts: Vec<(u32, String, f64, f64)>,
    }

    /// [`the_underground_eye`]'s rig at `r`, printed; `None` with no adapter.
    pub(super) fn underground_eye(r: i32) -> Option<UnderEye> {
        use flythrough::outdoor::OutdoorSource;
        use svet_world::{ChunkExtent, VoxelCoord, World};
        let zhi = 9;
        let source = OutdoorSource::new(1);
        let eye = VoxelCoord([743, 131, 15]);
        let c = eye.chunk().0;
        let extent = ChunkExtent::new([c[0] - r, c[1] - r, -3], [c[0] + r + 1, c[1] + r + 1, zhi]);
        let t = std::time::Instant::now();
        let world = World::generate(extent, &source, &flythrough::outdoor_materials());
        println!(
            "reading: the_underground_eye: extent {extent:?} ({} chunks) generated in {:.1} s",
            extent.len(),
            t.elapsed().as_secs_f64()
        );
        let mut rig = mirrored(world, eye)?;
        let mut out = UnderEye {
            near_vis: [0.0; 6],
            parts: Vec::new(),
        };
        println!("reading: adapter {}", rig.adapter);
        let p = [743.5f32, 131.5, 14.7];
        let top = source.height(743, 131) as f32 + 20.0;
        let mut views: Vec<(String, svet_render::Camera)> = [
            ("+x", [1.0, 0.0, 0.0]),
            ("-x", [-1.0, 0.0, 0.0]),
            ("+y", [0.0, 1.0, 0.0]),
            ("-y", [0.0, -1.0, 0.0]),
            ("up", [0.2, 0.0, 1.0]),
            ("down", [0.2, 0.0, -1.0]),
        ]
        .iter()
        .map(|(n, d)| {
            (
                n.to_string(),
                flythrough::camera_looking_at(p, [p[0] + d[0], p[1] + d[1], p[2] + d[2]]),
            )
        })
        .collect();
        views.push((
            "surface ref".into(),
            flythrough::camera_looking_at([p[0], p[1], top], [p[0] + 30.0, p[1], top - 20.0]),
        ));
        for (name, cam) in &views {
            let (rate, _) = hit_rates(&rig, cam);
            let hits: Vec<f64> = rate.iter().flatten().copied().collect();
            let mean = hits.iter().sum::<f64>() / hits.len().max(1) as f64;
            let lit = hits.iter().filter(|&&v| v > 0.0).count();
            let max = hits.iter().copied().fold(0.0, f64::max);
            println!(
                "reading: view {name}: sky ray hit rate over {} hit pixels mean {mean:.4} max {max:.3}, pixels with any hit {lit}",
                hits.len()
            );
        }
        let noon = flythrough::daylight::Clock::default().sky(flythrough::outdoor::BASE_Z as f32);
        let mut f = Frame::new(&rig.device, &rig.queue, 320, 180);
        f.set_sky(Some(noon));
        let t = std::time::Instant::now();
        let report = f
            .light_mut()
            .bake_until(
                &mut rig.gpu,
                &rig.world,
                rig.world.extent(),
                &svet_render::BakeSettings::default(),
                &mut |_| {},
            )
            .expect("the store fits");
        println!(
            "reading: bake {} chunks, {} faces, {} sky rays in {:.1} s",
            report.chunks,
            report.faces,
            report.sky_rays,
            t.elapsed().as_secs_f64()
        );
        let blocks = support::bake::frame_blocks(&f, rig.world.extent());
        let (vis, _) = support::bake::sky_cells_of(&blocks);
        let eb = eye.0.map(|v| v.div_euclid(8));
        for (label, near) in [
            ("within 6 bricks of the eye", 6),
            ("under z 400 (any)", 1000),
        ] {
            let mut by_face = [(0usize, 0.0f64, 0.0f32, 0usize); 6];
            let mut none = 0usize;
            for ((b, f), v) in &vis {
                let close = (0..3).all(|k| (b[k] - eb[k]).abs() <= near);
                if !close || b[2] * 8 >= 400 {
                    continue;
                }
                match v {
                    Some(v) => {
                        let e = &mut by_face[usize::from(*f)];
                        e.0 += 1;
                        e.1 += f64::from(*v);
                        e.2 = e.2.max(*v);
                        if *v > 0.05 {
                            e.3 += 1;
                        }
                    }
                    None => none += 1,
                }
            }
            for (fi, (n, sum, max, over)) in by_face.iter().enumerate() {
                if near == 6 {
                    out.near_vis[fi] = sum / (*n).max(1) as f64;
                }
                println!(
                    "reading: baked visibility {label}, face {fi}: {n} faces, mean {:.4}, max {max:.3}, over 0.05: {over}",
                    sum / (*n).max(1) as f64
                );
            }
            println!("reading: baked visibility {label}: {none} faces without a value");
        }
        for rays in [1u32, 0] {
            for (name, cam) in &views {
                f.set_lighting(Lighting {
                    lamp: false,
                    exposure: Exposure::Manual(1.0),
                    ..Lighting::default()
                });
                f.light_mut()
                    .set_light_hooks(svet_render::settings::LightHooks {
                        sky_rays_off: rays == 0,
                        ..Default::default()
                    });
                for _ in 0..64 {
                    f.render_once(&rig.gpu, cam, &LightSettings::default());
                }
                let (n, a, d) = hit_parts(&rig.device, &rig.queue, &f);
                println!(
                    "reading: noon bake, sky rays {rays}, view {name}: {n} hits, stored part luminance mean {a:.4e}, direct part mean {d:.4e}"
                );
                out.parts.push((rays, name.clone(), a, d));
            }
        }
        Some(out)
    }

    /// Plan 0086 Phase 8 diagnosis, streamed: the run-12 eye underground (743, 131, 14.7;
    /// seed 1, no trees) reached as by a jump (`support::streamed::streamed`), `SVET_UNDER_R` full (default 6),
    /// `sky_rays` `SVET_UNDER_RAYS` (default 1), facing +x, at 12:00. Printed at listed frames.
    /// `SVET_TEST_ADAPTER` picks the adapter.
    #[test]
    #[ignore = "reading"]
    fn the_underground_eye_streamed() {
        underground_streamed(
            6,
            1,
            &[1, 3, 10, 30, 60, 120, 240, 480, 720, 960, 1440, 1920],
            false,
            None,
        );
    }

    /// [`streamed`] at the run-12 eye underground at noon, facing +x, full radius `r`, stepped
    /// by count when `stepped` (`support::streamed::Streamed::stepped`), and optionally holding
    /// the outer `(r_full, r_lod)` arrival until `release_at`.
    pub(super) fn underground_streamed(
        r: i32,
        rays: u32,
        reads: &[u32],
        stepped: bool,
        release_at: Option<u32>,
    ) -> Vec<support::streamed::StreamedRead> {
        let source = std::sync::Arc::new(flythrough::outdoor::OutdoorSource::new(1));
        let camera = flythrough::Pose {
            name: "underground",
            position: [743.5, 131.5, 14.7],
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            exposure: 1.0,
        }
        .camera();
        support::streamed::streamed(support::streamed::Streamed {
            label: "the_underground_eye_streamed",
            source,
            eye: svet_world::VoxelCoord([743, 131, 15]),
            camera,
            sky: flythrough::daylight::Clock::default().sky(flythrough::outdoor::BASE_Z as f32),
            styles: Vec::new(),
            r,
            rays,
            reads: reads.to_vec(),
            hold: None,
            stepped,
            release_at,
        })
    }

    /// The forest floor's display changes ([`forest_floor_run`]): per frame read, the floor's
    /// and the canopy's p99 and mean change in display levels.
    pub(super) struct FloorRun {
        /// Per frame read: `[floor p99, floor mean, canopy p99, canopy mean]`.
        pub(super) frames: Vec<[f64; 4]>,
    }

    /// The p99 and the mean of `v`, 0 for none.
    fn p99_mean(mut v: Vec<f64>) -> (f64, f64) {
        if v.is_empty() {
            return (0.0, 0.0);
        }
        v.sort_by(f64::total_cmp);
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        (v[v.len() * 99 / 100], mean)
    }

    /// `cam` on [`forest_rig`]'s world under `sky` (the defaults, voxel leaves, the store baked
    /// whole, the lamp off) or, with `None`, the headlamp alone: FSR 2 at 1.5 over 320 x 180,
    /// 64 frames under the outdoor auto exposure (instant), then that
    /// exposure pinned and, with `turn`, the yaw turned by 90 degrees over 10 frames, then 64
    /// still frames. Each read frame's display change against the frame before, split by the
    /// hit's material at the internal pixel: the canopy (a leaf or bark voxel among the 8 about
    /// the hit) and the floor (any other hit).
    #[allow(
        clippy::disallowed_methods,
        reason = "the reading prints the bake's wall time"
    )]
    pub(super) fn forest_floor_run(
        rig: &mut Rig,
        cam: &svet_render::Camera,
        sky: Option<svet_render::sky::Sky>,
        turn: bool,
    ) -> FloorRun {
        use flythrough::outdoor::{BARK, is_leaf};
        use svet_render::{glam::Vec3, settings::UpscalerKind};
        let mut f = Frame::with_sizes(&rig.device, &rig.queue, [320, 180], [480, 270]);
        f.set_upscaler_kind(UpscalerKind::Fsr2(
            svet_render::settings::Fsr2Settings::default(),
        ));
        let base = Lighting {
            lamp: sky.is_none(),
            lamp_bounce: false,
            exposure: Exposure::Manual(1.0),
            ..Lighting::default()
        };
        f.set_look(svet_render::settings::LookSettings {
            far_normal: flythrough::LookPreset::DEFAULT.far_normal,
            ..svet_render::settings::LookSettings::default()
        });
        f.set_material_styles(&flythrough::outdoor_styles(flythrough::LeafShadow::Voxel));
        f.set_lighting(Lighting {
            exposure: Exposure::Auto(AutoExposure {
                min: flythrough::cli::OUTDOOR_MIN,
                ..AutoExposure::instant()
            }),
            ..base
        });
        let lit = sky.is_some();
        f.set_sky(sky);
        if lit {
            let t = std::time::Instant::now();
            f.light_mut()
                .bake_until(
                    &mut rig.gpu,
                    &rig.world,
                    rig.world.extent(),
                    &svet_render::BakeSettings::default(),
                    &mut |_| {},
                )
                .expect("the store fits");
            println!("reading: bake {:.1} s", t.elapsed().as_secs_f64());
        }
        f.set_dt(1.0 / 60.0);
        let light = LightSettings::default();
        for _ in 0..64 {
            f.render_once(&rig.gpu, cam, &light);
        }
        let st = svet_render::debug::read_buffer(
            &rig.device,
            &rig.queue,
            svet_render::debug::exposure_state(&f),
            0,
            28,
        );
        let exposure = svet_render::exposure::ExposureState::from_bytes(&st).current;
        f.set_lighting(Lighting {
            exposure: Exposure::Manual(exposure),
            ..base
        });
        let canopy_at = |p: &[f32; 4]| {
            (0..8).any(|k| {
                let v: [i32; 3] = std::array::from_fn(|a| {
                    let o = if k >> a & 1 == 1 { 0.01 } else { -0.01 };
                    (p[a] + o).floor() as i32
                });
                matches!(
                    rig.world.material_at(svet_world::VoxelCoord(v)),
                    Some(m) if is_leaf(m) || m == BARK
                )
            })
        };
        let read = |f: &Frame| svet_render::debug::read_rgba8(&rig.device, &rig.queue, f.target());
        let mut last = read(&f);
        let mut frames = Vec::new();
        let steps = if turn { 74 } else { 64 };
        let mut c = *cam;
        for k in 0..steps {
            if turn && k < 10 {
                c.yaw += std::f32::consts::FRAC_PI_2 / 10.0;
            }
            f.render_once(&rig.gpu, &c, &light);
            let now = read(&f);
            let hits = svet_render::debug::read_rgba32f(
                &rig.device,
                &rig.queue,
                svet_render::debug::hit_positions(&f),
            );
            let (hw, dw) = (
                svet_render::debug::hit_positions(&f).width() as usize,
                f.target().width() as usize,
            );
            let hh = hits.len() / hw;
            let dh = now.len() / 4 / dw;
            let (mut floor, mut canopy) = (Vec::new(), Vec::new());
            for (i, (a, b)) in now.chunks(4).zip(last.chunks(4)).enumerate() {
                let h = &hits[(i / dw * hh / dh) * hw + i % dw * hw / dw];
                if h[3] <= 0.0 || h[3] >= 1.0e30 || Vec3::from_slice(&h[..3]).is_nan() {
                    continue;
                }
                let d = f64::from((0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap_or(0));
                if canopy_at(h) {
                    canopy.push(d);
                } else {
                    floor.push(d);
                }
            }
            let (fp, fm) = p99_mean(floor);
            let (cp, cm) = p99_mean(canopy);
            frames.push([fp, fm, cp, cm]);
            last = now;
        }
        FloorRun { frames }
    }

    /// The mean over `frames` of each column.
    pub(super) fn floor_means(frames: &[[f64; 4]]) -> [f64; 4] {
        std::array::from_fn(|k| {
            frames.iter().map(|r| r[k]).sum::<f64>() / frames.len().max(1) as f64
        })
    }

    /// The testbed's sky with the sun fixed at elevation `el`, azimuth 180.
    pub(super) fn fixed_sun_sky(el: f32) -> svet_render::sky::Sky {
        flythrough::daylight::Clock {
            fixed_sun: Some([el, 180.0]),
            ..Default::default()
        }
        .sky(flythrough::outdoor::BASE_Z as f32)
    }
}

include!("gpu_outdoor/defects.rs");
include!("gpu_outdoor/flicker.rs");
include!("gpu_outdoor/dig_line.rs");
include!("gpu_outdoor/canopy.rs");
include!("gpu_outdoor/still.rs");
include!("gpu_outdoor/bars.rs");
include!("gpu_outdoor/rate.rs");
include!("gpu_outdoor/far_return.rs");
