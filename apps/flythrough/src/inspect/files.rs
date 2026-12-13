//! The `files` and `open` verbs (ADR-0115): the files a run can take, by kind, and a run
//! restarted on one. A kind is the flag that takes it: a `scene` is a `.vox` placed with
//! `--vox` (one beside a `.rig` of its name is that model's), a `model` a `.rig` viewed with
//! `--model`, `materials` a material table (`materials.txt`) read with `--materials`, and a
//! `path` one of the camera paths `--path` flies, which are compiled in and named, not files.

use super::session::err;
use std::path::{Path, PathBuf};

/// A file's kind, or a camera path's, as `files` names it, and the flag that takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Scene,
    Model,
    Materials,
    Path,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Model => "model",
            Self::Materials => "materials",
            Self::Path => "path",
        }
    }

    /// The flag a run takes this kind with.
    pub fn flag(self) -> &'static str {
        match self {
            Self::Scene => "--vox",
            Self::Model => "--model",
            Self::Materials => "--materials",
            Self::Path => "--path",
        }
    }

    /// The kind of the file at `path`, if the run takes it: by its extension, its name, and
    /// for a `.vox` whether a `.rig` of its name sits beside it.
    pub fn of_file(path: &Path) -> Option<Self> {
        let ext = path.extension().and_then(|e| e.to_str());
        match ext {
            Some("rig") => Some(Self::Model),
            Some("vox") if !path.with_extension("rig").is_file() => Some(Self::Scene),
            _ if path.file_name().is_some_and(|n| n == "materials.txt") => Some(Self::Materials),
            _ => None,
        }
    }
}

/// The files under `root` (every directory below it) the run takes, sorted by kind then path,
/// then every camera path by name.
pub fn list(root: &Path) -> Vec<(Kind, String)> {
    let mut found = Vec::new();
    walk(root, &mut found);
    let mut out: Vec<(Kind, String)> = found
        .into_iter()
        .filter_map(|p| Some((Kind::of_file(&p)?, p.display().to_string())))
        .collect();
    out.sort_by(|a, b| (a.0.name(), &a.1).cmp(&(b.0.name(), &b.1)));
    out.extend(
        crate::path::PATHS
            .iter()
            .map(|p| (Kind::Path, p.name.to_owned())),
    );
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for e in read.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// `files [DIR]`: `file KIND PATH` per file under `DIR` (the fly-through's assets folder when
/// none is given) and `file path NAME` per camera path, then `end`; `err 2` when `DIR` is no
/// directory.
pub fn files(dir: Option<&str>, out: &mut Vec<String>) {
    let root = dir.map_or_else(|| crate::assets::root().to_path_buf(), PathBuf::from);
    if !root.is_dir() {
        out.push(err(2, format!("{} is no directory", root.display())));
        return;
    }
    out.extend(
        list(&root)
            .into_iter()
            .map(|(k, p)| format!("file\t{}\t{}", k.name(), super::tree::field(&p))),
    );
    out.push("end".to_owned());
}

/// What `open TARGET` names: a camera path's name, or a file whose kind the run takes.
pub fn target(text: Option<&str>) -> Result<(Kind, String), String> {
    let Some(t) = text else {
        return Err(err(2, "open needs a file or a camera path"));
    };
    if crate::path::CameraPath::named(t).is_some() {
        return Ok((Kind::Path, t.to_owned()));
    }
    let p = Path::new(t);
    if !p.is_file() {
        return Err(err(2, format!("no file {t}")));
    }
    Kind::of_file(p).map(|k| (k, t.to_owned())).ok_or_else(|| {
        err(
            2,
            format!("{t}: the run takes a .vox, a .rig, a materials.txt or a camera path"),
        )
    })
}

/// `argv` with `kind`'s flag set to `value`: an earlier one and its value dropped, the pair
/// appended.
pub fn argv_with(argv: &[String], kind: Kind, value: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(argv.len() + 2);
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        if a == kind.flag() {
            it.next();
        } else {
            out.push(a.clone());
        }
    }
    out.extend([kind.flag().to_owned(), value.to_owned()]);
    out
}
