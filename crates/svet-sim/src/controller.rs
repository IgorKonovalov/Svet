//! A character controller composed of sweeps in a fixed per-tick order (ADR-0005).
//!
//! One tick: when the body starts it overlapping solid (an edit filled into it), a lift to
//! the first free pose of a fixed candidate sequence; then a horizontal move by the wish vector, with a step attempt and up to two slides
//! when a wall blocks it, and a probe for a climbable ledge when it stays blocked or, with
//! climb held, when it ran into a wall within 60 degrees of head-on; then a vertical move
//! under gravity. Every parameter is in fixed units per tick; the caller owns the tick rate.
//! A slope is a staircase of voxels and is climbed as steps.

use svet_world::{FIXED_ONE, Fixed3, World};

use crate::body::{Body, Boxes, Contact, LiquidContact, liquid_submergence};
use crate::sweep::{Sweep, bounded, overlaps_in, sweep_in, sweep_region};
use std::cell::RefCell;
use svet_world::fixed::isqrt;

/// Contacts a [`MoveResult`] keeps.
pub const MAX_CONTACTS: usize = 4;

/// Largest horizontal wish component accepted in a single controller tick: one chunk (64 voxels)
/// per tick, keeping the tick's box scan O(1) and all `i128` slide/climb products within bounds.
const MAX_WISH: i64 = 64 * FIXED_ONE;

/// Body size and motion limits, in fixed units (1/256 voxel) and fixed units per tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ControllerSettings {
    /// The body's radius.
    pub radius: i64,
    /// The body's height.
    pub height: i64,
    /// The highest rise a horizontal move climbs without stopping.
    pub step_height: i64,
    /// The highest ledge, above the foot, a climb reaches.
    pub climb_height: i64,
    /// Rise per tick while climbing.
    pub climb_speed: i64,
    /// Added to the vertical speed every airborne tick; negative.
    pub gravity: i64,
    /// The fastest fall, as a positive speed.
    pub max_fall: i64,
    /// The upward speed a jump starts with.
    pub jump_speed: i64,
    /// A downward sweep this long that hits a floor makes the body grounded.
    pub ground_probe: i64,
}

impl Default for ControllerSettings {
    /// A person at 10 cm voxels: a 0.3 m radius, 1.8 m tall, stepping 0.4 m and climbing
    /// 1.2 m ledges, the `walk` example's body.
    fn default() -> Self {
        Self {
            radius: 3 * FIXED_ONE,
            height: 18 * FIXED_ONE,
            step_height: 4 * FIXED_ONE,
            climb_height: 12 * FIXED_ONE,
            climb_speed: 64,
            gravity: -8,
            max_fall: 4 * FIXED_ONE,
            jump_speed: 160,
            ground_probe: 2,
        }
    }
}

/// One tick's input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct MoveInput {
    /// Horizontal motion wanted this tick, in fixed units.
    pub wish: [i64; 2],
    /// Jump this tick, if grounded.
    pub jump: bool,
    /// Held to climb a ledge the body is blocked by, and to keep climbing it.
    pub climb: bool,
}

/// A body's motion state between ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CharacterState {
    /// The centre of the body's base, in fixed point.
    pub foot: Fixed3,
    /// Vertical speed, fixed units per tick, up positive.
    pub vz: i64,
    /// Standing on a floor, as the last tick's ground probe found.
    pub grounded: bool,
    climbing: Option<Climb>,
    liquid_depth: i64,
    liquid_surface: Option<i64>,
}

/// A ledge climb in progress: rise to `clear_z` (high enough to clear any parapet lip), move
/// `dir` onto the ledge, then drop down to `landing_z` if `clear_z` rose above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Climb {
    clear_z: i64,
    landing_z: i64,
    dir: [i64; 2],
}

impl CharacterState {
    /// At rest at `foot`, not yet grounded (the first tick's probe decides), not climbing.
    pub fn new(foot: Fixed3) -> Self {
        Self {
            foot,
            vz: 0,
            grounded: false,
            climbing: None,
            liquid_depth: 0,
            liquid_surface: None,
        }
    }

    /// Whether a ledge climb is under way.
    pub fn is_climbing(&self) -> bool {
        self.climbing.is_some()
    }

    /// Whether the body overlaps `MaterialFlags::LIQUID` as of the last completed tick.
    pub fn in_liquid(&self) -> bool {
        self.liquid_depth > 0
    }

    /// Submerged height of the body in `1/256`-voxel fixed-point units (`0` when dry).
    pub fn liquid_depth(&self) -> i64 {
        self.liquid_depth
    }

    /// Local liquid surface elevation `Z` in `1/256`-voxel fixed-point units when [`Self::in_liquid`].
    pub fn liquid_surface_z(&self) -> Option<i64> {
        self.liquid_surface
    }
}

/// What one tick did.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MoveResult {
    /// The foot's displacement over the tick, in fixed units.
    pub moved: Fixed3,
    /// Grounded at the end of the tick.
    pub grounded: bool,
    /// The horizontal move stayed blocked by a wall after the step attempt and the slides.
    pub blocked: bool,
    /// The horizontal move stepped up onto a rise of more than zero and at most `step_height`.
    pub stepped: bool,
    /// A ledge climb finished this tick, with the body moved onto the ledge.
    pub climbed: bool,
    /// Where the foot would land climbing the ledge the body is blocked by, or, with `climb`
    /// held, the ledge whose wall the wish ran into within 60 degrees of head-on: a floor
    /// within `(step_height, climb_height]` above the foot.
    pub climb_available: Option<Fixed3>,
    /// The first [`MAX_CONTACTS`] contacts of the tick's sweeps, in sweep order.
    pub contacts: Vec<Contact>,
    /// The impact speed on the tick the body comes to rest on a floor while falling.
    pub landed: Option<i64>,
    /// The offset the controller lifted the body by before sweeping, zero when none.
    pub lifted: Fixed3,
    /// The body overlapped solid at the start and no free pose was within reach; the tick
    /// moved nothing.
    pub embedded: bool,
    /// Submerged height of the body at the end of the tick in `1/256`-voxel units (`0` when dry).
    pub liquid_depth: i64,
    /// True on a tick where the body crossed from dry air into `MaterialFlags::LIQUID`.
    pub entered_liquid: bool,
    /// True on a tick where the body exited `MaterialFlags::LIQUID` into dry air.
    pub exited_liquid: bool,
}

impl MoveResult {
    fn touch(&mut self, c: Option<Contact>) {
        if let Some(c) = c
            && self.contacts.len() < MAX_CONTACTS
        {
            self.contacts.push(c);
        }
    }
}

fn add(a: [i64; 3], b: Fixed3) -> [i64; 3] {
    [
        a[0].saturating_add(b.0[0]),
        a[1].saturating_add(b.0[1]),
        a[2].saturating_add(b.0[2]),
    ]
}

/// `w - n (w . n) / |n|²` over the horizontal components of `n`, in `i128`, each component
/// rounded toward the side `n` points to (up where `n_k > 0`, down where `n_k < 0`), so the
/// result never points into the wall: `p . n >= 0`. Rounded toward zero instead, `p . n` takes
/// the sign of `w . n`, which is negative for a wish into the wall, and on an oblique wall the
/// slide closed on the very edge it touched and the sweep stopped it at once. Zero when `n`
/// has no horizontal part.
fn project_on_wall(w: [i64; 2], n: [i64; 3]) -> [i64; 2] {
    let (n, w) = ([n[0], n[1]].map(i128::from), w.map(i128::from));
    let nn = n[0] * n[0] + n[1] * n[1];
    if nn == 0 {
        return [0, 0];
    }
    let dot = w[0] * n[0] + w[1] * n[1];
    [0, 1].map(|k| {
        let q = n[k] * dot;
        // `w_k - q / nn`, rounded up where `n_k > 0` (the quotient rounded down) and down
        // where `n_k < 0` (the quotient rounded up).
        let s = if n[k] > 0 {
            q.div_euclid(nn)
        } else {
            -(-q).div_euclid(nn)
        };
        (w[k] - s) as i64
    })
}

/// Whether `w` runs into the wall whose contact normal is `n` within 60 degrees of head-on:
/// `w . n < 0` and `4 (w . n)² >= |w|² |n|²` (the cosine is at least one half), in `i128`.
fn faces(w: [i64; 2], n: [i64; 3]) -> bool {
    let (w, n) = (w.map(i128::from), [n[0], n[1]].map(i128::from));
    let dot = w[0] * n[0] + w[1] * n[1];
    dot < 0 && 4 * dot * dot >= (w[0] * w[0] + w[1] * w[1]) * (n[0] * n[0] + n[1] * n[1])
}

/// Scales horizontal `wish` by submergence-proportional hydrodynamic wading drag in integer
/// `1/1024` units (`100 %` dry down to `~45 %` fully submerged, ADR-0135 / Plan 0184 Phase 3).
fn damp_liquid_wish(wish: [i64; 2], submerged: i64, height: i64) -> [i64; 2] {
    let h = i128::from(height.max(1));
    let sub = i128::from(submerged.clamp(0, height.max(1)));
    let factor_1024 = (1024 - (564 * sub) / h).clamp(460, 1024);
    wish.map(|w| {
        if w == 0 {
            0
        } else {
            let scaled = ((i128::from(w) * factor_1024) / 1024) as i64;
            if scaled == 0 { w.signum() } else { scaled }
        }
    })
}

/// Whether a sweep stopped on a floor contact.
fn on_floor(s: &Sweep) -> bool {
    s.contact.is_some_and(|c| c.is_floor())
}

thread_local! {
    /// The solid boxes of the tick running on this thread.
    static BOXES: RefCell<Boxes> = const { RefCell::new(Boxes::new()) };
}

/// A tick's world queries, over the boxes it collected.
struct Query<'a> {
    world: &'a World,
    boxes: &'a mut Boxes,
}

impl Query<'_> {
    fn sweep(&mut self, body: &Body, delta: Fixed3) -> Sweep {
        let delta = bounded(delta);
        let (lo, hi) = sweep_region(body, delta);
        sweep_in(self.boxes.select(self.world, lo, hi), body, delta)
    }

    fn overlaps(&mut self, body: &Body) -> bool {
        let (lo, hi) = sweep_region(body, Fixed3::default());
        overlaps_in(self.boxes.select(self.world, lo, hi), body)
    }
}

/// The depenetration candidates in their fixed order: up by 1 voxel at a time to `up_to`,
/// then for each distance `d` from 1 voxel to `around_to` in voxel steps, `+x, -x, +y, -y,
/// +z, -z` scaled by `d`.
pub(crate) fn depenetration_offsets(up_to: i64, around_to: i64) -> impl Iterator<Item = [i64; 3]> {
    let up = (1..)
        .map(|k| k * FIXED_ONE)
        .take_while(move |&d| d <= up_to)
        .map(|d| [0, 0, d]);
    let around = (1..)
        .map(|k| k * FIXED_ONE)
        .take_while(move |&d| d <= around_to)
        .flat_map(|d| {
            [
                [d, 0, 0],
                [-d, 0, 0],
                [0, d, 0],
                [0, -d, 0],
                [0, 0, d],
                [0, 0, -d],
            ]
        });
    up.chain(around)
}

/// Moves a body through a world, one tick at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CharacterController {
    /// The body size and motion limits.
    pub params: ControllerSettings,
}

impl CharacterController {
    /// A controller with these settings.
    pub fn new(params: ControllerSettings) -> Self {
        Self { params }
    }

    /// The body with its foot at `foot`.
    pub fn body(&self, foot: [i64; 3]) -> Body {
        Body {
            foot: Fixed3(foot),
            radius: self.params.radius,
            height: self.params.height,
        }
    }

    /// Whether a downward sweep of `ground_probe` from `foot` hits a floor.
    fn probe_floor(&self, q: &mut Query<'_>, foot: [i64; 3]) -> bool {
        let s = q.sweep(&self.body(foot), Fixed3([0, 0, -self.params.ground_probe]));
        s.contact.is_some_and(|c| c.is_floor())
    }

    /// Whether a downward sweep that ended at `foot` ends on a floor: it stopped on a floor
    /// contact, or it spent its delta and the ground probe from there hits one (a sweep that
    /// spends its delta reports no contact even when it ends touching, and a fall can end
    /// exactly on the floor).
    fn lands_on_floor(&self, q: &mut Query<'_>, s: &Sweep, foot: [i64; 3]) -> bool {
        match s.contact {
            Some(c) => c.is_floor(),
            None => self.probe_floor(q, foot),
        }
    }

    /// Sweep up by `step_height` (fully), forward by `rem` (more than zero), down by
    /// `step_height`; the landing foot when that ends on a floor at most `step_height` up,
    /// which may be no rise at all.
    fn step_attempt(&self, q: &mut Query<'_>, foot: [i64; 3], rem: [i64; 2]) -> Option<[i64; 3]> {
        let h = self.params.step_height;
        let up = q.sweep(&self.body(foot), Fixed3([0, 0, h]));
        if up.moved != Fixed3([0, 0, h]) {
            return None;
        }
        let f1 = add(foot, up.moved);
        let fw = q.sweep(&self.body(f1), Fixed3([rem[0], rem[1], 0]));
        if fw.moved == Fixed3::default() {
            return None;
        }
        let f2 = add(f1, fw.moved);
        let down = q.sweep(&self.body(f2), Fixed3([0, 0, -h]));
        let f3 = add(f2, down.moved);
        (on_floor(&down) && f3[2] - foot[2] <= h).then_some(f3)
    }

    /// `radius` units horizontally into the wall whose contact normal is `n`.
    fn wall_direction(&self, n: [i64; 3]) -> [i64; 2] {
        let (x, y) = (i128::from(n[0]), i128::from(n[1]));
        let len = isqrt((x * x + y * y) as u128) as i128;
        if len == 0 {
            return [0, 0];
        }
        let r = i128::from(self.params.radius);
        [(-x * r / len) as i64, (-y * r / len) as i64]
    }

    /// Sweep a copy up by `climb_height` or until a ceiling stops it (it must rise more than
    /// `step_height`), into the wall by `radius` (fully), and down by as much as it rose; the
    /// landing foot and clearance height when that ends on a floor risen by more than
    /// `step_height` and at most `climb_height`. The rise is not required to be the full
    /// `climb_height`: a ledge under a ceiling closer than `height + climb_height` above the
    /// foot is climbable when the body fits over it. When a parapet lip blocks moving forward at
    /// `f3[2]`, `clear_z` is `f1[2]` so the body rises over the lip before stepping forward.
    fn climb_probe(
        &self,
        q: &mut Query<'_>,
        foot: [i64; 3],
        dir: [i64; 2],
    ) -> Option<([i64; 3], i64)> {
        let p = &self.params;
        let up = q.sweep(&self.body(foot), Fixed3([0, 0, p.climb_height]));
        let rose = up.moved.0[2];
        if rose <= p.step_height {
            return None;
        }
        let f1 = add(foot, up.moved);
        let fw_delta = Fixed3([dir[0], dir[1], 0]);
        let fw = q.sweep(&self.body(f1), fw_delta);
        if fw.moved != fw_delta || dir == [0, 0] {
            return None;
        }
        let f2 = add(f1, fw.moved);
        let down = q.sweep(&self.body(f2), Fixed3([0, 0, -rose]));
        let f3 = add(f2, down.moved);
        let rise = f3[2] - foot[2];
        if !(on_floor(&down) && rise > p.step_height && rise <= p.climb_height) {
            return None;
        }
        let clear_z = if f3[2] < f1[2] {
            let fw_low = q.sweep(&self.body([foot[0], foot[1], f3[2]]), fw_delta);
            if fw_low.moved == fw_delta {
                f3[2]
            } else {
                f1[2]
            }
        } else {
            f3[2]
        };
        Some((f3, clear_z))
    }

    /// The first offset from `foot` at which the body overlaps nothing, in a fixed order: up
    /// by 1 voxel at a time to `step_height`, then for each distance `d` from 1 voxel to
    /// `climb_height` in voxel steps, `+x, -x, +y, -y, +z, -z` scaled by `d`. `None` when no
    /// candidate is free. The result depends on the world and the body alone.
    fn depenetrate(&self, q: &mut Query<'_>, foot: [i64; 3]) -> Option<[i64; 3]> {
        let p = &self.params;
        depenetration_offsets(p.step_height, p.climb_height)
            .find(|off| !q.overlaps(&self.body([0, 1, 2].map(|k| foot[k] + off[k]))))
    }

    /// Advances `state` by one tick of `input` and reports what happened.
    ///
    /// A body that starts the tick overlapping solid is first moved by [`Self::depenetrate`]'s
    /// offset, reported in `lifted`; when no candidate is free it stays, `embedded` is set and
    /// the tick does nothing else. The order is then fixed: a climb in progress (released `climb` ends it first); else the
    /// horizontal move, which may start a climb and run its first rise; then, unless the body
    /// is still climbing, the vertical move. A climbing tick takes no horizontal input and no
    /// gravity.
    ///
    /// The tick collects the world's solid boxes once, over the region its usual sweeps stay
    /// inside ([`Self::reach`]), into a scratch list kept per thread, and every sweep and
    /// overlap test reads them there. A sweep reaching past that region collects again over
    /// the smallest region holding both; either way each reads the boxes [`crate::sweep`]
    /// would.
    pub fn tick(&self, world: &World, state: &mut CharacterState, input: &MoveInput) -> MoveResult {
        let input = MoveInput {
            wish: input.wish.map(|w| w.clamp(-MAX_WISH, MAX_WISH)),
            ..*input
        };
        BOXES.with(|boxes| {
            let mut boxes = boxes.borrow_mut();
            let (lo, hi) = self.reach(state, &input);
            boxes.collect(world, lo, hi);
            let mut q = Query {
                world,
                boxes: &mut boxes,
            };
            self.tick_in(&mut q, state, &input)
        })
    }

    /// Solid-box collections the ticks on this thread have made so far, for tests.
    #[doc(hidden)]
    pub fn box_collections() -> u64 {
        BOXES.with(|b| b.borrow().collections)
    }

    /// The region the usual sweeps of a tick from `state` under `input` stay inside: the
    /// body's box at the foot, widened on each horizontal side by the wish (both components),
    /// up by the vertical speed when rising or `jump_speed` when the input jumps, down by
    /// `ground_probe`, the falling speed and the gravity; one unit more each way. A step, a
    /// slide, a climb or a depenetration reaches further and collects again
    /// ([`Boxes::cover`]).
    fn reach(&self, state: &CharacterState, input: &MoveInput) -> ([i64; 3], [i64; 3]) {
        let p = &self.params;
        let f = state.foot.0;
        let sum = |xs: &[i64]| xs.iter().fold(0i64, |a, &x| a.saturating_add(x.max(0)));
        let rising = if input.jump {
            p.jump_speed.max(state.vz)
        } else {
            state.vz
        };
        let side = sum(&[
            p.radius,
            input.wish[0].saturating_abs(),
            input.wish[1].saturating_abs(),
            1,
        ]);
        let up = sum(&[p.height, rising, 1]);
        let down = sum(&[
            p.ground_probe,
            state.vz.saturating_neg(),
            p.gravity.saturating_abs(),
            1,
        ]);
        let lo = [
            f[0].saturating_sub(side),
            f[1].saturating_sub(side),
            f[2].saturating_sub(down),
        ];
        let hi = [
            f[0].saturating_add(side),
            f[1].saturating_add(side),
            f[2].saturating_add(up),
        ];
        (lo, hi)
    }

    fn tick_in(
        &self,
        q: &mut Query<'_>,
        state: &mut CharacterState,
        input: &MoveInput,
    ) -> MoveResult {
        let mut r = MoveResult::default();
        let was_in_liquid = state.in_liquid();
        let start = state.foot.0;
        let mut foot = start;
        if q.overlaps(&self.body(foot)) {
            let Some(off) = self.depenetrate(q, foot) else {
                r.embedded = true;
                r.grounded = state.grounded;
                r.liquid_depth = state.liquid_depth;
                return r;
            };
            r.lifted = Fixed3(off);
            foot = [0, 1, 2].map(|k| foot[k] + off[k]);
        }
        let start_liq = liquid_submergence(q.world, &self.body(foot));
        let eff_input = match start_liq {
            Some(liq) if input.wish != [0, 0] => MoveInput {
                wish: damp_liquid_wish(input.wish, liq.submerged, self.params.height),
                ..*input
            },
            _ => *input,
        };
        if state.climbing.is_some() && !eff_input.climb {
            state.climbing = None;
        }
        if state.climbing.is_some() {
            self.climb(q, state, &mut foot, &mut r);
        } else if eff_input.wish != [0, 0] {
            self.horizontal(q, state, &mut foot, &eff_input, start_liq.is_some(), &mut r);
        }
        if state.climbing.is_none() {
            let mid_liq = if foot != start || start_liq.is_some() {
                liquid_submergence(q.world, &self.body(foot))
            } else {
                None
            };
            match mid_liq {
                Some(liq) => self.vertical_liquid(q, state, &mut foot, &eff_input, liq, &mut r),
                None => self.vertical(q, state, &mut foot, &eff_input, &mut r),
            }
        }
        let end_liq = if start_liq.is_some() || was_in_liquid || foot != start {
            liquid_submergence(q.world, &self.body(foot))
        } else {
            None
        };
        match end_liq {
            Some(liq) => {
                state.liquid_depth = liq.submerged;
                state.liquid_surface = Some(liq.z_surf);
                r.liquid_depth = liq.submerged;
                r.entered_liquid = !was_in_liquid;
            }
            None => {
                state.liquid_depth = 0;
                state.liquid_surface = None;
                r.liquid_depth = 0;
                r.exited_liquid = was_in_liquid;
            }
        }
        state.foot = Fixed3(foot);
        r.grounded = state.grounded;
        r.moved = Fixed3([0, 1, 2].map(|k| foot[k] - start[k]));
        r
    }

    fn horizontal(
        &self,
        q: &mut Query<'_>,
        state: &mut CharacterState,
        foot: &mut [i64; 3],
        input: &MoveInput,
        in_liquid: bool,
        r: &mut MoveResult,
    ) {
        let wish = input.wish;
        let s = q.sweep(&self.body(*foot), Fixed3([wish[0], wish[1], 0]));
        r.touch(s.contact);
        *foot = add(*foot, s.moved);
        let mut rem = [wish[0] - s.moved.0[0], wish[1] - s.moved.0[1]];
        let Some(mut wall) = s.contact.filter(|c| c.is_wall()) else {
            return;
        };
        let pushed = wall;
        if rem == [0, 0] {
            return;
        }
        if (state.grounded || in_liquid)
            && let Some(f) = self.step_attempt(q, *foot, rem)
        {
            // A sweep can stop short of a box it does not touch (every component rounds to
            // zero, or the iteration cap); the attempt then lifts, moves and drops back to the
            // same height. That is a plain continuation, not a step.
            r.stepped = f[2] > foot[2];
            *foot = f;
            return;
        }
        for _ in 0..2 {
            let p = project_on_wall(rem, wall.normal);
            if p == [0, 0] {
                break;
            }
            let s = q.sweep(&self.body(*foot), Fixed3([p[0], p[1], 0]));
            r.touch(s.contact);
            *foot = add(*foot, s.moved);
            rem = [p[0] - s.moved.0[0], p[1] - s.moved.0[1]];
            match s.contact {
                Some(c) if c.is_wall() && rem != [0, 0] => wall = c,
                _ => {
                    rem = [0, 0];
                    break;
                }
            }
        }
        r.blocked = rem != [0, 0];
        // A wish that meets a wall obliquely slides along it and is never blocked; with climb
        // held, the wall it ran into is probed when the wish is within 60 degrees of head-on.
        let probe_wall = if r.blocked {
            wall
        } else if input.climb && faces(wish, pushed.normal) {
            pushed
        } else {
            return;
        };
        let dir = self.wall_direction(probe_wall.normal);
        let probe = self.climb_probe(q, *foot, dir);
        r.climb_available = probe.map(|(landing, _)| Fixed3(landing));
        if let Some((landing, clear_z)) = probe
            && input.climb
        {
            state.climbing = Some(Climb {
                clear_z,
                landing_z: landing[2],
                dir,
            });
            self.climb(q, state, foot, r);
        }
    }

    /// One climbing tick: rise by `min(climb_speed, remaining)` to `clear_z`; once there, move
    /// onto the ledge and step down to `landing_z` if `clear_z` rose above it to clear a parapet
    /// lip, then leave the climbing state. A rise cut short by a ceiling ends the climb where it
    /// is.
    fn climb(
        &self,
        q: &mut Query<'_>,
        state: &mut CharacterState,
        foot: &mut [i64; 3],
        r: &mut MoveResult,
    ) {
        let Some(c) = state.climbing else {
            return;
        };
        state.vz = 0;
        state.grounded = false;
        let rise = self.params.climb_speed.min(c.clear_z - foot[2]).max(0);
        let up = q.sweep(&self.body(*foot), Fixed3([0, 0, rise]));
        r.touch(up.contact);
        *foot = add(*foot, up.moved);
        if up.moved.0[2] < rise {
            state.climbing = None;
            return;
        }
        if foot[2] >= c.clear_z {
            let fw_delta = Fixed3([c.dir[0], c.dir[1], 0]);
            let fw = q.sweep(&self.body(*foot), fw_delta);
            r.touch(fw.contact);
            *foot = add(*foot, fw.moved);
            if fw.moved == fw_delta && foot[2] > c.landing_z {
                let down = q.sweep(&self.body(*foot), Fixed3([0, 0, c.landing_z - foot[2]]));
                r.touch(down.contact);
                *foot = add(*foot, down.moved);
            }
            r.climbed = true;
            state.climbing = None;
        }
    }

    fn vertical(
        &self,
        q: &mut Query<'_>,
        state: &mut CharacterState,
        foot: &mut [i64; 3],
        input: &MoveInput,
        r: &mut MoveResult,
    ) {
        let p = &self.params;
        state.grounded = state.vz <= 0 && self.probe_floor(q, *foot);
        if state.grounded && input.jump {
            state.vz = p.jump_speed;
            state.grounded = false;
        } else if state.grounded {
            state.vz = 0;
        } else {
            state.vz = (state.vz + p.gravity).max(-p.max_fall);
        }
        if state.vz == 0 {
            return;
        }
        let s = q.sweep(&self.body(*foot), Fixed3([0, 0, state.vz]));
        r.touch(s.contact);
        *foot = add(*foot, s.moved);
        if state.vz < 0 {
            if self.lands_on_floor(q, &s, *foot) {
                state.grounded = true;
                r.landed = Some(-state.vz);
                state.vz = 0;
            }
        } else if s.contact.is_some_and(|c| c.is_ceiling()) {
            state.vz = 0;
        }
    }

    /// Vertical motion while overlapping `MaterialFlags::LIQUID` (Plan 0184 Phase 3):
    /// shallow wading (`< 1/2` body height) keeps grounded floor contact and jumps with water fall
    /// damping; deeper submergence applies hydrodynamic fall braking, reduced underwater sink
    /// speed, and upward swim lift on `input.jump` up to surface-treading height.
    fn vertical_liquid(
        &self,
        q: &mut Query<'_>,
        state: &mut CharacterState,
        foot: &mut [i64; 3],
        input: &MoveInput,
        liq: LiquidContact,
        r: &mut MoveResult,
    ) {
        let p = &self.params;
        let h = p.height.max(1);
        let deep = liq.submerged * 2 >= h;
        state.grounded = state.vz <= 0 && self.probe_floor(q, *foot);

        if !deep && state.grounded {
            if input.jump {
                state.vz = p.jump_speed;
                state.grounded = false;
            } else {
                state.vz = 0;
            }
        } else if input.jump {
            let tread_sub = if r.blocked { h / 3 } else { h / 2 };
            let below_surface = liq.z_surf - foot[2];
            if below_surface > tread_sub {
                let swim_speed = (p.jump_speed / 2).max(1);
                let swim_accel = (-p.gravity).max(1) * 2;
                let damped = if state.vz < 0 {
                    (state.vz * 3) / 4
                } else {
                    state.vz
                };
                let rem_rise = (below_surface - tread_sub).max(1);
                state.vz = (damped + swim_accel).min(swim_speed).min(rem_rise);
                state.grounded = false;
            } else {
                state.vz = (state.vz / 2).max(0);
            }
        } else if state.grounded {
            state.vz = 0;
        } else {
            let sub = liq.submerged.clamp(0, h);
            let water_grav = (((i128::from(p.gravity) * i128::from(4 * h - 3 * sub))
                / i128::from(4 * h)) as i64)
                .min(-1);
            let drag = ((i128::from(state.vz) * i128::from(sub)) / i128::from(6 * h)) as i64;
            let sink_cap = if deep {
                (p.max_fall / 12).max(1)
            } else {
                p.max_fall
            };
            state.vz = (state.vz - drag + water_grav).max(-sink_cap);
        }

        if state.vz == 0 {
            return;
        }
        let s = q.sweep(&self.body(*foot), Fixed3([0, 0, state.vz]));
        r.touch(s.contact);
        *foot = add(*foot, s.moved);
        if state.vz < 0 {
            if self.lands_on_floor(q, &s, *foot) {
                state.grounded = true;
                r.landed = Some(-state.vz);
                state.vz = 0;
            }
        } else if s.contact.is_some_and(|c| c.is_ceiling()) {
            state.vz = 0;
        }
    }
}
