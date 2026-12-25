//! A world streamed in process around an eye, reached as by a jump, with the live bake queue
//! and a frame stepped each frame (`streamed`): the readings of the first seconds after a jump.

use svet_render::debug;
use svet_render::test_support::{FrameSetters, LightSetters};
use svet_render::{Frame, LightSettings, exposure::Exposure, settings::Lighting};

/// A streamed rig ([`streamed`]): the world's source, the eye the streamer follows, the
/// camera, the sky, the material styles, the full radius, the sky rays and the frames read.
pub struct Streamed {
    pub label: &'static str,
    pub source: std::sync::Arc<dyn svet_world::WorldSource + Send + Sync>,
    pub eye: svet_world::VoxelCoord,
    pub camera: svet_render::Camera,
    pub sky: svet_render::sky::Sky,
    pub styles: Vec<u32>,
    pub r: i32,
    pub rays: u32,
    pub reads: Vec<u32>,
    /// The fly-through's streamed residency and mirror in place of the rig's own ([`Hold`]).
    pub hold: Option<Hold>,
    /// Stepped by count: each frame takes every chunk its update queued
    /// (`Streamer::wait_idle` in place of `poll`) and waits on the device after its step, so
    /// the queue's next step reads every earlier submit. Off, the frames run at the stream
    /// workers' and the device's pace.
    pub stepped: bool,
    /// Optional causal arrival gate: keeps the streamer at its initial `(1, 1)` spawn ball
    /// until frame `release_at`, when the full `(r_full, r_lod)` ball is released. `None`
    /// releases immediately before frame 0.
    pub release_at: Option<u32>,
}

/// [`streamed`] at the fly-through's streamed settings: LOD radius `r_lod`, the mirror's
/// default 3 GiB budget with the fly-through's record count and window, the column wait on or
/// off (`Lighting::column_wait`), and at the end the unbaked chunks within the full radius,
/// each with the chunks that hold its reach's columns from final
/// ([`svet_render::bake::finality_blockers`]) and why.
#[derive(Clone, Copy, Debug)]
pub struct Hold {
    pub r_lod: i32,
    pub wait: bool,
    /// The live queue's reach mode (`--reach`; the fly-through's default `Full`).
    pub reach: svet_render::bake::ReachMode,
}

/// What [`streamed`] read at a frame: the hit pixels' mean luminance of the accumulated
/// stored and direct parts, the store's missing and black counts (`StoreStats`), and the
/// mirrored chunks.
#[derive(Clone, Copy, Debug)]
pub struct StreamedRead {
    pub frame: u32,
    pub stored: f64,
    pub direct: f64,
    pub missing: u32,
    pub black: u32,
    /// Under a [`Hold`]: the full chunks mirrored within the full radius whose reach does not
    /// cross it by the queue's test ([`svet_render::bake::reach_crosses`]), not faceless and holding
    /// no block; 0 without a hold.
    pub unbaked_inner: u32,
    /// The chunks the lighting pixels hit that hold no block.
    pub hit_unbaked: u32,
    /// Lighting pixels that cast a sky ray this frame.
    pub sky_cast: u32,
    /// Mean sky openness (`0..=1`) across pixels that cast a sky ray this frame.
    pub sky_open: f64,
}

/// A world streamed in process around `s.eye`, reached as by a jump: the spawn's block first
/// (radii 1), then each frame the stream updated (full radius `s.r`, 2 more LOD, hysteresis 1,
/// 8 workers, a following window), polled (or waited, [`Streamed::stepped`]) and synced with no
/// budget, the live queue stepped at
/// the fly-through's settings (coarse 8, near 2, the default slice) and the frame rendered at
/// 320 x 180, manual exposure 1, the lamp off, the store's counters on. At each frame of
/// `s.reads`: the hit pixels' mean luminance of the accumulated stored part and of the direct
/// part, the share of lighting pixels that cast the sky ray and their mean visibility, the
/// store's missing and black counts, the mirrored chunks and the queue's depth. Printed and
/// returned; empty with no adapter.
pub fn streamed(s: Streamed) -> Vec<StreamedRead> {
    streamed_with(s, |_, _, _, _| {})
}

/// [`streamed`], with `each` called after every frame's step (the frame's index, the device,
/// the queue and the frame, which it may change).
pub fn streamed_with(
    s: Streamed,
    mut each: impl FnMut(u32, &svet_render::wgpu::Device, &svet_render::wgpu::Queue, &mut Frame),
) -> Vec<StreamedRead> {
    use super::sync_now;
    use svet_render::{GpuWorld, GpuWorldConfig, MirrorWindow, bake::QueueView};
    use svet_world::{StreamConfig, Streamer, World, persist::PersistConfig, stream::Residency};
    let mut out = Vec::new();
    let r = s.r;
    let residency = Residency {
        r_full: r,
        r_lod: s.hold.map_or(r + 2, |h| h.r_lod),
        hysteresis: 1,
        clip: None,
    };
    let side = 2 * (residency.r_lod + residency.hysteresis) + 1;
    let budget = s.hold.map_or(1u64 << 30, |_| {
        svet_render::GpuWorldConfig::DEFAULT_BUDGET_BYTES
    });
    let Some((device, queue, adapter)) = super::reading_device(budget) else {
        return out;
    };
    println!("reading: {} on {adapter}, r_full {r}", s.label);
    let eye = s.eye;
    let (_, mut res) = World::new(&crate::outdoor_materials()).into_writer();
    let world = std::sync::Arc::clone(res.world());
    let mut streamer = Streamer::new(
        std::sync::Arc::new(DynSource(s.source.clone())),
        StreamConfig {
            residency,
            workers: 8,
            persist: PersistConfig::default(),
        },
    );
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: budget,
            record_chunks: s.hold.map(|_| crate::stream_record_chunks(residency)),
            ..GpuWorldConfig::new(MirrorWindow::Follow { side })
        },
    );
    streamer.set_radii(1, 1);
    streamer.update(&[eye]);
    gpu.apply_events(&streamer.wait_idle(&mut res));
    gpu.set_focus(eye);
    sync_now(&mut gpu, &world).expect("the mirror fits");
    if s.release_at.is_none() {
        streamer.set_radii(residency.r_full, residency.r_lod);
    }
    let mut frame = streamed_frame(&device, &queue, &gpu, &s, residency.r_full);
    let camera = s.camera;
    let last = s.reads.iter().copied().max().unwrap_or(0);
    for f in 0..=last {
        if s.release_at == Some(f) {
            streamer.set_radii(residency.r_full, residency.r_lod);
        }
        streamer.update(&[eye]);
        let events = if s.stepped {
            streamer.wait_idle(&mut res)
        } else {
            streamer.poll(&mut res)
        };
        gpu.apply_events(&events);
        gpu.set_focus(eye);
        let mut enc = device.create_command_encoder(&Default::default());
        gpu.sync(&world, &mut enc).expect("the mirror fits");
        queue.submit([enc.finish()]);
        frame.light_mut().sync_residency(&streamer);
        let view = QueueView {
            eye: camera.position.to_array(),
            forward: camera.basis().0.to_array(),
            resident: Some(svet_render::bake::ResidentFn::tracked()),
            samples: None,
            hold: Some(residency.r_full + gpu.light_radius() + 1),
            half_angle: {
                let [w, h] = frame.output_size();
                svet_render::internals::view_half_angle(camera.vfov, w as f32 / h as f32)
            },
            frustum: None,
            full_radius: Some(residency.r_full),
            lod_radius: Some(residency.r_lod.max(residency.r_full)),
            focal_px: None,
        };
        let st = frame
            .light_mut()
            .bake_queue_step(&mut gpu, &world, &view)
            .expect("the queue runs")
            .expect("the queue's step");
        frame.render_once(&gpu, &camera, &LightSettings::default());
        let poll = if s.stepped {
            svet_render::wgpu::PollType::wait_indefinitely()
        } else {
            svet_render::wgpu::PollType::Poll
        };
        device.poll(poll).expect("the device polls");
        each(f, &device, &queue, &mut frame);
        if f == last && s.hold.is_some() {
            held_report(&gpu, &frame, &view, eye, residency.r_full);
            held_hits(&device, &queue, &gpu, &frame, &view, &|c| streamer.tier(c));
        }
        if !s.reads.contains(&f) {
            continue;
        }
        out.push(read_streamed_frame(
            &device,
            &queue,
            &gpu,
            &frame,
            eye,
            residency.r_full,
            f,
            &st,
        ));
    }
    out
}

#[allow(clippy::too_many_arguments, reason = "streamed frame readback helper")]
fn read_streamed_frame(
    device: &svet_render::wgpu::Device,
    queue: &svet_render::wgpu::Queue,
    gpu: &svet_render::GpuWorld,
    frame: &Frame,
    eye: svet_world::VoxelCoord,
    r_full: i32,
    f: u32,
    st: &svet_render::bake::QueueStats,
) -> StreamedRead {
    let lum = |p: &[f32; 4]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    let hits = debug::read_rgba32f(device, queue, debug::light_hit_positions(frame));
    let acc = debug::read_rgba16f(device, queue, debug::accumulated(frame));
    let dir = debug::read_rgba16f(device, queue, debug::direct_accumulated(frame));
    let vis = debug::read_rgba8(device, queue, debug::visibility_samples(frame));
    let ss = frame.light().read_store_stats();
    let (mut n, mut a, mut d, mut cast, mut open) = (0usize, 0.0f64, 0.0f64, 0usize, 0.0f64);
    for i in 0..hits.len() {
        if hits[i][3] < 1.0e30 {
            n += 1;
            a += f64::from(lum(&acc[i]));
            d += f64::from(dir[i][3]);
            if vis[4 * i + 3] > 0 {
                cast += 1;
                open += f64::from(vis[4 * i]) / 255.0;
            }
        }
    }
    let (unbaked_inner, hit_unbaked) = unbaked(gpu, frame, &hits, eye, r_full);
    let read = StreamedRead {
        frame: f,
        stored: a / n.max(1) as f64,
        direct: d / n.max(1) as f64,
        missing: ss.missing,
        black: ss.still_black,
        unbaked_inner,
        hit_unbaked,
        sky_cast: cast as u32,
        sky_open: open / cast.max(1) as f64,
    };
    println!(
        "reading: frame {f}: pending {}, coarse {}, {n} hits, stored {:.4e}, direct {:.4e}, sky ray cast at {cast} (mean open {:.4}), missing {} black {} fallback {}, mirrored {}, queue depth {} baked {} unbaked {} waiting reach {}, unbaked within the full radius by reach {}, hit chunks with no block {}",
        gpu.pending_chunks(),
        st.coarse,
        read.stored,
        read.direct,
        read.sky_open,
        ss.missing,
        ss.still_black,
        ss.fallback,
        gpu.mirrored_chunks(),
        st.depth,
        st.baked,
        st.unbaked,
        st.waiting_reach,
        read.unbaked_inner,
        read.hit_unbaked,
    );
    read
}

/// [`streamed`]'s frame: 320 x 180, LOD at the full radius `r_full`, manual exposure 1, the
/// lamp off, `s`'s sky rays, sky and styles, the column wait and reach of `s.hold` (else the
/// defaults), the store's counters on, and the live queue at the fly-through's settings.
fn streamed_frame(
    device: &svet_render::wgpu::Device,
    queue: &svet_render::wgpu::Queue,
    gpu: &svet_render::GpuWorld,
    s: &Streamed,
    r_full: i32,
) -> Frame {
    let mut frame = Frame::new(device, queue, 320, 180);
    frame.set_lod(svet_render::settings::LodSettings { r_full });
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    if s.rays == 0 {
        frame
            .light_mut()
            .set_light_hooks(svet_render::settings::LightHooks {
                sky_rays_off: true,
                ..Default::default()
            });
    }
    frame.set_sky(Some(s.sky));
    if !s.styles.is_empty() {
        frame.set_material_styles(&s.styles);
    }
    frame.light_mut().set_count_store(true);
    frame.set_dt(1.0 / 60.0);
    frame.light_mut().start_bake_queue(
        gpu,
        svet_render::bake::queue_settings(),
        svet_render::bake::Slice::DEFAULT,
    );
    frame.light_mut().set_bake_coarse(8, 2);
    if let Some(h) = s.hold {
        frame.light_mut().set_bake_reach(h.reach);
        if h.wait {
            frame.light_mut().set_bake_queue(|q| q.column_wait = true);
        }
    }
    frame
}

/// [`StreamedRead::unbaked_inner`] and [`StreamedRead::hit_unbaked`] (`hits`, the lighting
/// grid's hit positions).
fn unbaked(
    gpu: &svet_render::GpuWorld,
    frame: &svet_render::Frame,
    hits: &[[f32; 4]],
    eye: svet_world::VoxelCoord,
    r_full: i32,
) -> (u32, u32) {
    let e = eye.0.map(|v| v.div_euclid(64));
    let lr = gpu.light_radius();
    let q = frame.light().bake_queue().expect("the queue runs");
    let no_block = |c: svet_world::ChunkCoord| frame.light().store().block(c).is_none();
    let inner = gpu
        .full_chunks()
        .filter(|c| {
            let d2: i64 = (0..3).map(|k| i64::from(c.0[k] - e[k]).pow(2)).sum();
            d2 <= i64::from(r_full).pow(2)
                && !svet_render::bake::reach_crosses(*c, e, lr, r_full)
                && no_block(*c)
                && !q.tracks(*c).contains(&"faceless")
        })
        .count() as u32;
    let hit: std::collections::BTreeSet<[i32; 3]> = hits
        .iter()
        .filter(|h| h[3] < 1.0e30)
        .map(|h| [0, 1, 2].map(|k| (h[k].floor() as i32).div_euclid(64)))
        .filter(|c| no_block(svet_world::ChunkCoord(*c)))
        .collect();
    (inner, hit.len() as u32)
}

/// A shared world source as the streamer takes it.
struct DynSource(std::sync::Arc<dyn svet_world::WorldSource + Send + Sync>);

impl svet_world::WorldSource for DynSource {
    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        self.0.chunk(coord, out);
    }
}

/// [`Hold`]'s end report: every full chunk mirrored within `r_full` of `eye`'s chunk that holds
/// no block and is not known faceless, with its queue tracks and the chunks that hold its
/// reach's columns from final, each named pending, or wanted and absent with the streamer's
/// distance from the eye's chunk and whether it lies inside the mirror's window.
fn held_report(
    gpu: &svet_render::GpuWorld,
    frame: &svet_render::Frame,
    view: &svet_render::bake::QueueView,
    eye: svet_world::VoxelCoord,
    r_full: i32,
) {
    let e = eye.0.map(|v| v.div_euclid(64));
    let q = frame.light().bake_queue().expect("the queue runs");
    let store = frame.light().store();
    let lr = gpu.light_radius();
    let w = gpu.window();
    let mut unbaked = Vec::new();
    for c in gpu.full_chunks() {
        let d2: i64 = (0..3).map(|k| i64::from(c.0[k] - e[k]).pow(2)).sum();
        if d2 > i64::from(r_full).pow(2) || store.block(c).is_some() {
            continue;
        }
        let tracks = q.tracks(c);
        if tracks.contains(&"faceless") {
            continue;
        }
        unbaked.push((c, tracks));
    }
    println!(
        "reading: held: {} full chunks within r_full {r_full} unbaked (window {:?} + {:?})",
        unbaked.len(),
        w.min.0,
        w.size()
    );
    let mut blockers = std::collections::BTreeMap::<[i32; 3], (bool, usize)>::new();
    for (c, tracks) in &unbaked {
        let b = svet_render::bake::finality_blockers(gpu, *c, lr, view);
        println!(
            "reading: held: unbaked {:?} tracks {:?}: {} blockers",
            c.0,
            tracks,
            b.len()
        );
        for (bc, pending) in b {
            blockers.entry(bc.0).or_insert((pending, 0)).1 += 1;
        }
    }
    for (bc, (pending, n)) in blockers {
        let d2: i64 = (0..3).map(|k| i64::from(bc[k] - e[k]).pow(2)).sum();
        let inside = (0..3).all(|k| bc[k] >= w.min.0[k] && bc[k] < w.min.0[k] + w.size()[k]);
        println!(
            "reading: held: blocker {bc:?} holds {n}: pending {pending}, d2 {d2}, in window {inside}"
        );
    }
}

/// Which record a lighting pixel's hit reads in the store: `None` where its voxel's brick has a
/// record, else whether its chunk holds a block (the brick then lacks a record).
fn hit_without_record(
    store: &svet_render::bake::Store,
    hit: [f32; 4],
) -> Option<(svet_world::ChunkCoord, bool)> {
    let v = [0, 1, 2].map(|k| hit[k].floor() as i32);
    let c = svet_world::ChunkCoord(v.map(|x| x.div_euclid(64)));
    let Some(words) = store.block_words(c) else {
        return Some((c, false));
    };
    let slot = svet_world::layout::brick_slot(v.map(|x| x.rem_euclid(64) / 8));
    (words.get(slot).is_none_or(|&d| d == 0)).then_some((c, true))
}

/// The lighting pixels whose hit (`hits`, the frame's `light_hit_positions` read back) reads no
/// record value in `frame`'s store (the store's `missing`, of which the chain leaves `black`
/// unlit), grouped by the chunk they hit, nearest the eye (`view.eye`) first.
pub fn black_dump_lines(
    mirror: &svet_render::GpuWorld,
    frame: &svet_render::Frame,
    hits: &[[f32; 4]],
    view: &svet_render::bake::QueueView,
    at_frame: u32,
    black: u32,
) -> Vec<String> {
    let store = frame.light().store();
    let mut by = std::collections::BTreeMap::<[i32; 3], (u32, bool)>::new();
    for h in hits.iter().filter(|h| h[3] < 1.0e30) {
        if let Some((c, block)) = hit_without_record(store, *h) {
            by.entry(c.0).or_insert((0, block)).0 += 1;
        }
    }
    let p = view.eye;
    let e = p.map(|v| (v.floor() as i32).div_euclid(64));
    let lr = mirror.light_radius();
    let mut rows: Vec<_> = by
        .into_iter()
        .map(|(c, (n, block))| {
            let d = (0..3)
                .map(|k| f64::from(c[k] - e[k]).powi(2))
                .sum::<f64>()
                .sqrt();
            (d, c, n, block)
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = vec![format!(
        "dump black: frame {at_frame}, eye x {:.1} y {:.1} z {:.1} (chunk {} {} {}), black {black}, {} pixels with no record value over {} chunks",
        p[0],
        p[1],
        p[2],
        e[0],
        e[1],
        e[2],
        rows.iter().map(|r| r.2).sum::<u32>(),
        rows.len()
    )];
    let q = frame.light().bake_queue();
    for (d, c, n, block) in rows {
        let cc = svet_world::ChunkCoord(c);
        let blockers = svet_render::bake::finality_blockers(mirror, cc, lr, view);
        let crosses = view.full_radius.map_or("no streamer".to_owned(), |r| {
            svet_render::bake::reach_crosses(cc, e, lr, r).to_string()
        });
        out.push(format!(
            "dump black: chunk {} {} {}: {n} px, {d:.1} chunks out, block {}, tracks {:?}, mirrored {} lod {} pending {}, reach crosses the full radius (the queue's test) {crosses}, {} blockers {:?}",
            c[0],
            c[1],
            c[2],
            if block {
                "yes (brick without a record)"
            } else {
                "no"
            },
            q.map(|q| q.tracks(cc)).unwrap_or_default(),
            mirror.is_mirrored(cc),
            mirror.is_lod(cc),
            mirror.is_pending(cc),
            blockers.len(),
            blockers
                .iter()
                .take(4)
                .map(|(b, pending)| (b.0, *pending))
                .collect::<Vec<_>>(),
        ));
    }
    out
}

/// [`Hold`]'s report of the hit chunks with no block at the last frame: [`black_dump_lines`]
/// (frame 0 on them), then per chunk the lighting pixels that hit it, its queue tracks, its
/// streamer tier, whether the mirror holds it full, and the chunks that hold its columns from
/// final.
fn held_hits(
    device: &svet_render::wgpu::Device,
    queue: &svet_render::wgpu::Queue,
    gpu: &svet_render::GpuWorld,
    frame: &svet_render::Frame,
    view: &svet_render::bake::QueueView,
    tier: &dyn Fn(svet_world::ChunkCoord) -> Option<svet_world::stream::Tier>,
) {
    let hits = debug::read_rgba32f(device, queue, debug::light_hit_positions(frame));
    let mut by = std::collections::BTreeMap::<[i32; 3], usize>::new();
    for h in hits.iter().filter(|h| h[3] < 1.0e30) {
        let c = [0, 1, 2].map(|k| (h[k].floor() as i32).div_euclid(64));
        if frame
            .light()
            .store()
            .block(svet_world::ChunkCoord(c))
            .is_none()
        {
            *by.entry(c).or_default() += 1;
        }
    }
    if let Ok(path) = std::env::var("SVET_HELD_PNG") {
        // The display, and beside it the lighting grid: red where the hit's chunk holds no
        // block, grey where it does, black at a miss.
        let t = frame.target();
        let disp = debug::read_rgba8(device, queue, t);
        super::write_png(&path.clone().into(), &disp, t.width(), t.height());
        let g = debug::light_hit_positions(frame);
        let mask: Vec<u8> = hits
            .iter()
            .flat_map(|h| {
                if h[3] >= 1.0e30 {
                    return [0, 0, 0, 255];
                }
                let c = [0, 1, 2].map(|k| (h[k].floor() as i32).div_euclid(64));
                if frame
                    .light()
                    .store()
                    .block(svet_world::ChunkCoord(c))
                    .is_none()
                {
                    [255, 0, 0, 255]
                } else {
                    [128, 128, 128, 255]
                }
            })
            .collect();
        super::write_png(
            &format!("{path}.mask.png").into(),
            &mask,
            g.width(),
            g.height(),
        );
    }
    let black = frame.light().read_store_stats().still_black;
    for l in black_dump_lines(gpu, frame, &hits, view, 0, black) {
        println!("reading: {l}");
    }
    let q = frame.light().bake_queue().expect("the queue runs");
    let jobs = q.jobs();
    println!("reading: held hits: {} chunks hit with no block", by.len());
    for (c, n) in by {
        let cc = svet_world::ChunkCoord(c);
        let b = svet_render::bake::finality_blockers(gpu, cc, gpu.light_radius(), view);
        println!(
            "reading: held hit chunk {c:?}: {n} px, tracks {:?}, in a job {}, tier {:?}, mirrored {} lod {} pending {}, {} blockers {:?}",
            q.tracks(cc),
            jobs.contains(&cc),
            tier(cc),
            gpu.is_mirrored(cc),
            gpu.is_lod(cc),
            gpu.is_pending(cc),
            b.len(),
            b.iter().take(4).collect::<Vec<_>>()
        );
    }
}
