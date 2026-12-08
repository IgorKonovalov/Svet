//! The walker: it walks to a wall and stands on the floor, is lifted out of a fill under its
//! feet, is reported embedded inside a fill it cannot leave, and a replay over a world that
//! differs from the one it walked fails at the move.

use svet_dst::sim_steps::{START_FOOT, Walker};
use svet_dst::{Invariant, Start, run_scenario, scenario_text};
use svet_sim::MoveInput;
use svet_world::{EditOp, FIXED_ONE, Fixed3, Mode, OpLog};

/// Seed 0's world, a rock block of 48 x 48 x 36 voxels around the origin, and the walker's
/// 40 x 40 x 30 voxel cavity carved out of it, its floor at `z = -15`, where the walker starts.
const ROOM: &str = "seed 0x0\nworld noise seed 0xe220a8397b1dcdaf\nnet\n\
                    submit edit box -24 -24 -16 24 24 20 fill 1\n\
                    submit edit box -20 -20 -15 20 20 15 carve\n\
                    tick\n";

/// The move lines' feet in fixed units, and whether each was embedded.
fn walk(extra: &str) -> Vec<([i64; 3], bool, bool)> {
    let sc = scenario_text::parse(&format!("{ROOM}{extra}")).unwrap();
    let mut out = Vec::new();
    run_scenario(&sc, &mut |l| {
        if let Some((_, rest)) = l.split_once(" -> foot (") {
            let (xyz, flags) = rest.split_once(") grounded ").unwrap();
            let v: Vec<i64> = xyz
                .split(", ")
                .map(|c| {
                    let f: f64 = c.parse().unwrap();
                    (f * 256.0) as i64
                })
                .collect();
            let (g, e) = flags.split_once(" embedded ").unwrap();
            out.push(([v[0], v[1], v[2]], g == "true", e == "true"));
        }
    })
    .unwrap_or_else(|f| panic!("{f}"));
    out
}

#[test]
fn the_walker_walks_to_the_wall_on_the_floor() {
    let feet = walk(&"move 128 0\n".repeat(48));
    assert_eq!(feet.len(), 48);
    let (last, grounded, embedded) = feet[47];
    // The wall's face is at x = 20 voxels; the body's radius is 3 voxels.
    assert_eq!(last, [17 * FIXED_ONE, 0, -15 * FIXED_ONE]);
    assert!(grounded && !embedded);
    assert!(feet.iter().all(|f| !f.2 && f.0[2] == -15 * FIXED_ONE));
}

#[test]
fn a_fill_under_the_feet_lifts_the_walker() {
    let feet = walk("move 0 0\nsubmit edit box -4 -4 -15 4 4 -13 fill 3\ntick\nmove 0 0\n");
    assert_eq!(feet[0], ([0, 0, -15 * FIXED_ONE], true, false));
    assert_eq!(feet[1].0, [0, 0, -13 * FIXED_ONE]);
    assert!(!feet[1].2);
}

#[test]
fn a_fill_of_the_whole_room_embeds_the_walker() {
    let feet = walk("submit edit box -20 -20 -15 20 20 15 fill 2\ntick\nmove 64 0\nmove 0 0\n");
    assert_eq!(feet.len(), 2);
    for (foot, _, embedded) in feet {
        assert_eq!(foot, START_FOOT);
        assert!(embedded);
    }
}

#[test]
fn a_replay_over_a_different_world_fails_at_its_move() {
    let start = Start::new(svet_dst::WorldSpec {
        noise_seed: 0xe220_a839_7b1d_cdaf,
    });
    let (mut writer, _residency) = start.world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let corner = |v: [i64; 3]| Fixed3(v.map(|c| c * FIXED_ONE));
    for (lo, hi, mode) in [
        ([-24, -24, -16], [24, 24, 20], Mode::Fill(1)),
        ([-20, -20, -15], [20, 20, 15], Mode::Carve),
    ] {
        writer
            .apply(&EditOp::box_(corner(lo), corner(hi), mode))
            .unwrap();
    }
    let mut w = Walker::default();
    let still = MoveInput::default();
    for step in [7, 8] {
        w.step(&world, &still, step, 0).unwrap();
    }
    let (step, (inv, detail)) = w
        .check_replay(&start, &OpLog::new(), start.registry().0)
        .expect_err("the replay's world lacks the room");
    assert_eq!((step, inv), (7, Invariant::Walker), "{detail}");
    assert!(detail.starts_with("move 0 replays to "), "{detail}");
}
