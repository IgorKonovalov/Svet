//! Spatial audio: positional voices mixed to binaural stereo, played through `cpal`.
//!
//! The [`Mixer`] filters each voice through the head-related impulse responses of the
//! measured direction nearest to it ([`Hrtf`], SADIE II subject D2 shipped in `assets/`) and
//! renders blocks of interleaved stereo `f32` at [`RATE`] into a caller's buffer,
//! so every behaviour is testable without a device. [`Output`] moves a mixer onto the device
//! callback (ADR-0006): the callback owns it, drains a bounded command channel at the top of
//! each block and never blocks, allocates or frees for a command: what a voice leaves behind
//! goes back to the game thread through a [`Recycler`].
//!
//! Positions are in voxel units; the mixer and the probes turn them into metres with the
//! world's [`svet_world::World::voxel_size`]. A [`Sound`] is mono PCM at [`RATE`] that the
//! consumer decodes; the engine reads no audio files.
//!
//! This crate is the perceptual layer and is not deterministic by contract.
//!
//! ```
//! use svet_audio::*;
//!
//! let mut mixer = Mixer::new(Hrtf::sadie2_d2(), 0.1);
//! let tone: Vec<f32> = (0..4800).map(|n| (n as f32 * 0.1).sin()).collect();
//! mixer.apply(Command::Play(VoiceId(1), Sound::new(tone), PlaySettings::at([10.0, 0.0, 0.0])));
//! let mut out = vec![0.0; 2 * BLOCK];
//! mixer.render(&mut out, BLOCK);
//! assert!(out.iter().any(|&s| s != 0.0));
//! ```

mod acoustics;
mod command;
mod hrtf;
mod input;
mod mixer;
mod output;
mod reverb;
mod room_curve;
mod stream;
mod voice;
mod weather;

pub use acoustics::{
    Acoustics, BlockClock, Occlusion, Reflection, RoomEstimate, occlusion, occlusion_with,
    reflections,
};
#[cfg(feature = "test-support")]
pub use acoustics::{reflection_directions, reflection_keep, room_directions, taps};
pub use command::{Command, RoomTargets};
pub use hrtf::Hrtf;
pub use input::Microphone;
#[cfg(feature = "test-support")]
pub use mixer::TapSlot;
pub use mixer::{MixSettings, Mixer, Recycler};
pub use output::{Output, OutputStats};
#[cfg(feature = "test-support")]
pub use reverb::{ReverbClears, ReverbLine, ReverbNetwork};
pub use reverb::{ReverbSettings, TailLines};
pub use room_curve::RoomCurve;
pub use stream::{StreamMonitor, StreamReader, StreamWriter, VoiceStream};
pub use voice::{AcousticTargets, PlaySettings, Sound, Tap, VoiceId};
pub use weather::{ThunderStrike, WeatherAudio};

/// The mixer's, the tail's and the probes' tuning: capacities, ray counts, ranges, cadences and
/// slews. Each is the value the crate runs with; none is a setting.
pub mod tuning {
    pub use crate::acoustics::{
        MAX_T60_SECONDS, REFLECTION_RANGE_METERS, REFLECTION_RAYS, REFLECTION_SKIN_METERS,
        ROOM_COS_FLOOR, ROOM_INTERVAL_SECONDS, ROOM_MOVE_METERS, ROOM_RAYS, ROOM_RAYS_PER_UPDATE,
    };
    pub use crate::command::COMMAND_CAPACITY;
    pub use crate::mixer::{MAX_VOICES, TAP_JUMP_FRAMES, TAP_SILENT, TAP_SLEW_FRAMES_PER_FRAME};
    pub use crate::reverb::{
        REVERB_DELAY_SLEW_FRAMES_PER_FRAME, REVERB_LINES, REVERB_MAX_DELAY_FRAMES,
        REVERB_MAX_PREDELAY_FRAMES, REVERB_MIN_DELAY_FRAMES, TAIL_HANDOVER_RATIO,
    };
    pub use crate::room_curve::ROOM_CURVE_POINTS;
    pub use crate::stream::STREAM_CAPACITY_FRAMES;
    pub use crate::voice::{MAX_DELAY_FRAMES, MAX_TAPS, OPEN_CUTOFF_HZ};

    /// Metres per second.
    pub const SPEED_OF_SOUND: f32 = 343.0;
    /// Time constant of the one-pole smoother every per-voice gain moves through: 50 ms.
    pub const SMOOTHING_SECONDS: f32 = 0.05;
}

/// The mixer's sample rate in frames per second.
pub const RATE: u32 = 48_000;
/// Frames per mixer block: the unit of command draining and of filter crossfades.
pub const BLOCK: usize = 256;

/// The listener: a position and an orientation in voxel units. `right` is `forward x up`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    /// Voxel units.
    pub position: [f32; 3],
    /// Unit look direction.
    pub forward: [f32; 3],
    /// Unit up direction.
    pub up: [f32; 3],
}

impl Default for Listener {
    /// At the origin, facing +x with +z up.
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            forward: [1.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
        }
    }
}

/// What can go wrong opening or talking to the output.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AudioError {
    /// The host has no default output device.
    NoDevice,
    /// The host has no default input device.
    NoInputDevice,
    /// The device cannot open 48 kHz `f32` (stereo for output); names what it offered. A
    /// `String`, since `cpal` reports the offer as text, not as a type this crate can carry.
    Format(String),
    /// The command channel is full; the command was not sent.
    Busy,
    /// An HRIR pack failed validation.
    Pack(&'static str),
    /// A [`RoomCurve`]'s knots are malformed; names how.
    Curve(&'static str),
    /// The backend failed to build, start or keep the stream. A `String`: `cpal`'s message,
    /// kept as text so this enum stays `Clone + Eq` across `cpal`'s several error types.
    Stream(String),
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoDevice => write!(f, "no default output device"),
            Self::NoInputDevice => write!(f, "no default input device"),
            Self::Format(offered) => {
                write!(
                    f,
                    "the device cannot open 48 kHz f32 (stereo for output); it offers {offered}"
                )
            }
            Self::Busy => write!(f, "the audio command channel is full"),
            Self::Pack(why) => write!(f, "bad HRIR pack: {why}"),
            Self::Curve(why) => write!(f, "bad room curve: {why}"),
            Self::Stream(why) => write!(f, "audio stream: {why}"),
        }
    }
}

impl std::error::Error for AudioError {}

pub(crate) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

/// `a / |a|`, or `fallback` for a zero or non-finite vector. Large finite vectors whose
/// squared length overflows `f32` are scaled by their largest component before squaring.
pub(crate) fn normalize_or(a: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    if !a.iter().all(|c| c.is_finite()) {
        return fallback;
    }
    let l = length(a);
    if l.is_finite() {
        if l > 1e-12 {
            a.map(|c| c / l)
        } else {
            fallback
        }
    } else {
        let m = a[0].abs().max(a[1].abs()).max(a[2].abs());
        if !m.is_finite() || m <= 1e-12 {
            return fallback;
        }
        let s = a.map(|c| c / m);
        let sl = length(s);
        if sl.is_finite() && sl > 0.0 {
            s.map(|c| c / sl)
        } else {
            fallback
        }
    }
}
