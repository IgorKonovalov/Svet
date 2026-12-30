//! Walk mode character controller stepping, surface wave impulses, and [`CutawayMode`]
//! extracted from `fly.rs`.

use svet_render::WaveImpulse;
use svet_render::settings::LookSettings;
use svet_sim::{CharacterController, CharacterState, ControllerSettings, MoveInput, overlaps};
use svet_world::{AIR, CHUNK_EDGE, ChunkCoord, FIXED_ONE, Fixed3, World};

use super::*;

/// Controller ticks per second; parameters below are per tick.
pub const TICK_HZ: f32 = 60.0;
/// At most this many ticks catch up in one frame; a longer stall drops time.
pub(super) const MAX_TICKS_PER_FRAME: u32 = 8;
/// The eye above the foot: 1.7 m.
pub(super) const EYE: f32 = 17.0;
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
    pub(super) voxel_size: f32,
    /// Seconds not yet spent on ticks.
    pub(super) pending: f32,
    /// The last tick found the body embedded, so `walk: embedded` prints once per episode.
    pub(super) embedded: bool,
    /// Pending client-side surface wave impulses emitted by wading/swimming ticks this frame.
    pub(super) waves: [WaveImpulse; MAX_TICKS_PER_FRAME as usize],
    pub(super) wave_count: u8,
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
