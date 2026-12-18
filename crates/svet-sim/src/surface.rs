//! The surface mover: a kinematic sphere attached to the surface it touches (ADR-0062).
//!
//! A body is a sphere with an integer contact normal `n` (pointing from solid toward air) and
//! a forward `f` in the tangent plane, both kept at length [`DIR_ONE`]. One tick, in a fixed
//! order:
//!
//! 1. `f` is turned about `n` by the input's heading step, projected onto the tangent plane
//!    and renormalised.
//! 2. When attached, a sweep along `f` by the speed. A contact that stops it short with a
//!    normal other than `n` is a **concave** edge: its normal becomes `n`, and `f` is carried
//!    across by the shortest arc from the old normal to the new one. What is left of the speed
//!    is swept again along the forward, up to [`MAX_MOVE_SWEEPS`] sweeps a tick, from the
//!    body lifted [`SLIDE_LIFT`] off the contact (where that overlaps nothing) and with the
//!    part of it into each contact met this tick taken off (the slide): a body grazing a
//!    voxel's edge or corner, or in a crease between two surfaces, moves along them rather
//!    than stopping against them.
//! 3. When attached, a sweep along `-n` by the attach reach. A contact snaps the centre to it
//!    and its normal becomes `n` (a **convex** edge when that differs from the tick's starting
//!    normal and step 2 met nothing); no contact detaches the body and leaves the centre where
//!    step 2 put it.
//! 4. When detached, the vertical speed gains gravity (before the move), clamped to the
//!    fastest fall, and a sweep along it; a contact attaches the body with the contact's
//!    normal and reports the landing speed.
//!
//! An attached tick ends by reading the smoothed normal ([`SurfaceState::smooth_normal`]).
//!
//! A body that starts a tick overlapping solid (an edit filled into it) is first moved to the
//! first free offset of the controller's candidate order, or left where it is and reported
//! embedded. Gravity is the world's `-z`. Every quantity is an integer.

use std::cell::RefCell;

use svet_world::{FIXED_ONE, Fixed3, VoxelCoord, World};

use crate::arc::{DIR_ONE, cross, dot, length, normalize, project, rdiv, rotate, shortest_arc};
use crate::body::{Boxes, Contact, Sphere};
use crate::controller::{MAX_CONTACTS, depenetration_offsets};
use crate::sweep::{Sweep, bounded, overlaps_in, sweep_in, sweep_region};

/// The most sweeps a tick's move along the forward takes (step 2): the first, and one after
/// each contact that stops it short.
pub const MAX_MOVE_SWEEPS: usize = 3;

/// How far a sweep stopped short lifts the body off the contact before the next, in fixed
/// units (1/32 voxel): more than an advance's rounding off its line.
pub const SLIDE_LIFT: i64 = 8;

/// The sphere's size and motion limits, in fixed units (1/256 voxel) and fixed units per tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceSettings {
    /// The sphere's radius.
    pub radius: i64,
    /// How far along `-normal` a tick looks for the surface; past it the body detaches.
    pub attach_reach: i64,
    /// The fastest move a tick takes along the forward.
    pub speed_max: i64,
    /// Added to the vertical speed every detached tick; negative.
    pub gravity: i64,
    /// The fastest fall, as a positive speed.
    pub max_fall: i64,
    /// Read the smoothed normal each attached tick ([`SurfaceState::smooth_normal`]); off,
    /// it is the contact normal.
    pub smooth: bool,
}

impl Default for SurfaceSettings {
    /// A one-voxel sphere that looks 1.5 voxels for its surface, moves up to 4 voxels a tick
    /// and falls up to 4 a tick, reading the contact normal.
    fn default() -> Self {
        Self {
            radius: 256,
            attach_reach: 384,
            speed_max: 1024,
            gravity: -16,
            max_fall: 1024,
            smooth: false,
        }
    }
}

/// Cached `solid_gradient` sample for one contact voxel and world edit/residency stamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct SmoothCache {
    voxel: VoxelCoord,
    half: u32,
    stamp: (usize, usize, usize, u64),
    grad: Option<[i64; 3]>,
}

/// A surface body's motion state between ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceState {
    /// The sphere's centre, in fixed point.
    pub center: Fixed3,
    /// The contact normal, solid toward air, length [`DIR_ONE`] (exact on an axis).
    pub normal: [i64; 3],
    /// The surface's normal smoothed at the body's scale, length [`DIR_ONE`]: the
    /// solid-count gradient ([`World::solid_gradient`]) at the air voxel holding the contact
    /// point pushed half a voxel along the normal, over a cube of half-width `radius / 256`
    /// (at least 1). The contact normal where the gradient is zero, the query is refused or
    /// [`SurfaceSettings::smooth`] is off; kept while detached. For aligning a body's pose; the
    /// motion follows the contact normal.
    pub smooth_normal: [i64; 3],
    /// The direction of motion in the tangent plane, length [`DIR_ONE`].
    pub forward: [i64; 3],
    /// Held to a surface; off, the body falls under gravity.
    pub attached: bool,
    /// Vertical speed while detached, fixed units per tick, up positive.
    pub vz: i64,
    smooth_cache: Option<SmoothCache>,
}

impl SurfaceState {
    /// Attached at `center` with `normal` and `forward` (both normalised here; the forward is
    /// projected onto the tangent plane), at rest.
    pub fn new(center: Fixed3, normal: [i64; 3], forward: [i64; 3]) -> Self {
        let normal = normalize(normal);
        Self {
            center,
            normal,
            smooth_normal: normal,
            forward: tangent(forward, normal),
            attached: true,
            vz: 0,
            smooth_cache: None,
        }
    }
}

/// One tick's input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceInput {
    /// The turn about the normal this tick, as a Q8 `(cos, sin)` pair: `(256, 0)` is straight
    /// on, a positive sine turns counter-clockwise seen from the normal's side.
    pub heading: [i32; 2],
    /// The move along the forward this tick, clamped to `[0, speed_max]`.
    pub speed: i64,
}

impl Default for SurfaceInput {
    fn default() -> Self {
        Self {
            heading: [256, 0],
            speed: 0,
        }
    }
}

/// What changed the body's surface this tick: the earliest in the tick's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurfaceEvent {
    /// The move ran into a surface and the body took its normal.
    Concave,
    /// The attach step found the surface with a different normal (an edge rounded).
    Convex,
    /// The attach step found nothing within reach.
    Detached,
    /// A falling body touched a surface, at this speed.
    Landed(i64),
}

/// What one tick did.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SurfaceResult {
    /// The centre's displacement over the tick, in fixed units.
    pub moved: Fixed3,
    /// The surface change the tick made, if any.
    pub event: Option<SurfaceEvent>,
    /// The first [`MAX_CONTACTS`] contacts of the tick's sweeps, in sweep order.
    pub contacts: Vec<Contact>,
    /// The body overlapped solid at the start and no free offset was found; nothing moved.
    pub embedded: bool,
    /// The offset the body was lifted by before moving, zero when none.
    pub lifted: Fixed3,
}

impl SurfaceResult {
    fn touch(&mut self, s: &Sweep) {
        if let Some(c) = s.contact
            && self.contacts.len() < MAX_CONTACTS
        {
            self.contacts.push(c);
        }
    }

    fn event(&mut self, e: SurfaceEvent) {
        self.event.get_or_insert(e);
    }
}

/// `f` projected onto the plane of `n` and normalised; when that is zero (`f` along `n`), the
/// projection of the axis direction of lowest index that gives a non-zero one.
fn tangent(f: [i64; 3], n: [i64; 3]) -> [i64; 3] {
    let t = normalize(project(f, n));
    if t != [0; 3] {
        return t;
    }
    (0..3)
        .map(|k| {
            let mut e = [0; 3];
            e[k] = DIR_ONE;
            normalize(project(e, n))
        })
        .find(|t| *t != [0; 3])
        .unwrap_or([DIR_ONE, 0, 0])
}

/// `f` turned about `n` (length [`DIR_ONE`]) by the Q8 pair `[c, s]`: `(f c + (n x f) s /
/// 256) / 256`, rounded to nearest.
fn turn(f: [i64; 3], n: [i64; 3], h: [i32; 2]) -> [i64; 3] {
    if h == [256, 0] {
        return f;
    }
    let nf = cross(n, f);
    let (c, s) = (i128::from(h[0]), i128::from(h[1]));
    [0, 1, 2].map(|k| {
        let v = i128::from(f[k]) * c * 256 + i128::from(nf[k]) * s;
        rdiv(v, 256 * 256) as i64
    })
}

/// The move `d` after contacts with `planes` (the contacts' normals, not normalised): each
/// part of it into a plane taken off, `d` projected onto the plane while it closes on it.
fn slide(mut d: [i64; 3], planes: &[[i64; 3]]) -> [i64; 3] {
    for _ in 0..2 {
        for &m in planes {
            if dot(d, m) < 0 {
                d = project(d, m);
            }
        }
    }
    d
}

/// `d` scaled to length `len` (`d` of length [`DIR_ONE`]), each component toward zero.
fn along(d: [i64; 3], len: i64) -> Fixed3 {
    Fixed3(d.map(|c| (i128::from(c) * i128::from(len) / i128::from(DIR_ONE)) as i64))
}

fn add(a: [i64; 3], b: Fixed3) -> [i64; 3] {
    [0, 1, 2].map(|k| a[k].saturating_add(b.0[k]))
}

/// Whether a move along `dir` enters the surface of outward normal `normal` at least 30 degrees
/// from tangent (`cos(angle from head-on) >= 1/2`): a shallow side-wall graze slides along the
/// wall instead of flipping the attached normal onto it.
fn approaches(dir: [i64; 3], normal: [i64; 3]) -> bool {
    let n = normalize(normal);
    let d = dot(dir, n);
    d < 0 && 4 * d * d >= dot(dir, dir) * dot(n, n)
}

thread_local! {
    /// The solid boxes of the surface tick running on this thread.
    static BOXES: RefCell<Boxes> = const { RefCell::new(Boxes::new()) };
}

/// A surface tick's world queries, over the boxes it collected.
struct Query<'a> {
    world: &'a World,
    boxes: &'a mut Boxes,
}

impl Query<'_> {
    fn sweep(&mut self, sphere: &Sphere, delta: Fixed3) -> Sweep {
        let delta = bounded(delta);
        let (lo, hi) = sweep_region(sphere, delta);
        sweep_in(self.boxes.select(self.world, lo, hi), sphere, delta)
    }

    fn overlaps(&mut self, sphere: &Sphere) -> bool {
        let (lo, hi) = sweep_region(sphere, Fixed3::default());
        overlaps_in(self.boxes.select(self.world, lo, hi), sphere)
    }
}

/// Moves a sphere over the surfaces of a world, one tick at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceMover {
    /// The sphere's size and motion limits.
    pub params: SurfaceSettings,
}

impl SurfaceMover {
    /// A mover with these settings.
    pub fn new(params: SurfaceSettings) -> Self {
        Self { params }
    }

    /// The body centred at `center`.
    pub fn sphere(&self, center: [i64; 3]) -> Sphere {
        Sphere {
            center: Fixed3(center),
            radius: self.params.radius,
        }
    }

    /// Solid-box collections the surface ticks on this thread have made so far, for tests.
    #[doc(hidden)]
    pub fn box_collections() -> u64 {
        BOXES.with(|b| b.borrow().collections)
    }

    /// The region a tick's sweeps stay inside: the sphere at `center`, widened by the tick's
    /// move and slide lifts and, along `-normal`, by `attach_reach` (or by gravity/fall when
    /// detached). A concave turn or depenetration extends it through [`Boxes::cover`].
    fn reach(&self, state: &SurfaceState, input: &SurfaceInput) -> ([i64; 3], [i64; 3]) {
        let p = &self.params;
        let c = state.center.0;
        let r = p.radius.max(0);
        if state.attached {
            let speed = input.speed.clamp(0, p.speed_max.max(0));
            let pad = r
                .saturating_add(speed)
                .saturating_add(SLIDE_LIFT * (MAX_MOVE_SWEEPS as i64 - 1))
                .saturating_add(1);
            let att = along(state.normal.map(|v| -v), p.attach_reach.max(0)).0;
            let lo = [0, 1, 2].map(|k| c[k].saturating_sub(pad).saturating_add(att[k].min(0)));
            let hi = [0, 1, 2].map(|k| c[k].saturating_add(pad).saturating_add(att[k].max(0)));
            (lo, hi)
        } else {
            let vz = state.vz.saturating_add(p.gravity).max(-p.max_fall.max(0));
            let pad = r.saturating_add(1);
            let lo = [
                c[0].saturating_sub(pad),
                c[1].saturating_sub(pad),
                c[2].saturating_sub(pad).saturating_add(vz.min(0)),
            ];
            let hi = [
                c[0].saturating_add(pad),
                c[1].saturating_add(pad),
                c[2].saturating_add(pad).saturating_add(vz.max(0)),
            ];
            (lo, hi)
        }
    }

    /// The first offset from `center` at which the sphere overlaps nothing, in the
    /// controller's candidate order with both limits at twice the radius.
    fn depenetrate(&self, q: &mut Query<'_>, center: [i64; 3]) -> Option<[i64; 3]> {
        let lim = 2 * self.params.radius;
        depenetration_offsets(lim, lim)
            .find(|off| !q.overlaps(&self.sphere([0, 1, 2].map(|k| center[k] + off[k]))))
    }

    /// Takes the contact normal `c` as the body's normal, carrying the forward across by the
    /// shortest arc from the old normal. Whether the normal changed.
    fn take_normal(state: &mut SurfaceState, c: [i64; 3]) -> bool {
        let n = normalize(c);
        if n == state.normal || n == [0; 3] {
            return false;
        }
        let f = rotate(shortest_arc(state.normal, n), state.forward);
        state.forward = tangent(f, n);
        state.normal = n;
        true
    }

    /// The smoothed normal at `state`'s contact ([`SurfaceState::smooth_normal`]), cached per
    /// contact voxel and world edit/residency stamp.
    fn smooth_normal(&self, world: &World, state: &mut SurfaceState) -> [i64; 3] {
        if !self.params.smooth {
            return state.normal;
        }
        let r = self.params.radius;
        let p = add(
            state.center.0,
            along(state.normal.map(|v| -v), r - FIXED_ONE / 2),
        );
        let voxel = VoxelCoord(p.map(|v| v.div_euclid(FIXED_ONE) as i32));
        let half = (r / FIXED_ONE).max(1) as u32;
        let fs = world.feed_stats();
        let stamp = (
            fs.entries,
            fs.gone,
            fs.ring,
            world.store().placement_writes(),
        );
        if let Some(c) = state.smooth_cache
            && c.voxel == voxel
            && c.half == half
            && c.stamp == stamp
        {
            return c.grad.unwrap_or(state.normal);
        }
        let grad = match world.solid_gradient(voxel, half) {
            Ok(g) if g != [0; 3] => Some(normalize(g)),
            _ => None,
        };
        state.smooth_cache = Some(SmoothCache {
            voxel,
            half,
            stamp,
            grad,
        });
        grad.unwrap_or(state.normal)
    }

    /// Advances `state` by one tick of `input` and reports what happened (the module's order).
    pub fn tick(
        &self,
        world: &World,
        state: &mut SurfaceState,
        input: &SurfaceInput,
    ) -> SurfaceResult {
        BOXES.with(|boxes| {
            let mut boxes = boxes.borrow_mut();
            let (lo, hi) = self.reach(state, input);
            boxes.collect(world, lo, hi);
            let mut q = Query {
                world,
                boxes: &mut boxes,
            };
            self.tick_in(&mut q, state, input)
        })
    }

    fn tick_in(
        &self,
        q: &mut Query<'_>,
        state: &mut SurfaceState,
        input: &SurfaceInput,
    ) -> SurfaceResult {
        let p = &self.params;
        let mut r = SurfaceResult::default();
        let start = state.center.0;
        let mut c = start;
        if q.overlaps(&self.sphere(c)) {
            let Some(off) = self.depenetrate(q, c) else {
                r.embedded = true;
                return r;
            };
            r.lifted = Fixed3(off);
            c = add(c, Fixed3(off));
        }
        let n0 = state.normal;
        state.forward = tangent(
            turn(state.forward, state.normal, input.heading),
            state.normal,
        );
        if state.attached {
            let mut took_concave = false;
            let mut rest = input.speed.clamp(0, p.speed_max);
            // The contact normals that stopped this tick's sweeps so far.
            let mut planes = [[0i64; 3]; MAX_MOVE_SWEEPS];
            for hits in 0..MAX_MOVE_SWEEPS {
                // The contacts of the sweeps before this one.
                let move_dir = slide(state.forward, &planes[..hits]);
                let delta = slide(along(state.forward, rest).0, &planes[..hits]);
                let s = q.sweep(&self.sphere(c), Fixed3(delta));
                r.touch(&s);
                c = add(c, s.moved);
                rest = (rest - length(s.moved.0)).max(0);
                let Some(hit) = s.contact else { break };
                planes[hits] = hit.normal;
                if !took_concave
                    && approaches(move_dir, hit.normal)
                    && Self::take_normal(state, hit.normal)
                {
                    took_concave = true;
                    r.event(SurfaceEvent::Concave);
                }
                if rest == 0 {
                    break;
                }
                // Off the contact by [`SLIDE_LIFT`] where that overlaps nothing, so the next
                // sweep's first advance, rounded off the line of its delta, cannot reach into
                // a box the body grazes.
                let lifted = add(c, along(normalize(hit.normal), SLIDE_LIFT));
                if !q.overlaps(&self.sphere(lifted)) {
                    c = lifted;
                }
            }
            let reach = along(state.normal.map(|v| -v), p.attach_reach);
            let s = q.sweep(&self.sphere(c), reach);
            r.touch(&s);
            match s.contact {
                Some(hit) => {
                    c = add(c, s.moved);
                    let hn = normalize(hit.normal);
                    if !took_concave || dot(state.normal, hn) > 0 {
                        Self::take_normal(state, hit.normal);
                        if state.normal != n0 {
                            r.event(SurfaceEvent::Convex);
                        }
                    }
                }
                None => {
                    state.attached = false;
                    state.vz = 0;
                    r.event(SurfaceEvent::Detached);
                }
            }
        }
        if !state.attached {
            state.vz = (state.vz + p.gravity).max(-p.max_fall);
            let s = q.sweep(&self.sphere(c), Fixed3([0, 0, state.vz]));
            r.touch(&s);
            c = add(c, s.moved);
            if let Some(hit) = s.contact {
                let n = normalize(hit.normal);
                if n != [0; 3] {
                    state.forward = tangent(state.forward, n);
                    state.normal = n;
                }
                state.attached = true;
                r.event(SurfaceEvent::Landed(-state.vz));
                state.vz = 0;
            }
        }
        state.center = Fixed3(c);
        if state.attached {
            state.smooth_normal = self.smooth_normal(q.world, state);
        }
        r.moved = Fixed3([0, 1, 2].map(|k| c[k] - start[k]));
        r
    }
}

/// What lies ahead of a body: the parameters `t` of two rays, in the units of the ray's
/// direction (fixed units for a direction of length [`DIR_ONE`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Ahead {
    /// The first solid along `forward` within `reach`.
    pub wall: Option<i64>,
    /// The first solid along `-up` within `drop`, from the point `reach` ahead, or from one
    /// voxel short of the wall's hit when a wall is nearer. `None` is a drop deeper than
    /// `drop`.
    pub floor: Option<i64>,
}

/// Probes ahead of `from` for any steering: a wall along `forward` within `reach`, and the
/// floor under the point ahead within `drop` (two [`World::raycast`]s, no sweep). `forward`
/// and `up` are directions of length [`DIR_ONE`]. A ray the world refuses (past its limits)
/// reads as nothing found.
pub fn probe_ahead(
    world: &World,
    from: Fixed3,
    forward: [i64; 3],
    up: [i64; 3],
    reach: i64,
    drop: i64,
) -> Ahead {
    let wall = world
        .raycast(from, forward, reach)
        .ok()
        .flatten()
        .map(|h| h.t);
    let ahead = wall.map_or(reach, |t| (t - DIR_ONE).max(0));
    let point = Fixed3(add(from.0, along(forward, ahead)));
    let down = up.map(|v| -v);
    let floor = world.raycast(point, down, drop).ok().flatten().map(|h| h.t);
    Ahead { wall, floor }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svet_world::{ChunkExtent, FnSource, Material, MaterialTable};

    #[test]
    fn boxes_scratch_performs_zero_per_sweep_allocations_after_warmup() {
        let mut table = MaterialTable::new();
        let rock = table.push(Material::named("rock"));
        let world = World::generate(
            ChunkExtent::new([-1, -1, -1], [2, 2, 1]),
            &FnSource(|p: [i32; 3]| if p[2] < 0 { rock } else { svet_world::AIR }),
            &table,
        );
        let mover = SurfaceMover::new(SurfaceSettings {
            smooth: true,
            ..SurfaceSettings::default()
        });
        let mut st = SurfaceState::new(Fixed3([2560, 2560, 256]), [0, 0, 256], [256, 0, 0]);
        let input = SurfaceInput {
            heading: [256, 0],
            speed: 64,
        };
        for _ in 0..4 {
            mover.tick(&world, &mut st, &input);
        }
        let before_layout = BOXES.with(|b| b.borrow().scratch_layout());
        let before_col = SurfaceMover::box_collections();
        for _ in 0..60 {
            mover.tick(&world, &mut st, &input);
        }
        let after_layout = BOXES.with(|b| b.borrow().scratch_layout());
        assert_eq!(after_layout, before_layout);
        assert_eq!(SurfaceMover::box_collections() - before_col, 60);
    }
}
