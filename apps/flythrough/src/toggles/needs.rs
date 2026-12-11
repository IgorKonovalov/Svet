//! What a menu entry needs of the run to act ([`Needs`]).

use crate::hud::Modes;
use crate::hud::menu::RunView;

/// What an entry needs of the run to act, and the flag that gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    /// `--audio`: the output, the mixer and its trims.
    Audio,
    /// `--pan DEG`: the pan to switch.
    Pan,
    /// `--path NAME`: a camera path to resume.
    Path,
    /// `--castle`: the castle's shots.
    Castle,
    /// `--model PATH`: the viewer's clips.
    Model,
    /// A placed entity: its clip, cycled or paused.
    Placed,
    /// A bounded world (`--level`): walking, which a streamed world refuses.
    Bounded,
    /// A bounded world (`--level`): the coarse grid and the collapse it feeds.
    Coarse,
    /// A sky over the world (`--sky on`, the outdoor source's default): the clock.
    Sky,
    /// The outdoor hills (`--source outdoor`): their trees.
    Outdoor,
    /// A build with the frame profiler's feature (`crate::profiler::freeze`).
    Profiler,
    /// `--watch-shaders`: the modules to reload.
    Shaders,
    /// `--far-field on`: the far field placed, to switch on and off.
    FarField,
}

impl Needs {
    /// `Ok` when the run at `m` and `v` has what is needed, else the reason in words.
    pub fn check(self, m: &Modes, v: &RunView) -> Result<(), &'static str> {
        let (ok, why) = match self {
            Self::Audio => (v.audio.is_some(), "needs --audio"),
            Self::Pan => (m.pan.is_some(), "needs --pan"),
            Self::Path => (v.path, "needs --path"),
            Self::Castle => (v.castle, "needs --castle"),
            Self::Model => (v.model, "needs --model"),
            Self::Placed => (v.placed, "needs a placed entity"),
            Self::Bounded => (!v.streaming, "needs --level"),
            Self::Coarse => (v.coarse, "needs --level"),
            Self::Sky => (m.sky, "needs --sky on"),
            Self::Outdoor => (
                m.source.is_some_and(|s| s.starts_with("outdoor")),
                "needs --source outdoor",
            ),
            Self::Shaders => (!m.shaders.is_empty(), "needs --watch-shaders"),
            Self::FarField => (v.far, "needs --far-field"),
            Self::Profiler => return crate::profiler::freeze::needs(crate::profiler::BUILT),
        };
        if ok { Ok(()) } else { Err(why) }
    }
}
