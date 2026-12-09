//! The start-up banner's rows of the mirror and the bake thread, and the far field's row.

/// The mirror's packing row of the HUD and the banner: `mirror pack inline` or `... workers`.
pub fn mirror_pack_row(p: svet_render::Packing) -> String {
    format!("mirror pack {}", p.name())
}

/// The streamed mirror's sync budget in the start-up banner (`--sync-ms`):
/// `mirror sync 6 ms a frame`, or `mirror sync unbudgeted` under `--sync-ms 0`.
pub fn mirror_sync_row(t: Option<std::time::Duration>) -> String {
    match t {
        Some(d) => format!("mirror sync {} ms a frame", d.as_millis()),
        None => "mirror sync unbudgeted".to_owned(),
    }
}

/// The bake thread's apply cap in the start-up banner (`--apply-mib`):
/// `bake apply 2 MiB a frame`.
pub fn bake_apply_row(mib: usize) -> String {
    format!("bake apply {mib} MiB a frame")
}

/// The menu's `far field` cycle: drawn, drawn in the `levels` view, off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FarMode {
    On,
    /// Drawn, each hit tinted by its level (`svet_render::debug::set_far_levels_view`).
    Levels,
    Off,
}

impl FarMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Levels => "levels",
            Self::Off => "off",
        }
    }

    /// The mode after `self` in the menu's cycle: on, levels, off.
    pub fn next(self) -> Self {
        match self {
            Self::On => Self::Levels,
            Self::Levels => Self::Off,
            Self::Off => Self::On,
        }
    }
}

/// The far field as the banner names it: `far field on, 3 levels to 1024 m, normals
/// gradient, rule level`, `far field levels, ...`, `far field off`, and under the field look
/// `far field off (field look)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FarRow {
    pub mode: FarMode,
    /// Clip levels streamed, and the far limit in metres.
    pub levels: u8,
    pub limit_m: u32,
    /// The clip normal is the face's (the reading hook `far_face`), not the gradient's.
    pub face: bool,
    /// `--far-rule`: `level` (`MipRule::Half`) or `volume` (`MipRule::HalfVolume`).
    pub rule: &'static str,
}

impl FarRow {
    /// Whether the frame draws the far field: its mode on or levels, and not the field look.
    pub fn on(&self, field_look: bool) -> bool {
        self.mode != FarMode::Off && !field_look
    }

    /// The banner's words for the row under the field look or not.
    pub fn write(&self, out: &mut String, field_look: bool) {
        use std::fmt::Write as _;
        if field_look {
            out.push_str("far field off (field look)");
            return;
        }
        let _ = write!(out, "far field {}", self.mode.name());
        if self.mode != FarMode::Off {
            let _ = write!(
                out,
                ", {} levels to {} m, normals {}, rule {}",
                self.levels,
                self.limit_m,
                if self.face { "face" } else { "gradient" },
                self.rule
            );
        }
    }
}
