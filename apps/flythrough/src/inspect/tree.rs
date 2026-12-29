//! The protocol's rows over the menu's entries: `tree`'s `entry` rows, an entry found by its
//! label, the nearest labels a miss names, and the shared join to [`crate::settings_file::FIELDS`]
//! (`Layers` source tags and metric `[metres]` distance annotations, ADR-0058, Plan 0073).

use crate::hud::Modes;
use crate::hud::menu::{Entry, EntryKind, RunView, entries};
use crate::settings_file::{FIELDS, FieldKind, FieldRow, Layers, Source, field_by_menu_label};
use crate::toggles::Act;
use svet_render::{Profile, RenderSettings};

/// An entry's kind as the protocol names it: `flip` (a switch or a cycle `Enter` flips),
/// `number` (stepped up or down in its range) or `action` (run once).
pub fn kind(e: &Entry) -> &'static str {
    if e.is_number() {
        "number"
    } else {
        match e.kind {
            EntryKind::Toggle(_) => "flip",
            EntryKind::Action(_) => "action",
        }
    }
}

/// `text` as one field: a tab or a line break in it becomes a space, so it cannot split the
/// line; an empty field is `-`.
pub use svet_runtime::inspect::field;

/// Shared [`FieldRow`] backing a menu / inspector entry `label`, if it maps to a
/// [`RenderSettings::FIELDS`] leaf.
pub fn field_row(label: &str) -> Option<&'static FieldRow> {
    field_by_menu_label(label)
}

/// Effective [`Source`] (`profile < file < flag < window`) for a menu / inspector entry `label`,
/// or `None` when `label` does not map to a `RenderSettings::FIELDS` leaf.
pub fn entry_source(label: &str, layers: &Layers) -> Option<Source> {
    if label == "profile" {
        return Some(layers.profile_source());
    }
    field_row(label).map(|row| layers.source_of(row.name))
}

/// Metric distance annotation (`[metres]`) for a menu / inspector entry `label`, using the same
/// shared [`FieldRow`] formatter as `--settings`.
pub fn entry_meters(
    label: &str,
    settings: &RenderSettings,
    profile: Profile,
    voxel_size: f32,
) -> Option<String> {
    field_row(label).and_then(|row| row.meters_text(settings, profile, voxel_size))
}

/// One inspector row per [`RenderSettings::FIELDS`] leaf driven by [`crate::settings_file::FIELDS`],
/// carrying `setting\tNAME\tAPPLY\t[SOURCE]\tVALUE[\t[METRES]]`.
pub fn setting_rows(settings: &RenderSettings, layers: &Layers, voxel_size: f32) -> Vec<String> {
    let profile = layers.effective_profile();
    FIELDS
        .iter()
        .map(|row| {
            let src = format!("[{}]", layers.source_of(row.name).name());
            let val = (row.get)(settings);
            let mut cols = vec![
                "setting".to_owned(),
                field(row.name),
                field(row.apply.name()),
                src,
                field(&val),
            ];
            if let Some(m) = row.meters_text(settings, profile, voxel_size) {
                cols.push(field(&format!("[{m}]")));
            }
            cols.join("\t")
        })
        .collect()
}

/// Choice text for one state of `e`, stripping any leading `:` left when `e.words` formats as
/// `<label>: <value>` so choices match `settings::current_choice` and `verbs::reads`.
fn choice_word(e: &Entry, m: &Modes, v: &RunView) -> String {
    let raw = e.number_words(m, v);
    raw.strip_prefix(':')
        .map_or(raw.as_str(), str::trim_start)
        .to_owned()
}

/// Pipe-separated enum choices for cycle and picker entries (`ComboBox` options in `svet-editor`,
/// Plan 0169 Phases 4 & 4b). Driven from [`crate::settings_file::FIELDS`] where the entry maps to
/// a `Choice` leaf; returns an empty list for boolean `on`/`off` switches, numbers, and plain
/// actions.
pub fn choices(e: &Entry, m: &Modes, v: &RunView) -> Vec<String> {
    match e.kind {
        EntryKind::Toggle(t) if t.number.is_none() => {
            if let Some(row) = field_row(e.label)
                && let FieldKind::Choice(opts) = row.kind
                && opts.len() >= 2
            {
                return opts.iter().map(|s| (*s).to_owned()).collect();
            }
            let start = e.words(m, v);
            let mut probe = m.clone();
            let mut out = vec![choice_word(e, &probe, v)];
            for _ in 0..32 {
                (t.flip)(&mut probe, 0.0);
                let w = e.words(&probe, v);
                if w == start {
                    break;
                }
                let val = choice_word(e, &probe, v);
                if !out.contains(&val) {
                    out.push(val);
                }
            }
            if out.len() <= 2 && out.iter().all(|s| s == "on" || s == "off") {
                return Vec::new();
            }
            if out.len() >= 2 { out } else { Vec::new() }
        }
        EntryKind::Action(a) if a.act == Act::Profile => svet_render::Profile::ALL
            .iter()
            .map(|p| p.name().to_owned())
            .collect(),
        EntryKind::Action(a) if a.act == Act::NextSource => crate::cli::SOURCES
            .iter()
            .filter_map(|mode| mode.source_name().map(str::to_owned))
            .collect(),
        EntryKind::Action(a) if a.act == Act::Picker => {
            let mut out = vec!["none".to_owned()];
            out.extend(
                m.walkers
                    .library
                    .order()
                    .into_iter()
                    .filter_map(|i| m.walkers.library.entries.get(i).map(|e| e.name.clone())),
            );
            out
        }
        EntryKind::Action(a) if a.act == Act::StructurePicker => {
            let mut out = vec!["none".to_owned()];
            out.extend(
                m.structures
                    .order()
                    .into_iter()
                    .filter_map(|j| m.structures.entries.get(j).map(|e| e.name.clone())),
            );
            out
        }
        EntryKind::Action(a) if a.act == Act::LightPicker => vec![
            "none".to_owned(),
            crate::lights::LightPlaceKind::Analytic.name().to_owned(),
            crate::lights::LightPlaceKind::VoxelLamp.name().to_owned(),
        ],
        EntryKind::Action(a) if a.act == Act::MediaPicker => vec![
            "none".to_owned(),
            crate::lights::MediaPlaceKind::FogBox.name().to_owned(),
            crate::lights::MediaPlaceKind::SmokePlume.name().to_owned(),
            crate::lights::MediaPlaceKind::FirePlume.name().to_owned(),
        ],
        EntryKind::Action(a) if a.act == Act::ClipSelect => {
            let w = &m.walkers;
            w.preview
                .as_ref()
                .or_else(|| w.aimed.and_then(|id| w.placed.iter().find(|p| p.id == id)))
                .or_else(|| w.placed.last())
                .and_then(|p| w.library.entries.get(p.entry)?.viewer()?.loaded.as_ref())
                .map(|l| l.clips.iter().map(|(n, _)| n.clone()).collect())
                .unwrap_or_default()
        }
        EntryKind::Action(a) if a.act == Act::VariantSelect => m.walkers.active_variant_choices(),
        _ => Vec::new(),
    }
}

/// The `entry` row of `e` at `m` and `v`: `entry GROUP LABEL KIND WORDS KEYS RANGE NEEDS`,
/// tab-separated, `-` for no keys, no range or nothing needed, with an optional trailing 9th
/// field of pipe-separated enum choices for cycle entries (Plan 0169 Phase 4).
pub fn entry_row(e: &Entry, m: &Modes, v: &RunView) -> String {
    let needs = e.available(m, v).err().unwrap_or("");
    let opts = choices(e, m, v);
    let mut cols = vec![
        "entry".to_owned(),
        field(e.group.name()),
        field(e.label),
        kind(e).to_owned(),
        field(&e.words(m, v)),
        field(&e.keys()),
        field(&e.range(m, v).unwrap_or_default()),
        field(needs),
    ];
    if !opts.is_empty() {
        cols.push(field(&opts.join("|")));
    }
    cols.join("\t")
}

/// `entry_row` enriched with an optional 10th tab-separated metadata column carrying `[metres]`
/// (when backed by a distance leaf not already showing metres in `words`) and `[source]` (when
/// overridden above `profile`). Columns `0..=8` stay identical to [`entry_row`] (`col[8]` is `-`
/// when choices are absent and column 9 is emitted) so widget classification and existing tests
/// keep exact `words` text.
pub fn entry_row_with_layers(
    e: &Entry,
    m: &Modes,
    v: &RunView,
    settings: &RenderSettings,
    layers: &Layers,
) -> String {
    let needs = e.available(m, v).err().unwrap_or("");
    let opts = choices(e, m, v);
    let words = e.words(m, v);
    let mut meta_parts = Vec::new();
    if let Some(meters) = entry_meters(e.label, settings, layers.effective_profile(), m.voxel_size)
        && !words.contains(" m")
    {
        meta_parts.push(format!("[{meters}]"));
    }
    if let Some(src) = entry_source(e.label, layers)
        && src != Source::Profile
    {
        meta_parts.push(format!("[{}]", src.name()));
    }
    let meta = meta_parts.join(" ");
    let mut cols = vec![
        "entry".to_owned(),
        field(e.group.name()),
        field(e.label),
        kind(e).to_owned(),
        field(&words),
        field(&e.keys()),
        field(&e.range(m, v).unwrap_or_default()),
        field(needs),
    ];
    if !meta.is_empty() {
        cols.push(if opts.is_empty() {
            "-".to_owned()
        } else {
            field(&opts.join("|"))
        });
        cols.push(field(&meta));
    } else if !opts.is_empty() {
        cols.push(field(&opts.join("|")));
    }
    cols.join("\t")
}

/// The entry labelled `label` exactly.
pub fn find(label: &str) -> Option<Entry> {
    entries().find(|e| e.label == label)
}

/// The two labels nearest `label`: the longest shared start first, then the fewest edits.
pub fn nearest(label: &str) -> Vec<&'static str> {
    let mut all: Vec<(usize, usize, &'static str)> = entries()
        .map(|e| {
            let shared = label
                .chars()
                .zip(e.label.chars())
                .take_while(|(a, b)| a == b)
                .count();
            (usize::MAX - shared, edits(label, e.label), e.label)
        })
        .collect();
    all.sort();
    all.dedup_by_key(|x| x.2);
    all.into_iter().take(2).map(|x| x.2).collect()
}

/// The edit distance between `a` and `b` (insertions, deletions and substitutions of chars).
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diag + usize::from(ca != cb)).min(up + 1).min(row[j] + 1);
            diag = up;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_count_single_changes() {
        assert_eq!(edits("lampp", "lamp"), 1);
        assert_eq!(edits("lamp", "lamp"), 0);
        assert_eq!(edits("", "abc"), 3);
        assert_eq!(edits("kitten", "sitting"), 3);
    }

    #[test]
    fn a_field_keeps_one_line() {
        assert_eq!(field("a\tb\nc"), "a b c");
        assert_eq!(field(""), "-");
    }
}
