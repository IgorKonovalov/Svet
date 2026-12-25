//! Line-numbered TOML reader and delta serializer over [`super::FIELDS`] (ADR-0058, Plan 0073).

use super::fields::{FIELDS, field};
use super::layers::Layers;
use super::path::ConfigTarget;
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use svet_render::{Profile, RenderSettings};

/// Header written on top of every saved `settings.toml` (ADR-0058).
pub const SAVE_HEADER: &str =
    "# Saved by svet-flythrough (ADR-0058). Manual comments are overwritten on save.\n\n";

/// One warning emitted while loading a `settings.toml` file, with a 1-based line number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadWarning {
    /// 1-based line number in the TOML source.
    pub line: usize,
    /// Key path (e.g. `"render.bloom_levels"`, `"profile"`, or `"<syntax>"`).
    pub key: String,
    /// Human-readable reason the entry was ignored.
    pub message: String,
}

impl LoadWarning {
    /// Formats `<path> line <line>: <key>: <message>` for stderr and HUD notices.
    pub fn display_with(&self, path_label: &str) -> String {
        format!(
            "{path_label} line {}: {}: {}",
            self.line, self.key, self.message
        )
    }
}

impl std::fmt::Display for LoadWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}: {}", self.line, self.key, self.message)
    }
}

/// Result of parsing a `settings.toml` document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadResult {
    /// Valid `profile` choice from the file, if present.
    pub profile: Option<Profile>,
    /// Validated per-leaf edits from `[render]`, keyed by `RenderSettings::FIELDS` leaf name.
    pub edits: BTreeMap<&'static str, String>,
    /// Line-numbered warnings for syntax errors, unknown keys, type mismatches or out-of-range
    /// values; every warning leaves the affected setting at its profile value.
    pub warnings: Vec<LoadWarning>,
}

/// Converts a byte offset in `text` to a 1-based line number.
fn line_of(text: &str, byte_offset: usize) -> usize {
    let clamped = byte_offset.min(text.len());
    text.as_bytes()[..clamped]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

type SpannedTable = BTreeMap<toml::Spanned<String>, toml::Spanned<toml::Value>>;

/// Parses TOML text into a [`LoadResult`] with line-numbered warnings on invalid entries.
pub fn load_str(text: &str) -> LoadResult {
    let mut out = LoadResult::default();
    let doc: SpannedTable = match toml::from_str(text) {
        Ok(t) => t,
        Err(err) => {
            let line = err.span().map_or(1, |r| line_of(text, r.start));
            out.warnings.push(LoadWarning {
                line,
                key: "<syntax>".to_owned(),
                message: err.message().to_owned(),
            });
            return out;
        }
    };

    // Pass 1: parse top-level keys (`profile` and `render`), warning on anything unknown.
    let mut render_span: Option<std::ops::Range<usize>> = None;
    for (k, v) in &doc {
        let key = k.get_ref().as_str();
        match key {
            "profile" => {
                let line = line_of(text, v.span().start);
                match v.get_ref().as_str() {
                    Some(name) => match Profile::from_name(name) {
                        Some(p) => out.profile = Some(p),
                        None => out.warnings.push(LoadWarning {
                            line,
                            key: "profile".to_owned(),
                            message: format!(
                                "unknown profile {name:?}; expected floor, portable, performance, high or rich"
                            ),
                        }),
                    },
                    None => out.warnings.push(LoadWarning {
                        line,
                        key: "profile".to_owned(),
                        message: "expected profile name string".to_owned(),
                    }),
                }
            }
            "render" => {
                if v.get_ref().is_table() {
                    render_span = Some(v.span());
                } else {
                    out.warnings.push(LoadWarning {
                        line: line_of(text, v.span().start),
                        key: "render".to_owned(),
                        message: "expected [render] table".to_owned(),
                    });
                }
            }
            other => {
                out.warnings.push(LoadWarning {
                    line: line_of(text, k.span().start),
                    key: other.to_owned(),
                    message: "unknown top-level key".to_owned(),
                });
            }
        }
    }

    if render_span.is_none() {
        return out;
    }

    // Re-parse with spanned keys/values so every nested leaf carries its exact line.
    let mut probe = RenderSettings::profile(out.profile.unwrap_or(Profile::Floor));
    if let Ok(SpannedNode::Table(root)) = toml::from_str::<SpannedNode>(text)
        && let Some((_, render_val)) = root.into_iter().find(|(k, _)| k.get_ref() == "render")
        && let SpannedNode::Table(render) = render_val.into_inner()
    {
        for (k, v) in render {
            let section = k.get_ref().as_str();
            let key_line = line_of(text, k.span().start);
            let val_line = line_of(text, v.span().start);
            match v.into_inner() {
                SpannedNode::Table(sub) => {
                    for (sk, sv) in sub {
                        let leaf = format!("{section}.{}", sk.get_ref());
                        let s_key_line = line_of(text, sk.span().start);
                        let s_val_line = line_of(text, sv.span().start);
                        match sv.into_inner() {
                            SpannedNode::Leaf(val) => {
                                apply_leaf(
                                    &leaf, &val, s_key_line, s_val_line, &mut probe, &mut out,
                                );
                            }
                            SpannedNode::Table(_) => {
                                out.warnings.push(LoadWarning {
                                    line: s_val_line,
                                    key: format!("render.{leaf}"),
                                    message: "expected scalar setting value, got table".to_owned(),
                                });
                            }
                        }
                    }
                }
                SpannedNode::Leaf(val) => {
                    apply_leaf(section, &val, key_line, val_line, &mut probe, &mut out);
                }
            }
        }
    }

    out
}

/// Recursive TOML node preserving byte spans on every table key and value without `serde_derive`.
enum SpannedNode {
    Table(BTreeMap<toml::Spanned<String>, toml::Spanned<SpannedNode>>),
    Leaf(toml::Value),
}

impl<'de> serde::Deserialize<'de> for SpannedNode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NodeVisitor;
        impl<'de> serde::de::Visitor<'de> for NodeVisitor {
            type Value = SpannedNode;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("any TOML value")
            }
            fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E> {
                Ok(SpannedNode::Leaf(toml::Value::Boolean(v)))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
                Ok(SpannedNode::Leaf(toml::Value::Integer(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
                let n = i64::try_from(v).map_err(|_| E::custom("integer out of range"))?;
                Ok(SpannedNode::Leaf(toml::Value::Integer(n)))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Self::Value, E> {
                Ok(SpannedNode::Leaf(toml::Value::Float(v)))
            }
            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
                Ok(SpannedNode::Leaf(toml::Value::String(v.to_owned())))
            }
            fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
                Ok(SpannedNode::Leaf(toml::Value::String(v)))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = seq.next_element::<toml::Value>()? {
                    out.push(v);
                }
                Ok(SpannedNode::Leaf(toml::Value::Array(out)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut out = BTreeMap::new();
                while let Some((k, v)) =
                    map.next_entry::<toml::Spanned<String>, toml::Spanned<SpannedNode>>()?
                {
                    out.insert(k, v);
                }
                Ok(SpannedNode::Table(out))
            }
        }
        deserializer.deserialize_any(NodeVisitor)
    }
}

fn apply_leaf(
    leaf: &str,
    val: &toml::Value,
    key_line: usize,
    val_line: usize,
    probe: &mut RenderSettings,
    out: &mut LoadResult,
) {
    let Some(row) = field(leaf) else {
        out.warnings.push(LoadWarning {
            line: key_line,
            key: format!("render.{leaf}"),
            message: "unknown render setting".to_owned(),
        });
        return;
    };
    let saved = probe.clone();
    match (row.from_toml)(probe, val) {
        Ok(()) => {
            out.edits.insert(row.name, (row.get)(probe));
        }
        Err(message) => {
            *probe = saved;
            out.warnings.push(LoadWarning {
                line: val_line,
                key: format!("render.{leaf}"),
                message,
            });
        }
    }
}

/// Serializes `layers`'s persisted profile + `file`/`window` deltas (omitting CLI flags) as TOML.
pub fn format_save_toml(layers: &Layers) -> Result<String, String> {
    let (profile, merged, deltas) = layers.save_snapshot();
    format_delta_toml(profile, &merged, &deltas)
}

/// Serializes every leaf of `settings` against `profile` (all 62 leaves if `all`, else deltas).
pub fn format_settings_toml(
    profile: Profile,
    settings: &RenderSettings,
    all: bool,
) -> Result<String, String> {
    let base = RenderSettings::profile(profile);
    let keys: Vec<&'static str> = FIELDS
        .iter()
        .filter(|row| all || (row.get)(settings) != (row.get)(&base))
        .map(|row| row.name)
        .collect();
    format_delta_toml(profile, settings, &keys)
}

fn format_delta_toml(
    profile: Profile,
    settings: &RenderSettings,
    keys: &[&'static str],
) -> Result<String, String> {
    let mut root = toml::Table::new();
    root.insert(
        "profile".to_owned(),
        toml::Value::String(profile.name().to_owned()),
    );
    if !keys.is_empty() {
        let mut render = toml::Table::new();
        for &name in keys {
            let Some(row) = field(name) else { continue };
            let val = (row.to_toml)(settings);
            match row.toml_path() {
                (None, leaf) => {
                    render.insert(leaf.to_owned(), val);
                }
                (Some(section), leaf) => {
                    let sub = render
                        .entry(section.to_owned())
                        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
                    if let toml::Value::Table(t) = sub {
                        t.insert(leaf.to_owned(), val);
                    }
                }
            }
        }
        root.insert("render".to_owned(), toml::Value::Table(render));
    }
    let body = toml::to_string_pretty(&root).map_err(|e| format!("TOML encode failed: {e}"))?;
    Ok(format!("{SAVE_HEADER}{body}"))
}

/// Loads `path` from disk. A missing file returns an empty [`LoadResult`] with zero warnings; an
/// unreadable file records a line-1 I/O warning and falls back to profile values.
pub fn load_file(path: &Path) -> LoadResult {
    match std::fs::read_to_string(path) {
        Ok(text) => load_str(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => LoadResult::default(),
        Err(e) => LoadResult {
            profile: None,
            edits: BTreeMap::new(),
            warnings: vec![LoadWarning {
                line: 1,
                key: "<io>".to_owned(),
                message: e.to_string(),
            }],
        },
    }
}

/// Loads [`ConfigTarget`], returning `(Some(path), result)` when active or `(None, empty)` when
/// disabled/unavailable.
pub fn load_target(target: &ConfigTarget) -> (Option<PathBuf>, LoadResult) {
    match target.load_path() {
        Some(p) => (Some(p.to_path_buf()), load_file(p)),
        None => (None, LoadResult::default()),
    }
}

/// Sibling `.tmp` path used for atomic writes to `path`.
pub fn tmp_path_for(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".tmp");
    PathBuf::from(os)
}

/// Atomically writes `layers`'s persisted profile + `file`/`window` deltas (omitting CLI flags)
/// to `path` via sibling `.tmp` write + `sync_all` + `rename`. Returns the number of delta keys
/// written.
pub fn save_atomic(path: &Path, layers: &Layers) -> Result<usize, String> {
    let (_, _, deltas) = layers.save_snapshot();
    let count = deltas.len();
    let text = format_save_toml(layers)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    let tmp = tmp_path_for(path);
    let write_res = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("write {}: {e}", tmp.display()));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "rename {} -> {}: {e}",
            tmp.display(),
            path.display()
        ));
    }
    Ok(count)
}

/// Removes `path` if it exists (`settings reset`). Returns `Ok(true)` if a file was removed.
pub fn reset_file(path: &Path) -> Result<bool, String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("remove {}: {e}", path.display())),
    }
}
