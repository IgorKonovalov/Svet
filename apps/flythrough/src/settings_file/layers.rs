//! Layered render settings (`profile < file < flags < window`, ADR-0058, Plan 0073).
//!
//! Each layer above `Profile` (file, CLI flags, in-window edits) may name a base [`Profile`] and
//! override any subset of [`super::FIELDS`] leaves. The effective profile is the highest layer
//! naming one (`Floor` if none), and edits apply over it in order `file -> flag -> window`.

use super::fields::{FIELDS, field};
use std::collections::BTreeMap;
use svet_render::{Profile, RenderSettings};

/// Where an effective setting value came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    #[default]
    Profile,
    File,
    Flag,
    Window,
}

impl Source {
    /// Lower-case tag printed inside `[...]` in `--settings` and `inspect::tree`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::File => "file",
            Self::Flag => "flag",
            Self::Window => "window",
        }
    }
}

/// Mutable override layer index inside [`Layers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    File = 0,
    Flag = 1,
    Window = 2,
}

impl Layer {
    /// All override layers in precedence order (`File < Flag < Window`).
    pub const ALL: [Self; 3] = [Self::File, Self::Flag, Self::Window];

    /// The [`Source`] tag corresponding to this layer.
    pub const fn source(self) -> Source {
        match self {
            Self::File => Source::File,
            Self::Flag => Source::Flag,
            Self::Window => Source::Window,
        }
    }
}

/// Layered profile choices and per-leaf overrides (`profile < file < flags < window`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layers {
    /// Profile chosen by `[file, flag, window]`; `Profile::Floor` when all are `None`.
    pub profile: [Option<Profile>; 3],
    /// Canonical string edits by `[file, flag, window]`, keyed by [`super::FIELDS`] leaf name.
    pub edits: [BTreeMap<&'static str, String>; 3],
}

impl Layers {
    /// Sets the profile choice for `layer`.
    pub fn set_profile(&mut self, layer: Layer, profile: Option<Profile>) {
        self.profile[layer as usize] = profile;
    }

    /// Sets one validated leaf override in `layer`.
    pub fn set_edit(
        &mut self,
        layer: Layer,
        name: &str,
        value: impl Into<String>,
    ) -> Result<(), String> {
        let row = field(name).ok_or_else(|| format!("unknown render setting {name:?}"))?;
        let value = value.into();
        let mut probe = RenderSettings::profile(self.effective_profile());
        (row.set)(&mut probe, &value)?;
        self.edits[layer as usize].insert(row.name, (row.get)(&probe));
        Ok(())
    }

    /// Records a leaf override directly from an already-valid [`RenderSettings`] snapshot.
    pub fn record_from(&mut self, layer: Layer, name: &str, settings: &RenderSettings) {
        if let Some(row) = field(name) {
            self.edits[layer as usize].insert(row.name, (row.get)(settings));
        }
    }

    /// Records every leaf where `after` differs from `before` into `layer`.
    pub fn record_diff(&mut self, layer: Layer, before: &RenderSettings, after: &RenderSettings) {
        for row in FIELDS {
            let a = (row.get)(after);
            if a != (row.get)(before) {
                self.edits[layer as usize].insert(row.name, a);
            }
        }
    }

    /// Effective base profile: highest layer naming one, else [`Profile::Floor`].
    pub fn effective_profile(&self) -> Profile {
        self.profile[Layer::Window as usize]
            .or(self.profile[Layer::Flag as usize])
            .or(self.profile[Layer::File as usize])
            .unwrap_or(Profile::Floor)
    }

    /// Source of [`Self::effective_profile`].
    pub fn profile_source(&self) -> Source {
        if self.profile[Layer::Window as usize].is_some() {
            Source::Window
        } else if self.profile[Layer::Flag as usize].is_some() {
            Source::Flag
        } else if self.profile[Layer::File as usize].is_some() {
            Source::File
        } else {
            Source::Profile
        }
    }

    /// Highest layer overriding `name`, or [`Source::Profile`] when untouched.
    pub fn source_of(&self, name: &str) -> Source {
        if self.edits[Layer::Window as usize].contains_key(name) {
            Source::Window
        } else if self.edits[Layer::Flag as usize].contains_key(name) {
            Source::Flag
        } else if self.edits[Layer::File as usize].contains_key(name) {
            Source::File
        } else {
            Source::Profile
        }
    }

    /// Resolves `profile < file < flags < window` into effective [`RenderSettings`] and per-leaf
    /// [`Source`] tags.
    pub fn resolve(&self) -> (RenderSettings, BTreeMap<&'static str, Source>) {
        let mut settings = RenderSettings::profile(self.effective_profile());
        let mut sources: BTreeMap<&'static str, Source> =
            FIELDS.iter().map(|r| (r.name, Source::Profile)).collect();
        for layer in Layer::ALL {
            for (&name, val) in &self.edits[layer as usize] {
                if let Some(row) = field(name)
                    && (row.set)(&mut settings, val).is_ok()
                {
                    sources.insert(row.name, layer.source());
                }
            }
        }
        (settings, sources)
    }

    /// Applies the file-layer edits that were not superseded by CLI flags or in-window edits onto
    /// `settings`.
    pub fn apply_file_under_flags(&self, settings: &mut RenderSettings) {
        for (&name, val) in &self.edits[Layer::File as usize] {
            if self.edits[Layer::Flag as usize].contains_key(name)
                || self.edits[Layer::Window as usize].contains_key(name)
            {
                continue;
            }
            if let Some(row) = field(name) {
                let _ = (row.set)(settings, val);
            }
        }
    }

    /// Profile written by `settings save`: window or file choice, else `Floor` (omits CLI flags).
    pub fn save_profile(&self) -> Profile {
        self.profile[Layer::Window as usize]
            .or(self.profile[Layer::File as usize])
            .unwrap_or(Profile::Floor)
    }

    /// Effective settings built from `save_profile()` plus `file` and `window` edits only (omits
    /// CLI flags), alongside the list of leaves that differ from `save_profile()`.
    pub fn save_snapshot(&self) -> (Profile, RenderSettings, Vec<&'static str>) {
        let profile = self.save_profile();
        let base = RenderSettings::profile(profile);
        let mut merged = base.clone();
        for layer in [Layer::File, Layer::Window] {
            for (&name, val) in &self.edits[layer as usize] {
                if let Some(row) = field(name) {
                    let _ = (row.set)(&mut merged, val);
                }
            }
        }
        let deltas = FIELDS
            .iter()
            .filter(|row| (row.get)(&merged) != (row.get)(&base))
            .map(|row| row.name)
            .collect();
        (profile, merged, deltas)
    }

    /// Clears persisted (`File`) and live (`Window`) overrides while leaving CLI `Flag` overrides
    /// intact (`settings reset`).
    pub fn reset(&mut self) {
        self.profile[Layer::File as usize] = None;
        self.profile[Layer::Window as usize] = None;
        self.edits[Layer::File as usize].clear();
        self.edits[Layer::Window as usize].clear();
    }
}
