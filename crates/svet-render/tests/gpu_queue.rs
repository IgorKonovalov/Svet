//! The live queue (ADR-0046's scheduler) on a world of a few boxes, stepped headless on the
//! software adapter as a window's frame steps it (`test_support::WorldRig::queue_step`: the
//! mirror synced, then `svet_render::LightStoreMut::bake_queue_step` with no sample count, so each step is sized by
//! its slice and waits on nothing). This binary reads the order the score gives.

use svet_render::test_support::{FrameSetters, LightSetters};
use svet_render::test_support::{WorldRig, camera_looking_x, software_device};
use svet_render::{
    BakeSettings, Frame, GpuWorldConfig,
    exposure::Exposure,
    settings::{Lighting, LightingResolution},
};
use svet_render::{MirrorWindow, bake::QueueStats, wgpu};
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, Material, MaterialFlags, MaterialId,
    MaterialTable, Mode, UniformSource, VoxelCoord, World,
};

const ROCK: MaterialId = 1;
const ORE: MaterialId = 2;

/// Rock, an emissive ore, an indestructible shell and rubble at 1 to 4: the rows the queue
/// tests have lit since ADR-0046.
fn table() -> MaterialTable {
    let mut t = MaterialTable::new();
    let row = |name: &str, albedo: [f32; 3]| Material {
        albedo,
        ..Material::named(name)
    };
    assert_eq!(t.push(row("rock", [0.42, 0.38, 0.34])), ROCK);
    let mut ore = row("ore", [0.72, 0.45, 0.20]);
    ore.emission = [1.6, 0.9, 0.35];
    assert_eq!(t.push(ore), ORE);
    let mut shell = row("shell", [0.12, 0.12, 0.14]);
    shell.flags = MaterialFlags::INDESTRUCTIBLE;
    t.push(shell);
    t.push(row("rubble", [0.36, 0.33, 0.30]));
    t
}

fn fill(writer: &mut svet_world::WorldWriter, min: [i64; 3], max: [i64; 3], m: MaterialId) {
    writer
        .apply(&EditOp::box_(
            Fixed3(min.map(|v| v * FIXED_ONE)),
            Fixed3(max.map(|v| v * FIXED_ONE)),
            Mode::Fill(m),
        ))
        .expect("the box is resident");
}

/// Six chunks in a row along x, a rock block in each chunk of `rocks` (16 voxels from its
/// borders) and an ore plate in chunk 2.
fn row(rocks: &[i64]) -> std::sync::Arc<World> {
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [6, 1, 1]),
        &UniformSource(AIR),
        &table(),
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    for &x in rocks {
        fill(
            &mut writer,
            [x * 64 + 16, 16, 16],
            [x * 64 + 48, 48, 48],
            ROCK,
        );
    }
    fill(&mut writer, [140, 28, 48], [150, 36, 50], ORE);
    world
}

/// The row's camera, in chunk 2.
const ROW_EYE: [f32; 3] = [150.5, 32.5, 60.5];

/// The coarse pass's count a brick direction.
const COARSE: u32 = 16;

/// Steps before a test gives up on an empty queue.
const MAX_STEPS: usize = 600;

/// A `Setup::slice_ms` under this asks for the smallest slice (a step draws the cap's floor).
const SMALLEST_SLICE_MS: f64 = 1e-3;

/// How a rig's queue and mirror start.
struct Setup {
    eye: [f32; 3],
    pool_bytes: u64,
    coarse: u32,
    near: i32,
    slice_ms: f64,
    /// The queue's order; `None` keeps its default.
    order: Option<svet_render::bake::QueueOrder>,
}

impl Setup {
    fn at(eye: [f32; 3]) -> Self {
        Self {
            eye,
            pool_bytes: 16 << 20,
            coarse: 0,
            near: svet_render::settings::QueueSettings::DEFAULT_NEAR,
            slice_ms: 1.5,
            order: None,
        }
    }
}

/// The score at angle weight `angle` and refine weight 2.
fn score(angle: f32) -> svet_render::bake::QueueOrder {
    svet_render::bake::QueueOrder::Score {
        angle,
        refine: svet_render::bake::Refine::Weight(2.0),
    }
}

struct Q(WorldRig);

impl Q {
    fn step(&mut self) -> QueueStats {
        let view = self.0.queue_view();
        self.0.queue_step(&view)
    }

    fn q(&self) -> svet_render::bake::QueueRead<'_> {
        self.0
            .frame
            .light()
            .bake_queue()
            .expect("the queue started")
    }
}

/// `world` under a mirror over its extent (light radius 2) synced once, its focus and camera
/// at `setup.eye`, a 32 x 18 frame with the lamp off at a manual exposure, and the live queue
/// started at 64 samples a brick direction (rounds of 64) with `setup`'s coarse pass, near
/// ring and slice.
fn rig(world: std::sync::Arc<World>, setup: &Setup) -> Option<Q> {
    let (device, queue) = software_device(64 << 20, wgpu::Features::empty())?;
    let cfg = GpuWorldConfig {
        budget_bytes: 64 << 20,
        light_radius: 2,
        sync_budget_bytes: u64::MAX,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut frame = Frame::new(&device, &queue, 32, 18);
    frame.set_resolution(LightingResolution::Full);
    frame.set_lighting(Lighting {
        lamp: false,
        lamp_bounce: false,
        exposure: Exposure::Manual(8.0),
        bake_pool_bytes: setup.pool_bytes,
        ..Lighting::default()
    });
    frame.set_dt(1.0 / 60.0);
    let mut rig = WorldRig::on(
        device,
        queue,
        world,
        cfg,
        frame,
        camera_looking_x(setup.eye),
    );
    rig.gpu
        .set_focus(VoxelCoord(setup.eye.map(|v| v.floor() as i32)));
    rig.sync();
    let counts = BakeSettings {
        round: 64,
        brick_samples: 64,
        ..BakeSettings::default()
    };
    rig.frame
        .light_mut()
        .start_bake_queue(&rig.gpu, counts, setup.slice_ms);
    rig.frame
        .light_mut()
        .set_bake_coarse(setup.coarse, setup.near);
    if setup.slice_ms < SMALLEST_SLICE_MS {
        // The smallest slice holds jobs in the loop over several steps; the drain value would
        // replace it while chunks in view wait (ADR-0080 rule 3), so such a rig runs without one.
        rig.frame.light_mut().set_bake_queue(|q| q.drain = None);
    }
    if let Some(order) = setup.order {
        rig.frame
            .light_mut()
            .set_bake_queue(move |q| q.order = order);
    }
    Some(Q(rig))
}

/// Steps until the queue is empty: the chunks' x in the order they first appear in `jobs()`.
fn open_order(q: &mut Q) -> Vec<i32> {
    let mut order = Vec::new();
    for _ in 0..MAX_STEPS {
        q.step();
        for c in q.q().jobs() {
            if !order.contains(&c.0[0]) {
                order.push(c.0[0]);
            }
        }
        if q.q().empty() {
            return order;
        }
    }
    panic!("the queue is not empty after {MAX_STEPS} steps");
}

/// ADR-0048's score on the row, camera in chunk 2 looking +x, `near` 0, coarse pass on, refine
/// weight 2: the chunks first open by `|o| x (1 + W x a)`, behind the camera `a` 0.632. At
/// angle weight 4: ahead 1, 2, 3, behind 1 x 3.53 and 2 x 3.53, so 2, 3, 4, 5, 1, 0; at 1:
/// behind 1.63 and 3.26, so 2, 3, 1, 4, 5, 0; at 0 the distance, ties ahead first, so 2, 3, 1,
/// 4, 0, 5, as under the distance order. About 15 s on lavapipe: soak.
#[test]
#[ignore = "soak"]
fn the_score_blends_distance_and_the_view() {
    for (order, want) in [
        (score(4.0), [2, 3, 4, 5, 1, 0]),
        (score(1.0), [2, 3, 1, 4, 5, 0]),
        (score(0.0), [2, 3, 1, 4, 0, 5]),
        (svet_render::bake::QueueOrder::Distance, [2, 3, 1, 4, 0, 5]),
    ] {
        let Some(mut q) = rig(
            row(&[0, 1, 2, 3, 4, 5]),
            &Setup {
                coarse: COARSE,
                near: 0,
                slice_ms: 1e-6,
                order: Some(order),
                ..Setup::at(ROW_EYE)
            },
        ) else {
            return;
        };
        let got = open_order(&mut q);
        println!("{order:?}: {got:?}");
        assert_eq!(got, want, "{order:?}");
    }
}
