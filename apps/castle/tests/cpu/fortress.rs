//! The crusader fortress (Plan 0120 Phase 6): its ramp walked by the character controller,
//! its walls closed around the wards, and no voxel of it standing on nothing.

use castle::{CRUSADER_HI, CRUSADER_LO, EXPLICIT_AIR, Fortress, OUTER, RAMP};
use svet_sim::{CharacterController, CharacterState, ControllerSettings, MoveInput};
use svet_world::{AIR, ChunkExtent, Fixed3, FnSource, Material, World};

/// Whether castle-local `p` is solid on its site, given its index `i` from the parts: a
/// castle voxel, or the ground the site fills under the outer wall's footprint below the
/// floor (`castle::Site::fill_box`) that no part carves.
fn solid(p: [i32; 3], i: u8) -> bool {
    if i == EXPLICIT_AIR {
        return false;
    }
    let under = p[2] < 0 && (0..2).all(|k| (OUTER[0]..OUTER[1]).contains(&p[k]));
    i != 0 || under
}

/// Done-when 1: the character controller, steered along the ramp's centre line from its foot
/// through both turns and the outer gate into the ward, reaches the ward's floor; every tick
/// it rises no more than its step height and never sinks (it never falls), and the ramp's
/// surface rises at most one voxel per two along its run.
#[test]
fn the_ramp_is_walked_to_the_ward() {
    for s in -2..400 {
        let rise = castle::ramp_top(s + 2) - castle::ramp_top(s);
        assert!((0..=1).contains(&rise), "run {s}: {rise}");
    }
    let (lo, hi) = ([-320, 64, -128], [-64, 384, 64]);
    let size = [0, 1, 2].map(|k| (hi[k] - lo[k]) as usize);
    let idx = castle::indices_in(Fortress::Crusader, lo, hi);
    let at = move |p: [i32; 3]| {
        if (0..3).all(|k| (lo[k]..hi[k]).contains(&p[k])) {
            let [x, y, z] = [0, 1, 2].map(|k| (p[k] - lo[k]) as usize);
            idx[x + size[0] * (y + size[1] * z)]
        } else {
            0
        }
    };
    let world = World::generate(
        ChunkExtent::new(lo.map(|c| c.div_euclid(64)), hi.map(|c| c.div_euclid(64))),
        &FnSource(move |p: [i32; 3]| if solid(p, at(p)) { 1 } else { AIR }),
        &[Material::named("stone")].into_iter().collect(),
    );
    let settings = ControllerSettings::default();
    let ctl = CharacterController::new(settings);
    let fixed = |c: i32| i64::from(c) * 256 + 128;
    let [fu, fv] = RAMP[0];
    let start = [
        fixed(fu),
        fixed(fv),
        i64::from(castle::ramp_top(0) + 1) * 256,
    ];
    let mut state = CharacterState::new(Fixed3(start));
    let mut path = RAMP[1..].to_vec();
    path.push([-100, 300]);
    let (mut k, mut ticks) = (0, 0);
    while k < path.len() {
        ticks += 1;
        assert!(
            ticks < 20_000,
            "stuck at {:?} on the way to {:?}",
            state.foot.0,
            path[k]
        );
        let f = state.foot.0;
        let d = [fixed(path[k][0]) - f[0], fixed(path[k][1]) - f[1]];
        let len = (d[0] * d[0] + d[1] * d[1]).isqrt();
        if len < 128 {
            k += 1;
            continue;
        }
        let wish = d.map(|c| c * 64 / len);
        let r = ctl.tick(
            &world,
            &mut state,
            &MoveInput {
                wish,
                ..Default::default()
            },
        );
        let rise = state.foot.0[2] - f[2];
        if ticks > 1 {
            assert!(r.grounded, "airborne at {:?}", state.foot.0);
            assert!(
                rise >= 0 && rise <= settings.step_height,
                "rise {rise} at {f:?}"
            );
        }
    }
    assert_eq!(state.foot.0[2], 0, "on the ward's floor");
}

/// Done-when 2: every inner-wall column lies inside the outer wall's inner faces; at the
/// ward's floor (`w` 2), a flood of air from the
/// inner ward reaches the outer ward through the inner gate and the box's edge through the
/// outer gate, and with the outer gate's passage shut it does not reach the edge.
#[test]
fn the_walls_are_concentric_and_closed() {
    let (lo, hi) = (CRUSADER_LO, CRUSADER_HI);
    let n = (hi[0] - lo[0]) as usize;
    let layer =
        |w: i32| castle::indices_in(Fortress::Crusader, [lo[0], lo[1], w], [hi[0], hi[1], w + 1]);
    let cell = |u: i32, v: i32| (u - lo[0]) as usize + n * (v - lo[1]) as usize;
    let floor = layer(2);
    let mut walls = 0;
    for v in lo[1]..hi[1] {
        for u in lo[0]..hi[0] {
            if castle::inner_wall(u, v) {
                assert!(castle::inside_outer_wall(u, v), "({u}, {v})");
                walls += 1;
            }
        }
    }
    assert!(walls > 30_000, "{walls} inner-wall columns");
    let (gu, gv) = castle::OUTER_GATE;
    let flood = |shut: bool| {
        let mut seen = vec![false; n * n];
        let mut stack = vec![(100, 120)];
        let (mut edge, mut outer_ward) = (false, false);
        while let Some((u, v)) = stack.pop() {
            if !(lo[0]..hi[0]).contains(&u) || !(lo[1]..hi[1]).contains(&v) {
                edge = true;
                continue;
            }
            let c = cell(u, v);
            let gate = (gu[0]..gu[1]).contains(&u) && (gv[0]..gv[1]).contains(&v);
            if seen[c] || floor[c] != 0 || (shut && gate) {
                continue;
            }
            seen[c] = true;
            outer_ward |= (u, v) == (-100, 300);
            stack.extend([(u + 1, v), (u - 1, v), (u, v + 1), (u, v - 1)]);
        }
        (edge, outer_ward)
    };
    assert_eq!(
        flood(false),
        (true, true),
        "open: the edge and the outer ward"
    );
    assert_eq!(flood(true), (false, true), "the outer gate shut");
}

/// Done-when 3: over the hills' whole castle on its site's ground (the fill under the outer
/// wall), a six-way flood of solid voxels from the box's bottom reaches every castle voxel:
/// the machicolations, the loggia, the sails and the fronds are all held.
#[test]
#[ignore = "soak"]
fn no_fortress_voxel_floats() {
    let (lo, hi) = (CRUSADER_LO, CRUSADER_HI);
    let size = [0, 1, 2].map(|k| (hi[k] - lo[k]) as usize);
    let total = size.iter().product::<usize>();
    let index = |p: [i32; 3]| {
        let [x, y, z] = [0, 1, 2].map(|k| (p[k] - lo[k]) as usize);
        x + size[0] * (y + size[1] * z)
    };
    let mut kind = vec![0u8; total];
    let file = castle::fortress_vox_tiles_where(Fortress::Crusader, 8, |_| true);
    for p in file.placements() {
        let m = &file.models[p.model];
        let c = p.min_corner(m.size).0;
        for v in &m.voxels {
            let q = [0, 1, 2].map(|k| c[k] + i32::from(v[k]));
            kind[index(q)] = v[3];
        }
    }
    drop(file);
    let mut held = vec![false; total];
    let mut castle_voxels = 0u64;
    for w in lo[2]..hi[2] {
        for v in lo[1]..hi[1] {
            for u in lo[0]..hi[0] {
                let i = index([u, v, w]);
                held[i] = solid([u, v, w], kind[i]);
                castle_voxels += u64::from(kind[i] != 0 && kind[i] != EXPLICIT_AIR);
            }
        }
    }
    drop(kind);
    let mut seen = vec![false; total];
    let mut stack: Vec<[i32; 3]> = Vec::new();
    for v in lo[1]..hi[1] {
        for u in lo[0]..hi[0] {
            stack.push([u, v, lo[2]]);
        }
    }
    let mut reached = 0u64;
    while let Some(p) = stack.pop() {
        if (0..3).any(|k| !(lo[k]..hi[k]).contains(&p[k])) {
            continue;
        }
        let i = index(p);
        if seen[i] || !held[i] {
            continue;
        }
        seen[i] = true;
        reached += 1;
        let [u, v, w] = p;
        stack.extend([
            [u + 1, v, w],
            [u - 1, v, w],
            [u, v + 1, w],
            [u, v - 1, w],
            [u, v, w + 1],
            [u, v, w - 1],
        ]);
    }
    let solid_total = held.iter().filter(|&&s| s).count() as u64;
    println!("fortress: {castle_voxels} castle voxels, {solid_total} solid, {reached} held");
    // The first floating voxel in each 64-voxel cell, up to 16 cells.
    let mut floating: Vec<[i32; 3]> = Vec::new();
    for i in (0..total).filter(|&i| held[i] && !seen[i]) {
        let x = i % size[0];
        let y = (i / size[0]) % size[1];
        let z = i / (size[0] * size[1]);
        let p = [x as i32 + lo[0], y as i32 + lo[1], z as i32 + lo[2]];
        let cell = |q: [i32; 3]| q.map(|c| c.div_euclid(64));
        if floating.len() < 16 && floating.iter().all(|&f| cell(f) != cell(p)) {
            floating.push(p);
        }
    }
    assert_eq!(reached, solid_total, "floating, the first: {floating:?}");
}

/// Every shot of the hills' castle has its eye in air with at least 10 voxels of air along
/// each axis both ways, on the site's ground.
#[test]
fn every_hills_shot_has_room_around_its_eye() {
    let site = castle::Site::hills(|_, _| 0);
    for shot in castle::CastleShot::ALL
        .into_iter()
        .filter(|s| s.on(Fortress::Crusader))
    {
        let (eye, _, _) = shot.pose_on(&site);
        let l = [0, 1, 2].map(|k| eye[k] - site.origin[k]);
        let (lo, hi) = (l.map(|c| c - 10), l.map(|c| c + 11));
        let idx = castle::indices_in(Fortress::Crusader, lo, hi);
        for (k, &i) in idx.iter().enumerate() {
            let p = [k % 21, (k / 21) % 21, k / 441].map(|c| c as i32);
            let off = [0, 1, 2].map(|a| p[a] - 10);
            let on_axis = off.iter().filter(|&&o| o != 0).count() <= 1;
            let q = [0, 1, 2].map(|a| lo[a] + p[a]);
            assert!(!on_axis || !solid(q, i), "{shot:?}: {q:?} by the eye {l:?}");
        }
    }
}
