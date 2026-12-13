//! The far field at a streamed start (Plan 0139 Phase 4): the first world frame comes after
//! the coarsest clip level in view is generated and mirrored, so it stands as the ground
//! wherever the full tier has not landed.

use super::*;
use std::sync::{Arc, Condvar, Mutex};
use svet_world::lod::{ClipCoord, ClipFill, ClipResidency};
use svet_world::stream::{Footprint, Residency, StreamView};
use svet_world::{ChunkCoord, StreamConfig, Streamer, WorldSource};

/// The streamed radii: full 5, no LOD-only ring, two clip levels of radius 8.
const R_FULL: i32 = 5;
const R_CLIP: i32 = 8;
const LEVELS: u8 = 2;
/// `far.rs`'s switch at those radii: level 1 from `3 x 64 - 32`, level 2 from
/// `6 x 128 - 64`, the far limit `6 x 256`.
const SWITCH: [f32; 4] = [160.0, 704.0, f32::MAX, 1536.0];
/// The near chunks the start waits for first: the priority footprint, 5 chunks cubed.
const NEAR_FIRST: Footprint = Footprint { half: 1, reach: 1 };
/// The wall across the view, min and max exclusive: its face 800 voxels ahead of the eye,
/// 256 high, wider than the frame at that distance (996 voxels to a side) and nearer than
/// the far limit at its top corners (1300 voxels).
const WALL: ([i32; 3], [i32; 3]) = ([800, -1100, 0], [864, 1100, 256]);

/// The plane with the wall, its full chunks outside [`NEAR_FIRST`] of the eye's chunk held
/// until [`Gated::open`]: a start whose full tier past the near chunks has not landed.
struct Gated {
    inner: PlaneBoxSource,
    focus: ChunkCoord,
    open: Mutex<bool>,
    wake: Condvar,
}

impl Gated {
    /// Lets every held full chunk through.
    fn open(&self) {
        *self.open.lock().expect("the gate's lock") = true;
        self.wake.notify_all();
    }
}

/// Opens the gate when dropped: declared after the streamer, it goes first, so the workers
/// held in a full chunk end before the streamer joins them, on a failed assertion too.
struct OpenAtEnd(Arc<Gated>);

impl Drop for OpenAtEnd {
    fn drop(&mut self) {
        self.0.open();
    }
}

impl WorldSource for Gated {
    fn chunk(&self, coord: ChunkCoord, out: &mut svet_world::layout::Chunk) {
        let o = [0, 1, 2].map(|k| coord.0[k] - self.focus.0[k]);
        if !NEAR_FIRST.contains(o) {
            let mut open = self.open.lock().expect("the gate's lock");
            while !*open {
                open = self.wake.wait(open).expect("the gate's lock");
            }
        }
        self.inner.chunk(coord, out);
    }

    fn coarse_chunk(
        &self,
        at: ClipCoord,
        rule: MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> ClipFill {
        self.inner.coarse_chunk(at, rule, out)
    }
}

/// The view the start's order looks toward: the frame's corners from `camera` plus 10
/// degrees, as the fly-through's (`run::far::stream_view`).
fn start_view(camera: &svet_render::Camera) -> StreamView {
    let ty = (camera.vfov / 2.0).tan();
    let tx = ty * WIDTH as f32 / HEIGHT as f32;
    let half = tx.hypot(ty).atan() + 10f32.to_radians();
    let q = |v: f32| (v * 16384.0).round() as i32;
    StreamView::new(camera.basis().0.to_array().map(q), q(half.cos()))
}

/// One tick of a start's stage: the stream updated toward `view`, polled into the mirror,
/// and the mirror synced with no time budget.
fn tick(
    rig: &mut FarRig,
    streamer: &mut Streamer,
    res: &mut svet_world::Residency,
    view: StreamView,
) {
    let eye = VoxelCoord(EYE.map(|v| v as i32));
    streamer.set_view(Some(view));
    streamer.update(&[eye]);
    let ev = streamer.poll(res);
    rig.gpu.apply_events(&ev);
    rig.gpu.set_focus(eye);
    let world = Arc::clone(res.world());
    svet_render::test_support::sync_now(&mut rig.gpu, &world).expect("the mirror fits");
}

/// Plan 0139 Phase 4: a streamed start whose full tier past the near chunks has not landed
/// (the source holds those chunks back). The start waits for its near chunks, places the far
/// field and waits for the coarsest level's clip chunks in view
/// (`svet_runtime::startup::far_ground`), as the fly-through's loading does. At the first
/// world frame 0 of those clip chunks are absent from the mirror, exact, the streamer holds
/// the near chunks alone as full ones (125, exact), and the frame holds 0 pixels of sky
/// under the wall's top edge, exact: the edge is one row of the level camera's frame, row
/// 51.7, so every pixel from row 54 down is a hit, and no pixel above row 49 is. The ground
/// between the near chunks and the wall is the coarsest level's, drawn inside its own start
/// because no finer level has arrived.
#[test]
fn a_start_shows_the_coarsest_level_in_view() {
    let Some((device, queue)) = software_device(256 << 20) else {
        return;
    };
    let eye = VoxelCoord(EYE.map(|v| v as i32));
    let camera = camera_looking_x(EYE);
    let source = Arc::new(Gated {
        inner: PlaneBoxSource::new(GROUND).with_box(WALL.0, WALL.1, GROUND),
        focus: eye.chunk(),
        open: Mutex::new(false),
        wake: Condvar::new(),
    });
    let residency = Residency {
        r_full: R_FULL,
        r_lod: R_FULL,
        hysteresis: 1,
        clip: Some(ClipResidency {
            levels: LEVELS,
            r_clip: R_CLIP,
            ..ClipResidency::default()
        }),
    };
    let (_, mut res) = World::new(&cave_table()).into_writer();
    let world = Arc::clone(res.world());
    let mut streamer = Streamer::new(
        source.clone(),
        StreamConfig {
            residency,
            workers: 4,
            persist: svet_world::persist::PersistConfig::default(),
        },
    );
    streamer.set_priority(Some(NEAR_FIRST));
    let _open = OpenAtEnd(source.clone());
    let gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: 256 << 20,
            clip_window: R_CLIP + 1,
            clip_records: 2048,
            clip_quads: 4 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Follow {
                side: 2 * (R_FULL + 1) + 1,
            })
        },
    );
    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    frame.set_resolution(svet_render::settings::LightingResolution::Full);
    let mut rig = FarRig {
        device,
        queue,
        gpu,
        frame,
    };
    let view = start_view(&camera);
    // A stage that does not end fails here, not at the run's timeout.
    const TICKS: u32 = 20_000;

    // The near residency: the start's own chunks, resident and mirrored full.
    let near = svet_runtime::startup::near_chunks(eye.chunk());
    let mut near_ticks = 0;
    while !near
        .iter()
        .all(|&c| rig.gpu.is_mirrored(c) && !rig.gpu.is_lod(c))
    {
        tick(&mut rig, &mut streamer, &mut res, view);
        near_ticks += 1;
        assert!(near_ticks < TICKS, "the near residency did not end");
    }

    // The far ground: the far field placed, then the coarsest level in view.
    rig.gpu.set_far(LEVELS, SWITCH);
    let ground = svet_runtime::startup::far_ground(LEVELS, R_CLIP, eye, &view);
    let mut waiting = ground.clone();
    let mut ticks = 0;
    while !waiting.is_empty() {
        tick(&mut rig, &mut streamer, &mut res, view);
        ticks += 1;
        waiting.retain(|&at| !svet_render::debug::clip_mirrored(&rig.gpu, at));
        assert!(ticks < TICKS, "the far ground did not end: {waiting:?}");
    }
    rig.frame.set_far_field(true, SWITCH);
    svet_render::debug::set_far_seam(&mut rig.frame, 0.0, 0.0);

    // The first world frame.
    let px = rig.hits_from(&camera);
    let st = streamer.stats();
    let absent = ground
        .iter()
        .filter(|&&at| !svet_render::debug::clip_mirrored(&rig.gpu, at) || world.clip(at).is_none())
        .count();
    let rows = |r: std::ops::Range<u32>| {
        let (a, b) = (px_index((0, r.start)), px_index((0, r.end)));
        &px[a..b]
    };
    let sky_under = rows(54..HEIGHT).iter().filter(|p| !p.found).count();
    let hit_over = rows(0..49).iter().filter(|p| p.found).count();
    let wall = px
        .iter()
        .filter(|p| p.found && (p.p[0] - WALL.0[0] as f32).abs() < 1e-2)
        .count();
    let coarse_ground = px
        .iter()
        .filter(|p| p.found && p.level == u16::from(LEVELS) && p.p[3] < SWITCH[1])
        .count();
    let far_stats = svet_render::debug::far_stats(&rig.gpu);
    println!(
        "first frame after {near_ticks} ticks of the near residency and {ticks} of the far ground: {} clip chunks of level {LEVELS} in view, {absent} absent; resident full {}, clip {:?}; sky under the edge {sky_under}, hits over it {hit_over}, wall {wall}, level {LEVELS} ground inside its start {coarse_ground}; {far_stats:?}",
        ground.len(),
        st.resident_full,
        st.resident_clip,
    );
    assert!(ground.len() > 100, "{} clip chunks in view", ground.len());
    assert_eq!(
        absent, 0,
        "clip chunks of the coarsest level in view absent"
    );
    assert_eq!(st.resident_full, 125, "the near chunks alone are full");
    assert_eq!(st.resident_clip[0], 0, "no finer level has arrived");
    assert_eq!(hit_over, 0, "the sky over the wall");
    assert_eq!(sky_under, 0, "sky under the wall's top edge");
    assert!(wall > 10_000, "{wall} pixels of the wall");
    assert!(
        coarse_ground > 2000,
        "{coarse_ground} pixels of the coarsest level's ground"
    );
}
