//! Free flight and walking: mouse look and WASD movement of a camera in voxel units, z up, or
//! a gamepad's sticks through the same `Input`. Flight moves the camera freely; walking moves
//! a character body through the world with the `svet-sim` controller at a fixed 60 Hz tick and
//! puts the camera at its eye.
//!
//! A stick passes a radial dead zone of [`DEAD_ZONE`] and a squared response: deflection `m`
//! reads `((m - DEAD_ZONE) / (1 - DEAD_ZONE))^2` along the stick's direction, so the move
//! stick sets the speed and the look stick the turn rate.

use svet_app::{Axis, Input, KeyCode, MouseButton, PadButton};
use svet_render::glam::{Vec2, Vec3};
use svet_render::{Camera, WaveImpulse, settings::LookSettings};
use svet_sim::{CharacterController, CharacterState, ControllerSettings, MoveInput, overlaps};
use svet_world::{AIR, CHUNK_EDGE, ChunkCoord, FIXED_ONE, Fixed3, World};

/// Radians of turn per unit of relative mouse motion.
const LOOK_PER_COUNT: f32 = 0.0025;
/// Pitch stays inside this many radians of the horizon, so the basis never degenerates.
const PITCH_LIMIT: f32 = 1.55;
/// Flight speed in voxels per second (3 m/s), `Shift`'s boost factor, and `Shift+Ctrl`'s
/// turbo factor (`96 m/s` at `1.0x` scale).
const SPEED: f32 = 30.0;
const BOOST: f32 = 4.0;
const TURBO: f32 = 32.0;
/// Bounds and per-wheel-step factor for RMB-hold scroll speed adjustment (ADR-0124).
const MIN_SPEED_SCALE: f32 = 0.1;
const MAX_SPEED_SCALE: f32 = 40.0;
const SPEED_WHEEL_STEP: f32 = 1.15;
/// Voxels of camera pan per unit of relative mouse motion during middle-button drag.
const PAN_PER_COUNT: f32 = 0.08;
/// A stick deflection under this reads 0.
pub const DEAD_ZONE: f32 = 0.15;
/// Radians per second the look stick turns at full deflection.
const LOOK_RATE: f32 = 2.5;

#[derive(Clone, Copy, Debug)]
pub struct Fly {
    pub camera: Camera,
    /// Edge of one voxel in metres (`World::voxel_size`); scales flight and pan speed to keep
    /// physical speed constant (Plan 0176).
    voxel_size: f32,
    /// `R3` latched boost; it lets go once the move stick returns inside the dead zone.
    boost: bool,
    /// Multiplicative fly speed scale adjusted by mouse wheel while RMB is held (ADR-0124).
    speed_scale: f32,
}

impl Fly {
    pub fn new(camera: Camera) -> Self {
        Self {
            camera,
            voxel_size: World::DEFAULT_VOXEL_SIZE,
            boost: false,
            speed_scale: 1.0,
        }
    }

    /// Sets the world's voxel edge in metres so flight and pan speeds stay metric.
    pub fn with_voxel_size(mut self, voxel_size: f32) -> Self {
        self.voxel_size = if voxel_size.is_finite() && voxel_size > 0.0 {
            voxel_size
        } else {
            World::DEFAULT_VOXEL_SIZE
        };
        self
    }

    /// Current multiplicative fly speed scale (`1.0` default, clamped to `0.1..=40.0`).
    pub fn speed_scale(&self) -> f32 {
        self.speed_scale
    }

    /// Physical flight speed in metres per second at the current scale (`3 m/s` base, `12 m/s`
    /// with `Shift` at `1.0x`).
    pub fn speed_mps(&self, boosted: bool) -> f32 {
        let base = SPEED * World::DEFAULT_VOXEL_SIZE * self.speed_scale;
        if boosted { base * BOOST } else { base }
    }

    /// Physical turbo flight speed (`Shift` + `Ctrl`) in metres per second at the current scale
    /// (`96 m/s` at `1.0x`).
    pub fn turbo_speed_mps(&self) -> f32 {
        SPEED * World::DEFAULT_VOXEL_SIZE * self.speed_scale * TURBO
    }

    /// Scales flight speed by `scroll_lines` of wheel motion, clamped to `0.1..=40.0`.
    pub fn adjust_speed(&mut self, scroll_lines: f32) {
        if scroll_lines.is_finite() && scroll_lines != 0.0 {
            self.speed_scale = (self.speed_scale * SPEED_WHEEL_STEP.powf(scroll_lines))
                .clamp(MIN_SPEED_SCALE, MAX_SPEED_SCALE);
        }
    }

    /// Turns by the frame's mouse motion and look stick and moves over `dt` seconds by the
    /// held keys and the move stick: `W`/`S` or the stick's y along the view, `A`/`D` or its x
    /// sideways, `Space`/`C`, `E`/`Q` or `R1`/`L1` up and down in world z. Keys move at
    /// `SPEED * speed_scale`, the stick at that speed times its response; `Shift` held or `R3`
    /// latched multiplies by [`BOOST`], and `Shift` + `Ctrl` held multiplies by [`TURBO`].
    /// Holding RMB lets the scroll wheel scale flight speed; holding MMB (without RMB) pans
    /// along the camera's right/up axes.
    #[cfg(test)]
    pub fn update(&mut self, input: &Input, dt: f32) {
        self.update_with_qe(input, dt, true);
    }

    /// As [`Self::update`], gating `Q`/`E` vertical flight on `allow_qe` so placement mode keeps
    /// `E` bound to placing the ghost.
    pub fn update_with_qe(&mut self, input: &Input, dt: f32, allow_qe: bool) {
        let rmb = input.button_held(MouseButton::Right);
        let shift = input.held(KeyCode::ShiftLeft) || input.held(KeyCode::ShiftRight);
        let ctrl = input.held(KeyCode::ControlLeft) || input.held(KeyCode::ControlRight);
        if rmb && input.scroll() != 0.0 {
            self.adjust_speed(input.scroll());
        }
        let scale = World::DEFAULT_VOXEL_SIZE / self.voxel_size;
        if input.button_held(MouseButton::Middle) && !rmb {
            let [dx, dy] = input.mouse_delta();
            let (_, right, up) = self.camera.basis();
            let pan = PAN_PER_COUNT * scale * self.speed_scale;
            self.camera.position += (-right * dx as f32 + up * dy as f32) * pan;
        } else {
            look(&mut self.camera, input, dt);
        }
        if input.pad_pressed(PadButton::R3) {
            self.boost = true;
        } else if stick(input, Axis::MoveX, Axis::MoveY) == Vec2::ZERO {
            self.boost = false;
        }
        let c = &mut self.camera;
        let (forward, right, _) = c.basis();
        let qe = if allow_qe {
            axis(input, KeyCode::KeyE, KeyCode::KeyQ)
        } else {
            0.0
        };
        let up = axis(input, KeyCode::Space, KeyCode::KeyC)
            + qe
            + f32::from(u8::from(input.pad_held(PadButton::R1)))
            - f32::from(u8::from(input.pad_held(PadButton::L1)));
        let wish = forward * move_axis(input, KeyCode::KeyW, KeyCode::KeyS, Axis::MoveY)
            + right * move_axis(input, KeyCode::KeyD, KeyCode::KeyA, Axis::MoveX)
            + Vec3::Z * up.clamp(-1.0, 1.0);
        let base = SPEED * scale * self.speed_scale;
        let speed = if shift && ctrl {
            base * TURBO
        } else if shift || self.boost {
            base * BOOST
        } else {
            base
        };
        c.position += wish.clamp_length_max(1.0) * speed * dt;
    }
}

/// Turns `camera` by the frame's mouse motion and, over `dt` seconds, the look stick.
fn look(camera: &mut Camera, input: &Input, dt: f32) {
    let [dx, dy] = input.mouse_delta();
    let s = stick(input, Axis::LookX, Axis::LookY) * LOOK_RATE * dt;
    camera.yaw -= dx as f32 * LOOK_PER_COUNT + s.x;
    camera.pitch =
        (camera.pitch - dy as f32 * LOOK_PER_COUNT + s.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
}

/// `+1`, `-1` or `0` from a pair of held keys.
fn axis(input: &Input, plus: KeyCode, minus: KeyCode) -> f32 {
    f32::from(u8::from(input.held(plus))) - f32::from(u8::from(input.held(minus)))
}

/// The stick of `x` and `y` after the radial dead zone and the squared response; its length
/// is at most 1.
fn stick(input: &Input, x: Axis, y: Axis) -> Vec2 {
    let v = Vec2::new(input.axis(x), input.axis(y));
    let m = v.length();
    if m <= DEAD_ZONE {
        return Vec2::ZERO;
    }
    let r = ((m.min(1.0) - DEAD_ZONE) / (1.0 - DEAD_ZONE)).powi(2);
    v / m * r
}

/// The key pair plus the stick component `a` (after the stick's dead zone and response),
/// clamped to `[-1, 1]`.
pub fn move_axis(input: &Input, plus: KeyCode, minus: KeyCode, a: Axis) -> f32 {
    let s = match a {
        Axis::MoveX => stick(input, Axis::MoveX, Axis::MoveY).x,
        Axis::MoveY => stick(input, Axis::MoveX, Axis::MoveY).y,
        Axis::LookX => stick(input, Axis::LookX, Axis::LookY).x,
        Axis::LookY => stick(input, Axis::LookX, Axis::LookY).y,
        Axis::TriggerL | Axis::TriggerR => input.axis(a),
    };
    (axis(input, plus, minus) + s).clamp(-1.0, 1.0)
}

/// Controller ticks per second; parameters below are per tick.
pub const TICK_HZ: f32 = 60.0;
/// At most this many ticks catch up in one frame; a longer stall drops time.
const MAX_TICKS_PER_FRAME: u32 = 8;
/// The eye above the foot: 1.7 m.
const EYE: f32 = 17.0;
/// Walking speed: 128 fixed units (0.5 voxel) per tick, 3 m/s at 60 Hz.
const WALK_WISH: f32 = 128.0;

/// Eye height above the foot in voxels for a world with `voxel_size`-metre voxels (`1.7 m`).
pub fn eye_height_for(voxel_size: f32) -> f32 {
    EYE * (World::DEFAULT_VOXEL_SIZE / voxel_size)
}

/// Walking horizontal wish in fixed units per tick for `voxel_size`-metre voxels (`3 m/s` at 60 Hz).
pub fn walk_wish_for(voxel_size: f32) -> f32 {
    WALK_WISH * (World::DEFAULT_VOXEL_SIZE / voxel_size)
}

/// The body and limits of walk mode at 10 cm voxels: a 0.6 m by 1.8 m cylinder that steps 0.4 m,
/// climbs ledges up to 1.2 m and jumps about 0.6 m.
pub fn walk_params() -> ControllerSettings {
    ControllerSettings::default()
}

/// The body and limits of walk mode for a world whose voxels are `voxel_size` metres on an edge.
pub fn walk_params_for(voxel_size: f32) -> ControllerSettings {
    ControllerSettings::for_voxel_size(voxel_size)
}

/// Walk mode: a character body moved by the controller, the camera at its eye.
#[derive(Clone, Copy, Debug)]
pub struct Walk {
    pub controller: CharacterController,
    pub state: CharacterState,
    /// Edge of one voxel in metres (`World::voxel_size`).
    voxel_size: f32,
    /// Seconds not yet spent on ticks.
    pending: f32,
    /// The last tick found the body embedded, so `walk: embedded` prints once per episode.
    embedded: bool,
    /// Pending client-side surface wave impulses emitted by wading/swimming ticks this frame.
    waves: [WaveImpulse; MAX_TICKS_PER_FRAME as usize],
    wave_count: u8,
}

/// Checks whether every chunk overlapping the half-open fixed-point box `[lo, hi)` (`1/256`
/// voxel units) is currently resident in `world.store()`.
///
/// `svet_sim` treats absent chunks as empty air, so walk mode requires all chunks touching the
/// body or its single-tick swept box to be resident before spawning or advancing a tick.
fn chunks_resident(world: &World, lo: [i64; 3], hi: [i64; 3]) -> bool {
    let edge = i64::from(CHUNK_EDGE);
    let c_lo = lo.map(|v| v.div_euclid(FIXED_ONE).div_euclid(edge) as i32);
    let c_hi = [0, 1, 2].map(|k| {
        (hi[k] - 1)
            .max(lo[k])
            .div_euclid(FIXED_ONE)
            .div_euclid(edge) as i32
    });
    let store = world.store();
    for cz in c_lo[2]..=c_hi[2] {
        for cy in c_lo[1]..=c_hi[1] {
            for cx in c_lo[0]..=c_hi[0] {
                if !store.contains(ChunkCoord([cx, cy, cz])) {
                    return false;
                }
            }
        }
    }
    true
}

impl Walk {
    /// A body whose eye is at the camera, or `None` when any chunk touching the body is not
    /// resident or the body would overlap solid masonry there.
    pub fn at_camera(world: &World, camera: &Camera) -> Option<Self> {
        let voxel_size = world.voxel_size();
        let s = walk_params_for(voxel_size);
        let controller = CharacterController::new(s);
        let p = camera.position - Vec3::Z * eye_height_for(voxel_size);
        if !p.is_finite() {
            return None;
        }
        let foot = p.to_array().map(|v| (v * FIXED_ONE as f32).floor() as i64);
        let lo = [
            foot[0] - s.radius - FIXED_ONE,
            foot[1] - s.radius - FIXED_ONE,
            foot[2] - s.ground_probe - FIXED_ONE,
        ];
        let hi = [
            foot[0] + s.radius + FIXED_ONE,
            foot[1] + s.radius + FIXED_ONE,
            foot[2] + s.height + FIXED_ONE,
        ];
        if !chunks_resident(world, lo, hi) || overlaps(world, &controller.body(foot)) {
            return None;
        }
        Some(Self {
            controller,
            state: CharacterState::new(Fixed3(foot)),
            voxel_size,
            pending: 0.0,
            embedded: false,
            waves: [WaveImpulse::default(); MAX_TICKS_PER_FRAME as usize],
            wave_count: 0,
        })
    }

    /// Drains surface wave impulses emitted by character wading and swimming over the frame.
    pub fn drain_wave_impulses(&mut self, out: &mut Vec<WaveImpulse>, step_s: f32) {
        let dt = step_s.max(1.0 / 240.0);
        let n = usize::from(self.wave_count);
        for imp in &self.waves[..n] {
            // `imp.dv_dt_m3_s` stores single-tick displaced volume `dv_m3` prior to frame scaling.
            out.push(WaveImpulse {
                dv_dt_m3_s: imp.dv_dt_m3_s / dt,
                ..*imp
            });
        }
        self.wave_count = 0;
    }

    /// The tick input from held keys and the move stick at 10 cm voxels: `W`/`S`/`A`/`D` walk
    /// along the camera's heading at 3 m/s, the stick at 3 m/s times its response; `Space` or
    /// `South` jumps and, held against a wall with a standable top within 1.2 m, climbs it.
    #[cfg(test)]
    pub fn input(input: &Input, camera: &Camera) -> MoveInput {
        Self::input_at(input, camera, World::DEFAULT_VOXEL_SIZE)
    }

    /// As [`Self::input`], scaled for a world whose voxels are `voxel_size` metres on an edge.
    pub fn input_at(input: &Input, camera: &Camera, voxel_size: f32) -> MoveInput {
        let (forward, right, _) = camera.basis();
        let f = Vec2::new(forward.x, forward.y).normalize_or_zero();
        let r = Vec2::new(right.x, right.y).normalize_or_zero();
        let w = (f * move_axis(input, KeyCode::KeyW, KeyCode::KeyS, Axis::MoveY)
            + r * move_axis(input, KeyCode::KeyD, KeyCode::KeyA, Axis::MoveX))
        .clamp_length_max(1.0)
            * walk_wish_for(voxel_size);
        let space = input.held(KeyCode::Space) || input.pad_held(PadButton::South);
        MoveInput {
            wish: [w.x.round() as i64, w.y.round() as i64],
            jump: space,
            climb: space,
        }
    }

    /// Turns the camera, runs the ticks `dt` seconds owe, and puts the camera at the eye.
    /// Returns the state-change lines to print: `walk: grounded`, `walk: stepped`,
    /// `walk: climbing`, `walk: climbed`, `walk: lifted out of solid`, `walk: embedded`.
    pub fn update(
        &mut self,
        world: &World,
        input: &Input,
        camera: &mut Camera,
        dt: f32,
    ) -> Vec<&'static str> {
        look(camera, input, dt);
        self.pending += dt;
        let step = 1.0 / TICK_HZ;
        let mut ticks = 0;
        let mut lines = Vec::new();
        while self.pending >= step && ticks < MAX_TICKS_PER_FRAME {
            self.pending -= step;
            ticks += 1;
            lines.extend(self.tick(world, &Self::input_at(input, camera, self.voxel_size)));
        }
        if ticks == MAX_TICKS_PER_FRAME {
            self.pending = 0.0;
        }
        camera.position = self.eye();
        lines
    }

    /// One controller tick, and the state-change lines it caused. Holds stationary when any
    /// chunk overlapping the body's swept AABB is not yet resident in `world.store()`.
    pub fn tick(&mut self, world: &World, input: &MoveInput) -> Vec<&'static str> {
        let foot = self.state.foot.0;
        let s = walk_params_for(self.voxel_size);
        let max_wish = 64 * FIXED_ONE;
        let wx = input.wish[0].clamp(-max_wish, max_wish);
        let wy = input.wish[1].clamp(-max_wish, max_wish);
        let dz_down =
            (self.state.vz + s.gravity).min(0).max(-s.max_fall) - s.ground_probe - FIXED_ONE;
        let climbing = input.climb || self.state.is_climbing();
        let up_step = if climbing {
            s.step_height.max(s.climb_height)
        } else {
            s.step_height
        };
        let climb_reach = if climbing { s.radius } else { 0 };
        let up_vel = self
            .state
            .vz
            .max(if input.jump { s.jump_speed } else { 0 })
            .max(0);
        let lo = [
            foot[0] - s.radius - climb_reach + wx.min(0) - FIXED_ONE,
            foot[1] - s.radius - climb_reach + wy.min(0) - FIXED_ONE,
            foot[2] + dz_down,
        ];
        let hi = [
            foot[0] + s.radius + climb_reach + wx.max(0) + FIXED_ONE,
            foot[1] + s.radius + climb_reach + wy.max(0) + FIXED_ONE,
            foot[2] + s.height + up_step + up_vel + FIXED_ONE,
        ];
        if !chunks_resident(world, lo, hi) {
            return Vec::new();
        }
        let (was_grounded, was_climbing) = (self.state.grounded, self.state.is_climbing());
        let prev_sub = self.state.liquid_depth();
        let prev_z_surf = self.state.liquid_surface_z();
        let r = self.controller.tick(world, &mut self.state, input);
        self.record_liquid_wave(&r, prev_sub, prev_z_surf);
        let mut lines = Vec::new();
        if r.lifted != Fixed3::default() {
            lines.push("walk: lifted out of solid");
        }
        if r.embedded && !self.embedded {
            lines.push("walk: embedded");
        }
        self.embedded = r.embedded;
        if r.entered_liquid {
            lines.push("walk: entered water");
        }
        if r.exited_liquid {
            lines.push("walk: left water");
        }
        if r.stepped {
            lines.push("walk: stepped");
        }
        if self.state.is_climbing() && !was_climbing {
            lines.push("walk: climbing");
        }
        if r.climbed {
            lines.push("walk: climbed");
        }
        if self.state.grounded && !was_grounded {
            lines.push("walk: grounded");
        }
        lines
    }

    fn record_liquid_wave(
        &mut self,
        r: &svet_sim::MoveResult,
        prev_sub: i64,
        prev_z_surf: Option<i64>,
    ) {
        let Some(zf) = self.state.liquid_surface_z().or(prev_z_surf) else {
            return;
        };
        if usize::from(self.wave_count) >= self.waves.len() {
            return;
        }
        let m_per_fixed = self.voxel_size / (FIXED_ONE as f32);
        let rad_m = (self.controller.params.radius as f32 * m_per_fixed).max(0.25);
        let area_m2 = std::f32::consts::PI * rad_m * rad_m;
        let d_sub_m = (self.state.liquid_depth() - prev_sub) as f32 * m_per_fixed;
        let mut dv_m3 = area_m2 * d_sub_m * 2.4;
        if r.entered_liquid {
            dv_m3 = dv_m3.max(0.095);
        } else if r.exited_liquid {
            dv_m3 = dv_m3.min(-0.060);
        }
        let vx = r.moved.0[0] as f32 * m_per_fixed * TICK_HZ * 2.2;
        let vy = r.moved.0[1] as f32 * m_per_fixed * TICK_HZ * 2.2;
        let near_surface =
            (zf - self.state.foot.0[2]) <= self.controller.params.height + 15 * FIXED_ONE;
        let moving_xy = vx.hypot(vy) > 0.20;
        if !r.entered_liquid
            && !r.exited_liquid
            && dv_m3.abs() < 4e-4
            && !(near_surface && moving_xy)
        {
            return;
        }
        let idx = usize::from(self.wave_count);
        self.waves[idx] = WaveImpulse {
            pos_xy_m: [
                self.state.foot.0[0] as f32 * m_per_fixed,
                self.state.foot.0[1] as f32 * m_per_fixed,
            ],
            z_surf_m: zf as f32 * m_per_fixed,
            radius_m: rad_m,
            dv_dt_m3_s: dv_m3,
            vel_xy_m_s: if near_surface { [vx, vy] } else { [0.0, 0.0] },
            _pad: 0.0,
        };
        self.wave_count += 1;
    }

    /// The eye position in voxels.
    pub fn eye(&self) -> Vec3 {
        Vec3::from_array(self.state.foot.0.map(|v| v as f32 / FIXED_ONE as f32))
            + Vec3::Z * eye_height_for(self.voxel_size)
    }
}

/// When the cutaway view is on (`LookSettings::cutaway`): `Auto` while the camera's voxel is
/// neither air nor translucent (rock, or not resident: outside the level or beyond the
/// streamed window), or forced `On` or `Off`. `--cutaway` sets it and `X` cycles it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CutawayMode {
    #[default]
    Auto,
    On,
    Off,
}

impl CutawayMode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::On, Self::Off];

    /// The lower-case name `--cutaway` parses and the fly-through prints.
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    /// The next mode in `ALL` order, wrapping: auto, on, off.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&m| m == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// Whether the cutaway is on for a camera at `position` (voxels) over `world`.
    pub fn active(self, world: &World, position: Vec3) -> bool {
        match self {
            Self::On => true,
            Self::Off => false,
            Self::Auto => {
                let v = position.floor().to_array().map(|c| c as i32);
                world
                    .material_at(v)
                    .is_none_or(|m| m != AIR && !world.materials().is_translucent(m))
            }
        }
    }

    /// Sets `look.cutaway` for a camera at `position` over `world`; once a frame.
    pub fn update(self, look: &mut LookSettings, world: &World, position: Vec3) {
        look.cutaway = self.active(world, position);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fly() -> Fly {
        Fly::new(Camera {
            position: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            vfov: 1.0,
        })
    }

    /// In `Auto`, a camera in the level's rock turns the cutaway on after one update, and the
    /// spawn pocket's air turns it off; outside the extent (not resident) it is on. `On` and
    /// `Off` ignore the camera.
    #[test]
    fn auto_cutaway_follows_the_camera_voxel() {
        use crate::cave::CaveSource;
        let source = CaveSource::new(1, svet_world::ChunkExtent::new([0, 0, 0], [4, 4, 2]));
        let world = World::generate(source.extent, &source, &crate::cave_materials());
        let pocket = Vec3::from_array(source.spawn().0.map(|v| v as f32 + 0.5));
        // The shell: two voxels of indestructible rock inside each face of the extent.
        let rock = Vec3::new(0.5, 0.5, 0.5);
        let outside = Vec3::new(-200.0, 128.5, 64.5);
        assert_ne!(world.material_at([0, 0, 0]), Some(AIR));
        assert_eq!(world.material_at(source.spawn()), Some(AIR));
        let mut look = LookSettings::default();
        assert!(!look.cutaway);
        CutawayMode::Auto.update(&mut look, &world, rock);
        assert!(look.cutaway, "in rock");
        CutawayMode::Auto.update(&mut look, &world, pocket);
        assert!(!look.cutaway, "in the spawn pocket");
        CutawayMode::Auto.update(&mut look, &world, outside);
        assert!(look.cutaway, "outside the extent");
        CutawayMode::Off.update(&mut look, &world, rock);
        assert!(!look.cutaway, "forced off in rock");
        CutawayMode::On.update(&mut look, &world, pocket);
        assert!(look.cutaway, "forced on in air");
        assert_eq!(
            CutawayMode::ALL.map(CutawayMode::next),
            [CutawayMode::On, CutawayMode::Off, CutawayMode::Auto]
        );
    }

    #[test]
    fn w_moves_along_the_view_at_three_meters_per_second() {
        let mut f = fly();
        let mut input = Input::default();
        input.key_down(KeyCode::KeyW);
        f.update(&input, 0.5);
        assert!((f.camera.position - Vec3::new(15.0, 0.0, 0.0)).length() < 1e-4);
    }

    /// The camera's travel along +x (its heading at yaw 0) after one 0.1 s update.
    fn fly_distance(f: &mut Fly, input: &Input) -> f32 {
        let x0 = f.camera.position.x;
        f.update(input, 0.1);
        f.camera.position.x - x0
    }

    /// The move stick at full deflection moves as the key pair does, 3.0 voxels in 0.1 s;
    /// inside the dead zone it moves nothing; at half deflection it moves
    /// `3.0 x ((0.5 - 0.15) / 0.85)^2`; latched boost moves 12.0; `W` plus the stick clamps
    /// to the key pair's 3.0.
    #[test]
    fn the_move_stick_sets_the_flight_speed_by_its_deflection() {
        let at = |v: f32| {
            let mut input = Input::default();
            input.set_axis(Axis::MoveY, v);
            fly_distance(&mut fly(), &input)
        };
        assert!((at(1.0) - 3.0).abs() < 1e-4, "{}", at(1.0));
        assert_eq!(at(0.1), 0.0);
        assert!((at(0.5) - 0.5086).abs() < 1e-3, "{}", at(0.5));

        let mut f = fly();
        let mut input = Input::default();
        input.set_axis(Axis::MoveY, 1.0);
        input.pad_down(PadButton::R3);
        assert!((fly_distance(&mut f, &input) - 12.0).abs() < 1e-4);
        input.end_frame();
        assert!(
            (fly_distance(&mut f, &input) - 12.0).abs() < 1e-4,
            "latched"
        );
        input.set_axis(Axis::MoveY, 0.0);
        assert_eq!(fly_distance(&mut f, &input), 0.0);
        input.set_axis(Axis::MoveY, 1.0);
        assert!(
            (fly_distance(&mut f, &input) - 3.0).abs() < 1e-4,
            "the latch let go in the dead zone"
        );

        let mut input = Input::default();
        input.key_down(KeyCode::KeyW);
        input.set_axis(Axis::MoveY, 1.0);
        assert!((fly_distance(&mut fly(), &input) - 3.0).abs() < 1e-4);
    }

    /// `R1` rises and `L1` sinks at the key pair's speed.
    #[test]
    fn r1_and_l1_fly_up_and_down() {
        let mut f = fly();
        let mut input = Input::default();
        input.pad_down(PadButton::R1);
        f.update(&input, 0.1);
        assert!((f.camera.position.z - 3.0).abs() < 1e-4);
        input.pad_up(PadButton::R1);
        input.pad_down(PadButton::L1);
        f.update(&input, 0.2);
        assert!((f.camera.position.z + 3.0).abs() < 1e-4);
    }

    /// The look stick at full deflection turns 2.5 rad/s, 0.25 rad in 0.1 s, rightward
    /// (yaw falls, as the mouse turns right), and adds to the frame's mouse motion; up
    /// raises the pitch.
    #[test]
    fn the_look_stick_turns_at_its_rate_and_adds_to_the_mouse() {
        let mut f = fly();
        let mut input = Input::default();
        input.set_axis(Axis::LookX, 1.0);
        f.update(&input, 0.1);
        assert!((f.camera.yaw + 0.25).abs() < 1e-6, "{}", f.camera.yaw);

        let mut f = fly();
        input.add_mouse_delta(100.0, 0.0);
        f.update(&input, 0.1);
        assert!((f.camera.yaw + 0.25 + 100.0 * LOOK_PER_COUNT).abs() < 1e-6);

        let mut f = fly();
        let mut input = Input::default();
        input.set_axis(Axis::LookY, 1.0);
        f.update(&input, 0.1);
        assert!((f.camera.pitch - 0.25).abs() < 1e-6);
    }

    /// `Walk::input` takes the stick as it takes the keys: `MoveY` 1.0 wishes what `W` held
    /// does, and `South` held jumps and climbs as `Space` does.
    #[test]
    fn walk_input_takes_the_stick_and_south_like_w_and_space() {
        let cam = camera_at(Vec3::ZERO, 0.0);
        let mut keys = Input::default();
        keys.key_down(KeyCode::KeyW);
        let mut pad = Input::default();
        pad.set_axis(Axis::MoveY, 1.0);
        let k = Walk::input(&keys, &cam);
        let p = Walk::input(&pad, &cam);
        assert_eq!(k.wish, [128, 0]);
        assert_eq!(p.wish, k.wish);
        assert!(!p.jump);
        pad.pad_down(PadButton::South);
        let p = Walk::input(&pad, &cam);
        assert!(p.jump && p.climb);
    }

    #[test]
    fn mouse_right_turns_right_and_mouse_down_looks_down() {
        let mut f = fly();
        let mut input = Input::default();
        input.add_mouse_delta(100.0, 100.0);
        f.update(&input, 0.0);
        let (forward, _, _) = f.camera.basis();
        assert!(
            forward.y < 0.0,
            "turned toward -y, the camera's right at yaw 0"
        );
        assert!(forward.z < 0.0, "looks down");
    }

    /// A floor of material 1 at `z < 0` over chunks `[-1, 1)³`.
    fn floor_world() -> World {
        let mut t = svet_world::MaterialTable::new();
        let rock = t.push(svet_world::Material::named("rock"));
        struct Floor(u16);
        impl svet_world::WorldSource for Floor {
            fn chunk(&self, c: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
                if c.0[2] < 0 {
                    for slot in 0..svet_world::layout::CHUNK_BRICKS {
                        out.set_brick(slot, svet_world::layout::Brick::Uniform(self.0));
                    }
                }
            }
        }
        World::generate(
            svet_world::ChunkExtent::new([-1, -1, -1], [2, 1, 1]),
            &Floor(rock),
            &t,
        )
    }

    fn camera_at(p: Vec3, pitch: f32) -> Camera {
        Camera {
            position: p,
            yaw: 0.0,
            pitch,
            vfov: 1.0,
        }
    }

    #[test]
    fn walking_with_w_moves_three_meters_per_second() {
        let world = floor_world();
        let mut cam = camera_at(Vec3::new(0.5, 0.5, 20.0), 0.0);
        let mut walk = Walk::at_camera(&world, &cam).unwrap();
        let mut input = Input::default();
        // Fall to the floor from 0.3 m up.
        for _ in 0..30 {
            walk.update(&world, &input, &mut cam, 1.0 / 60.0 + 1e-6);
        }
        assert!(walk.state.grounded);
        assert_eq!(walk.state.foot.0[2], 0);
        let x0 = walk.state.foot.0[0];
        input.key_down(KeyCode::KeyW);
        for _ in 0..60 {
            walk.update(&world, &input, &mut cam, 1.0 / 60.0 + 1e-6);
        }
        // 60 ticks at 128 units: 30 voxels, 3 m.
        assert_eq!(walk.state.foot.0[0] - x0, 60 * 128);
        assert!((cam.position.z - EYE).abs() < 1e-4);
    }

    /// The hand-driven check scripted: dig a 1 m hole under the feet, fall in, then hold
    /// forward and `Space` until the body climbs out.
    #[test]
    fn a_body_falls_into_a_dug_hole_and_climbs_out_with_w_and_space() {
        use svet_world::{EditOp, Mode};
        let (mut writer, _residency) = floor_world().into_writer();
        let world = std::sync::Arc::clone(writer.world());
        let mut walk = Walk {
            controller: CharacterController::new(walk_params()),
            state: CharacterState::new(Fixed3([128, 128, 0])),
            voxel_size: World::DEFAULT_VOXEL_SIZE,
            pending: 0.0,
            embedded: false,
            waves: [WaveImpulse::default(); MAX_TICKS_PER_FRAME as usize],
            wave_count: 0,
        };
        let idle = MoveInput::default();
        for _ in 0..5 {
            walk.tick(&world, &idle);
        }
        assert!(walk.state.grounded);
        // A 1 m (10 voxel) deep, 1 m wide hole under the feet.
        let r = writer
            .apply(&EditOp::box_(
                Fixed3([-5 * 256, -5 * 256, -10 * 256]),
                Fixed3([5 * 256, 5 * 256, 0]),
                Mode::Carve,
            ))
            .unwrap();
        assert_eq!(r.changed_from, [(1, 1000)]);
        let mut lines = Vec::new();
        for _ in 0..120 {
            lines.extend(walk.tick(&world, &idle));
        }
        assert_eq!(walk.state.foot.0[2], -10 * 256, "fell to the hole's floor");
        assert!(walk.state.grounded);
        let mut cam = camera_at(Vec3::ZERO, 0.0);
        let mut input = Input::default();
        input.key_down(KeyCode::KeyW);
        input.key_down(KeyCode::Space);
        let mut climbed = false;
        for _ in 0..240 {
            let step = walk.tick(&world, &Walk::input(&input, &cam));
            climbed |= step.contains(&"walk: climbed");
            lines.extend(step);
            cam.position = walk.eye();
            if climbed && walk.state.grounded {
                break;
            }
        }
        assert!(climbed, "{lines:?}");
        assert!(walk.state.foot.0[2] >= 0 && walk.state.foot.0[0] >= 5 * 256);
        assert!(lines.contains(&"walk: climbing"));
        assert!(lines.contains(&"walk: grounded"));
    }

    /// The owner's walk check, scripted: in a 1 m deep trench, facing its long wall 30
    /// degrees off head-on, `W` plus `Space` climbs out. The wish slides along the wall, so
    /// the climb has to begin without the body being blocked.
    #[test]
    fn w_and_space_climb_out_of_a_trench_facing_its_wall_at_an_angle() {
        use svet_world::{EditOp, Mode};
        let (mut writer, _residency) = floor_world().into_writer();
        let world = std::sync::Arc::clone(writer.world());
        writer
            .apply(&EditOp::box_(
                Fixed3([-10 * 256, -60 * 256, -10 * 256]),
                Fixed3([10 * 256, 60 * 256, 0]),
                Mode::Carve,
            ))
            .unwrap();
        let mut walk = Walk {
            controller: CharacterController::new(walk_params()),
            state: CharacterState::new(Fixed3([128, 128, -10 * 256])),
            voxel_size: World::DEFAULT_VOXEL_SIZE,
            pending: 0.0,
            embedded: false,
            waves: [WaveImpulse::default(); MAX_TICKS_PER_FRAME as usize],
            wave_count: 0,
        };
        let mut cam = Camera {
            yaw: 30f32.to_radians(),
            ..camera_at(walk.eye(), 0.0)
        };
        let mut input = Input::default();
        input.key_down(KeyCode::KeyW);
        input.key_down(KeyCode::Space);
        let mut lines = Vec::new();
        for _ in 0..180 {
            lines.extend(walk.tick(&world, &Walk::input(&input, &cam)));
            cam.position = walk.eye();
            if lines.contains(&"walk: climbed") {
                break;
            }
        }
        assert!(lines.contains(&"walk: climbing"), "{lines:?}");
        assert!(lines.contains(&"walk: climbed"), "{lines:?}");
        // `Space` held hops the body off the rim on the tick it climbs out.
        assert!(walk.state.foot.0[2] >= 0, "out of the trench");
        assert!(walk.state.foot.0[0] >= 10 * 256 - walk_params().radius);
    }

    /// Random walks on the seed-1 level with `Space` held on a third of them and a carve near
    /// the body before a quarter of them: after every tick the body does not overlap the
    /// world, it never stays put for 30 ticks at a pose where no sweep (16 horizontal
    /// directions, up, down) moves it, and some walk climbs a ledge. Before the sweep left
    /// out boxes a move does not close on, the body froze in mid-air beside a voxel edge
    /// within the first few walks of every seed tried. Every 50th walk fills rock over the
    /// body's feet first, which the next tick lifts it out of.
    #[test]
    fn random_walks_on_the_level_never_freeze_or_overlap() {
        use crate::cave::{CaveSource, LEVEL_CHUNKS};
        use svet_sim::sweep;
        let source = CaveSource::new(1, svet_world::ChunkExtent::new([0, 0, 0], LEVEL_CHUNKS));
        let (mut writer, _residency) =
            World::generate(source.extent, &source, &crate::cave_materials()).into_writer();
        let world = std::sync::Arc::clone(writer.world());
        let c = CharacterController::new(walk_params());
        let mut st = CharacterState::new(Fixed3(source.spawn().0.map(|v| i64::from(v) * 256)));
        let mut rng = 1u64;
        let mut next = || {
            rng = rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            rng >> 33
        };
        let dirs: Vec<[i64; 3]> = (0..16)
            .map(|k| {
                let a = k as f32 * std::f32::consts::TAU / 16.0;
                [(a.cos() * 128.0) as i64, (a.sin() * 128.0) as i64, 0]
            })
            .chain([[0, 0, 256], [0, 0, -256]])
            .collect();
        let (mut still, mut climbs, mut ticks, mut digs, mut lifts) = (0, 0, 0, 0, 0);
        for walk in 0..800 {
            if walk % 50 == 0 {
                let f = st.foot.0;
                let r = writer.apply(&svet_world::EditOp::sphere(
                    Fixed3([f[0], f[1], f[2] + 256]),
                    768,
                    svet_world::Mode::Fill(crate::cave::ROCK),
                ));
                assert!(r.is_ok_and(|r| !r.changed_from.is_empty()), "walk {walk}");
                assert!(overlaps(&world, &c.body(f)), "walk {walk}");
            }
            let a = (next() % 3600) as f32 / 3600.0 * std::f32::consts::TAU;
            let wish = [
                (a.cos() * 128.0).round() as i64,
                (a.sin() * 128.0).round() as i64,
            ];
            let space = next() % 3 == 0;
            if next() % 4 == 0 {
                // A dig near the body, as the left click makes: up to 3 m off in plan.
                let f = st.foot.0;
                let mut off = |span: u64, lo: i64| (next() % span) as i64 - lo;
                let at = [
                    f[0] + off(60, 30) * 256,
                    f[1] + off(60, 30) * 256,
                    f[2] + off(30, 10) * 256,
                ];
                let radius = (5 + next() % 11) as i64 * 256;
                let r = writer.apply(&svet_world::EditOp::sphere(
                    Fixed3(at),
                    radius,
                    svet_world::Mode::Carve,
                ));
                digs += u32::from(r.is_ok());
            }
            for _ in 0..20 + next() % 100 {
                let input = MoveInput {
                    wish,
                    jump: space,
                    climb: space,
                };
                let r = c.tick(&world, &mut st, &input);
                ticks += 1;
                climbs += u32::from(r.climbed);
                lifts += u32::from(r.lifted != Fixed3::default());
                assert!(!r.embedded, "walk {walk}: embedded at {:?}", st.foot.0);
                let f = st.foot.0;
                assert!(
                    !overlaps(&world, &c.body(f)),
                    "walk {walk}: overlapping at {f:?}"
                );
                let m = r.moved.0;
                still = if m[0] * m[0] + m[1] * m[1] + m[2] * m[2] < 4 && !st.is_climbing() {
                    still + 1
                } else {
                    0
                };
                if still == 30 {
                    let free = dirs.iter().any(|d| {
                        let s = sweep(&world, &c.body(f), Fixed3(*d)).moved.0;
                        s[0] * s[0] + s[1] * s[1] + s[2] * s[2] >= 16 * 16
                    });
                    assert!(free, "walk {walk}: frozen at {f:?}, vz {}", st.vz);
                }
            }
        }
        assert!(ticks > 40_000);
        assert!(digs > 100, "{digs} carves");
        assert!(climbs > 0, "no climb in {ticks} ticks");
        assert_eq!(lifts, 16);
    }

    #[test]
    fn pitch_is_clamped_short_of_vertical() {
        let mut f = fly();
        let mut input = Input::default();
        input.add_mouse_delta(0.0, -1.0e6);
        f.update(&input, 0.0);
        assert_eq!(f.camera.pitch, PITCH_LIMIT);
    }

    /// Plan 0169 Phase 2: `E`/`Q` rise/descend in world z, scroll wheel while RMB is held adjusts
    /// fly speed within bounds, and middle-drag pans along camera right/up without turning.
    #[test]
    fn qe_vertical_wheel_speed_and_mmb_pan() {
        let mut f = fly();
        let mut input = Input::default();
        input.key_down(KeyCode::KeyE);
        f.update(&input, 0.1);
        assert!((f.camera.position.z - 3.0).abs() < 1e-4);
        input.key_up(KeyCode::KeyE);
        input.key_down(KeyCode::KeyQ);
        f.update(&input, 0.2);
        assert!((f.camera.position.z + 3.0).abs() < 1e-4);
        input.key_up(KeyCode::KeyQ);

        // Holding RMB + scroll up scales flight speed above 1.0.
        input.button_down(MouseButton::Right);
        input.add_scroll(2.0);
        f.update(&input, 0.0);
        assert!(f.speed_scale() > 1.2);
        let scaled = f.speed_scale();
        input.end_frame();
        input.key_down(KeyCode::KeyW);
        let x0 = f.camera.position.x;
        f.update(&input, 0.1);
        assert!(((f.camera.position.x - x0) - 3.0 * scaled).abs() < 1e-3);
        input.key_up(KeyCode::KeyW);
        input.button_up(MouseButton::Right);

        // Holding RMB + scroll up scales flight speed up to `MAX_SPEED_SCALE` (40.0x) and
        // clamps cleanly; holding Shift alone does not consume scroll events.
        let mut fast = fly();
        let mut rmb_in = Input::default();
        rmb_in.button_down(MouseButton::Right);
        rmb_in.add_scroll(10.0);
        fast.update(&rmb_in, 0.0);
        assert!(
            (fast.speed_scale() - SPEED_WHEEL_STEP.powf(10.0)).abs() < 1e-3,
            "rmb+wheel scale {}",
            fast.speed_scale()
        );
        assert!(
            (fast.speed_mps(true) - fast.speed_scale() * 12.0).abs() < 1e-3,
            "boosted m/s {}",
            fast.speed_mps(true)
        );
        assert!(
            (fast.turbo_speed_mps() - fast.speed_scale() * 96.0).abs() < 1e-3,
            "turbo m/s {}",
            fast.turbo_speed_mps()
        );
        rmb_in.end_frame();
        rmb_in.add_scroll(100.0);
        fast.update(&rmb_in, 0.0);
        assert_eq!(fast.speed_scale(), MAX_SPEED_SCALE);
        assert_eq!(MAX_SPEED_SCALE, 40.0);

        let mut shift_only = fly();
        let mut shift_in = Input::default();
        shift_in.key_down(KeyCode::ShiftLeft);
        shift_in.add_scroll(10.0);
        shift_only.update(&shift_in, 0.0);
        assert_eq!(shift_only.speed_scale(), 1.0);

        // Middle-drag pans camera position without rotating yaw or pitch.
        let mut pan_fly = fly();
        let mut pan_in = Input::default();
        pan_in.button_down(MouseButton::Middle);
        pan_in.add_mouse_delta(50.0, 25.0);
        pan_fly.update(&pan_in, 0.0);
        assert_eq!(pan_fly.camera.yaw, 0.0);
        assert_eq!(pan_fly.camera.pitch, 0.0);
        let (_, right, up) = pan_fly.camera.basis();
        let expected = (-right * 50.0 + up * 25.0) * PAN_PER_COUNT;
        assert!((pan_fly.camera.position - expected).length() < 1e-4);
    }

    #[test]
    fn five_cm_flight_and_walk_match_ten_cm_meters() {
        let mut f5 = fly().with_voxel_size(0.05);
        let mut input = Input::default();
        input.key_down(KeyCode::KeyW);
        f5.update(&input, 0.5);
        // 3 m/s * 0.5 s = 1.5 m = 30 voxels at 0.05 m.
        assert!((f5.camera.position.x * 0.05 - 1.5).abs() < 1e-4);

        let w5 = floor_world().with_voxel_size(0.05);
        let mut cam = camera_at(Vec3::new(1.0, 1.0, 40.0), 0.0);
        let mut walk = Walk::at_camera(&w5, &cam).unwrap();
        let idle = Input::default();
        for _ in 0..30 {
            walk.update(&w5, &idle, &mut cam, 1.0 / 60.0 + 1e-6);
        }
        assert!(walk.state.grounded);
        assert_eq!(walk.state.foot.0[2], 0);
        let x0 = walk.state.foot.0[0];
        for _ in 0..60 {
            walk.update(&w5, &input, &mut cam, 1.0 / 60.0 + 1e-6);
        }
        let dist_m = (walk.state.foot.0[0] - x0) as f32 / FIXED_ONE as f32 * 0.05;
        assert!((dist_m - 3.0).abs() < 1e-4, "walked {dist_m} m");
        assert!((cam.position.z * 0.05 - 1.7).abs() < 1e-4);
    }

    /// Plan 0166 Phase 3: `Shift` + `Ctrl` (left or right modifiers) flies at `TURBO` (`32x`
    /// base = `8x` `Shift` boost = `96 m/s` at `1.0x`), `Ctrl` alone stays at base speed, and
    /// releasing `Ctrl` returns immediately to `BOOST` (`4x`).
    #[test]
    fn shift_ctrl_turbo_flies_at_32x_and_drops_back_on_ctrl_release() {
        let mut base_in = Input::default();
        base_in.key_down(KeyCode::KeyW);
        let base_step = fly_distance(&mut fly(), &base_in);
        assert!((base_step - 3.0).abs() < 1e-4, "base {base_step}");

        // Ctrl alone does not boost.
        for ctrl in [KeyCode::ControlLeft, KeyCode::ControlRight] {
            let mut ctrl_in = Input::default();
            ctrl_in.key_down(KeyCode::KeyW);
            ctrl_in.key_down(ctrl);
            let d = fly_distance(&mut fly(), &ctrl_in);
            assert!((d - base_step).abs() < 1e-4, "{ctrl:?} alone: {d}");
        }

        // Either Shift key boosts 4x, either Shift + either Ctrl boosts 32x (8x Shift), and
        // releasing Ctrl drops straight back to 4x on the next frame.
        for shift in [KeyCode::ShiftLeft, KeyCode::ShiftRight] {
            for ctrl in [KeyCode::ControlLeft, KeyCode::ControlRight] {
                let mut f = fly();
                let mut input = Input::default();
                input.key_down(KeyCode::KeyW);
                input.key_down(shift);
                let boost_step = fly_distance(&mut f, &input);
                assert!(
                    (boost_step - 4.0 * base_step).abs() < 1e-4,
                    "{shift:?} boost: {boost_step}"
                );

                input.key_down(ctrl);
                let turbo_step = fly_distance(&mut f, &input);
                assert!(
                    (turbo_step - 32.0 * base_step).abs() < 1e-3
                        && (turbo_step - 8.0 * boost_step).abs() < 1e-3,
                    "{shift:?}+{ctrl:?} turbo: {turbo_step}"
                );

                input.key_up(ctrl);
                let after_release = fly_distance(&mut f, &input);
                assert!(
                    (after_release - boost_step).abs() < 1e-4,
                    "{shift:?} after {ctrl:?} release: {after_release}"
                );
            }
        }
    }

    #[test]
    fn non_resident_chunks_refuse_at_camera_and_hold_tick_without_falling() {
        // Empty streamed world (`0` resident chunks): `at_camera` refuses rather than spawning in air.
        let empty = World::new(&svet_world::MaterialTable::new()).with_voxel_size(0.05);
        let cam_unloaded = camera_at(Vec3::new(10.0, 10.0, 40.0), 0.0);
        assert!(Walk::at_camera(&empty, &cam_unloaded).is_none());

        // Resident chunks `[-1..2, -1..1, -1..1)`: camera outside `x >= 128` (`cx = 2`) or
        // non-finite is refused.
        let w = floor_world().with_voxel_size(0.05);
        assert!(Walk::at_camera(&w, &camera_at(Vec3::new(140.0, 10.0, 40.0), 0.0)).is_none());
        assert!(Walk::at_camera(&w, &camera_at(Vec3::new(f32::NAN, 10.0, 40.0), 0.0)).is_none());
        assert!(
            Walk::at_camera(&w, &camera_at(Vec3::new(f32::INFINITY, 10.0, 40.0), 0.0)).is_none()
        );

        // Spawn near the eastern boundary (`x = 120`, `cx = 1`, unloaded `cx = 2` starts at `x = 128`):
        let cam_edge = camera_at(Vec3::new(120.0, 10.0, 34.0), 0.0);
        let mut walk = Walk::at_camera(&w, &cam_edge).expect("inside resident chunk");
        let before = walk.state;
        // Wishing `+x` by `8` voxels reaches `120 + 6 + 8 = 134 >= 128` (`cx = 2` non-resident),
        // so `tick` holds stationary without moving or falling!
        let lines = walk.tick(
            &w,
            &MoveInput {
                wish: [8 * FIXED_ONE, 0],
                jump: false,
                climb: false,
            },
        );
        assert!(lines.is_empty());
        assert_eq!(walk.state.foot, before.foot);
        assert_eq!(walk.state.vz, before.vz);

        // Climbing widens the horizontal AABB by `s.radius` (`120 + 6 + 6 + 1 = 133 >= 128`), so
        // chunk-boundary climbs also hold stationary instead of probing into unloaded `cx = 2`.
        let lines = walk.tick(
            &w,
            &MoveInput {
                wish: [0, 0],
                jump: false,
                climb: true,
            },
        );
        assert!(lines.is_empty());
        assert_eq!(walk.state.foot, before.foot);
        assert_eq!(walk.state.vz, before.vz);
    }
}
