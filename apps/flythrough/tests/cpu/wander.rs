//! Plan 0079 Phase 4: the wander with no device. Eight walkers and eight spiders of the
//! committed library wander a hand-built closed room for 1500 ticks (25 s at 60 Hz): every
//! tick's poses hash to a constant blessed on Linux, nothing embeds, the walkers stay inside,
//! the spiders stay attached and cover several faces; a dig under a body drops it, wander on
//! or off.

use std::path::Path;

use flythrough::entities::Walkers;
use flythrough::entities::library;
use flythrough::entities::library::with_entity_materials;
use flythrough::entities::mover::{Mover, Stance};
use flythrough::showcase_materials;
use flythrough::viewer::material;
use svet_entity::{EntityId, Pose};
use svet_sim::SurfaceEvent;
use svet_world::hash::Fnv1a;
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, MaterialTable, Mode, World, WorldWriter,
};

/// The room's ticks: 25 s at 60 Hz.
const TICKS: u32 = 1500;

/// The showcase's table with the walker's rows, the table the library builds under.
fn table() -> MaterialTable {
    with_entity_materials(&showcase_materials())
}

/// Whether voxel `p` is solid in the room: a `64^3` box of rock `[0, 64)^3` whose interior
/// `[1, 63)^3` is air, standing on and under more rock (`z < 0` and `z >= 64`) so a dig through
/// its floor or ceiling finds rock; two pillars floor to ceiling (`[18, 24) x [18, 24)` and
/// `[40, 46) x [34, 40)`) and a step 4 voxels high over `y >= 50`.
fn solid(p: [i32; 3]) -> bool {
    let inside = |lo: [i32; 3], hi: [i32; 3]| (0..3).all(|k| p[k] >= lo[k] && p[k] < hi[k]);
    if !inside([1, 1, 1], [63, 63, 63]) {
        return true;
    }
    inside([18, 18, 1], [24, 24, 63])
        || inside([40, 34, 1], [46, 40, 63])
        || inside([1, 50, 1], [63, 63, 5])
}

/// The room under `table`.
fn room(table: &MaterialTable) -> World {
    let rock = material(table, "rock").expect("a rock row");
    World::generate(
        ChunkExtent::new([0, 0, -1], [1, 1, 2]),
        &FnSource(|p: [i32; 3]| if solid(p) { rock } else { AIR }),
        table,
    )
}

/// The committed library built under `table`, the wander's seed 1.
fn walkers(table: &MaterialTable) -> Walkers {
    let lib = library::scan(Path::new(library::DEFAULT_DIR));
    let mut w = Walkers::default().with_library(lib).with_seed(1);
    assert!(w.library.build(table).is_empty(), "the library builds");
    w
}

fn entry(w: &Walkers, name: &str) -> usize {
    w.library
        .entries
        .iter()
        .position(|e| e.name == name)
        .expect("the entry")
}

/// SplitMix64, for the placements' points.
struct Points(u64);

impl Points {
    fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A floor point (world voxels, on the floor's top at z = 1) at least 8 voxels from the
    /// walls, the pillars and the step, so a body placed there stands clear.
    fn floor_point(&mut self) -> [f32; 3] {
        loop {
            let x = 9 + (self.draw() % 46) as i32;
            let y = 9 + (self.draw() % 33) as i32;
            let clear = (-8..=8).all(|dx| (-8..=8).all(|dy| !solid([x + dx, y + dy, 2])));
            if clear {
                return [x as f32 + 0.5, y as f32 + 0.5, 1.0];
            }
        }
    }
}

/// The room with 8 walkers and 8 spiders placed on seeded floor points, each facing a seeded
/// way, the wander on.
fn course() -> (World, MaterialTable, Walkers) {
    let t = table();
    let world = room(&t);
    let mut w = walkers(&t);
    let (wi, si) = (entry(&w, "walker"), entry(&w, "spider"));
    let mut pts = Points(79);
    for k in 0..16 {
        let i = if k < 8 { wi } else { si };
        let yaw = (pts.draw() % 360) as f32;
        let stance = Stance::floor(pts.floor_point(), yaw.to_radians());
        w.place_at(&t, i, stance).expect("placed");
    }
    assert!(w.placed.iter().all(|p| p.mover.is_some()));
    w.walking = true;
    (world, t, w)
}

fn feed_pose(h: &mut Fnv1a, p: &Pose) {
    for v in p.root.0 {
        h.write(&v.to_le_bytes());
    }
    for v in p.root_q.0 {
        h.write(&v.to_le_bytes());
    }
    for pp in &p.parts {
        for v in pp.t {
            h.write(&v.to_le_bytes());
        }
        for v in pp.q.0 {
            h.write(&v.to_le_bytes());
        }
    }
}

fn mover(w: &Walkers, id: EntityId) -> &Mover {
    let p = w.placed.iter().find(|p| p.id == id).expect("placed");
    p.mover.as_ref().expect("a mover")
}

/// Done-when 1: every tick's poses over the room's course hash to the pinned constant (blessed
/// on Linux again with Plan 0162 Phase 2's fixed-point support easing).
#[test]
fn the_room_course_hashes_to_the_pinned_constant() {
    let (world, _, mut w) = course();
    let mut h = Fnv1a::default();
    for _ in 0..TICKS {
        w.tick(&world);
        for p in &w.placed {
            feed_pose(&mut h, &p.mover.as_ref().expect("a mover").now);
        }
    }
    // Re-pinned in Plan 0191 Phase 3: 3D `Brick::Full` `SolidBox` merging matches `Brick::Uniform` seamless floors.
    assert_eq!(h.finish(), 0x6d70_60cd_e1c0_3801, "the room course's hash");
}

/// Done-when 2: over the same course no tick embeds a body, every walker's foot stays inside
/// the room's interior, every spider is attached on at least 95 % of ticks, and the spiders
/// between them hold at least three distinct axis normals.
#[test]
fn the_wander_stays_in_the_room_and_never_embeds() {
    let (world, _, mut w) = course();
    let mut attached = [0u32; 8];
    let mut normals = std::collections::BTreeSet::new();
    for tick in 0..TICKS {
        for (k, (id, s)) in w.tick(&world).into_iter().enumerate() {
            assert!(!s.embedded, "tick {tick}: body {k} embedded");
            let m = mover(&w, id);
            if let Some(g) = m.ground() {
                let f = g.foot.0;
                let lo = FIXED_ONE;
                let hi = 63 * FIXED_ONE;
                assert!(
                    (0..3).all(|c| f[c] >= lo && f[c] < hi),
                    "tick {tick}: walker {k} at {f:?}"
                );
            }
            if let Some(st) = m.surface() {
                if st.attached {
                    attached[k - 8] += 1;
                }
                let n = st.normal;
                if n.iter().filter(|&&c| c == 0).count() == 2 {
                    normals.insert(n);
                }
            }
        }
    }
    for (k, a) in attached.iter().enumerate() {
        assert!(a * 100 >= TICKS * 95, "spider {k} attached {a} of {TICKS}");
    }
    assert!(normals.len() >= 3, "the spiders' axis normals: {normals:?}");
}

/// The carve of a sphere of radius 1 m (10 voxels) at `at` (fixed units).
fn dig(writer: &mut WorldWriter, at: [i64; 3]) {
    writer
        .apply(&EditOp::sphere(Fixed3(at), 10 * FIXED_ONE, Mode::Carve))
        .expect("resident");
}

/// Done-when 5: in the room a carve of radius 1 m under a walker's foot is followed by a tick
/// that reads it not grounded and within 60 ticks a landing; a carve of the ceiling patch a
/// spider stands on is followed by `Detached`, then `Landed`, then the spider attached with
/// normal `+z`. The same with the wander on and off (the movers tick either way).
#[test]
fn a_dig_under_a_wandering_walker_drops_it() {
    for wandering in [true, false] {
        let (world, t, mut w) = course();
        let (mut writer, _residency) = world.into_writer();
        let world = std::sync::Arc::clone(writer.world());
        w.walking = wandering;
        for _ in 0..30 {
            w.tick(&world);
        }
        // The first walker, standing on the room's floor.
        let id = w.placed[0].id;
        let foot = mover(&w, id).ground().expect("a walker").foot.0;
        assert_eq!(foot[2], FIXED_ONE, "on the floor");
        dig(&mut writer, foot);
        let steps = w.tick(&world);
        let s = steps.iter().find(|(i, _)| *i == id).expect("ticked").1;
        assert!(!s.on_surface, "wander {wandering}: grounded after the dig");
        let landed = (0..60).any(|_| {
            let steps = w.tick(&world);
            steps.iter().any(|(i, s)| *i == id && s.landed.is_some())
        });
        assert!(landed, "wander {wandering}: no landing within 60 ticks");

        // A spider on the ceiling over a clear patch of floor (20 voxels or more from the
        // walker's crater), its legs to the ceiling.
        let si = entry(&w, "spider");
        let far = |p: &&[f32; 2]| {
            let d = [0, 1].map(|k| p[k] * 256.0 - foot[k] as f32);
            (d[0] * d[0] + d[1] * d[1]).sqrt() >= 20.0 * 256.0
        };
        let [x, y] = *[[12.5, 12.5], [52.5, 12.5], [30.5, 30.5]]
            .iter()
            .find(far)
            .expect("a clear patch");
        let up = Stance {
            point: [x, y, 63.0],
            up: [0.0, 0.0, -1.0],
            forward: [0.0, -1.0, 0.0],
            yaw: 0.0,
        };
        let sid = w.place_at(&t, si, up).expect("placed");
        let s = w.tick(&world);
        let s = s.iter().find(|(i, _)| *i == sid).expect("ticked").1;
        assert!(
            s.on_surface,
            "wander {wandering}: the spider holds the ceiling"
        );
        let c = mover(&w, sid).surface().expect("a spider").center.0;
        dig(&mut writer, [c[0], c[1], 63 * FIXED_ONE]);
        let mut events = Vec::new();
        for _ in 0..240 {
            let steps = w.tick(&world);
            let s = steps.iter().find(|(i, _)| *i == sid).expect("ticked").1;
            if let Some(e) = s.event {
                events.push(e);
            }
            if matches!(s.event, Some(SurfaceEvent::Landed(_))) {
                break;
            }
        }
        assert_eq!(events.first(), Some(&SurfaceEvent::Detached), "{events:?}");
        assert!(
            matches!(events.last(), Some(SurfaceEvent::Landed(_))),
            "wander {wandering}: {events:?}"
        );
        let st = mover(&w, sid).surface().expect("a spider");
        assert!(st.attached);
        assert_eq!(st.normal, [0, 0, 256]);
    }
}

/// The library spider placed as `--entities 1` places it in the showcase at the README's
/// `walkers` pose (on the floor under the ring's point 30 voxels along `+x` from the eye at
/// (680, 300, 215), facing the eye), wandering for 20 s: it moves on every tick and its path
/// covers at least 10 voxels in every second (its speed is 15). A spider that stopped against
/// the voxel edges it grazed turned on the spot for 15 s at a time here.
#[test]
fn a_wandering_spider_travels_in_the_showcase() {
    let t = table();
    let source = flythrough::showcase::ShowcaseSource::new(1);
    let world = World::generate(source.extent(), &source, &t);
    let mut w = walkers(&t);
    let si = entry(&w, "spider");
    let eye = [680.0, 300.0, 215.0];
    let ring = Walkers::ring_points(1, eye)[0];
    let o = Fixed3(ring.map(|v| (v * 256.0).round() as i64));
    let drop = world
        .raycast(o, [0, 0, -256], 200 * 256)
        .expect("resident")
        .expect("a floor under the ring")
        .t as f32
        / 256.0;
    let feet = [ring[0], ring[1], ring[2] - drop];
    w.place_entry(&t, si, feet, flythrough::entities::facing(feet, eye))
        .expect("placed");
    w.walking = true;
    let mut path = Vec::new();
    for tick in 0..1200 {
        let s = w.tick(&world)[0].1;
        let m = s.moved.0;
        assert_ne!(m, [0; 3], "tick {tick}: the spider stood still");
        let len = ((m[0] * m[0] + m[1] * m[1] + m[2] * m[2]) as f64).sqrt();
        if tick % 60 == 0 {
            path.push(0.0);
        }
        *path.last_mut().expect("a second") += len / 256.0;
    }
    assert!(path.iter().all(|&p| p >= 10.0), "voxels a second: {path:?}");
}

/// Angle in degrees between two 3D vectors (diagnostics only).
fn vec_angle_deg(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let la = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let lb = (b[0] * b[0] + b[1] * b[1] + b[2] * b[2]).sqrt();
    if la == 0.0 || lb == 0.0 {
        return 0.0;
    }
    (dot / (la * lb)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Angle in degrees between two Q14 quaternions (shortest arc).
fn quat_angle_deg(a: svet_entity::Quat, b: svet_entity::Quat) -> f64 {
    let dot: f64 = (0..4)
        .map(|k| f64::from(a.0[k]) * f64::from(b.0[k]))
        .sum::<f64>()
        .abs();
    let na = (0..4)
        .map(|k| f64::from(a.0[k]).powi(2))
        .sum::<f64>()
        .sqrt();
    let nb = (0..4)
        .map(|k| f64::from(b.0[k]).powi(2))
        .sum::<f64>()
        .sqrt();
    if na == 0.0 || nb == 0.0 {
        return 0.0;
    }
    2.0 * (dot / (na * nb)).clamp(0.0, 1.0).acos().to_degrees()
}

/// Angle in degrees between two `part_to_world` rotation matrices (scaled by `detail` = 2).
fn xform_angle_deg(a: &[[f32; 4]; 3], b: &[[f32; 4]; 3], detail: f64) -> f64 {
    let mut trace = 0.0f64;
    for r in 0..3 {
        for c in 0..3 {
            trace += f64::from(a[r][c]) * detail * f64::from(b[r][c]) * detail;
        }
    }
    ((trace - 1.0) * 0.5).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Builds the outdoor hills table with the spider rig's extra material rows.
fn outdoor_spider_table() -> MaterialTable {
    let mut t = with_entity_materials(&flythrough::outdoor_materials());
    let mfile = svet_assets::MaterialFile::parse(flythrough::materials::BUILT_IN)
        .expect("built-in materials parse");
    flythrough::materials::append_named(&mut t, &mfile, ["crystal", "amethyst", "ember", "jade"]);
    t
}

/// Builds a 5x5x3 chunk patch of `OutdoorSource::new(1)` around the steepest nearby hillside
/// near `Spawn::Outside`, returning `(world, table, start_xyz, slope_sign, slope_dz)`.
fn outdoor_hills_patch() -> (World, MaterialTable, [i32; 3], f32, i32) {
    use flythrough::outdoor::{OutdoorSource, Spawn};
    use svet_world::CHUNK_EDGE;

    let t = outdoor_spider_table();
    let src = OutdoorSource::new(1);
    let (eye, _) = src.spawn(Spawn::Outside);
    let mut best_xy = [eye.0[0], eye.0[1]];
    let mut best_slope = 0i32;
    for dx in (-40..=40).step_by(8) {
        for dy in (-40..=40).step_by(8) {
            let (x, y) = (eye.0[0] + dx, eye.0[1] + dy);
            let dz = (src.height(x + 24, y) - src.height(x, y)).abs();
            if dz > best_slope {
                best_slope = dz;
                best_xy = [x, y];
            }
        }
    }
    let [sx, sy] = best_xy;
    let sz = src.height(sx, sy);
    let slope_sign = if src.height(sx + 24, sy) >= sz {
        1.0f32
    } else {
        -1.0f32
    };
    let cx = sx.div_euclid(CHUNK_EDGE);
    let cy = sy.div_euclid(CHUNK_EDGE);
    let cz = sz.div_euclid(CHUNK_EDGE);
    let world = World::generate(
        ChunkExtent::new([cx - 2, cy - 2, cz - 1], [cx + 3, cy + 3, cz + 2]),
        &src,
        &t,
    );
    (world, t, [sx, sy, sz], slope_sign, best_slope)
}

fn spawn_hills_spider(
    world: &World,
    t: &MaterialTable,
    start: [i32; 3],
    slope_sign: f32,
    wandering: bool,
) -> Walkers {
    let mut w = walkers(t);
    let si = entry(&w, "spider");
    let feet = [
        start[0] as f32 + 0.5,
        start[1] as f32 + 0.5,
        (start[2] + 1) as f32,
    ];
    let stance = Stance {
        point: feet,
        up: [0.0, 0.0, 1.0],
        forward: [slope_sign, 0.0, 0.0],
        yaw: if slope_sign > 0.0 {
            std::f32::consts::FRAC_PI_2
        } else {
            -std::f32::consts::FRAC_PI_2
        },
    };
    w.place_at(t, si, stance).expect("spider placed");
    w.walking = wandering;
    for _ in 0..4 {
        w.tick(world);
    }
    w
}

fn trace_hills_ticks(
    world: &World,
    w: &mut Walkers,
    walk_clip: &svet_entity::Clip,
    start: [i32; 3],
    best_slope: i32,
) -> Vec<bool> {
    use flythrough::entities::mover::walk_tick;

    let mut hist = [0u32; 6];
    let (mut center_dwell, mut center_rev, mut root_dwell, mut root_rev) = (0u32, 0u32, 0u32, 0u32);
    let (mut max_cz, mut max_cddz, mut max_rz, mut max_rddz) = (0i64, 0i64, 0i64, 0i64);
    let (mut max_n_deg, mut max_sn_deg, mut max_q_deg) = (0.0f64, 0.0f64, 0.0f64);
    let (mut n_gt5, mut sn_gt5, mut q_gt5) = (0u32, 0u32, 0u32);
    let (mut clip_stalls, mut clip_jumps_gt1, mut max_clip_delta, mut idle_fade_ticks) =
        (0u32, 0u32, 0u64, 0u32);
    let (mut concave, mut convex, mut detached) = (0u32, 0u32, 0u32);

    let init_m = w.placed[0].mover.as_ref().expect("mover");
    let mut prev_st = *init_m.surface().expect("surface");
    let mut prev_pose = init_m.now.clone();
    let mut prev_clip_t = walk_tick(init_m.distance, walk_clip).unwrap_or(0);
    let (mut prev_cdz, mut prev_rdz): (Option<i64>, Option<i64>) = (None, None);
    let mut tick_root_reversed = Vec::with_capacity(300);

    for tick in 0..300u32 {
        let step = w.tick(world)[0].1;
        assert!(!step.embedded, "tick {tick}: embedded");
        let m = w.placed[0].mover.as_ref().expect("mover");
        let st = *m.surface().expect("surface");
        let pose = m.now.clone();
        let mv = step.moved.0;
        let len = ((mv[0] * mv[0] + mv[1] * mv[1] + mv[2] * mv[2]) as f64).sqrt() as i64;
        hist[match len {
            0 => 0,
            1..=31 => 1,
            32..=59 => 2,
            60..=67 => 3,
            68..=127 => 4,
            _ => 5,
        }] += 1;
        let f_dir = prev_st.forward;
        let f_len = ((f_dir[0] * f_dir[0] + f_dir[1] * f_dir[1] + f_dir[2] * f_dir[2]) as f64)
            .sqrt()
            .max(1.0);
        let c_fwd = (mv[0] * f_dir[0] + mv[1] * f_dir[1] + mv[2] * f_dir[2]) as f64 / f_len;
        center_dwell += u32::from(c_fwd <= 0.0);
        center_rev += u32::from(c_fwd < 0.0);
        let r_mv = [0, 1, 2].map(|k| pose.root.0[k] - prev_pose.root.0[k]);
        let r_fwd = (r_mv[0] * f_dir[0] + r_mv[1] * f_dir[1] + r_mv[2] * f_dir[2]) as f64 / f_len;
        root_dwell += u32::from(r_fwd <= 0.0);
        root_rev += u32::from(r_fwd < 0.0);
        tick_root_reversed.push(r_fwd < 0.0);

        max_cz = max_cz.max(mv[2].abs());
        if let Some(p) = prev_cdz {
            max_cddz = max_cddz.max((mv[2] - p).abs());
        }
        prev_cdz = Some(mv[2]);
        max_rz = max_rz.max(r_mv[2].abs());
        if let Some(p) = prev_rdz {
            max_rddz = max_rddz.max((r_mv[2] - p).abs());
        }
        prev_rdz = Some(r_mv[2]);

        let ndeg = vec_angle_deg(
            prev_st.normal.map(|v| v as f64),
            st.normal.map(|v| v as f64),
        );
        let sdeg = vec_angle_deg(
            prev_st.smooth_normal.map(|v| v as f64),
            st.smooth_normal.map(|v| v as f64),
        );
        let qdeg = quat_angle_deg(prev_pose.root_q, pose.root_q);
        max_n_deg = max_n_deg.max(ndeg);
        max_sn_deg = max_sn_deg.max(sdeg);
        max_q_deg = max_q_deg.max(qdeg);
        n_gt5 += u32::from(ndeg > 5.0);
        sn_gt5 += u32::from(sdeg > 5.0);
        q_gt5 += u32::from(qdeg > 5.0);
        match step.event {
            Some(SurfaceEvent::Concave) => concave += 1,
            Some(SurfaceEvent::Convex) => convex += 1,
            Some(SurfaceEvent::Detached) => detached += 1,
            _ => {}
        }
        let clip_t = walk_tick(m.distance, walk_clip).unwrap_or(0);
        let clip_d = clip_t.saturating_sub(prev_clip_t);
        clip_stalls += u32::from(clip_d == 0);
        clip_jumps_gt1 += u32::from(clip_d > 1);
        max_clip_delta = max_clip_delta.max(clip_d);
        idle_fade_ticks += u32::from(m.still > 0);
        prev_clip_t = clip_t;
        prev_st = st;
        prev_pose = pose;
    }

    eprintln!(
        "HILLS_TICK [start=({},{},{}) slope={best_slope}/24] \
         hist={hist:?} center(dwell={center_dwell},rev={center_rev},max_dz={max_cz},max_ddz={max_cddz}) \
         root(dwell={root_dwell},rev={root_rev},max_dz={max_rz},max_ddz={max_rddz}) \
         ang(n={max_n_deg:.2}[gt5={n_gt5}],sn={max_sn_deg:.2}[gt5={sn_gt5}],q={max_q_deg:.2}[gt5={q_gt5}]) \
         clip(stalls={clip_stalls},gt1={clip_jumps_gt1},max_d={max_clip_delta},idle={idle_fade_ticks}) \
         events(concave={concave},convex={convex},det={detached})",
        start[0], start[1], start[2]
    );
    // Plan 0162 Phase 2: eased support surface eliminates root dwell/reversal and cuts peak
    // normal snap (> 90%) and root vertical jerk (> 80%) on rolling outdoor hills.
    assert_eq!(center_dwell, 0, "hills center dwell");
    assert_eq!(center_rev, 0, "hills center reversal");
    assert_eq!(root_dwell, 0, "hills root dwell");
    assert_eq!(root_rev, 0, "hills root reversal");
    assert!(max_n_deg <= 5.0, "hills max_n_deg {max_n_deg:.2}");
    assert!(max_sn_deg <= 2.0, "hills max_sn_deg {max_sn_deg:.2}");
    assert!(max_rddz <= 60, "hills max_root_ddz {max_rddz}");
    tick_root_reversed
}

fn transform_point(xf: &[[f32; 4]; 3], local: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|r| {
        f64::from(xf[r][3])
            + (0..3)
                .map(|c| f64::from(xf[r][c]) * f64::from(local[c]))
                .sum::<f64>()
    })
}

fn trace_hills_display_rate(
    world: &World,
    w: &mut Walkers,
    model: &svet_entity::Model,
    body_pivot: [f32; 3],
    hz: u32,
    tick_root_reversed: &[bool],
) {
    use svet_render::DisplayPose;

    let local_root = [body_pivot[0], body_pivot[1], body_pivot[2] - 25.0];
    let init_ticks = w.placed[0].mover.as_ref().expect("mover").ticks;
    let frames = hz * 5;
    let dt = 1.0f32 / hz as f32;
    let mut prev_xf: Option<[[f32; 4]; 3]> = None;
    let mut prev_root_p: Option<[f64; 3]> = None;
    let mut prev_body_p: Option<[f64; 3]> = None;
    let mut prev_ticks = init_ticks;
    let (mut total_frames, mut root_dwell, mut root_rev, mut body_rev) = (0u32, 0u32, 0u32, 0u32);
    let (mut rev_on_root_rev, mut rev_on_mono) = (0u32, 0u32);
    let (mut max_step, mut max_dz, mut max_ang) = (0.0f64, 0.0f64, 0.0f64);

    for _ in 0..frames {
        w.tick_movers(dt, world);
        let alpha = w.ticker.alpha();
        let m = w.placed[0].mover.as_ref().expect("mover");
        let dp = DisplayPose::between(model, &m.prev, &m.now, alpha).expect("fits");
        let xf = dp.part_to_world(0).expect("body part");
        let rp = transform_point(&xf, local_root);
        let bp = transform_point(&xf, body_pivot);
        let f_dir = m.surface().expect("surface").forward;
        let f_len = ((f_dir[0] * f_dir[0] + f_dir[1] * f_dir[1] + f_dir[2] * f_dir[2]) as f64)
            .sqrt()
            .max(1.0);
        let cur_ticks = m.ticks;
        let elapsed_prev = prev_ticks.saturating_sub(init_ticks) as usize;
        let elapsed_cur = cur_ticks.saturating_sub(init_ticks) as usize;
        if let (Some(prp), Some(pbp), Some(pxf)) = (prev_root_p, prev_body_p, prev_xf) {
            total_frames += 1;
            let dr = [0, 1, 2].map(|k| rp[k] - prp[k]);
            let db = [0, 1, 2].map(|k| bp[k] - pbp[k]);
            let step_len = (dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2]).sqrt();
            let r_fwd =
                (dr[0] * f_dir[0] as f64 + dr[1] * f_dir[1] as f64 + dr[2] * f_dir[2] as f64)
                    / f_len;
            let b_fwd =
                (db[0] * f_dir[0] as f64 + db[1] * f_dir[1] as f64 + db[2] * f_dir[2] as f64)
                    / f_len;
            max_step = max_step.max(step_len);
            max_dz = max_dz.max(dr[2].abs());
            max_ang = max_ang.max(xform_angle_deg(&pxf, &xf, 2.0));
            root_dwell += u32::from(r_fwd <= 1e-6);
            body_rev += u32::from(b_fwd < -1e-6);
            if r_fwd < -1e-6 {
                root_rev += 1;
                let lo = elapsed_prev.saturating_sub(1);
                let hi = elapsed_cur.min(tick_root_reversed.len());
                if (lo..hi).any(|i| tick_root_reversed.get(i).copied().unwrap_or(false)) {
                    rev_on_root_rev += 1;
                } else {
                    rev_on_mono += 1;
                }
            }
        }
        prev_ticks = cur_ticks;
        prev_root_p = Some(rp);
        prev_body_p = Some(bp);
        prev_xf = Some(xf);
    }
    let ticks_seen = prev_ticks.saturating_sub(init_ticks);
    assert!(
        (298..=302).contains(&ticks_seen),
        "{hz} Hz: expected ~300 ticks, got {ticks_seen}"
    );
    eprintln!(
        "HILLS_DISPLAY [{hz} Hz, frames={total_frames}, ticks={ticks_seen}] \
         root_dwell={root_dwell} root_rev={root_rev} body_rev={body_rev} \
         (on_root_rev_tick={rev_on_root_rev}, on_monotonic_tick={rev_on_mono}) \
         max_root_step={max_step:.3}vox max_root_dz={max_dz:.3}vox max_ang={max_ang:.2}deg"
    );
    assert_eq!(root_dwell, 0, "hills {hz} Hz display root dwell");
    assert_eq!(root_rev, 0, "hills {hz} Hz display root reversal");
    assert_eq!(body_rev, 0, "hills {hz} Hz display body reversal");
}

fn trace_flat_display_control(t: &MaterialTable, model: &svet_entity::Model, body_pivot: [f32; 3]) {
    use svet_render::DisplayPose;

    let rock = material(t, "rock").expect("rock row");
    let flat = World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 2, 1]),
        &FnSource(|p: [i32; 3]| if p[2] < 0 { rock } else { AIR }),
        t,
    );
    let local_root = [body_pivot[0], body_pivot[1], body_pivot[2] - 25.0];
    for hz in [50u32, 60u32, 120u32] {
        let mut w = walkers(t);
        let si = entry(&w, "spider");
        let stance = Stance {
            point: [0.5, 0.5, 0.0],
            up: [0.0, 0.0, 1.0],
            forward: [1.0, 0.0, 0.0],
            yaw: std::f32::consts::FRAC_PI_2,
        };
        w.place_at(t, si, stance).expect("placed");
        w.walking = true;
        for _ in 0..4 {
            w.tick(&flat);
        }
        let frames = hz * 3;
        let dt = 1.0f32 / hz as f32;
        let mut prev_rp: Option<[f64; 3]> = None;
        let (mut dwell, mut rev) = (0u32, 0u32);
        let (mut min_fwd, mut max_fwd) = (f64::MAX, f64::MIN);
        for _ in 0..frames {
            w.tick_movers(dt, &flat);
            let alpha = w.ticker.alpha();
            let m = w.placed[0].mover.as_ref().expect("mover");
            let dp = DisplayPose::between(model, &m.prev, &m.now, alpha).expect("fits");
            let rp = transform_point(&dp.part_to_world(0).expect("body"), local_root);
            let f_dir = m.surface().expect("surface").forward;
            let f_len = ((f_dir[0] * f_dir[0] + f_dir[1] * f_dir[1] + f_dir[2] * f_dir[2]) as f64)
                .sqrt()
                .max(1.0);
            if let Some(prp) = prev_rp {
                let dr = [0, 1, 2].map(|k| rp[k] - prp[k]);
                let fwd =
                    (dr[0] * f_dir[0] as f64 + dr[1] * f_dir[1] as f64 + dr[2] * f_dir[2] as f64)
                        / f_len;
                min_fwd = min_fwd.min(fwd);
                max_fwd = max_fwd.max(fwd);
                dwell += u32::from(fwd <= 1e-6);
                rev += u32::from(fwd < -1e-6);
            }
            prev_rp = Some(rp);
        }
        eprintln!(
            "FLAT_DISPLAY [{hz} Hz, frames={}] dwell={dwell} rev={rev} fwd=[{min_fwd:.4},{max_fwd:.4}]vox",
            frames - 1
        );
        assert_eq!(dwell, 0, "flat {hz} Hz: unexpected dwell");
        assert_eq!(rev, 0, "flat {hz} Hz: unexpected reversal");
    }
}

/// Plan 0162 Phase 1: deterministic 300-tick outdoor hills spider crawl trace comparing per-tick
/// `SurfaceMover` / `Mover::root()` states with per-frame `DisplayPose::between` poses at
/// `50 Hz`, `60 Hz` and `120 Hz`, isolating riser-step jerk vs `DisplayPose` tick pairing.
#[test]
fn outdoor_hills_spider_crawl_and_display_blend_trace() {
    let (world, t, start, slope_sign, best_slope) = outdoor_hills_patch();
    let mut w_tick = spawn_hills_spider(&world, &t, start, slope_sign, true);
    let si = entry(&w_tick, "spider");
    let loaded = w_tick.library.entries[si]
        .viewer()
        .and_then(|v| v.loaded.as_ref())
        .expect("spider loaded")
        .clone();
    let walk_clip = loaded
        .clips
        .iter()
        .find(|(n, _)| n == "walk")
        .map(|(_, c)| c.clone())
        .expect("walk clip");
    let body_pivot = loaded.model.parts()[0].pivot.map(|v| v as f32 / 256.0);

    let tick_root_reversed = trace_hills_ticks(&world, &mut w_tick, &walk_clip, start, best_slope);
    for hz in [50u32, 60u32, 120u32] {
        let mut w = spawn_hills_spider(&world, &t, start, slope_sign, true);
        trace_hills_display_rate(
            &world,
            &mut w,
            &loaded.model,
            body_pivot,
            hz,
            &tick_root_reversed,
        );
    }
    trace_flat_display_control(&t, &loaded.model, body_pivot);
}
