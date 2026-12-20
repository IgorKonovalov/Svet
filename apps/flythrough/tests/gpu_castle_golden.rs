//! `castle_gate.png`: the castle's gate golden on the software adapter (lavapipe), from a
//! world built from only the castle tiles that meet its view; `castle_sun_nave.png` and
//! `castle_sun_ward.png`, the crusader fortress on the hills of seed 1 at noon, the same way.
//! `SVET_BLESS=1` rewrites them.

use flythrough::test_support as support;

use flythrough::castle;
use svet_render::test_support::FrameSetters;
use svet_world::VoxelCoord;

/// The gate golden's world: chunks x -1..4, y -4..5, z -1..4 around the spawn's view, built
/// from only the castle tiles that meet them.
fn gate_world() -> (svet_world::World, usize) {
    let extent = svet_world::ChunkExtent::new([-1, -4, -1], [4, 5, 4]);
    let (lo, hi) = (extent.min.0.map(|c| c * 64), extent.max.0.map(|c| c * 64));
    let file = castle::castle_vox_where(4, castle::tiles_meeting(lo, hi));
    let tiles = castle::tiles()
        .iter()
        .filter(|t| castle::tiles_meeting(lo, hi)(t))
        .count();
    let src = flythrough::hall_castle_source(
        1,
        castle::castle_prefabs(&file).expect("every index is mapped"),
    );
    drop(file);
    let table =
        flythrough::castle_materials(&flythrough::with_emissive_ore(&flythrough::cave_materials()));
    (svet_world::World::generate(extent, &src, &table), tiles)
}

/// The process's peak resident set in bytes from `/proc/self/status`, where there is one.
fn peak_rss() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: u64 = s
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kb * 1024)
}

/// `castle_gate.png`: the spawn pose facing the gate, the headlamp on and the torches lit,
/// after 16 frames of history, on lavapipe. The world holds only the 6 tiles that meet its
/// extent, and building it peaks under 300 MiB, read before a device opens: that peak is the
/// build's, and building every tile reads about 458 000 kB. The whole process's peak, which
/// is the frame's, is printed as a reading.
#[test]
fn castle_gate_golden() {
    use support::*;
    let (world, tiles) = gate_world();
    assert_eq!(tiles, 6);
    if let Some(peak) = peak_rss() {
        println!("castle_gate.png: build peak RSS {peak} B");
        assert!(peak < 300 << 20, "build peak RSS {peak} B");
    }
    let Some(img) = gate_image(&world, None) else {
        return;
    };
    assert_golden("castle_gate.png", &img);
    if let Some(peak) = peak_rss() {
        println!("castle_gate.png: process peak RSS {peak} B");
    }
}

/// The gate pose after 16 frames of history, the headlamp on and the torches lit, read back
/// as RGBA8; `None` without a software adapter. With `profile`, the frame renders at its
/// internal scale through FSR 2 and applies its `Live` and `Settle` fields, the exposure kept
/// at the golden's; its `Rebuild` fields do not reach the fixed mirror.
fn gate_image(world: &svet_world::World, profile: Option<svet_render::Profile>) -> Option<Vec<u8>> {
    use support::*;
    let mut rig = LookRig::new(world, None)?;
    if let Some(p) = profile {
        let mut s = svet_render::RenderSettings::profile(p);
        s.lighting.exposure = svet_render::settings::Lighting::default().exposure;
        let output = [WIDTH, HEIGHT];
        rig.frame = svet_render::Frame::with_sizes(
            &rig.device,
            &rig.queue,
            s.scale.internal(output),
            output,
        );
        rig.frame
            .set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
                svet_render::settings::Fsr2Settings {
                    sharpness: s.fsr2.sharpness,
                    ..svet_render::settings::Fsr2Settings::default()
                },
            ));
        rig.frame.apply_settings(&s);
    }
    let (eye, yaw, pitch) = castle::CastleShot::Gate.pose();
    let camera = svet_render::Camera {
        position: eye.map(|v| v as f32 + 0.5).into(),
        yaw: (yaw as f32).to_radians(),
        pitch: (pitch as f32).to_radians(),
        vfov: 70f32.to_radians(),
    };
    rig.gpu.set_focus(VoxelCoord(eye));
    for _ in 0..4 {
        sync_now(&mut rig.gpu, world).expect("mirror fits the adapter");
    }
    // The store the cube faces read: the chunks around the eye's.
    rig.bake_around(world, eye, 1, 64);
    for _ in 0..16 {
        rig.frame
            .render_once(&rig.gpu, &camera, &svet_render::LightSettings::default());
    }
    let img = svet_render::debug::read_rgba8(&rig.device, &rig.queue, rig.frame.target());
    println!(
        "gate ({profile:?}): {} light samples, bins covering 1 %: {}",
        rig.gpu.light_samples(),
        bins_covering(&img, 0.01)
    );
    Some(img)
}

/// `profile_portable_gate.png`: the gate pose in the portable profile, held to the goldens'
/// floor (0.1 % of pixels over 2/255), and differing from the floor profile's image at the
/// same pose in more than that share, so the profile reached the frame. The gate holds the
/// torches and the lamp that portable's light cap and lamp bounce cut.
#[test]
#[ignore = "soak"]
fn portable_profile_golden() {
    use support::*;
    use svet_render::Profile;
    let (world, _) = gate_world();
    let Some(img) = gate_image(&world, Some(Profile::Portable)) else {
        return;
    };
    assert_golden("profile_portable_gate.png", &img);
    let floor = gate_image(&world, Some(Profile::Floor)).expect("the adapter rendered once");
    let f = fraction_differing(&img, &floor, 2);
    println!(
        "profile_portable_gate.png: {:.4} % of pixels differ from the floor's by more than 2/255",
        f * 100.0
    );
    assert!(
        f > 0.001,
        "portable: {:.4} % differ from the floor",
        f * 100.0
    );
}

/// The hills' castle at seed 1 over the castle-local box `lo..hi` (rounded out to chunks),
/// the hills' default sparse trees under it, built from only the castle tiles that meet it,
/// under `table`; and the site.
fn sun_world_with_table(
    lo: [i32; 3],
    hi: [i32; 3],
    table: &svet_world::MaterialTable,
) -> (svet_world::World, castle::Site) {
    use flythrough::outdoor::OutdoorSource;
    use flythrough::trees::{ForestSource, LEAF_FILL, TreeDensity};
    let hills = OutdoorSource::new(1);
    let site = castle::Site::hills(|x, y| hills.height(x, y));
    let (wlo, whi) = (site.world(lo), site.world(hi));
    let extent = svet_world::ChunkExtent::new(
        wlo.map(|v| v.div_euclid(64)),
        whi.map(|v| (v + 63).div_euclid(64)),
    );
    let (clo, chi) = (extent.min.0.map(|c| c * 64), extent.max.0.map(|c| c * 64));
    let stone = castle::stone_row(table).expect("the castle's rows");
    let file = castle::fortress_vox_where(site.fortress, 4, site.tiles_meeting(clo, chi));
    let placements = castle::castle_prefabs_on(&file, &site, stone).expect("every index is mapped");
    drop(file);
    let forest = ForestSource::new(hills, TreeDensity::Sparse, LEAF_FILL);
    let src = flythrough::castle_stamped(forest, &site, stone, placements);
    (svet_world::World::generate(extent, &src, table), site)
}

/// The hills' castle at seed 1 over the castle-local box `lo..hi` (rounded out to chunks),
/// the hills' default sparse trees under it, built from only the castle tiles that meet it,
/// under the table `--source outdoor --castle` runs with; and the site.
fn sun_world(lo: [i32; 3], hi: [i32; 3]) -> (svet_world::World, castle::Site) {
    sun_world_with_table(lo, hi, &flythrough::outdoor_castle_materials())
}

/// `shot` at noon in `world`, at the outdoor goldens' picks (the
/// outdoor auto exposure with instant adaptation, the lamp off, the sky of 12:00): the store
/// baked over the eye's chunk and its neighbours, then 64 frames, read back as RGBA8; `None`
/// without a software adapter. The eye's exposure prints as a reading.
fn sun_image(
    world: &svet_world::World,
    site: &castle::Site,
    shot: castle::CastleShot,
) -> Option<Vec<u8>> {
    use flythrough::daylight::Clock;
    use support::*;
    use svet_render::exposure::{AutoExposure, Exposure};
    let mut rig = LookRig::new(world, None)?;
    while sync_now(&mut rig.gpu, world)
        .expect("mirror fits the adapter")
        .pending_chunks
        > 0
    {}
    rig.frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        exposure: Exposure::Auto(AutoExposure {
            min: flythrough::cli::OUTDOOR_MIN,
            ..AutoExposure::instant()
        }),
        ..flythrough::default_lighting()
    });
    let noon = Clock {
        minutes: 12.0 * 60.0,
        ..Clock::default()
    };
    rig.frame
        .set_sky(Some(noon.sky(flythrough::outdoor::BASE_Z as f32)));
    rig.frame.set_dt(1.0 / 60.0);
    let (eye, yaw, pitch) = shot.pose_on(site);
    let camera = svet_render::Camera {
        position: eye.map(|v| v as f32 + 0.5).into(),
        yaw: (yaw as f32).to_radians(),
        pitch: (pitch as f32).to_radians(),
        vfov: 70f32.to_radians(),
    };
    rig.gpu.set_focus(VoxelCoord(eye));
    rig.bake_around(world, eye, 1, 64);
    for _ in 0..64 {
        rig.frame
            .render_once(&rig.gpu, &camera, &svet_render::LightSettings::default());
    }
    let st = svet_render::debug::read_buffer(
        &rig.device,
        &rig.queue,
        svet_render::debug::exposure_state(&rig.frame),
        0,
        28,
    );
    let st = svet_render::exposure::ExposureState::from_bytes(&st);
    println!(
        "{} at noon: eye {:+.3} EV, {} light samples",
        shot.name(),
        st.current.log2(),
        rig.gpu.light_samples()
    );
    Some(svet_render::debug::read_rgba8(
        &rig.device,
        &rig.queue,
        rig.frame.target(),
    ))
}

/// `castle_sun_nave.png`: the hills' church at noon from the `nave` shot, looking west along
/// the vault at the rose, the light coming in through the lantern, the clerestory and the
/// glass. The world is the church's box from below its floor to over its spires' tops, so
/// no light ray leaves it through a wall the world cut off.
#[test]
#[ignore = "soak"]
fn castle_sun_nave_golden() {
    let (world, site) = sun_world([130, 140, -10], [530, 460, 650]);
    let Some(img) = sun_image(&world, &site, castle::CastleShot::Nave) else {
        return;
    };
    support::assert_golden("castle_sun_nave.png", &img);
}

/// `castle_sun_ward.png`: the hills' outer ward at noon from the `ward` shot, looking east
/// along the great hall's loggia, the outer wall's north-west corner behind the eye.
#[test]
#[ignore = "soak"]
fn castle_sun_ward_golden() {
    let (world, site) = sun_world([-170, -170, -60], [460, 60, 200]);
    let Some(img) = sun_image(&world, &site, castle::CastleShot::Ward) else {
        return;
    };
    support::assert_golden("castle_sun_ward.png", &img);
}

/// Plan 0155 Phase 1 attribution spike: splits composite, direct, sky/pair, store (emissive
/// vs baked sky) and aerial haze across the castle poses under current emitting glass and
/// trial non-emitting `TRANSLUCENT` glass.
mod reading {
    use super::*;
    use std::path::{Path, PathBuf};
    use svet_render::exposure::{AutoExposure, Exposure, ExposureState};
    use svet_render::test_support::octa16_normal;
    use svet_render::wgpu;
    use svet_world::{Material, MaterialFlags, MaterialId, MaterialTable};

    const GLASS_NAMES: [&str; 6] = [
        "castle glass",
        "castle glass red",
        "castle glass amber",
        "castle glass green",
        "castle glass violet",
        "castle glass azure",
    ];

    fn out_dir() -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("live/p1-castle");
        std::fs::create_dir_all(&dir).expect("create live/p1-castle");
        dir
    }

    fn trial_translucent_table(base: &MaterialTable) -> MaterialTable {
        let mut out = MaterialTable::new();
        for row in base.rows().iter().skip(1) {
            let mut m: Material = row.clone();
            if GLASS_NAMES.contains(&m.name.as_str()) {
                m.flags = m.flags | MaterialFlags::TRANSLUCENT;
                m.emission = [0.0; 3];
                m.opacity = 0.75;
            }
            out.push(m);
        }
        out
    }

    fn glass_ids(table: &MaterialTable) -> Vec<MaterialId> {
        (1..table.len())
            .filter_map(|i| {
                let id = i as MaterialId;
                table
                    .get(id)
                    .filter(|m| GLASS_NAMES.contains(&m.name.as_str()))
                    .map(|_| id)
            })
            .collect()
    }

    fn emitting_ids(table: &MaterialTable) -> Vec<MaterialId> {
        (1..table.len())
            .filter_map(|i| {
                let id = i as MaterialId;
                table
                    .get(id)
                    .filter(|m| m.emission.iter().any(|&e| e > 0.0))
                    .map(|_| id)
            })
            .collect()
    }

    fn luma_rgb(c: [f32; 3]) -> f32 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    fn luma_u8(p: &[u8]) -> f32 {
        (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.0
    }

    fn aces_u8(c: [f32; 3]) -> [u8; 4] {
        let ch = |x: f32| {
            let x = x.max(0.0);
            let m = ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0);
            (m.powf(1.0 / 2.2) * 255.0).round().clamp(0.0, 255.0) as u8
        };
        [ch(c[0]), ch(c[1]), ch(c[2]), 255]
    }

    fn sky_open_by_normal(sky_e: &[[f32; 4]; 6], n: [f32; 3]) -> [f32; 3] {
        let mut s = [0.0f32; 3];
        let mut wsum = 0.0f32;
        for (a, &na) in n.iter().enumerate() {
            let w = na * na;
            let dir = 2 * a + usize::from(na > 0.0);
            if dir != 4 {
                let scale = if dir == 5 { 1.0 } else { 2.0 };
                for k in 0..3 {
                    s[k] += sky_e[dir][k] * scale * w;
                }
            }
            wsum += w;
        }
        let inv = 1.0 / wsum.max(1e-6);
        s.map(|v| v * inv)
    }

    fn read_sky_e(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &svet_render::Frame,
    ) -> [[f32; 4]; 6] {
        let bytes = svet_render::debug::read_buffer(
            device,
            queue,
            svet_render::debug::sky_irradiance(frame),
            0,
            6 * 16,
        );
        let mut out = [[0.0f32; 4]; 6];
        for (i, chunk) in bytes.chunks_exact(16).enumerate() {
            for k in 0..4 {
                out[i][k] = f32::from_le_bytes(chunk[4 * k..4 * k + 4].try_into().unwrap());
            }
        }
        out
    }

    fn read_exposure(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &svet_render::Frame,
    ) -> ExposureState {
        let st = svet_render::debug::read_buffer(
            device,
            queue,
            svet_render::debug::exposure_state(frame),
            0,
            28,
        );
        ExposureState::from_bytes(&st)
    }

    struct Capture {
        w: u32,
        h: u32,
        exposure: f32,
        composite: Vec<u8>,
        aerial_off: Vec<u8>,
        hit_info: Vec<[u16; 4]>,
        accum: Vec<[f32; 4]>,
        accum_no_emit: Vec<[f32; 4]>,
        direct: Vec<[f32; 4]>,
        filtered: Vec<[f32; 4]>,
        pair: Vec<[f32; 4]>,
        vis: Vec<u8>,
        moments: Vec<[f32; 4]>,
        layers: Vec<[f32; 4]>,
        sky_e: [[f32; 4]; 6],
        has_sky: bool,
    }

    impl Capture {
        fn store_emissive(&self, i: usize) -> [f32; 3] {
            [0, 1, 2].map(|k| (self.accum[i][k] - self.accum_no_emit[i][k]).max(0.0))
        }

        fn store_sky(&self, i: usize) -> [f32; 3] {
            if !self.has_sky {
                return [0.0; 3];
            }
            [
                self.accum_no_emit[i][0].max(0.0),
                self.accum_no_emit[i][1].max(0.0),
                self.accum_no_emit[i][2].max(0.0),
            ]
        }

        fn sky_pair(&self, i: usize) -> [f32; 3] {
            if !self.has_sky || self.vis[4 * i + 3] <= 127 {
                return [0.0; 3];
            }
            let n = octa16_normal(self.hit_info[i][0], self.hit_info[i][1]);
            let e = sky_open_by_normal(&self.sky_e, n);
            let px = self.pair[i][0].max(0.0);
            e.map(|v| v * px * self.exposure)
        }

        fn aerial_delta(&self, i: usize) -> [f32; 3] {
            [0, 1, 2].map(|k| {
                (f32::from(self.composite[4 * i + k]) - f32::from(self.aerial_off[4 * i + k])).abs()
                    / 255.0
            })
        }

        fn is_hit(&self, i: usize) -> bool {
            (self.hit_info[i][3] & 1) != 0
        }

        fn is_translucent(&self, i: usize) -> bool {
            (self.hit_info[i][3] & 4) != 0
        }

        fn material(&self, i: usize) -> MaterialId {
            self.hit_info[i][2]
        }

        fn normal(&self, i: usize) -> [f32; 3] {
            octa16_normal(self.hit_info[i][0], self.hit_info[i][1])
        }
    }

    struct TermStats {
        mean: f64,
        std_dev: f64,
        p99: f64,
        outliers_3x: usize,
    }

    fn compute_stats(vals: &[f32], mask: &[bool], w: usize, h: usize, floor: f32) -> TermStats {
        let mut active: Vec<f32> = vals
            .iter()
            .zip(mask)
            .filter_map(|(&v, &m)| m.then_some(v))
            .collect();
        if active.is_empty() {
            return TermStats {
                mean: 0.0,
                std_dev: 0.0,
                p99: 0.0,
                outliers_3x: 0,
            };
        }
        let n = active.len() as f64;
        let mean = active.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
        let var = active
            .iter()
            .map(|&v| (f64::from(v) - mean).powi(2))
            .sum::<f64>()
            / n;
        active.sort_by(f32::total_cmp);
        let p99 = f64::from(active[((active.len() - 1) as f64 * 0.99) as usize]);
        let mut outliers_3x = 0usize;
        let mut win = Vec::with_capacity(25);
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                if !mask[idx] || vals[idx] <= floor {
                    continue;
                }
                win.clear();
                for dy in -2i32..=2 {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= h as i32 {
                        continue;
                    }
                    for dx in -2i32..=2 {
                        let nx = x as i32 + dx;
                        if nx < 0 || nx >= w as i32 {
                            continue;
                        }
                        let ni = ny as usize * w + nx as usize;
                        if mask[ni] {
                            win.push(vals[ni]);
                        }
                    }
                }
                if win.len() >= 9 {
                    win.sort_by(f32::total_cmp);
                    let med = win[win.len() / 2];
                    if vals[idx] > 3.0 * med.max(1e-4) {
                        outliers_3x += 1;
                    }
                }
            }
        }
        TermStats {
            mean,
            std_dev: var.sqrt(),
            p99,
            outliers_3x,
        }
    }

    fn local_contrast_rms(vals: &[f32], mask: &[bool], w: usize, h: usize, radius: i32) -> f64 {
        let mut sum_sq = 0.0f64;
        let mut count = 0usize;
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                if !mask[idx] {
                    continue;
                }
                let (mut s, mut c) = (0.0f64, 0usize);
                for dy in -radius..=radius {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= h as i32 {
                        continue;
                    }
                    for dx in -radius..=radius {
                        let nx = x as i32 + dx;
                        if nx < 0 || nx >= w as i32 {
                            continue;
                        }
                        let ni = ny as usize * w + nx as usize;
                        if mask[ni] {
                            s += f64::from(vals[ni]);
                            c += 1;
                        }
                    }
                }
                if c >= 9 {
                    let d = f64::from(vals[idx]) - s / c as f64;
                    sum_sq += d * d;
                    count += 1;
                }
            }
        }
        (sum_sq / count.max(1) as f64).sqrt()
    }

    fn write_term_sheet(path: &Path, cap: &Capture) {
        let (w, h) = (cap.w as usize, cap.h as usize);
        let (sw, sh) = (w * 3, h * 2);
        let mut sheet = vec![0u8; sw * sh * 4];
        let mut put = |px: usize, py: usize, tile_x: usize, tile_y: usize, rgba: [u8; 4]| {
            let x = tile_x * w + px;
            let y = tile_y * h + py;
            let o = (y * sw + x) * 4;
            sheet[o..o + 4].copy_from_slice(&rgba);
        };
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let comp = [
                    cap.composite[4 * i],
                    cap.composite[4 * i + 1],
                    cap.composite[4 * i + 2],
                    255,
                ];
                let ad = cap.aerial_delta(i);
                let aerial_vis = [
                    (ad[0] * 4.0 * 255.0).round().clamp(0.0, 255.0) as u8,
                    (ad[1] * 4.0 * 255.0).round().clamp(0.0, 255.0) as u8,
                    (ad[2] * 4.0 * 255.0).round().clamp(0.0, 255.0) as u8,
                    255,
                ];
                let direct_vis = aces_u8([cap.direct[i][0], cap.direct[i][1], cap.direct[i][2]]);
                let em_vis = aces_u8(cap.store_emissive(i));
                let ssky_vis = aces_u8(cap.store_sky(i));
                let pair_vis = aces_u8(cap.sky_pair(i));
                put(x, y, 0, 0, comp);
                put(x, y, 1, 0, aerial_vis);
                put(x, y, 2, 0, direct_vis);
                put(x, y, 0, 1, em_vis);
                put(x, y, 1, 1, ssky_vis);
                put(x, y, 2, 1, pair_vis);
            }
        }
        support::write_png(&path.to_path_buf(), &sheet, sw as u32, sh as u32);
    }

    struct PoseSpec {
        eye: [i32; 3],
        yaw: i32,
        pitch: i32,
        time_min: Option<f64>,
        bake_centers: Vec<([i32; 3], i32, u32)>,
        filter: bool,
        frames: u32,
    }

    fn run_capture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &svet_world::World,
        size: [u32; 2],
        spec: &PoseSpec,
    ) -> Capture {
        use flythrough::daylight::Clock;
        use flythrough::hud::Media;
        let cfg =
            svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(world.extent()));
        let mut gpu = svet_render::GpuWorld::with_config(device, queue, cfg);
        gpu.set_focus(VoxelCoord(spec.eye));
        while support::sync_now(&mut gpu, world)
            .expect("mirror fits adapter")
            .pending_chunks
            > 0
        {}
        let mut frame = svet_render::Frame::new(device, queue, size[0], size[1]);
        let mut lighting = svet_render::settings::Lighting {
            lamp: false,
            filter: spec.filter,
            exposure: Exposure::Auto(AutoExposure {
                min: if spec.time_min.is_some() {
                    flythrough::cli::OUTDOOR_MIN
                } else {
                    AutoExposure::default().min
                },
                ..AutoExposure::instant()
            }),
            ..flythrough::default_lighting()
        };
        frame.set_lighting(lighting);
        let has_sky = spec.time_min.is_some();
        if let Some(minutes) = spec.time_min {
            let clock = Clock {
                minutes,
                ..Clock::default()
            };
            let sky = Media::default().on(clock.sky(flythrough::outdoor::BASE_Z as f32));
            frame.set_sky(Some(sky));
        }
        frame.set_dt(1.0 / 60.0);
        frame.light_mut().set_count_store(true);
        for &(center, radius, samples) in &spec.bake_centers {
            support::bake_around(&mut gpu, &mut frame, world, center, radius, samples);
        }
        let camera = svet_render::Camera {
            position: spec.eye.map(|v| v as f32 + 0.5).into(),
            yaw: (spec.yaw as f32).to_radians(),
            pitch: (spec.pitch as f32).to_radians(),
            vfov: 70f32.to_radians(),
        };
        for _ in 0..spec.frames {
            frame.render_once(&gpu, &camera, &svet_render::LightSettings::default());
        }
        let ex_state = read_exposure(device, queue, &frame);
        let composite = svet_render::debug::read_rgba8(device, queue, frame.target());
        let hit_info = svet_render::debug::read_rgba16u(
            device,
            queue,
            svet_render::debug::hit_records(&frame),
        );
        let accum =
            svet_render::debug::read_float(device, queue, svet_render::debug::accumulated(&frame));
        let direct = svet_render::debug::read_float(
            device,
            queue,
            svet_render::debug::direct_accumulated(&frame),
        );
        let filtered =
            svet_render::debug::read_float(device, queue, svet_render::debug::filtered(&frame));
        let pair = svet_render::debug::read_float(
            device,
            queue,
            svet_render::debug::visibility_pair(&frame),
        );
        let vis = svet_render::debug::read_rgba8(
            device,
            queue,
            svet_render::debug::visibility_samples(&frame),
        );
        let moments =
            svet_render::debug::read_float(device, queue, svet_render::debug::moments(&frame));
        let layers =
            svet_render::debug::read_float(device, queue, svet_render::debug::layers(&frame));
        let sky_e = read_sky_e(device, queue, &frame);

        // Probe 1: aerial off at pinned settled exposure (keeps history live).
        lighting.exposure = Exposure::Manual(ex_state.current);
        let mut s = frame.settings();
        s.lighting = lighting;
        s.aerial = false;
        frame.apply_settings(&s);
        frame.render_once(&gpu, &camera, &svet_render::LightSettings::default());
        let aerial_off = svet_render::debug::read_rgba8(device, queue, frame.target());

        // Probe 2: zero all emitting material scales at pinned exposure -> pure baked sky store.
        for id in emitting_ids(world.materials()) {
            frame.set_emission_scale(id, 0.0);
        }
        frame.render_once(&gpu, &camera, &svet_render::LightSettings::default());
        let accum_no_emit =
            svet_render::debug::read_float(device, queue, svet_render::debug::accumulated(&frame));

        Capture {
            w: size[0],
            h: size[1],
            exposure: ex_state.current,
            composite,
            aerial_off,
            hit_info,
            accum,
            accum_no_emit,
            direct,
            filtered,
            pair,
            vis,
            moments,
            layers,
            sky_e,
            has_sky,
        }
    }

    fn report_pose(label: &str, mode: &str, cap: &Capture, table: &MaterialTable, save_pngs: bool) {
        let (w, h) = (cap.w as usize, cap.h as usize);
        let n = w * h;
        let hit_mask: Vec<bool> = (0..n).map(|i| cap.is_hit(i)).collect();
        let all_mask = vec![true; n];
        let comp_l: Vec<f32> = (0..n)
            .map(|i| luma_u8(&cap.composite[4 * i..4 * i + 4]))
            .collect();
        let direct_l: Vec<f32> = (0..n)
            .map(|i| luma_rgb([cap.direct[i][0], cap.direct[i][1], cap.direct[i][2]]))
            .collect();
        let em_l: Vec<f32> = (0..n).map(|i| luma_rgb(cap.store_emissive(i))).collect();
        let ssky_l: Vec<f32> = (0..n).map(|i| luma_rgb(cap.store_sky(i))).collect();
        let pair_l: Vec<f32> = (0..n).map(|i| luma_rgb(cap.sky_pair(i))).collect();
        let aerial_l: Vec<f32> = (0..n).map(|i| luma_rgb(cap.aerial_delta(i))).collect();

        let s_comp = compute_stats(&comp_l, &all_mask, w, h, 0.02);
        let s_dir = compute_stats(&direct_l, &hit_mask, w, h, 0.01);
        let s_em = compute_stats(&em_l, &hit_mask, w, h, 0.01);
        let s_ssky = compute_stats(&ssky_l, &hit_mask, w, h, 0.01);
        let s_pair = compute_stats(&pair_l, &hit_mask, w, h, 0.01);
        let s_aer = compute_stats(&aerial_l, &all_mask, w, h, 0.005);

        let mut src_counts = [0usize; 12];
        let mut pass_count = 0usize;
        let mut sky_cast_count = 0usize;
        let gids = glass_ids(table);
        let mut glass_px = 0usize;
        let mut glass_l_sum = 0.0f64;
        let mut glass_ref_sum = 0.0f64;
        let mut glass_t_sum = 0.0f64;
        for (i, &cl) in comp_l.iter().enumerate() {
            if !cap.is_hit(i) && !cap.is_translucent(i) {
                continue;
            }
            if cap.is_hit(i) {
                let sw = usize::from(svet_render::debug::source_word(cap.moments[i][3]));
                if sw < src_counts.len() {
                    src_counts[sw] += 1;
                }
                if cap.filtered[i][3] < 0.0 {
                    pass_count += 1;
                }
                if cap.vis[4 * i + 3] > 127 {
                    sky_cast_count += 1;
                }
            }
            if cap.is_translucent(i) || (cap.is_hit(i) && gids.contains(&cap.material(i))) {
                glass_px += 1;
                glass_l_sum += f64::from(cl);
                glass_ref_sum += f64::from(luma_rgb([
                    cap.layers[i][0],
                    cap.layers[i][1],
                    cap.layers[i][2],
                ]));
                glass_t_sum += f64::from(cap.layers[i][3]);
            }
        }
        let hits = hit_mask.iter().filter(|&&b| b).count().max(1);
        println!(
            "POSE {label:<14} {mode:<5} EV={:+6.2} | comp={:.3}({:.3},out={}) dir={:.3}({:.3}) em={:.3}({:.3}) ssky={:.3}({:.3}) pair={:.3}({:.3},out={}) aer={:.3}(p99={:.3}) | cast={:.1}% pass={:.1}% src[rec={},sum={},nov={},l1={},hor={}] | glass(n={},disp={:.3},ref={:.4},T={:.3})",
            cap.exposure.log2(),
            s_comp.mean,
            s_comp.std_dev,
            s_comp.outliers_3x,
            s_dir.mean,
            s_dir.std_dev,
            s_em.mean,
            s_em.std_dev,
            s_ssky.mean,
            s_ssky.std_dev,
            s_pair.mean,
            s_pair.std_dev,
            s_pair.outliers_3x,
            s_aer.mean,
            s_aer.p99,
            sky_cast_count as f64 * 100.0 / hits as f64,
            pass_count as f64 * 100.0 / hits as f64,
            src_counts[usize::from(svet_render::debug::SOURCE_RECORD)],
            src_counts[usize::from(svet_render::debug::SOURCE_OWN_SUMMARY)],
            src_counts[usize::from(svet_render::debug::SOURCE_NO_VALUE)],
            src_counts[usize::from(svet_render::debug::SOURCE_LEVEL1)],
            src_counts[usize::from(svet_render::debug::SOURCE_HORIZON)],
            glass_px,
            glass_l_sum / glass_px.max(1) as f64,
            glass_ref_sum / glass_px.max(1) as f64,
            glass_t_sum / glass_px.max(1) as f64,
        );

        report_reveal_roi(label, mode, cap, table, &gids, &comp_l, &em_l, &ssky_l);

        if save_pngs {
            let dir = out_dir();
            support::write_png(
                &dir.join(format!("{label}_{mode}_composite.png")),
                &cap.composite,
                cap.w,
                cap.h,
            );
            support::write_png(
                &dir.join(format!("{label}_{mode}_aerial_off.png")),
                &cap.aerial_off,
                cap.w,
                cap.h,
            );
            write_term_sheet(&dir.join(format!("{label}_{mode}_terms.png")), cap);
        }
    }

    #[allow(clippy::too_many_arguments, reason = "diagnostic ROI helper")]
    fn report_reveal_roi(
        label: &str,
        mode: &str,
        cap: &Capture,
        table: &MaterialTable,
        gids: &[MaterialId],
        comp_l: &[f32],
        em_l: &[f32],
        ssky_l: &[f32],
    ) {
        let (w, h) = (cap.w as usize, cap.h as usize);
        let n = w * h;
        // Reveal-adjacent stone pixels (within 10 px of any glass pixel) for stripe attribution.
        let is_glass_px: Vec<bool> = (0..n)
            .map(|i| cap.is_translucent(i) || (cap.is_hit(i) && gids.contains(&cap.material(i))))
            .collect();
        let stone_id = castle::stone_row(table).unwrap_or(0);
        let trim_id = stone_id + 1;
        let mut reveal_mask = vec![false; n];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if !cap.is_hit(i)
                    || cap.is_translucent(i)
                    || (cap.material(i) != stone_id && cap.material(i) != trim_id)
                {
                    continue;
                }
                'near: for dy in -10i32..=10 {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= h as i32 {
                        continue;
                    }
                    for dx in -10i32..=10 {
                        let nx = x as i32 + dx;
                        if nx < 0 || nx >= w as i32 {
                            continue;
                        }
                        if is_glass_px[ny as usize * w + nx as usize] {
                            reveal_mask[i] = true;
                            break 'near;
                        }
                    }
                }
            }
        }
        let rev_n = reveal_mask.iter().filter(|&&b| b).count();
        if rev_n > 0 {
            let rev_chroma = |rgb: fn(&Capture, usize) -> [f32; 3]| -> f64 {
                let s: f64 = (0..n)
                    .filter(|&i| reveal_mask[i])
                    .map(|i| {
                        let c = rgb(cap, i);
                        f64::from(c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]))
                    })
                    .sum();
                s / rev_n as f64
            };
            let comp_rgb = |c: &Capture, i: usize| {
                [
                    f32::from(c.composite[4 * i]) / 255.0,
                    f32::from(c.composite[4 * i + 1]) / 255.0,
                    f32::from(c.composite[4 * i + 2]) / 255.0,
                ]
            };
            let rev_em = compute_stats(em_l, &reveal_mask, w, h, 0.01);
            let rev_comp = compute_stats(comp_l, &reveal_mask, w, h, 0.02);
            let rev_ssky = compute_stats(ssky_l, &reveal_mask, w, h, 0.01);
            println!(
                "  REVEAL {label:<12} {mode:<5} n={rev_n} | comp_lum={:.3}(sd={:.3}) comp_chroma={:.4} | em_lum={:.3}(sd={:.3}) em_chroma={:.4} | ssky_lum={:.3}(sd={:.3})",
                rev_comp.mean,
                rev_comp.std_dev,
                rev_chroma(comp_rgb),
                rev_em.mean,
                rev_em.std_dev,
                rev_chroma(Capture::store_emissive),
                rev_ssky.mean,
                rev_ssky.std_dev,
            );
        }
    }

    fn report_vault_roi(tag: &str, cap: &Capture, table: &MaterialTable) {
        let (w, h) = (cap.w as usize, cap.h as usize);
        let n = w * h;
        let stone_id = castle::stone_row(table).unwrap_or(0);
        let trim_id = stone_id + 1;
        let mut vault_mask = vec![false; n];
        let (mut rec_n, mut nov_n, mut sum_n, mut cast_n, mut pass_n) = (0, 0, 0, 0, 0);
        for y in 0..(h / 2) {
            for x in (w * 30 / 100)..(w * 70 / 100) {
                let i = y * w + x;
                if !cap.is_hit(i) || cap.is_translucent(i) {
                    continue;
                }
                let m = cap.material(i);
                let nrm = cap.normal(i);
                if (m == stone_id || m == trim_id) && nrm[2] < 0.2 {
                    vault_mask[i] = true;
                    let sw = svet_render::debug::source_word(cap.moments[i][3]);
                    if sw == svet_render::debug::SOURCE_RECORD {
                        rec_n += 1;
                    } else if sw == svet_render::debug::SOURCE_NO_VALUE {
                        nov_n += 1;
                    } else if sw == svet_render::debug::SOURCE_OWN_SUMMARY {
                        sum_n += 1;
                    }
                    if cap.vis[4 * i + 3] > 127 {
                        cast_n += 1;
                    }
                    if cap.filtered[i][3] < 0.0 {
                        pass_n += 1;
                    }
                }
            }
        }
        let vn = vault_mask.iter().filter(|&&b| b).count();
        let comp_l: Vec<f32> = (0..n)
            .map(|i| luma_u8(&cap.composite[4 * i..4 * i + 4]))
            .collect();
        let aoff_l: Vec<f32> = (0..n)
            .map(|i| luma_u8(&cap.aerial_off[4 * i..4 * i + 4]))
            .collect();
        let em_l: Vec<f32> = (0..n).map(|i| luma_rgb(cap.store_emissive(i))).collect();
        let ssky_l: Vec<f32> = (0..n).map(|i| luma_rgb(cap.store_sky(i))).collect();
        let pair_l: Vec<f32> = (0..n).map(|i| luma_rgb(cap.sky_pair(i))).collect();
        let dir_l: Vec<f32> = (0..n)
            .map(|i| luma_rgb([cap.direct[i][0], cap.direct[i][1], cap.direct[i][2]]))
            .collect();
        let sc = compute_stats(&comp_l, &vault_mask, w, h, 0.02);
        let sa = compute_stats(&aoff_l, &vault_mask, w, h, 0.02);
        let sem = compute_stats(&em_l, &vault_mask, w, h, 0.01);
        let ssk = compute_stats(&ssky_l, &vault_mask, w, h, 0.01);
        let sp = compute_stats(&pair_l, &vault_mask, w, h, 0.01);
        let sd = compute_stats(&dir_l, &vault_mask, w, h, 0.01);
        let lc_comp = local_contrast_rms(&comp_l, &vault_mask, w, h, 12);
        let lc_aoff = local_contrast_rms(&aoff_l, &vault_mask, w, h, 12);
        let lc_em = local_contrast_rms(&em_l, &vault_mask, w, h, 12);
        let lc_ssky = local_contrast_rms(&ssky_l, &vault_mask, w, h, 12);
        let lc_pair = local_contrast_rms(&pair_l, &vault_mask, w, h, 12);
        println!(
            "  VAULT {tag:<24} n={vn} (rec={rec_n},sum={sum_n},nov={nov_n},cast={cast_n},pass={pass_n}) EV={:+.2} | comp={:.3}(sd={:.4},lc12={:.4}) aoff={:.3}(lc12={:.4}) | em={:.4}(lc12={:.4}) ssky={:.4}(lc12={:.4}) pair={:.4}(lc12={:.4}) dir={:.4}",
            cap.exposure.log2(),
            sc.mean,
            sc.std_dev,
            lc_comp,
            sa.mean,
            lc_aoff,
            sem.mean,
            lc_em,
            ssk.mean,
            lc_ssky,
            sp.mean,
            lc_pair,
            sd.mean,
        );
    }

    fn cave_crossing_world(table: &MaterialTable) -> svet_world::World {
        let lo = castle::Site::HALL.world([180, 140, -10]);
        let hi = castle::Site::HALL.world([530, 460, 450]);
        let extent = svet_world::ChunkExtent::new(
            lo.map(|v| v.div_euclid(64)),
            hi.map(|v| (v + 63).div_euclid(64)),
        );
        let (clo, chi) = (extent.min.0.map(|c| c * 64), extent.max.0.map(|c| c * 64));
        let file = castle::castle_vox_where(4, castle::tiles_meeting(clo, chi));
        let src = flythrough::hall_castle_source(
            1,
            castle::castle_prefabs(&file).expect("every index is mapped"),
        );
        drop(file);
        svet_world::World::generate(extent, &src, table)
    }

    #[test]
    #[ignore = "a reading: Plan 0155 Phase 1 castle light attribution"]
    fn castle_light_attribution() {
        let Some((device, queue, adapter_name)) = support::reading_device(512 << 20) else {
            return;
        };
        println!("=== Plan 0155 Phase 1 castle light attribution on {adapter_name} (640x360) ===");
        let size = [640, 360];
        let outdoor_emit = flythrough::outdoor_castle_materials();
        let outdoor_trans = trial_translucent_table(&outdoor_emit);
        let cave_emit = flythrough::castle_materials(&flythrough::with_emissive_ore(
            &flythrough::cave_materials(),
        ));
        let cave_trans = trial_translucent_table(&cave_emit);

        // 1. Church interior poses: dawn apse, dawn nave, noon nave.
        for (mode, table) in [("emit", &outdoor_emit), ("trans", &outdoor_trans)] {
            let (world, site) = sun_world_with_table([130, 140, -10], [530, 460, 650], table);
            for (label, shot, time_min) in [
                ("dawn_apse", castle::CastleShot::Apse, 6.5 * 60.0),
                ("dawn_nave", castle::CastleShot::Nave, 6.5 * 60.0),
                ("noon_nave", castle::CastleShot::Nave, 12.0 * 60.0),
            ] {
                let (eye, yaw, pitch) = shot.pose_on(&site);
                let spec = PoseSpec {
                    eye,
                    yaw,
                    pitch,
                    time_min: Some(time_min),
                    bake_centers: vec![(eye, 1, 64)],
                    filter: true,
                    frames: 64,
                };
                let cap = run_capture(&device, &queue, &world, size, &spec);
                report_pose(label, mode, &cap, table, true);
                if label == "dawn_apse" {
                    report_vault_roi(&format!("r1_s64_{mode}"), &cap, table);
                }
            }

            // Dawn apse vault mottling sweep: radius & brick_samples & atrous on/off.
            let (eye, yaw, pitch) = castle::CastleShot::Apse.pose_on(&site);
            for (tag, radius, samples, filter) in [
                ("r3_s64", 3, 64, true),
                ("r3_s64_nofilt", 3, 64, false),
                ("r3_s256", 3, 256, true),
                ("r3_s1024", 3, 1024, true),
            ] {
                let spec = PoseSpec {
                    eye,
                    yaw,
                    pitch,
                    time_min: Some(6.5 * 60.0),
                    bake_centers: vec![(eye, radius, samples)],
                    filter,
                    frames: 64,
                };
                let cap = run_capture(&device, &queue, &world, size, &spec);
                report_vault_roi(&format!("{tag}_{mode}"), &cap, table);
                if tag == "r3_s1024" || tag == "r3_s64" {
                    support::write_png(
                        &out_dir().join(format!("dawn_apse_{tag}_{mode}_composite.png")),
                        &cap.composite,
                        cap.w,
                        cap.h,
                    );
                    write_term_sheet(
                        &out_dir().join(format!("dawn_apse_{tag}_{mode}_terms.png")),
                        &cap,
                    );
                }
            }
        }

        // 2. Dusk exterior approach (18:30).
        for (mode, table) in [("emit", &outdoor_emit), ("trans", &outdoor_trans)] {
            let (world, site) = sun_world_with_table([-200, 120, -40], [460, 480, 640], table);
            let (eye, yaw, pitch) = castle::CastleShot::Approach.pose_on(&site);
            let church_mid = site.world([260, 300, 120]);
            let spec = PoseSpec {
                eye,
                yaw,
                pitch,
                time_min: Some(18.5 * 60.0),
                bake_centers: vec![(eye, 1, 64), (church_mid, 2, 64)],
                filter: true,
                frames: 64,
            };
            let cap = run_capture(&device, &queue, &world, size, &spec);
            report_pose("dusk_approach", mode, &cap, table, true);
        }

        // 3. Dusk exterior skyline (18:30).
        for (mode, table) in [("emit", &outdoor_emit), ("trans", &outdoor_trans)] {
            let (world, site) = sun_world_with_table([-300, -300, -40], [500, 500, 600], table);
            let (eye, yaw, pitch) = castle::CastleShot::Skyline.pose_on(&site);
            let church_mid = site.world([260, 300, 120]);
            let spec = PoseSpec {
                eye,
                yaw,
                pitch,
                time_min: Some(18.5 * 60.0),
                bake_centers: vec![(eye, 1, 64), (church_mid, 2, 64)],
                filter: true,
                frames: 64,
            };
            let cap = run_capture(&device, &queue, &world, size, &spec);
            report_pose("dusk_skyline", mode, &cap, table, true);
        }

        // 4. Cave crossing (no sky, candle ring + stained glass).
        for (mode, table) in [("emit", &cave_emit), ("trans", &cave_trans)] {
            let world = cave_crossing_world(table);
            let (eye, yaw, pitch) = castle::CastleShot::Crossing.pose();
            let spec = PoseSpec {
                eye,
                yaw,
                pitch,
                time_min: None,
                bake_centers: vec![(eye, 2, 256)],
                filter: true,
                frames: 64,
            };
            let cap = run_capture(&device, &queue, &world, size, &spec);
            report_pose("cave_crossing", mode, &cap, table, true);
        }
    }

    fn detect_wall_fireflies(
        cap: &Capture,
        table: &MaterialTable,
    ) -> Vec<(usize, usize, f32, f32)> {
        let (w, h) = (cap.w as usize, cap.h as usize);
        let stone_id = castle::stone_row(table).unwrap_or(0);
        let trim_id = stone_id + 1;
        let mut wall_mask = vec![false; w * h];
        let comp_l: Vec<f32> = (0..w * h)
            .map(|i| luma_u8(&cap.composite[4 * i..4 * i + 4]))
            .collect();
        for y in (h * 20 / 100)..(h * 95 / 100) {
            for x in (w * 36 / 100)..(w * 64 / 100) {
                let i = y * w + x;
                if !cap.is_hit(i) || cap.is_translucent(i) {
                    continue;
                }
                let m = cap.material(i);
                let n = cap.normal(i);
                if (m == stone_id || m == trim_id) && n[0] > 0.5 {
                    wall_mask[i] = true;
                }
            }
        }
        let mut out = Vec::new();
        let mut win = Vec::with_capacity(25);
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if !wall_mask[i] || comp_l[i] <= 0.02 {
                    continue;
                }
                win.clear();
                for dy in -2i32..=2 {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= h as i32 {
                        continue;
                    }
                    for dx in -2i32..=2 {
                        let nx = x as i32 + dx;
                        if nx < 0 || nx >= w as i32 {
                            continue;
                        }
                        let ni = ny as usize * w + nx as usize;
                        if wall_mask[ni] {
                            win.push(comp_l[ni]);
                        }
                    }
                }
                if win.len() >= 9 {
                    win.sort_by(f32::total_cmp);
                    let med = win[win.len() / 2];
                    if comp_l[i] > 3.0 * med.max(1e-4) {
                        out.push((x, y, comp_l[i], comp_l[i] / med.max(1e-4)));
                    }
                }
            }
        }
        out.sort_by(|a, b| b.3.total_cmp(&a.3));
        out
    }

    fn trace_firefly_frames(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &svet_world::World,
        site: &castle::Site,
        px: (usize, usize),
    ) {
        use flythrough::daylight::Clock;
        let (eye, yaw, pitch) = castle::CastleShot::Nave.pose_on(site);
        let cfg =
            svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(world.extent()));
        let mut gpu = svet_render::GpuWorld::with_config(device, queue, cfg);
        gpu.set_focus(VoxelCoord(eye));
        while support::sync_now(&mut gpu, world)
            .expect("mirror fits adapter")
            .pending_chunks
            > 0
        {}
        let mut frame = svet_render::Frame::new(device, queue, support::WIDTH, support::HEIGHT);
        frame.set_lighting(svet_render::settings::Lighting {
            lamp: false,
            exposure: Exposure::Auto(AutoExposure {
                min: flythrough::cli::OUTDOOR_MIN,
                ..AutoExposure::instant()
            }),
            ..flythrough::default_lighting()
        });
        let noon = Clock {
            minutes: 12.0 * 60.0,
            ..Clock::default()
        };
        frame.set_sky(Some(noon.sky(flythrough::outdoor::BASE_Z as f32)));
        frame.set_dt(1.0 / 60.0);
        support::bake_around(&mut gpu, &mut frame, world, eye, 1, 64);
        let camera = svet_render::Camera {
            position: eye.map(|v| v as f32 + 0.5).into(),
            yaw: (yaw as f32).to_radians(),
            pitch: (pitch as f32).to_radians(),
            vfov: 70f32.to_radians(),
        };
        let idx = px.1 * support::WIDTH as usize + px.0;
        println!("--- Frame trace for firefly pixel ({}, {}) ---", px.0, px.1);
        let mut age_drops = 0u32;
        let mut prev_age = 0.0f32;
        for f in 1..=64u32 {
            frame.render_once(&gpu, &camera, &svet_render::LightSettings::default());
            let pair = svet_render::debug::read_float(
                device,
                queue,
                svet_render::debug::visibility_pair(&frame),
            )[idx];
            let vis = svet_render::debug::read_rgba8(
                device,
                queue,
                svet_render::debug::visibility_samples(&frame),
            );
            let s = f32::from(vis[4 * idx]) / 255.0;
            let comp = svet_render::debug::read_rgba8(device, queue, frame.target());
            let rgb = [comp[4 * idx], comp[4 * idx + 1], comp[4 * idx + 2]];
            let drop_mark = if f > 1 && pair[3] < prev_age {
                age_drops += 1;
                " <-- AGE_DROP(!in_band)"
            } else {
                ""
            };
            if s > 0.0 || !drop_mark.is_empty() || f <= 10 || f == 64 {
                println!(
                    "  f={f:2}: s={s:.3} pair=(r={:.4}, b={:.4}, age={:4.1}) rgb={rgb:?}{drop_mark}",
                    pair[0], pair[2], pair[3]
                );
            }
            prev_age = pair[3];
        }
        println!("  total age drops across 64 frames: {age_drops}");
    }

    #[test]
    #[ignore = "a reading: Plan 0155 Phase 1 castle light attribution"]
    fn castle_nave_firefly_lavapipe() {
        let outdoor_emit = flythrough::outdoor_castle_materials();
        let outdoor_trans = trial_translucent_table(&outdoor_emit);
        let (world_emit, site) =
            sun_world_with_table([130, 140, -10], [530, 460, 650], &outdoor_emit);
        let Some((device, queue)) =
            support::software_device(svet_render::test_support::pool_bytes_for(&world_emit))
        else {
            return;
        };
        println!(
            "=== Plan 0155 Phase 1 castle_sun_nave_golden lavapipe firefly attribution (320x180) ==="
        );
        let (eye, yaw, pitch) = castle::CastleShot::Nave.pose_on(&site);
        let spec = PoseSpec {
            eye,
            yaw,
            pitch,
            time_min: Some(12.0 * 60.0),
            bake_centers: vec![(eye, 1, 64)],
            filter: true,
            frames: 64,
        };
        let cap_emit = run_capture(
            &device,
            &queue,
            &world_emit,
            [support::WIDTH, support::HEIGHT],
            &spec,
        );
        report_pose("noon_nave_lp", "emit", &cap_emit, &outdoor_emit, true);
        let ff_emit = detect_wall_fireflies(&cap_emit, &outdoor_emit);
        println!(
            "  DARK CENTER WALL fireflies (emit, >3x 5x5 median): {}",
            ff_emit.len()
        );
        for &(x, y, lum, ratio) in ff_emit.iter().take(10) {
            let i = y * support::WIDTH as usize + x;
            let p = cap_emit.pair[i];
            let m = cap_emit.moments[i];
            let f = cap_emit.filtered[i];
            let sw = svet_render::debug::source_word(m[3]);
            println!(
                "    px=({x:3},{y:3}) lum={lum:.3} ({ratio:.1}x) rgb={:?} pair=(r={:.4},b={:.4},age={:.1}) vis_cast={} src={sw} filt=({:.3},{:.3},{:.3},v={:.4})",
                &cap_emit.composite[4 * i..4 * i + 3],
                p[0],
                p[2],
                p[3],
                cap_emit.vis[4 * i + 3] > 127,
                f[0],
                f[1],
                f[2],
                f[3],
            );
        }

        // Write firefly highlight image (magenta dots on detected outliers).
        let mut mark = cap_emit.composite.clone();
        for &(x, y, _, _) in &ff_emit {
            let i = (y * support::WIDTH as usize + x) * 4;
            mark[i..i + 4].copy_from_slice(&[255, 0, 255, 255]);
        }
        support::write_png(
            &out_dir().join("noon_nave_lp_emit_fireflies.png"),
            &mark,
            support::WIDTH,
            support::HEIGHT,
        );

        if let Some(&(x, y, _, _)) = ff_emit.first() {
            trace_firefly_frames(&device, &queue, &world_emit, &site, (x, y));
        }

        let (world_trans, _) =
            sun_world_with_table([130, 140, -10], [530, 460, 650], &outdoor_trans);
        let cap_trans = run_capture(
            &device,
            &queue,
            &world_trans,
            [support::WIDTH, support::HEIGHT],
            &spec,
        );
        report_pose("noon_nave_lp", "trans", &cap_trans, &outdoor_trans, true);
        let ff_trans = detect_wall_fireflies(&cap_trans, &outdoor_trans);
        println!(
            "  DARK CENTER WALL fireflies (trans, >3x 5x5 median): {}",
            ff_trans.len()
        );
    }
}
