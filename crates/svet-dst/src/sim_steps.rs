//! The walker: a character controller moved one tick per [`crate::Step::Move`] on the server's
//! world, checked after every move and replayed at the end of the run.
//!
//! After a move the body overlaps solid exactly when the move reports it embedded (it started
//! the tick inside solid with no free pose in reach, and moved nothing); a move that is not
//! embedded ends clear. At the end a second controller replays the same moves on a fresh copy
//! of the generated world, applying before each move the op log entries the live walker had
//! seen, and must reach the same [`CharacterState`] at every move.

use std::sync::Arc;
use svet_sim::{CharacterController, CharacterState, ControllerSettings, MoveInput, overlaps};
use svet_world::{FIXED_ONE, OpLog, PrefabRegistry, World};

use crate::report::Invariant;
use crate::scenario::CAVITY;
use crate::world_steps::Start;

/// A 0.6 m by 1.8 m cylinder that steps 0.4 m, climbs ledges up to 1.2 m and jumps about
/// 0.6 m, at 60 ticks a second (the fly-through's walk mode).
pub const PARAMS: ControllerSettings = ControllerSettings {
    radius: 768,
    height: 4608,
    step_height: 1024,
    climb_height: 3072,
    climb_speed: 64,
    gravity: -8,
    max_fall: 1024,
    jump_speed: 160,
    ground_probe: 2,
};

/// The walker's start: the middle of the start cavity's floor, in fixed point.
pub const START_FOOT: [i64; 3] = [0, 0, CAVITY.0[2] as i64 * FIXED_ONE];

/// One move the live walker made: the op log length it saw, its input, and its state after.
#[derive(Clone, Copy, Debug)]
struct Move {
    step: usize,
    ops: usize,
    input: MoveInput,
    after: CharacterState,
}

/// The live walker and the moves it made.
pub struct Walker {
    controller: CharacterController,
    /// The walker's current state.
    pub state: CharacterState,
    moves: Vec<Move>,
}

impl Default for Walker {
    fn default() -> Self {
        Self {
            controller: CharacterController::new(PARAMS),
            state: CharacterState::new(svet_world::Fixed3(START_FOOT)),
            moves: Vec::new(),
        }
    }
}

/// A foot in voxels, exact to 1/256, as a step line prints it.
fn foot(s: &CharacterState) -> String {
    let [x, y, z] = s.foot.0.map(crate::scenario::Voxels);
    format!("({x}, {y}, {z})")
}

impl Walker {
    /// Moves the walker one tick on `world`, whose op log holds `ops` entries (ops and
    /// boundaries), as step `step`;
    /// checks the overlap against the result's `embedded`.
    pub fn step(
        &mut self,
        world: &World,
        input: &MoveInput,
        step: usize,
        ops: usize,
    ) -> Result<String, (Invariant, String)> {
        let r = self.controller.tick(world, &mut self.state, input);
        let over = overlaps(world, &self.controller.body(self.state.foot.0));
        if over != r.embedded {
            let d = format!(
                "the walker at {} overlaps solid: {over}, the move reports embedded: {}",
                foot(&self.state),
                r.embedded
            );
            return Err((Invariant::Walker, d));
        }
        self.moves.push(Move {
            step,
            ops,
            input: *input,
            after: self.state,
        });
        Ok(format!(
            "foot {} grounded {} embedded {}",
            foot(&self.state),
            self.state.grounded,
            r.embedded
        ))
    }

    /// Replays the moves on a fresh copy of `start`'s world, applying `log`'s ops (stamps
    /// resolved in `prefabs`) up to the entry count each move saw; a move whose replayed state
    /// differs fails at its step.
    pub fn check_replay(
        &self,
        start: &Start,
        log: &OpLog,
        prefabs: &PrefabRegistry,
    ) -> Result<(), (usize, (Invariant, String))> {
        let (mut writer, _) = start.world().into_writer();
        let world = Arc::clone(writer.world());
        let mut state = CharacterState::new(svet_world::Fixed3(START_FOOT));
        let mut applied = 0;
        for (k, m) in self.moves.iter().enumerate() {
            for e in &log.entries()[applied..m.ops] {
                if let Some(op) = e.op() {
                    // A logged op applied on the server; its result is the replay check's.
                    let _ = op.apply(&mut writer, prefabs);
                }
            }
            applied = m.ops;
            self.controller.tick(&world, &mut state, &m.input);
            if state != m.after {
                let d = format!(
                    "move {k} replays to {} vz {} grounded {}, live {} vz {} grounded {}",
                    foot(&state),
                    state.vz,
                    state.grounded,
                    foot(&m.after),
                    m.after.vz,
                    m.after.grounded
                );
                return Err((m.step, (Invariant::Walker, d)));
            }
        }
        Ok(())
    }

    /// The state after every move, for the run's summary: the foot, the vertical speed (each
    /// little-endian), whether grounded and whether climbing.
    pub fn write_states(&self, out: &mut Vec<u8>) {
        for m in &self.moves {
            let s = &m.after;
            for v in s.foot.0.iter().chain([&s.vz]) {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.push(u8::from(s.grounded) | u8::from(s.is_climbing()) << 1);
        }
    }

    /// Moves made so far.
    pub fn moves(&self) -> usize {
        self.moves.len()
    }
}
