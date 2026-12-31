//! The surface ratchet (Plan 0071 Phase 0): the public methods of `Frame`, its light handles
//! (`LightStore`, `LightStoreMut`) and `GpuWorld` may shrink but not grow without a deliberate
//! bump here. The crate root's names are pinned by `scripts/check-surface.mjs`.
//!
//! The test reads the sources as text, on the CPU, with no device. It relies on rustfmt's
//! layout (CI checks it): an inherent block opens on a column-0 `impl Frame {` line and closes
//! on the first column-0 `}`, and its methods sit four spaces in, their attributes on the lines
//! above. It reads `src/frame/` for `Frame` and the handles and `src/gpu_world/` for
//! `GpuWorld`, subdirectories included.
//!
//! Beside the ratchet (Plan 0071 Phase 4): the apps reach no `svet_render::internals` item
//! outside their test code, and the calls that replaced the ones they did answer as the apps'
//! own arithmetic did.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// `pub fn` in every `impl Frame` block. Lower it when you cut; raise it only with a reason in
/// the commit (+1 `Frame::set_weather_zones` Plan 0182 Phase 2; +1 `Frame::push_rubble` Plan
/// 0196 Phase 1; +1 `Frame::set_grass_materials` Plan 0127 Phase 1; +1 `Frame::set_moon_map`
/// Plan 0209 Phase 1; +1 `Frame::prepare_startup` Plan 0212 Phase 2; +1
/// `Frame::set_foliage_materials` Plan 0174 Phase 1; +1 `Frame::clear_rubble` Plan 0226 Phase 1;
/// +2 `Frame::{invalidate_edit, resize_output}` Plan 0226 Phase 3).
const FRAME_PUB_FNS: usize = 79;
/// `pub fn` in every `impl LightStore` and `impl LightStoreMut` block together. Lower it when
/// you cut; raise it only with a reason in the commit.
const LIGHT_HANDLE_PUB_FNS: usize = 39;
/// `pub fn` in every `impl GpuWorld` block. Lower it when you cut; raise it only with a reason
/// in the commit (`+2` for `sync_far_skirt` and `far_skirt_bytes`, Plan 0202 Phase 1; `+1` for
/// `sync_and_submit`, Plan 0226 Phase 2).
const GPU_WORLD_PUB_FNS: usize = 60;
/// The files that hold an `impl Frame` block. A file that loses its block (moved, renamed or
/// merged) fails the test by name, so a count can't read 0 by accident; update the list with
/// the move.
const FRAME_FILES: &[&str] = &[
    "src/frame/apply.rs",
    "src/frame/bake_thread.rs",
    "src/frame/baked.rs",
    "src/frame/bloom.rs",
    "src/frame/clouds.rs",
    "src/frame/encode.rs",
    "src/frame/light_store.rs",
    "src/frame/lights.rs",
    "src/frame/media.rs",
    "src/frame/mod.rs",
    "src/frame/night.rs",
    "src/frame/output_binds.rs",
    "src/frame/pipelines.rs",
    "src/frame/probe_channel.rs",
    "src/frame/sky.rs",
    "src/frame/subvoxel.rs",
    "src/frame/upscale.rs",
    "src/frame/weather.rs",
];

/// The files that hold an `impl LightStore` or `impl LightStoreMut` block, checked like
/// [`FRAME_FILES`].
const LIGHT_HANDLE_FILES: &[&str] = &["src/frame/bake_thread.rs", "src/frame/baked.rs"];

/// The files that hold an `impl GpuWorld` block, checked like [`FRAME_FILES`].
const GPU_WORLD_FILES: &[&str] = &[
    "src/gpu_world/columns.rs",
    "src/gpu_world/image.rs",
    "src/gpu_world/lights.rs",
    "src/gpu_world/mod.rs",
    "src/gpu_world/slot.rs",
    "src/gpu_world/stage.rs",
    "src/gpu_world/window.rs",
];

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every `.rs` file under `dir`, as `(path relative to the crate, text)`, sorted by path.
fn sources(dir: &Path) -> Vec<(String, String)> {
    let root = crate_root();
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in fs::read_dir(&d).unwrap_or_else(|e| panic!("read {}: {e}", d.display())) {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|x| x == "rs") {
                let text = fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
                let rel = path
                    .strip_prefix(&root)
                    .expect("under the crate")
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, text));
            }
        }
    }
    out.sort();
    out
}

/// Whether `line` opens an inherent impl of `ty`: `impl Frame {`, `impl super::Frame {`,
/// `impl<'a> LightStore<'a> {`, `impl LightStore<'_> {`.
fn opens_impl(line: &str, ty: &str) -> bool {
    let Some(mut rest) = line.strip_prefix("impl") else {
        return false;
    };
    if let Some(generic) = rest.strip_prefix('<') {
        let Some(close) = generic.find('>') else {
            return false;
        };
        rest = &generic[close + 1..];
    }
    let Some(rest) = rest.strip_prefix(' ') else {
        return false;
    };
    let Some(path) = rest.strip_suffix(" {") else {
        return false;
    };
    let path = path.split_once('<').map_or(path, |(p, _)| p);
    path == ty || path.strip_suffix(ty).is_some_and(|p| p.ends_with("::"))
}

/// Whether `line` declares a public method four spaces in.
fn is_pub_fn(line: &str) -> bool {
    let Some(mut rest) = line.strip_prefix("    pub ") else {
        return false;
    };
    for q in ["const ", "async ", "unsafe "] {
        rest = rest.strip_prefix(q).unwrap_or(rest);
    }
    rest.starts_with("fn ")
}

/// Per file, the `pub fn` count over the inherent impl blocks of `ty`; a file is listed iff it
/// holds at least one block.
fn pub_fns(files: &[(String, String)], ty: &str) -> BTreeMap<String, usize> {
    let mut per_file = BTreeMap::new();
    for (path, text) in files {
        let mut inside = false;
        for line in text.lines() {
            if inside {
                if line == "}" {
                    inside = false;
                } else if is_pub_fn(line) {
                    *per_file.get_mut(path).expect("opened") += 1;
                }
            } else if opens_impl(line, ty) {
                inside = true;
                per_file.entry(path.clone()).or_insert(0);
            }
        }
        assert!(!inside, "{path}: an `impl {ty}` block never closes");
    }
    per_file
}

fn check_methods(tys: &[&str], dir: &str, expected: &[&str], pinned: usize) {
    let files = sources(&crate_root().join(dir));
    let mut per_file = BTreeMap::new();
    for ty in tys {
        for (path, n) in pub_fns(&files, ty) {
            *per_file.entry(path).or_insert(0) += n;
        }
    }
    let ty = tys.join("` and `");
    for want in expected {
        assert!(
            per_file.contains_key(*want),
            "expected an `impl {ty}` block in {want}, found none; blocks are in {:?}",
            per_file.keys().collect::<Vec<_>>()
        );
    }
    let total: usize = per_file.values().sum();
    assert!(
        total <= pinned,
        "`{ty}` has {total} pub fns, over the pinned {pinned}: {per_file:?}. Cut one, or raise \
         the pin with a reason in the commit"
    );
}

#[test]
fn frame_pub_fns_are_pinned() {
    check_methods(&["Frame"], "src/frame", FRAME_FILES, FRAME_PUB_FNS);
}

#[test]
fn light_handle_pub_fns_are_pinned() {
    check_methods(
        &["LightStore", "LightStoreMut"],
        "src/frame",
        LIGHT_HANDLE_FILES,
        LIGHT_HANDLE_PUB_FNS,
    );
}

#[test]
fn gpu_world_pub_fns_are_pinned() {
    check_methods(
        &["GpuWorld"],
        "src/gpu_world",
        GPU_WORLD_FILES,
        GPU_WORLD_PUB_FNS,
    );
}

/// The objects that hold the device and queue they were built with (ADR-0105). A method of
/// theirs (a `pub fn` with a `self` receiver) takes neither; a constructor (no receiver) does.
const HOLDERS: &[&str] = &[
    "Frame",
    "LightStore",
    "LightStoreMut",
    "GpuWorld",
    "Presenter",
    "HudOverlay",
    "LoadingScreen",
    "EntityMirror",
    "PassTimer",
];

/// Per type of `tys`, the `pub fn`s of its inherent impl blocks in `files` whose parameter list
/// has a `self` receiver and a `wgpu::Device` or `wgpu::Queue` (any path) among its types, as
/// `path: Type::name`; and the types with no block at all.
fn methods_taking_the_pair(files: &[(String, String)], tys: &[&str]) -> (Vec<String>, Vec<String>) {
    let (mut found, mut blocks) = (Vec::new(), Vec::new());
    for (path, text) in files {
        let lines: Vec<&str> = text.lines().collect();
        let mut inside: Option<&str> = None;
        for (i, line) in lines.iter().enumerate() {
            if let Some(ty) = inside {
                if *line == "}" {
                    inside = None;
                } else if is_pub_fn(line) {
                    let name = line
                        .split("fn ")
                        .nth(1)
                        .and_then(|r| r.split(['(', '<']).next())
                        .unwrap_or("?");
                    // The parameter list: from the first `(` to its matching `)`.
                    let (mut depth, mut params, mut started) = (0i32, String::new(), false);
                    'sig: for l in &lines[i..] {
                        for c in l.chars() {
                            match c {
                                '(' => {
                                    depth += 1;
                                    if !started {
                                        started = true;
                                        continue;
                                    }
                                }
                                ')' => {
                                    depth -= 1;
                                    if depth == 0 {
                                        break 'sig;
                                    }
                                }
                                _ => {}
                            }
                            if started {
                                params.push(c);
                            }
                        }
                        params.push(' ');
                    }
                    let first = params.split(',').next().unwrap_or("").trim();
                    let receiver = first.ends_with("self") || first.starts_with("self");
                    let pair = ["Device", "Queue"]
                        .iter()
                        .any(|t| params.contains(&format!("wgpu::{t}")));
                    if receiver && pair {
                        found.push(format!("{path}: {ty}::{name}"));
                    }
                }
            } else if let Some(ty) = tys.iter().find(|ty| opens_impl(line, ty)) {
                inside = Some(ty);
                blocks.push(*ty);
            }
        }
    }
    let missing = tys
        .iter()
        .filter(|ty| !blocks.contains(ty))
        .map(|ty| (*ty).to_owned())
        .collect();
    (found, missing)
}

/// ADR-0105: no method of the render objects takes a device or a queue; the objects keep the
/// ones they were built with.
#[test]
fn no_method_takes_the_device_or_the_queue() {
    let files = sources(&crate_root().join("src"));
    let (found, missing) = methods_taking_the_pair(&files, HOLDERS);
    assert!(missing.is_empty(), "no `impl` block found for {missing:?}");
    assert!(
        found.is_empty(),
        "these methods take a `wgpu::Device` or `wgpu::Queue`; use the one the object holds \
         (ADR-0105): {found:#?}"
    );
}

/// The scan above finds a seeded method that takes the pair, over several lines, and names
/// it; it leaves a constructor that takes them alone.
#[test]
fn the_pair_scan_names_a_seeded_method() {
    let seed = "impl Frame {\n    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {\n        todo!()\n    }\n\n    pub fn seeded(\n        &mut self,\n        encoder: &mut wgpu::CommandEncoder,\n        queue: &svet_render::wgpu::Queue,\n    ) {}\n}\n\nimpl<'a> LightStore<'a> {\n    pub fn read(self, device: &wgpu::Device) -> u32 {\n        0\n    }\n}\n";
    let files = vec![("src/seed.rs".to_owned(), seed.to_owned())];
    let (found, missing) = methods_taking_the_pair(&files, &["Frame", "LightStore", "Presenter"]);
    assert_eq!(
        found,
        [
            "src/seed.rs: Frame::seeded",
            "src/seed.rs: LightStore::read"
        ]
    );
    assert_eq!(missing, ["Presenter"]);
}

/// Whether `line` is a test-only `cfg` attribute (`#[cfg(test)]` or one gating the
/// `test-support` feature).
fn is_test_cfg(line: &str) -> bool {
    matches!(
        line.trim(),
        "#[cfg(test)]"
            | "#[cfg(feature = \"test-support\")]"
            | "#[cfg(any(test, feature = \"test-support\"))]"
    )
}

/// From `text` (a Rust source), the lines outside test-only `#[cfg(...)]` items, with the names
/// of the file modules a test-only `mod name;` declares. An item is skipped from its attribute to
/// its closing brace (braces in strings, chars and comments not counted) or its `;`.
fn non_test_lines(text: &str) -> (Vec<(usize, &str)>, Vec<String>) {
    let lines: Vec<&str> = text.lines().collect();
    let (mut kept, mut test_mods) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < lines.len() {
        if !is_test_cfg(lines[i]) {
            kept.push((i + 1, lines[i]));
            i += 1;
            continue;
        }
        // Skip to the item's end: the `;` before any `{`, or the `{`'s matching `}`.
        let (mut depth, mut opened) = (0i32, false);
        let mut lex = Lexer::default();
        'item: while i < lines.len() {
            let line = lines[i];
            let decl = line.trim_start();
            if !opened
                && let Some(name) = decl
                    .strip_prefix("mod ")
                    .or_else(|| decl.strip_prefix("pub mod "))
                    .or_else(|| decl.strip_prefix("pub(crate) mod "))
                    .and_then(|r| r.strip_suffix(';'))
            {
                test_mods.push(name.to_owned());
            }
            i += 1;
            for c in lex.code(line) {
                match c {
                    '{' => (depth, opened) = (depth + 1, true),
                    '}' => depth -= 1,
                    ';' if !opened => break 'item,
                    _ => {}
                }
                if opened && depth == 0 {
                    break 'item;
                }
            }
        }
    }
    (kept, test_mods)
}

/// The code characters of a line, past string and char literals and comments, carried across
/// lines (a block comment, a multi-line string).
#[derive(Default)]
struct Lexer {
    in_block: u32,
    in_str: bool,
}

impl Lexer {
    fn code(&mut self, line: &str) -> Vec<char> {
        let cs: Vec<char> = line.chars().collect();
        let mut out = Vec::new();
        let mut k = 0;
        while k < cs.len() {
            let (c, next) = (cs[k], cs.get(k + 1).copied());
            if self.in_block > 0 {
                match (c, next) {
                    ('*', Some('/')) => (self.in_block, k) = (self.in_block - 1, k + 2),
                    ('/', Some('*')) => (self.in_block, k) = (self.in_block + 1, k + 2),
                    _ => k += 1,
                }
            } else if self.in_str {
                match c {
                    '\\' => k += 2,
                    '"' => (self.in_str, k) = (false, k + 1),
                    _ => k += 1,
                }
            } else {
                match (c, next) {
                    ('/', Some('/')) => break,
                    ('/', Some('*')) => (self.in_block, k) = (1, k + 2),
                    ('"', _) => (self.in_str, k) = (true, k + 1),
                    // A char literal: `'x'` or `'\x'`; a lifetime has no closing quote.
                    ('\'', Some('\\')) => {
                        k += cs[k + 2..]
                            .iter()
                            .position(|&q| q == '\'')
                            .map_or(1, |p| p + 3)
                    }
                    ('\'', Some(_)) if cs.get(k + 2) == Some(&'\'') => k += 3,
                    _ => {
                        out.push(c);
                        k += 1;
                    }
                }
            }
        }
        out
    }
}

/// Plan 0071 Phase 4: no line of an app's `src/` outside `#[cfg(test)]` code names
/// `internals::`, comments included. A file a `#[cfg(test)] mod name;` declares is test code
/// whole.
#[test]
fn the_apps_reach_no_internals_outside_their_tests() {
    let apps = crate_root().join("../../apps");
    let mut srcs = Vec::new();
    for entry in fs::read_dir(&apps).unwrap_or_else(|e| panic!("read {}: {e}", apps.display())) {
        let src = entry.expect("a directory entry").path().join("src");
        if src.is_dir() {
            srcs.push(src);
        }
    }
    assert!(srcs.len() >= 2, "the apps' src/ directories: {srcs:?}");
    let mut found = Vec::new();
    let mut files = 0;
    for src in srcs {
        let mut stack = vec![src];
        let mut texts = Vec::new();
        while let Some(d) = stack.pop() {
            for entry in fs::read_dir(&d).unwrap_or_else(|e| panic!("read {}: {e}", d.display())) {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|x| x == "rs") {
                    let text = fs::read_to_string(&path)
                        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
                    texts.push((path, text));
                }
            }
        }
        // A test module file `name.rs` sits beside its parent `parent.rs` in `parent/`, or
        // beside `mod.rs`, `lib.rs` or `main.rs` in the same directory; a directory module
        // `name/` covers every file beneath it.
        let mut test_files = std::collections::BTreeSet::new();
        let mut test_dirs = Vec::new();
        for (path, text) in &texts {
            let dir = match path.file_stem().and_then(|s| s.to_str()) {
                Some("mod" | "lib" | "main") => path.parent().expect("a parent").to_path_buf(),
                _ => path.with_extension(""),
            };
            for name in non_test_lines(text).1 {
                test_files.insert(dir.join(format!("{name}.rs")));
                test_dirs.push(dir.join(&name));
            }
        }
        for (path, text) in &texts {
            if test_files.contains(path) || test_dirs.iter().any(|d| path.starts_with(d)) {
                continue;
            }
            files += 1;
            for (n, line) in non_test_lines(text).0 {
                if line.contains("internals::") {
                    found.push(format!("{}:{n}: {}", path.display(), line.trim()));
                }
            }
        }
    }
    assert!(files > 50, "read {files} app source files");
    assert!(
        found.is_empty(),
        "internals:: outside test code:\n{}",
        found.join("\n")
    );
}

/// Plan 0071 Phase 4: `QueueView::from_camera` gives the view the fly-through built for its
/// bake queue step (the camera's eye and forward, `view_half_angle` and `view_half_angles` at
/// the output's aspect, `Bands::focal_px` of its height), for three poses; the half-angles'
/// bits are the ones a run of the fly-through's own construction read at Phase 4's start
/// commit (`1ed05353`).
#[test]
fn the_queue_view_from_a_camera_is_the_apps() {
    use svet_render::internals::{view_half_angle, view_half_angles};
    use svet_render::{
        Camera,
        bake::{Bands, QueueView},
        glam::Vec3,
    };
    let poses = [
        (
            1.2f32,
            [1280u32, 720u32],
            [10.0f32, 20.0, 30.0],
            0.3f32,
            -0.2f32,
            0x3f61_f628u32,
        ),
        (
            0.9,
            [1920, 1080],
            [-5.5, 300.25, 64.0],
            2.5,
            0.6,
            0x3f35_a5c0,
        ),
        (1.5, [640, 900], [0.0, 0.0, 0.0], -1.0, 0.0, 0x3f40_0000),
    ];
    for (vfov, size, pos, yaw, pitch, half_bits) in poses {
        let camera = Camera {
            position: Vec3::from(pos),
            yaw,
            pitch,
            vfov,
        };
        let aspect = size[0].max(1) as f32 / size[1].max(1) as f32;
        let old = QueueView {
            eye: camera.position.to_array(),
            forward: camera.basis().0.to_array(),
            resident: None,
            samples: None,
            hold: None,
            half_angle: view_half_angle(camera.vfov, aspect),
            frustum: Some(view_half_angles(camera.vfov, aspect)),
            full_radius: None,
            lod_radius: None,
            focal_px: Some(Bands::focal_px(size[1], camera.vfov)),
        };
        let new = QueueView::from_camera(&camera, size);
        #[cfg(target_os = "linux")]
        assert_eq!(old.half_angle.to_bits(), half_bits, "{size:?}");
        assert!(
            old.half_angle.to_bits().abs_diff(half_bits) <= 1,
            "{size:?}: {:#x} vs {half_bits:#x}",
            old.half_angle.to_bits()
        );
        let fields = |v: &QueueView| {
            (
                v.eye.map(f32::to_bits),
                v.forward.map(f32::to_bits),
                v.half_angle.to_bits(),
                v.frustum.map(|f| f.map(f32::to_bits)),
                v.focal_px.map(f32::to_bits),
                (v.samples, v.hold, v.full_radius, v.lod_radius),
                v.resident.is_none(),
            )
        };
        assert_eq!(fields(&new), fields(&old), "{size:?}");
    }
}
