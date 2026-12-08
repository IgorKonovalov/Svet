//! Plan 0115 Phase 3: the floor form's stillness, a reading. The hills of seed 1, the chunks
//! within 8 of the forest spawn's (2 down, 3 up), and in each arm of `SVET_VEG` one form stood
//! over the open ground in front of the spawn:
//! - `bare`: the hills alone;
//! - `classic`: the classic forest (`--trees forest`, the trees' leaf fill);
//! - `blob<R>`: [`svet_world::prefab::build::blob`] at roughness `R`, radii [`RADII`], one of
//!   [`VARIANTS`] seeds per site, on [`LEAF`];
//! - `thinned<R>`: the same blobs with each voxel kept where a hash of the site's seed and the
//!   local voxel has its low bit clear (keep 1 of 2, the trees' way of thinning).
//!
//! The sites are a grid of [`SPACING`] voxels over the extent's columns, each moved by a hashed
//! offset of up to [`JITTER`] voxels and skipped within [`EYE_CLEAR`] of the eye's column, the
//! blob sunk [`SINK`] of its height into the ground at the site's surface; the blobs are stamped
//! after the mirror is built and the mirror synced again. `SVET_VEG_PROFILE` is `floor` (the
//! fly-through's frame, 1920 x 1080 at FSR 2 1.5) or `portable` (1280 x 720 at 1.5, the Portable
//! profile's queue, lamp bounce, bloom and translucent layers).
//!
//! The protocol is `planted::reading::planted_pan`'s: 120 frames with the queue stepping, the
//! shared settle, the exposure pinned, 32 still frames, then a pan to the left at 0.25 degrees a
//! frame over 240 frames. Per segment and class the mean share of display pixels whose luma moved
//! by over 4 levels against the frame before, and the mean |dY|; besides the distance classes, a
//! `plant` class: pixels whose hit voxel (the voxel 0.05 past the hit along the eye's ray) is a
//! leaf row, with the mean share of the display it covers. The first and last frames go under
//! `live/vegetation/<profile>/<arm>/`. Nothing is asserted.

use super::*;
use flythrough::outdoor::{LEAF, LEAF_ROWS};
use svet_render::test_support::FrameSetters;
use svet_world::{MaterialId, Prefab, World};

/// The still strip's frames, the pan's frames and its yaw a frame in degrees.
const STILL: usize = 32;
const PAN: usize = 240;
const PAN_DEG: f32 = 0.25;

/// The blobs' radii in voxels, Phase 1's test shape (1.2 x 1.2 x 0.8 m at 10 cm).
const RADII: [u32; 3] = [12, 12, 8];
/// Seeds of the blob variants; a site takes one by a hash.
const VARIANTS: u64 = 4;
/// The sites' grid step, their hashed offset's reach, the clearance round the eye's column, and
/// the share of a blob's height sunk into the ground (1 / `SINK`).
const SPACING: i32 = 64;
const JITTER: i32 = 12;
const EYE_CLEAR: i32 = 32;
const SINK: i32 = 4;
/// The salt of the sites' and the thinning's hashes.
const SITE_SALT: u64 = 0x5EED_0115_0003_0001;
const THIN_SALT: u64 = 0x5EED_0115_0003_0002;

/// An arm's form over the hills.
#[derive(Clone, Copy, Debug)]
enum Form {
    Bare,
    Classic,
    Blob { roughness: u8, thinned: bool },
}

impl Form {
    fn parse(s: &str) -> Self {
        let num = |rest: &str| -> u8 { rest.parse().unwrap_or_else(|_| panic!("arm {s}")) };
        match s {
            "bare" => Self::Bare,
            "classic" => Self::Classic,
            _ if s.starts_with("thinned") => Self::Blob {
                roughness: num(&s["thinned".len()..]),
                thinned: true,
            },
            _ if s.starts_with("blob") => Self::Blob {
                roughness: num(&s["blob".len()..]),
                thinned: false,
            },
            _ => panic!("unknown arm {s}: bare, classic, blob<R> or thinned<R>"),
        }
    }
}

/// The blob of variant `v` at `roughness` on [`LEAF`], thinned at keep 1 of 2 when `thinned`.
fn blob_variant(v: u64, roughness: u8, thinned: bool) -> Prefab {
    let b = svet_world::prefab::build::blob(v + 1, RADII, roughness, LEAF);
    if !thinned {
        return b;
    }
    Prefab::from_fn(b.size(), |l| {
        let l = l.map(|c| c as i32);
        b.get(l)
            .filter(|_| svet_world::hash::hash3(THIN_SALT ^ (v + 1), l) & 1 == 0)
    })
}

/// The sites' columns over `[min, max)` in x and y, clear of the eye's column `eye`, each with
/// its variant.
fn sites(min: [i32; 2], max: [i32; 2], eye: [i32; 2]) -> Vec<([i32; 2], u64)> {
    let mut out = Vec::new();
    let cells = |k: usize| (min[k].div_euclid(SPACING) + 1)..max[k].div_euclid(SPACING);
    for gy in cells(1) {
        for gx in cells(0) {
            let h = svet_world::hash::hash3(SITE_SALT, [gx, gy, 0]);
            let off = |shift: u32| ((h >> shift) % (2 * JITTER as u64 + 1)) as i32 - JITTER;
            let c = [gx * SPACING + off(0), gy * SPACING + off(16)];
            let d = [c[0] - eye[0], c[1] - eye[1]];
            if d[0].abs() < EYE_CLEAR && d[1].abs() < EYE_CLEAR {
                continue;
            }
            out.push((c, (h >> 32) % VARIANTS));
        }
    }
    out
}

/// The hills of seed 1 with `form`, the chunks within `r` of the forest spawn's in x and y (2
/// down, 3 up), mirrored, and the spawn's camera; with the voxels stamped.
fn vegetation_rig(form: Form, r: i32) -> Option<(Rig, Camera, usize)> {
    use flythrough::outdoor::{OutdoorSource, Spawn};
    use flythrough::trees::{ForestSource, LEAF_FILL, TreeDensity};
    use svet_world::{CHUNK_EDGE, ChunkExtent};
    let hills = OutdoorSource::new(1);
    let (eye, facing) = hills.spawn(Spawn::Forest);
    let c = eye.chunk().0;
    let extent = ChunkExtent::new(
        [c[0] - r, c[1] - r, c[2] - 2],
        [c[0] + r + 1, c[1] + r + 1, c[2] + 3],
    );
    let table = flythrough::outdoor_materials();
    let t = std::time::Instant::now();
    let world = match form {
        Form::Classic => World::generate(
            extent,
            &ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL),
            &table,
        ),
        _ => World::generate(extent, &hills, &table),
    };
    let mut rig = support::terms::mirrored(world, eye)?;
    let mut voxels = 0usize;
    if let Form::Blob { roughness, thinned } = form {
        let variants: Vec<Prefab> = (0..VARIANTS)
            .map(|v| blob_variant(v, roughness, thinned))
            .collect();
        let lo = [c[0] - r, c[1] - r].map(|v| v * CHUNK_EDGE);
        let hi = [c[0] + r + 1, c[1] + r + 1].map(|v| v * CHUNK_EDGE);
        for (s, v) in sites(lo, hi, [eye.0[0], eye.0[1]]) {
            let p = &variants[v as usize];
            let size = p.size().map(|n| n as i32);
            let origin = [
                s[0] - size[0] / 2,
                s[1] - size[1] / 2,
                hills.height(s[0], s[1]) + 1 - size[2] / SINK,
            ];
            let res = rig
                .writer
                .stamp(p, origin, svet_world::prefab::Rot::IDENTITY)
                .expect("the stamp fits");
            voxels += res
                .changed_from
                .iter()
                .map(|&(_, n)| n as usize)
                .sum::<usize>();
        }
        use support::SyncNow;
        while rig
            .gpu
            .sync_now(&rig.world, &rig.device, &rig.queue)
            .expect("the mirror fits")
            .pending_chunks
            > 0
        {}
    }
    println!(
        "{form:?} r {r}: generated, mirrored and stamped in {:.1} s",
        t.elapsed().as_secs_f64()
    );
    let p = eye.0.map(|v| v as f32 + 0.5);
    let d = facing.map(|v| v as f32);
    let cam = flythrough::camera_looking_at(p, [p[0] + d[0], p[1] + d[1], p[2] + d[2]]);
    Some((rig, cam, voxels))
}

/// Per lighting pixel: whether its hit voxel is a leaf row.
fn plant_grid(world: &World, hits: &[[f32; 4]], eye: [f32; 3]) -> Vec<bool> {
    hits.iter()
        .map(|h| {
            if h[3] > 1e30 || !h[3].is_finite() {
                return false;
            }
            let d = [h[0] - eye[0], h[1] - eye[1], h[2] - eye[2]];
            let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
            let v = [0, 1, 2].map(|k| (h[k] + 0.05 * d[k] / n).floor() as i32);
            world
                .material_at(v)
                .is_some_and(|m: MaterialId| LEAF_ROWS.contains(&m))
        })
        .collect()
}

/// A segment's sums: per distance class and the plant class the mean (share, |dY|), and the
/// plant class's mean share of the display.
struct Seg {
    classes: [(f64, f64); 5],
    plant: (f64, f64),
    plant_cover: f64,
}

/// A segment's frames at `cams`, each against the one before.
fn segment(
    rig: &mut Rig,
    s: &mut Stepper,
    cams: &[Camera],
    dir: &Path,
    name: &str,
    out: [u32; 2],
) -> Seg {
    let (dw, dh) = (out[0] as usize, out[1] as usize);
    let mut prev: Option<Vec<u8>> = None;
    let mut sum = [(0.0, 0.0); 5];
    let (mut p_over, mut p_sum, mut p_n, mut cover) = (0usize, 0f64, 0usize, 0f64);
    let mut pairs = 0usize;
    for (i, cam) in cams.iter().enumerate() {
        queue_step(rig, &mut s.frame, cam);
        let shot = s.step(rig, cam);
        let gw = svet_render::debug::light_hit_positions(&s.frame).width() as usize;
        let e = cam.position.to_array();
        let cls = classes_at(&shot.hits, &shot.source, gw, e, out);
        let plant = plant_grid(&rig.world, &shot.hits, e);
        let y = lumas(&shot.display);
        if let Some(p) = &prev {
            let c = change_by_class(p, &y, &cls, 4);
            for k in 0..5 {
                sum[k].0 += c[k].0;
                sum[k].1 += c[k].1;
            }
            let (mut n, mut over, mut dy) = (0usize, 0usize, 0f64);
            for j in 0..dw * dh {
                if plant[grid_of(j, dw, dh, gw, shot.hits.len())] {
                    let d = p[j].abs_diff(y[j]);
                    n += 1;
                    dy += f64::from(d);
                    if d > 4 {
                        over += 1;
                    }
                }
            }
            p_over += over;
            p_sum += dy;
            p_n += n;
            cover += n as f64 / (dw * dh) as f64;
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
    let pn = p_n.max(1) as f64;
    Seg {
        classes: sum.map(|(a, b)| (a / n, b / n)),
        plant: (100.0 * p_over as f64 / pn, p_sum / pn),
        plant_cover: 100.0 * cover / n,
    }
}

/// The Portable profile's knobs the rig's frame takes (`RenderSettings::profile`): the queue,
/// the lamp bounce, the bloom and the translucent layers (the light cap has no test setter; the
/// scene has no lamps).
fn portable(f: &mut Frame) {
    let p = svet_render::RenderSettings::profile(svet_render::Profile::Portable);
    f.light_mut().set_bake_budget(p.bake.budget);
    f.light_mut().set_bake_tiers(p.bake.tiers);
    f.light_mut().set_bake_drain(p.bake.drain);
    f.set_lighting(svet_render::settings::Lighting {
        lamp_bounce: p.lighting.lamp_bounce,
        ..f.lighting()
    });
    f.set_bloom_levels(p.bloom_levels);
    f.set_look(svet_render::settings::LookSettings {
        translucent_layers: p.look.translucent_layers,
        ..f.look()
    });
}

fn fmt_seg(s: &Seg) -> String {
    format!(
        "{}, plant {:.2} % / {:.3} (cover {:.2} %)",
        fmt_classes(&s.classes),
        s.plant.0,
        s.plant.1,
        s.plant_cover
    )
}

pub(super) mod reading {
    use super::*;

    /// The module's protocol over each arm of `SVET_VEG` (`bare,classic,blob0,blob32,blob64,
    /// thinned64` unset) at `SVET_VEG_PROFILE`; `SVET_TEST_ADAPTER` picks the adapter.
    #[test]
    #[ignore = "reading"]
    fn vegetation_pan() {
        let arms = std::env::var("SVET_VEG")
            .unwrap_or_else(|_| "bare,classic,blob0,blob32,blob64,thinned64".into());
        let profile = std::env::var("SVET_VEG_PROFILE").unwrap_or_else(|_| "floor".into());
        let mut arm = Arm::from_spec("default");
        match profile.as_str() {
            "floor" => {}
            "portable" => arm.out = [1280, 720],
            other => panic!("unknown profile {other}: floor or portable"),
        }
        let out = arm.out;
        let mut rows = Vec::new();
        for name in arms.split(',') {
            let form = Form::parse(name);
            let Some((mut rig, cam0, voxels)) = vegetation_rig(form, 8) else {
                return;
            };
            let rig = &mut rig;
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../live/vegetation")
                .join(&profile)
                .join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let mut f = frame_for(rig, &arm);
            if profile == "portable" {
                portable(&mut f);
            }
            let mut s = Stepper::new(rig, f);
            for _ in 0..SETTLE {
                queue_step(rig, &mut s.frame, &cam0);
                s.run(rig, &cam0);
            }
            let settled = support::baked::settle(rig, &mut s.frame, &cam0, 0, name);
            if let svet_render::exposure::Exposure::Auto(_) = s.frame.lighting().exposure {
                let e = s
                    .frame
                    .exposure_readout()
                    .map(|r| r.exposure)
                    .expect("a read-back");
                s.frame.set_lighting(svet_render::settings::Lighting {
                    exposure: svet_render::exposure::Exposure::Manual(e),
                    ..s.frame.lighting()
                });
            }
            let still: Vec<Camera> = vec![cam0; STILL];
            let c_still = segment(rig, &mut s, &still, &dir, "still", out);
            let pan: Vec<Camera> = (1..=PAN)
                .map(|k| yawed(&cam0, PAN_DEG * k as f32))
                .collect();
            let c_pan = segment(rig, &mut s, &pan, &dir, "pan", out);
            let row = format!(
                "{name} ({voxels} stamped voxels) on {} at {profile}: settle {} frames; still: {}; pan: {}",
                rig.adapter,
                settled.frames,
                fmt_seg(&c_still),
                fmt_seg(&c_pan),
            );
            println!("{row}");
            rows.push(row);
        }
        println!(
            "vegetation pan, change over 4 levels a frame (share / mean |dY|) by class, plant = leaf-row hits:"
        );
        for r in rows {
            println!("  {r}");
        }
    }
}
