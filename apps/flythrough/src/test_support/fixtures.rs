//! A test fixture cached on disk under `target/test-fixtures/`, keyed by the hash of every
//! input its build reads: nextest runs each test in a process of its own, so a fixture shared
//! across tests is built once per key, not once per binary. A file lock orders the tests that
//! ask at once (the first builds, the rest wait and read); a file whose key differs, or that
//! does not decode, is rebuilt.
//!
//! The trap: the key must hold every input, the code included. [`source_key`] hashes the
//! source files a build runs through; a file the build reaches that the caller leaves out of
//! its list lets a stale fixture pass.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use svet_world::hash::Fnv1a;

/// `target/test-fixtures/`, under `CARGO_TARGET_DIR` when set, else beside the running test
/// binary's profile directory (`<target>/<profile>/deps/<binary>`), falling back to the
/// workspace's `target/test-fixtures`.
pub fn dir() -> PathBuf {
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        return PathBuf::from(target).join("test-fixtures");
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.ancestors().find(|p| {
            p.file_name()
                .is_some_and(|n| n == "deps" || n == "examples")
        })
        && let Some(target) = parent.parent().and_then(Path::parent)
    {
        return target.join("test-fixtures");
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-fixtures")
}

/// The FNV-1a hash of the files under `paths` (each a file or a directory read recursively,
/// relative to the workspace root): every `.rs` file's path relative to the root and its
/// bytes, in sorted order, so an edit, a rename, an added or a removed file moves the key.
pub fn source_key(paths: &[&str]) -> u64 {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    source_key_under(&root, paths)
}

/// [`source_key`] under `root`.
pub fn source_key_under(root: &Path, paths: &[&str]) -> u64 {
    let mut files = Vec::new();
    for p in paths {
        collect(root, &root.join(p), &mut files);
    }
    files.sort();
    let mut h = Fnv1a::default();
    for (rel, path) in files {
        h.write(rel.as_bytes());
        h.write(&[0]);
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        h.write(&(bytes.len() as u64).to_le_bytes());
        h.write(&bytes);
    }
    h.finish()
}

fn collect(root: &Path, path: &Path, out: &mut Vec<(String, PathBuf)>) {
    if path.is_dir() {
        for e in fs::read_dir(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())) {
            collect(root, &e.expect("a directory entry").path(), out);
        }
    } else if path.extension().is_some_and(|x| x == "rs") {
        let rel = path.strip_prefix(root).unwrap_or(path);
        out.push((rel.to_string_lossy().replace('\\', "/"), path.to_owned()));
    } else {
        assert!(path.exists(), "{}: no such file", path.display());
    }
}

/// The fixture `name` for `key` from `dir`: read and decoded when its file is there and
/// decodes, else built, encoded, written (to a temporary file renamed into place) and
/// returned. The files of `name` under other keys are removed when it is written. Calls for
/// one `name` hold an exclusive lock on `<name>.lock` throughout, so one builds while the
/// others wait.
pub fn cached_in<T>(
    dir: &Path,
    name: &str,
    key: u64,
    encode: impl FnOnce(&T) -> Vec<u8>,
    decode: impl FnOnce(&[u8]) -> Option<T>,
    build: impl FnOnce() -> T,
) -> T {
    fs::create_dir_all(dir).expect("the fixture directory");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(format!("{name}.lock")))
        .expect("the fixture's lock file");
    lock.lock().expect("the fixture's lock");
    let path = dir.join(format!("{name}-{key:016x}.bin"));
    if let Ok(bytes) = fs::read(&path)
        && let Some(v) = decode(&bytes)
    {
        return v;
    }
    let v = build();
    let tmp = dir.join(format!("{name}-{key:016x}.tmp"));
    fs::write(&tmp, encode(&v)).expect("the fixture writes");
    fs::rename(&tmp, &path).expect("the fixture lands");
    let prefix = format!("{name}-");
    for e in fs::read_dir(dir).expect("the fixture directory").flatten() {
        let file = e.file_name();
        let file = file.to_string_lossy();
        if file.starts_with(&prefix) && e.path() != path {
            let _ = fs::remove_file(e.path());
        }
    }
    drop::<File>(lock);
    v
}

/// [`cached_in`] under [`dir`].
pub fn cached<T>(
    name: &str,
    key: u64,
    encode: impl FnOnce(&T) -> Vec<u8>,
    decode: impl FnOnce(&[u8]) -> Option<T>,
    build: impl FnOnce() -> T,
) -> T {
    cached_in(&dir(), name, key, encode, decode, build)
}
