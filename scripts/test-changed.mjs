#!/usr/bin/env node
// Run a nextest tier, or clippy, narrowed to the crates a change touched and their dependents.
//
// The per-phase gate (dev skill, lane rules): a phase that edits svet-sim should not wait for
// the audio or the net tests, nor build them. This script maps the changed files to workspace
// packages, closes the set over the workspace packages that depend on them (normal, dev, build
// and optional dependencies alike), and runs
// `cargo nextest run -p <each> --profile <tier> -E 'rdeps(a) | rdeps(b)'`. The `-p` flags keep
// cargo from building any other package's test targets (`wasmtime` and the guests among them);
// the `rdeps` filter and the tier's own default-filter still pick the tests (quick keeps no GPU
// test, gpu no CPU test). The soak tests are `#[ignore = "soak"]`, which no profile can select,
// so `--profile soak` adds `--run-ignored only` and `--profile full` `--run-ignored all`,
// unless the arguments after `--` already name one.
//
// Which targets: `--profile quick` passes `--lib --bins` and `--test <name>` only for
// non-`gpu_*` integration test targets of the selected packages (zero `gpu_*` binaries and zero
// examples compiled), skipping targets whose `required-features` are not enabled in the
// passthrough flags. `--profile gpu --binaries <list>` passes `--test <name>` only for the
// selected `gpu_*` targets, and `soleCommand` passes `--test <stem>` only for the binaries
// owning the selected `sole` tests.
//
// `--clippy` runs `cargo clippy -p <each> --all-targets -- -D warnings` over the same package
// set instead of a test tier. A lint that fires only in a package outside the set is the tip
// gate's and CI's to catch: both keep `--workspace`. It turns on the `pkg/feature`s CI's
// clippy step names (read from .github/workflows/ci.yml) of the packages in the set, omitting
// `flythrough/wasm` unless `svet-script-wasm`, `flythrough-logic`, `apps/flythrough/tests/component.rs`
// or a non-package workspace root file is in the changed set.
//
// A narrowed set unifies features over fewer packages than `--workspace` does, so its first
// build may compile a dependency once more with a smaller feature set; cargo keeps both.
//
// Which change: the working tree against HEAD (unstaged, staged and untracked files), the
// unit a dev agent gates before its phase commit. With no working-tree change the last commit
// (HEAD~1..HEAD) is taken instead, or nothing where HEAD has no parent (a shallow clone).
// `--since <rev>` adds the commits since the merge base with <rev> (`--since main` is a lane's
// whole branch, for its tip gate).
//
// Which packages: a file under a package's directory selects that package. A file that changes
// what every crate builds or runs (the root Cargo.toml, Cargo.lock, the toolchain, the nextest
// config, the cargo, clippy, rustfmt and deny configs) selects every package, `--workspace`.
// Files under docs/, scripts/, .agents/, .claude/, .github/ and markdown anywhere select nothing.
// A tracked file another package's sources read by path (a `CARGO_MANIFEST_DIR` literal,
// `include_str!`, `include_bytes!`, `#[path]`) selects that package too: svet-assets' tests
// read the fly-through's `assets/materials.txt`, svet-app's the README.
// Anything else outside a package (root assets/, for one) selects every package: the safe
// reading.
//
// Which gpu binaries: `apps/flythrough` depends on every crate, so `rdeps` of any render change
// selects every flythrough gpu binary. `--binaries a,b` (gpu tier only) replaces the package
// filter with the named `gpu_*` binaries, `binary(=a) | binary(=b)`, plus every binary whose
// own `tests/gpu_*.rs` (or `tests/gpu_*/*.rs`) file the change touched and any binary mapped in
// `scripts/test-changed-gpu.json` (`{ "<path prefix>": ["gpu_a", ...] }`), building only those
// targets and their owning packages. A name two packages share (`gpu_exposure`) selects both
// when named; a touched file selects its own package's by `binary_id`. With `--auto-pick`, a
// changed `.rs` file under a package's `src/` also names the public items its diff touched and
// joins every gpu binary whose own files name one of them as a word (`[`GENERIC`]` excluded).
// The whole gpu tier runs at a plan's tip. The soak line the tiers exclude is docs/nfr.md
// section 7's: 10 s on the dev reference's lavapipe, 60 s on CI.
//
// The sole marks: a test over the soak line that is the gate's only test of its mechanism, and
// cannot be shortened without weakening its claim, leaves the gate as
// `#[ignore = "sole: <the mechanism it alone covers>"]` (owner, 2026-11-24). Being ignored, it
// runs in the soak and full tiers as every soak mark does; this script runs it on `--profile
// gate` (after the gate run) and on `--sole` (alone, e.g. `--profile gate --sole --since main`),
// compiling only the binaries owning the selected sole tests. Per-phase `quick` and `gpu` runs
// skip the sole pass. `--list-sole` prints every sole test of the workspace with its package
// and mechanism, read from the marks: the list docs/nfr.md section 7 points at.
//
// No GPU test passes by skipping: a tier that runs GPU tests (gpu, gate, soak, full) runs with
// `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, so a test that finds no software Vulkan adapter (lavapipe)
// fails and names itself, as on CI, instead of printing "skipped" and passing. `--allow-skip`
// leaves the variable as the caller's environment has it (a machine that has no lavapipe on
// purpose). The quick tier and `--clippy` open no device and take nothing.
//
// Which adapter: `--adapter rtx|lavapipe` (the gpu tier only). `lavapipe` is the run above,
// the one a close, a gate and the soak take. `rtx` is a phase's fast run: it sets
// `SVET_TEST_ADAPTER=rtx` and leaves `SVET_REQUIRE_SOFTWARE_ADAPTER` out, so the asserting
// tests open their device on the RTX (`svet_render::test_support::software_device`; a machine
// without one runs them on lavapipe and prints so). The goldens are blessed on lavapipe and
// never compared elsewhere: an rtx run excludes every binary and test named `golden`
// ([`GOLDENS`]), and the shared golden helpers skip a comparison inside any other test with a
// printed line. A test that fails on the RTX is read again on lavapipe before it counts. An
// rtx run holds the real adapter alone (lane rule 6's lock), a lavapipe one shares it.
// Without the flag the gpu tier runs on the rtx, unless the caller's environment already
// sets `SVET_REQUIRE_SOFTWARE_ADAPTER=1` (a wrapper that holds the shared lock): then on
// lavapipe.
// The gate, soak and full tiers are lavapipe's alone.
//
// Fail-fast is off: every test run passes `--no-fail-fast`, so one failure or timeout does not
// hide the tests behind it (nextest's default stops the run at the first). `--fail-fast` or
// `--max-fail` after `--` takes it back, and a build-only run (`--no-run`) gets no policy:
// nextest refuses the two together.
//
// The guests: `svet-script-wasm`'s tests load the components `scripts/build-guests.sh` places
// under `target/guests/`, and panic without them. A run that takes that package while the
// directory holds no component says so in one line before it starts (a fresh worktree has
// none); the tests still run and fail by name.
//
// Usage:  node scripts/test-changed.mjs [--profile quick|gpu|gate|soak|full] [--since <rev>]
//                                       [--binaries gpu_a,gpu_b] [--auto-pick] [--adapter rtx|lavapipe]
//                                       [--clippy] [--sole] [--allow-skip]
//                                       [--dry-run] [-- <more nextest or clippy arguments>]
//         node scripts/test-changed.mjs --list-sole
// Exit: nextest's or clippy's exit code; 0 with a message when nothing changed that a crate
//       covers; 2 on a usage error (an unknown argument, a flag missing its value,
//       `--binaries` or `--adapter` outside the gpu tier or with `--clippy`, an adapter that
//       is neither name, or a name that is no gpu test binary of the workspace).
// Tests: `node --test scripts/test-changed.test.mjs`.

import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, readdirSync, existsSync } from "node:fs";
import { dirname, posix, resolve, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const EVERYTHING = /^(Cargo\.toml|Cargo\.lock|rust-toolchain\.toml|clippy\.toml|rustfmt\.toml|deny\.toml|\.config\/nextest\.toml|\.cargo\/)/;
const NOTHING = /^(docs|scripts|\.agents|\.claude|\.github)\/|\.md$|^(LICENSE|README)/;

// `cargo metadata --no-deps`: the workspace's packages with their declared dependencies, which
// name a path dependency on another member by its package name.
export function readMetadata(root = ROOT) {
  return JSON.parse(
    execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], {
      cwd: root,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      maxBuffer: 64 * 1024 * 1024,
    }),
  );
}

// Workspace packages, longest directory first so a nested package (apps/flythrough/logic)
// wins over its parent.
function packageDirs(metadata, root) {
  return metadata.packages
    .map((p) => ({ name: p.name, dir: relative(root, dirname(p.manifest_path)).split(sep).join("/") }))
    .sort((a, b) => b.dir.length - a.dir.length);
}

// The tracked files of the workspace under `prefixes`, repo-relative with `/` separators.
function trackedFiles(root, prefixes) {
  return execFileSync("git", ["ls-files", "-z", "--", ...prefixes], {
    cwd: root,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    maxBuffer: 64 * 1024 * 1024,
  })
    .split("\0")
    .filter(Boolean);
}

// A path a source names relative to the manifest directory: `concat!(env!("CARGO_MANIFEST_DIR"),
// "/x")` or `Path::new(env!("CARGO_MANIFEST_DIR")).join("x")`, the first literal after the macro.
const MANIFEST_RELATIVE = /env!\(\s*"CARGO_MANIFEST_DIR"\s*\)\s*\)?\s*(?:,|\.join\()\s*"([^"]+)"/g;
// A path a source names relative to its own file: `include_str!`, `include_bytes!`, `#[path]`.
const FILE_RELATIVE = /(?:include_str!|include_bytes!)\(\s*"([^"]+)"\s*\)|#\[path\s*=\s*"([^"]+)"\]/g;

// Classify which target kind inside `pkg` reads a cross-package path so test/example/doctest/
// bench readers do not widen blast radius to workspace-wide `rdeps(pkg)` (Plan 0189 Phase 4).
function readerKind(file, pkg, text, matchIndex, isFileRelative) {
  const rel = file.slice(pkg.dir.length + 1);
  if (rel.startsWith("tests/") || /(^|\/)[^/]*_tests(\/|\.rs$)/.test(rel)) return "test";
  if (rel.startsWith("benches/")) return "bench";
  if (rel.startsWith("examples/")) return "example";
  if (isFileRelative && /#\[\s*doc\s*=\s*$/.test(text.slice(Math.max(0, matchIndex - 24), matchIndex))) {
    return "doctest";
  }
  return "lib";
}

// The tracked paths a package's sources read from outside the package's own directory:
// [{ path, pkg, kind }], `path` a tracked file or a directory holding tracked files, `kind` one
// of `"lib" | "test" | "example" | "doctest" | "bench"`. Only `"lib"` reads propagate to
// `rdeps(pkg)`; `"test"`/`"example"` select `package(=pkg)` directly, `"doctest"` selects
// `cargo test --doc -p pkg`, and `"bench"` is omitted from nextest runs (clippy checks benches).
export function crossReads(metadata, root = ROOT) {
  const packages = packageDirs(metadata, root);
  const tracked = trackedFiles(root, ["."]);
  const exists = (p) => p !== "." && tracked.some((t) => t === p || t.startsWith(p + "/"));
  const out = new Map();
  for (const file of trackedFiles(root, ["crates", "apps"]).filter((f) => f.endsWith(".rs"))) {
    const pkg = packages.find((p) => file.startsWith(p.dir + "/"));
    if (!pkg) continue;
    const text = readFileSync(resolve(root, file), "utf8");
    const named = [
      ...[...text.matchAll(MANIFEST_RELATIVE)].map((m) => ({
        path: posix.join(pkg.dir, m[1]),
        kind: readerKind(file, pkg, text, m.index, false),
      })),
      ...[...text.matchAll(FILE_RELATIVE)].map((m) => ({
        path: posix.join(posix.dirname(file), m[1] ?? m[2]),
        kind: readerKind(file, pkg, text, m.index, true),
      })),
    ];
    for (const { path, kind } of named) {
      if (path.startsWith("..") || path === pkg.dir || path.startsWith(pkg.dir + "/") || !exists(path)) continue;
      out.set(`${path} ${pkg.name} ${kind}`, { path, pkg: pkg.name, kind });
    }
  }
  return [...out.values()].sort((a, b) =>
    `${a.path} ${a.pkg} ${a.kind}`.localeCompare(`${b.path} ${b.pkg} ${b.kind}`),
  );
}

const crossReadsCache = new Map();
function cachedCrossReads(metadata, root) {
  if (!crossReadsCache.has(root)) crossReadsCache.set(root, crossReads(metadata, root));
  return crossReadsCache.get(root);
}

// The changed files mapped to packages: `everything` when one of them reaches every crate.
// A file another package reads ([`crossReads`]) selects that package according to its reader
// `kind`: `"lib"` (or omitted) enters `selected` (`rdeps`), `"test"`/`"example"` enters
// `directOnly` (`package(=pkg)`), `"doctest"` enters `doctests` (`cargo test --doc -p pkg`),
// and `"bench"` enters `benches` (skipped by nextest; checked by clippy).
export function selectPackages(metadata, files, root = ROOT, reads) {
  const packages = packageDirs(metadata, root);
  let everything = false;
  const selected = new Set();
  const directOnly = new Set();
  const doctests = new Set();
  const benches = new Set();
  const ignored = [];
  const read = [];
  const activeReads =
    reads !== undefined ? reads : files.size > 0 ? cachedCrossReads(metadata, root) : [];
  for (const f of files) {
    if (EVERYTHING.test(f)) {
      everything = true;
      continue;
    }
    const readers = activeReads.filter((r) => f === r.path || f.startsWith(r.path + "/"));
    for (const r of readers) {
      const kind = r.kind ?? "lib";
      if (kind === "lib") selected.add(r.pkg);
      else if (kind === "test" || kind === "example") directOnly.add(r.pkg);
      else if (kind === "doctest") doctests.add(r.pkg);
      else if (kind === "bench") benches.add(r.pkg);
      read.push(r.kind ? { file: f, pkg: r.pkg, kind: r.kind } : { file: f, pkg: r.pkg });
    }
    const pkg = packages.find((p) => f === p.dir || f.startsWith(p.dir + "/"));
    if (pkg) selected.add(pkg.name);
    else if (NOTHING.test(f)) {
      if (readers.length === 0) ignored.push(f);
    } else everything = true;
  }
  return { everything, selected, directOnly, doctests, benches, ignored, read };
}

// The named packages and every workspace package that depends on one of them, directly or
// through another member, by any dependency kind. Sorted by name.
export function withDependents(metadata, names) {
  const members = new Set(metadata.packages.map((p) => p.name));
  const dependents = new Map([...members].map((m) => [m, new Set()]));
  for (const p of metadata.packages) {
    for (const d of p.dependencies) {
      if (members.has(d.name) && d.name !== p.name) dependents.get(d.name).add(p.name);
    }
  }
  const closed = new Set(names);
  const queue = [...names];
  while (queue.length) {
    for (const up of dependents.get(queue.pop()) ?? []) {
      if (!closed.has(up)) {
        closed.add(up);
        queue.push(up);
      }
    }
  }
  return [...closed].sort();
}

// Deduplicate and sort a list of strings.
function uniqueSorted(items) {
  return [...new Set(items)].sort();
}

// Feature names enabled by `--features`/`-F`/`--all-features` in `passthrough`.
function parseEnabledFeatures(passthrough) {
  let all = false;
  const noDefault = passthrough.includes("--no-default-features");
  const enabled = new Set();
  const add = (val) => {
    for (const tok of val.split(/[\s,]+/).filter(Boolean)) enabled.add(tok);
  };
  for (let i = 0; i < passthrough.length; i++) {
    const a = passthrough[i];
    if (a === "--all-features") all = true;
    else if ((a === "--features" || a === "-F") && i + 1 < passthrough.length) add(passthrough[++i]);
    else if (a.startsWith("--features=")) add(a.slice("--features=".length));
    else if (a.startsWith("-F=")) add(a.slice("-F=".length));
  }
  return { all, noDefault, enabled };
}

// Whether `target`'s `required-features` (if any) are satisfied under `parsed` passthrough flags.
function featuresEnabled(pkg, target, parsed) {
  const req = target["required-features"];
  if (!req || req.length === 0 || parsed.all) return true;
  const defaults = parsed.noDefault ? new Set() : new Set(pkg.features?.default ?? []);
  return req.every((f) => defaults.has(f) || parsed.enabled.has(f) || parsed.enabled.has(`${pkg.name}/${f}`));
}

// Whether `file` belongs to integration test target `t` (`tests/x.rs` or `tests/x/**/*.rs`).
function targetOwnsFile(t, file) {
  return file === t.src || file.startsWith(t.src.replace(/\.rs$/, "") + "/");
}

// The workspace's gpu test binaries: every integration test target named `gpu_*`, keyed by
// its source file.
export function gpuTargets(metadata, root = ROOT) {
  return metadata.packages.flatMap((p) =>
    p.targets
      .filter((t) => t.kind.includes("test") && t.name.startsWith("gpu_"))
      .map((t) => ({
        name: t.name,
        pkg: p.name,
        pkgMeta: p,
        target: t,
        id: `${p.name}::${t.name}`,
        src: relative(root, t.src_path).split(sep).join("/"),
      })),
  );
}

// Item names that every binary's files hold: they pick nothing.
export const GENERIC = new Set([
  "new", "default", "from", "into", "clone", "fmt", "drop", "hash", "build", "tick", "step",
  "apply", "update", "reset", "with", "read", "write", "load", "save", "parse", "render",
  "frame", "world", "tests", "test", "size", "len", "get", "set", "run", "main",
]);

const ITEM =
  /^(\s*)(pub\s+)?(?:(?:const|unsafe|async|extern\s+"[^"]*")\s+)*(fn|struct|enum|trait|type|const|static|mod|union)\s+([A-Za-z_][A-Za-z0-9_]*)/;
const IMPL = /^(\s*)(?:unsafe\s+)?impl\b(?:<[^{]*?>)?\s+(?:[A-Za-z_][\w:]*(?:<[^{]*?>)?\s+for\s+)?(?:[\w]+::)*([A-Za-z_][A-Za-z0-9_]*)/;

// A declaration on `line`: { indent, pub, name, impl } or null.
function declaration(line) {
  const m = ITEM.exec(line);
  if (m) return { indent: m[1].length, pub: !!m[2], name: m[4], impl: false };
  const i = IMPL.exec(line);
  if (i) return { indent: i[1].length, pub: false, name: i[2], impl: true };
  return null;
}

// The names of the `pub` items declared in `text`.
export function publicItems(text) {
  return text.split("\n").flatMap((l) => {
    const d = declaration(l);
    return d && d.pub ? [d.name] : [];
  });
}

// The names of the `pub` items enclosing line `at` (0-based) of `lines`: walking up, each
// declaration indented no deeper than the level reached so far encloses it; a `pub` one gives
// its name, and an `impl` around a `pub` one its type's.
export function enclosingItems(lines, at) {
  const out = [];
  const first = lines[at] ?? "";
  let level = first.trim() ? first.length - first.trimStart().length : Infinity;
  let inner = false;
  for (let i = Math.min(at, lines.length - 1); i >= 0 && level >= 0; i--) {
    const d = declaration(lines[i]);
    if (!d || d.indent > level) continue;
    if (d.impl) {
      if (inner) out.push(d.name);
    } else {
      inner = d.pub;
      if (d.pub) out.push(d.name);
    }
    level = d.indent - 1;
  }
  return out;
}

// The public item names a unified diff (`-U0`) of one file changed, `after` the file's text
// now (empty when deleted): the `pub` items declared on its `+` and `-` lines and those
// enclosing each hunk's lines in `after`.
export function changedItems(diff, after) {
  const lines = after.split("\n");
  const names = new Set();
  for (const l of diff.split("\n")) {
    const h = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@/.exec(l);
    if (h) {
      const start = Number(h[1]);
      const count = h[2] === undefined ? 1 : Number(h[2]);
      // A pure removal sits after line `start`; a change covers `start .. start + count`.
      const at = count === 0 ? [start] : Array.from({ length: count }, (_, k) => start + k);
      for (const n of at) for (const name of enclosingItems(lines, Math.max(n - 1, 0))) names.add(name);
    } else if (/^[+-](?![+-]{2} )/.test(l)) {
      for (const name of publicItems(l.slice(1))) names.add(name);
    }
  }
  return names;
}

// The gpu binaries whose own files name one of `items` as a word, generic names aside.
// `readOwn(target)` gives the text of a target's own files.
export function binariesNaming(targets, items, readOwn) {
  const names = [...items].filter((n) => n.length >= 4 && !GENERIC.has(n));
  if (names.length === 0) return [];
  const word = new RegExp(`\\b(${names.join("|")})\\b`);
  return targets.filter((t) => word.test(readOwn(t)));
}

// The binaries the path map gives the changed files: every entry whose key prefixes one.
export function binariesMapped(map, files) {
  const out = new Set();
  for (const [prefix, names] of Object.entries(map)) {
    if ([...files].some((f) => f.startsWith(prefix))) for (const n of names) out.add(n);
  }
  return [...out];
}

// The text of a gpu target's own files: `tests/gpu_x.rs` and everything under `tests/gpu_x/`.
export function readOwnFiles(root = ROOT) {
  return (t) => {
    const dir = resolve(root, t.src.replace(/\.rs$/, ""));
    const texts = [readFileSync(resolve(root, t.src), "utf8")];
    const walk = (d) => {
      let entries;
      try {
        entries = readdirSync(d, { withFileTypes: true });
      } catch {
        return;
      }
      for (const e of entries) {
        const p = resolve(d, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith(".rs")) texts.push(readFileSync(p, "utf8"));
      }
    };
    walk(dir);
    return texts.join("\n");
  };
}

const SOLE = /^[ \t]*#\[\s*ignore\s*=\s*"sole:\s*([^"]+?)\s*"\s*\]/gm;

// Every sole-marked test of the workspace, from the tracked `.rs` files under crates/ and
// apps/: { pkg, name, mechanism, file, gpu }, `name` the first `fn` after the mark and `gpu`
// true for a file under a `tests/gpu_*` path (a gpu binary or a file it includes).
export function soleTests(metadata, root = ROOT) {
  const packages = packageDirs(metadata, root);
  const files = execFileSync("git", ["ls-files", "-z", "--", "crates", "apps"], {
    cwd: root,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    maxBuffer: 64 * 1024 * 1024,
  })
    .split("\0")
    .filter((f) => f.endsWith(".rs"));
  const out = [];
  for (const file of files) {
    const text = readFileSync(resolve(root, file), "utf8");
    for (const m of text.matchAll(SOLE)) {
      const name = /\bfn\s+([A-Za-z_][A-Za-z0-9_]*)/.exec(text.slice(m.index + m[0].length))?.[1];
      const pkg = packages.find((p) => file.startsWith(p.dir + "/"))?.name;
      if (name && pkg) out.push({ pkg, name, mechanism: m[1], file, gpu: /\/tests\/gpu_/.test(file) });
    }
  }
  return out.sort((a, b) => `${a.pkg} ${a.name}`.localeCompare(`${b.pkg} ${b.name}`));
}

// The second run's arguments: the sole tests of the changed packages and their dependents
// that the tier keeps (quick the CPU ones, gpu the gpu ones, gate both), `--run-ignored only`.
// Emits `--test <stem>` only for the binaries owning the selected sole tests.
// null when the tier has none in the set or runs ignored tests already (soak, full).
export function soleCommand({ metadata, files, profile, sole, adapter = "lavapipe", passthrough = [], root = ROOT }) {
  if (!["quick", "gpu", "gate"].includes(profile)) return null;
  const { everything, selected, directOnly } = selectPackages(metadata, files, root);
  if (!everything && selected.size === 0 && directOnly.size === 0) return null;
  const reach = everything
    ? null
    : new Set([...(selected.size ? withDependents(metadata, [...selected]) : []), ...directOnly]);
  const keep = sole.filter(
    (t) => (!reach || reach.has(t.pkg)) && (profile === "gate" || t.gpu === (profile === "gpu")),
  );
  if (keep.length === 0) return null;
  const pkgs = [...new Set(keep.map((t) => t.pkg))].sort();
  const targetArgs = [];
  if (keep.every((t) => typeof t.file === "string")) {
    const stems = new Set();
    let needsLibBins = false;
    for (const t of keep) {
      const m = /\/tests\/([^/]+?)(?:\.rs|\/)/.exec(t.file);
      if (m) stems.add(m[1]);
      else needsLibBins = true;
    }
    if (needsLibBins) targetArgs.push("--lib", "--bins");
    for (const stem of uniqueSorted([...stems])) targetArgs.push("--test", stem);
  }
  const all = keep.map((t) => `(package(=${t.pkg}) & test(/(^|::)${t.name}$/))`).join(" | ");
  const expr = adapter === "rtx" ? `(${all}) & not ${GOLDENS}` : all;
  return {
    args: ["nextest", "run", ...pkgs.flatMap((p) => ["-p", p]), "--profile", profile, ...targetArgs, "--run-ignored", "only", "-E", expr, ...failFast(passthrough), ...passthrough],
    tests: keep,
  };
}

// The tests an rtx run leaves out: every binary and every test named `golden`. Their images
// are blessed on lavapipe and compared there alone.
export const GOLDENS = "(binary(/golden/) | test(/golden/))";

// `--no-fail-fast` unless the caller's own nextest arguments set the policy, or build only
// (`--no-run`, which nextest refuses beside a fail policy).
function failFast(passthrough) {
  const set = passthrough.some((a) => /^--(no-fail-fast|fail-fast|max-fail)(=|$)|^--no-run$/.test(a));
  return set ? [] : ["--no-fail-fast"];
}

// The variable that names the hardware adapter the asserting GPU tests run on
// (`svet_render::test_support::TEST_ADAPTER`).
export const TEST_ADAPTER = "SVET_TEST_ADAPTER";

// The adapter a run takes: the one asked for; else, for the gpu tier, the rtx unless the
// caller's environment requires the software adapter; lavapipe for every other tier.
export function pickAdapter({ profile, asked, env = process.env }) {
  if (asked) return asked;
  return profile === "gpu" && env[REQUIRE_SOFTWARE] !== "1" ? "rtx" : "lavapipe";
}

// Whether a test run with `args` takes `svet-script-wasm` while `<root>/target/guests` holds no
// component: its tests would fail on the missing files, not on the change.
export function guestsMissing(args, root = ROOT) {
  const taken = args.includes("--workspace") || args.some((a, i) => a === "svet-script-wasm" && args[i - 1] === "-p");
  if (!taken || args[0] !== "nextest") return false;
  try {
    return !readdirSync(resolve(root, "target/guests")).some((f) => f.endsWith(".wasm"));
  } catch {
    return true;
  }
}

// The variable that turns a GPU test's missing software adapter from a skip into a failure
// (`svet_render::test_support::REQUIRE_SOFTWARE`).
export const REQUIRE_SOFTWARE = "SVET_REQUIRE_SOFTWARE_ADAPTER";

// The environment the runs take: `env` with [`REQUIRE_SOFTWARE`] set to 1 for a tier that runs
// GPU tests on lavapipe, unless `allowSkip` or `clippy`; on the rtx, [`TEST_ADAPTER`] set to
// `rtx` and [`REQUIRE_SOFTWARE`] taken out (it outranks the other in the tests). A lavapipe
// run takes [`TEST_ADAPTER`] out, so a caller's leftover cannot move a gate. Returns
// { env, required }.
export function runEnv({ profile, clippy = false, allowSkip = false, adapter = "lavapipe", env = process.env }) {
  const gpu = !clippy && ["gpu", "gate", "soak", "full"].includes(profile);
  const out = { ...env };
  if (gpu && adapter === "rtx") {
    delete out[REQUIRE_SOFTWARE];
    out[TEST_ADAPTER] = "rtx";
    return { env: out, required: false };
  }
  if (gpu) delete out[TEST_ADAPTER];
  const required = gpu && !allowSkip;
  if (required) out[REQUIRE_SOFTWARE] = "1";
  return { env: out, required };
}

// The `pkg/feature` list of CI's workspace clippy step (`cargo clippy --workspace --all-targets
// --features a/x,b/y`), or [] when ci.yml has no such line.
export function ciClippyFeatures(root = ROOT) {
  const ci = resolve(root, ".github/workflows/ci.yml");
  if (!existsSync(ci)) return [];
  const m = readFileSync(ci, "utf8").match(/cargo clippy --workspace --all-targets --features (\S+)/);
  return m ? m[1].split(",") : [];
}

// The cargo arguments for a change. Returns { args, notes } or { args: null, notes } when
// nothing changed that a crate covers. `files` is a Set of repo-relative paths.
// `picked` (gpu targets, with `binaries` only) are the binaries the change picks on top of the
// named ones ([`binariesMapped`], and [`binariesNaming`] when `--auto-pick` is passed).
export function buildCommand({ metadata, files, profile = "quick", binaries, picked = [], clippy = false, adapter = "lavapipe", passthrough = [], root = ROOT, clippyFeatures = ciClippyFeatures(root) }) {
  const notes = [];
  const { everything, selected, directOnly, doctests, benches, read } = selectPackages(metadata, files, root);
  for (const r of read) notes.push(`${r.file} is read by ${r.pkg}${r.kind ? ` (${r.kind})` : ""}`);
  const enabledFeats = parseEnabledFeatures(passthrough);

  let binaryExpr;
  let binaryPackages;
  let binaryTargetNames;
  if (binaries) {
    const targets = gpuTargets(metadata, root);
    const terms = new Set(binaries.map((b) => `binary(=${b})`));
    const owners = new Set(targets.filter((t) => binaries.includes(t.name)).map((t) => t.pkg));
    const touched = targets.filter(
      (t) =>
        [...files].some((f) => targetOwnsFile(t, f)) &&
        !binaries.includes(t.name) &&
        featuresEnabled(t.pkgMeta, t.target, enabledFeats),
    );
    const pickedOnly = picked.filter(
      (p) =>
        !binaries.includes(p.name) &&
        !touched.some((t) => t.id === p.id) &&
        (!p.pkgMeta || featuresEnabled(p.pkgMeta, p.target, enabledFeats)),
    );
    for (const t of [...touched, ...pickedOnly]) {
      const shared = targets.filter((u) => u.name === t.name).length > 1;
      terms.add(shared ? `binary_id(=${t.id})` : `binary(=${t.name})`);
      owners.add(t.pkg);
    }
    binaryExpr = [...terms].join(" | ");
    binaryPackages = [...owners].sort();
    binaryTargetNames = uniqueSorted([...binaries, ...touched.map((t) => t.name), ...pickedOnly.map((t) => t.name)]);
    const joined = touched.length ? `; joined by the change: ${touched.map((t) => t.id).join(", ")}` : "";
    const byChange = pickedOnly.length ? `; picked by the path map or --auto-pick: ${pickedOnly.map((t) => t.id).join(", ")}` : "";
    notes.push(`binaries ${binaries.join(", ")}${joined}${byChange}`);
  }

  if (!binaryExpr && !everything && selected.size === 0 && directOnly.size === 0) {
    if (!clippy && doctests.size > 0 && ["quick", "gate"].includes(profile)) {
      const docPkgs = [...doctests].sort();
      notes.push(`doctest readers ${docPkgs.join(", ")} -> cargo test --doc`);
      return { args: ["test", "--doc", ...docPkgs.flatMap((p) => ["-p", p])], notes };
    }
    if (clippy && benches.size > 0) {
      const benchPkgs = [...benches].sort();
      notes.push(`bench readers ${benchPkgs.join(", ")} -> cargo clippy --benches`);
      return {
        args: ["clippy", ...benchPkgs.flatMap((p) => ["-p", p]), "--benches", ...passthrough, "--", "-D", "warnings"],
        notes,
      };
    }
    notes.push("no crate changed, nothing to run");
    return { args: null, notes };
  }

  let packageArgs;
  let selectedClosure;
  let directExtras = [];
  if (binaryPackages) {
    packageArgs = binaryPackages.flatMap((p) => ["-p", p]);
  } else if (everything) {
    packageArgs = ["--workspace"];
    notes.push("a change outside the packages selects every package");
  } else {
    const depClosure = selected.size ? withDependents(metadata, [...selected]) : [];
    directExtras = [...directOnly].filter((p) => !depClosure.includes(p)).sort();
    const set = uniqueSorted([...depClosure, ...directExtras]);
    selectedClosure = new Set(set);
    packageArgs = set.flatMap((p) => ["-p", p]);
    if (selected.size) {
      notes.push(`packages ${[...selected].sort().join(", ")}; with their dependents ${depClosure.join(", ")}`);
    }
    if (directExtras.length) {
      notes.push(`direct readers ${directExtras.join(", ")} (no rdeps propagation)`);
    }
  }

  if (clippy) {
    const needsWasm =
      everything ||
      selected.has("svet-script-wasm") ||
      selected.has("flythrough-logic") ||
      [...files].some(
        (f) =>
          f === "apps/flythrough/tests/component.rs" ||
          f.startsWith("apps/flythrough/tests/component/") ||
          f.startsWith("crates/svet-script-wasm/") ||
          f.startsWith("apps/flythrough/logic/"),
      );
    const inSet = (f) => {
      if (f === "flythrough/wasm" && !needsWasm) return false;
      return packageArgs[0] === "--workspace" || packageArgs.includes(f.split("/")[0]);
    };
    const features = clippyFeatures.filter(inSet);
    const featureArgs = features.length ? ["--features", features.join(",")] : [];
    if (features.length) notes.push(`CI's clippy features ${features.join(", ")}`);
    return { args: ["clippy", ...packageArgs, "--all-targets", ...featureArgs, ...passthrough, "--", "-D", "warnings"], notes };
  }

  const targetArgs = [];
  if (binaryTargetNames) {
    for (const name of binaryTargetNames) targetArgs.push("--test", name);
  } else if (profile === "quick") {
    const pkgs = everything ? metadata.packages : metadata.packages.filter((p) => selectedClosure.has(p.name));
    const cpuTests = uniqueSorted(
      pkgs.flatMap((p) =>
        p.targets
          .filter((t) => t.kind.includes("test") && !t.name.startsWith("gpu_") && featuresEnabled(p, t, enabledFeats))
          .map((t) => t.name),
      ),
    );
    targetArgs.push("--lib", "--bins", ...cpuTests.flatMap((name) => ["--test", name]));
  }

  const args = ["nextest", "run", ...packageArgs, "--profile", profile, ...targetArgs];
  // An rtx run leaves the goldens out of whatever the change selects.
  const kept = (expr) => (adapter !== "rtx" ? expr : expr ? `(${expr}) & not ${GOLDENS}` : `not ${GOLDENS}`);
  if (adapter === "rtx") notes.push("on the rtx: the goldens are left out (lavapipe compares them)");
  if (binaryExpr) {
    notes.push(`the named gpu binaries -> -E '${kept(binaryExpr)}'`);
    args.push("-E", kept(binaryExpr));
  } else if (!everything) {
    const terms = [
      ...[...selected].sort().map((p) => `rdeps(${p})`),
      ...directExtras.map((p) => `package(=${p})`),
    ];
    const expr = kept(terms.join(" | "));
    notes.push(`tests -> -E '${expr}'`);
    args.push("-E", expr);
  } else if (adapter === "rtx") {
    args.push("-E", kept(""));
  }
  args.push(...failFast(passthrough));
  const runIgnored = { soak: "only", full: "all" }[profile];
  if (runIgnored && !passthrough.some((a) => a.startsWith("--run-ignored"))) {
    args.push("--run-ignored", runIgnored);
  }
  args.push(...passthrough);
  return { args, notes };
}

// Extra cargo runs to build and verify `flythrough-logic` as a wasm32-wasip2 component whenever
// `apps/flythrough/logic/` changes (Plan 0168 Phase 4): catches dropped `export_logic!` or
// component-only regressions in `quick`/`gate`/`--clippy` before CI.
export function wasmLogicCommands({ files, profile = "quick", clippy = false, soleOnly = false, passthrough = [] }) {
  if (soleOnly) return [];
  const touched = [...files].some((f) => f.startsWith("apps/flythrough/logic/"));
  if (!touched) return [];
  if (clippy) {
    return [["clippy", "-p", "flythrough-logic", "--features", "component", "--target", "wasm32-wasip2", "--", "-D", "warnings"]];
  }
  if (!["quick", "gate"].includes(profile)) return [];
  return [
    ["rustc", "-p", "flythrough-logic", "--target", "wasm32-wasip2", "--release", "--features", "component", "--crate-type", "cdylib"],
    ["nextest", "run", "-p", "flythrough", "--features", "wasm", "--profile", "quick", "--test", "component", "-E", "binary(component)", ...failFast(passthrough)],
  ];
}

// The ordered cargo runs for a change: the primary tier/clippy pass (unless `soleOnly`),
// wasm32-wasip2 component verification when `apps/flythrough/logic/` changed, and, for non-clippy
// `--sole` or `gate` runs, the sole-test pass. Returns `{ runs, notes }`.
export function planRuns({
  metadata,
  files,
  profile = "quick",
  binaries,
  picked = [],
  clippy = false,
  soleOnly = false,
  sole = [],
  adapter = "lavapipe",
  passthrough = [],
  root = ROOT,
}) {
  const runs = [];
  const notes = [];
  if (!soleOnly) {
    const { args, notes: buildNotes } = buildCommand({
      metadata,
      files,
      profile,
      binaries,
      picked,
      clippy,
      adapter,
      passthrough,
      root,
    });
    notes.push(...buildNotes);
    if (!args) return { runs, notes };
    runs.push(args);
    const { everything, doctests, benches } = selectPackages(metadata, files, root);
    if (!clippy && !binaries && doctests.size > 0 && ["quick", "gate"].includes(profile) && args[0] !== "test") {
      const docPkgs = [...doctests].sort();
      notes.push(`doctest readers ${docPkgs.join(", ")} -> cargo test --doc`);
      runs.push(["test", "--doc", ...docPkgs.flatMap((p) => ["-p", p])]);
    }
    if (clippy && !everything && benches.size > 0 && !args.includes("--benches")) {
      const covered = new Set(args.flatMap((a, i) => (args[i - 1] === "-p" ? [a] : [])));
      const missing = [...benches].filter((p) => !covered.has(p)).sort();
      if (missing.length) {
        notes.push(`bench readers ${missing.join(", ")} -> cargo clippy --benches`);
        runs.push(["clippy", ...missing.flatMap((p) => ["-p", p]), "--benches", ...passthrough, "--", "-D", "warnings"]);
      }
    }
  }
  const wasmRuns = wasmLogicCommands({ files, profile, clippy, soleOnly, passthrough });
  if (wasmRuns.length) {
    notes.push("apps/flythrough/logic changed: verifying wasm32-wasip2 component build and exports");
    runs.push(...wasmRuns);
  }
  const runSole = !clippy && (soleOnly || profile === "gate");
  const second = runSole ? soleCommand({ metadata, files, profile, sole, adapter, passthrough, root }) : null;
  if (second) {
    notes.push(`the sole tests in reach: ${second.tests.map((t) => `${t.pkg}::${t.name}`).join(", ")}`);
    runs.push(second.args);
  } else if (soleOnly) {
    notes.push(`no sole test of the ${profile} tier in reach`);
  }
  return { runs, notes };
}

// The last commit's files, for a clean working tree. A shallow clone (CI's checkout) or a root
// commit has no HEAD~1, so it takes no files instead of failing.
export function lastCommit(root = ROOT) {
  const git = (...a) => execFileSync("git", a, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
  try {
    git("rev-parse", "--verify", "--quiet", "HEAD~1^{commit}");
  } catch {
    return { files: new Set(), described: "nothing: HEAD has no parent here (a shallow clone or a root commit)", range: ["HEAD"] };
  }
  const files = new Set(git("diff", "--name-only", "HEAD~1", "HEAD").split("\n").filter(Boolean));
  return { files, described: "the last commit (the working tree is clean)", range: ["HEAD~1", "HEAD"] };
}

// The text of `path` at commit `rev`, or "" when `rev` has no such path (the range deleted it;
// a merge's first-parent diff names the files it removed), as `changedItems` takes a deleted file.
function textAt(rev, path, root) {
  const git = (...a) => execFileSync("git", a, { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024, stdio: ["ignore", "pipe", "ignore"] });
  try {
    git("cat-file", "-e", `${rev}:${path}`);
  } catch {
    return "";
  }
  return git("show", `${rev}:${path}`);
}

// The gpu targets the change picks: those the path map gives, plus (with `autoPick`) those
// whose own files name a public item the diff over `range` touched in a package's `src/`.
export function pickBinaries(metadata, files, range, root = ROOT, { autoPick = false } = {}) {
  const targets = gpuTargets(metadata, root);
  const out = new Map();
  if (autoPick) {
    const untracked = new Set(
      execFileSync("git", ["ls-files", "--others", "--exclude-standard"], { cwd: root, encoding: "utf8" }).split("\n"),
    );
    const srcDirs = packageDirs(metadata, root).map((p) => `${p.dir}/src/`);
    const items = new Set();
    for (const f of files) {
      if (!f.endsWith(".rs") || !srcDirs.some((d) => f.startsWith(d))) continue;
      const path = resolve(root, f);
      const after = existsSync(path) ? readFileSync(path, "utf8") : "";
      const found = untracked.has(f)
        ? publicItems(after)
        : changedItems(
            execFileSync("git", ["diff", "-U0", ...range, "--", f], { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }),
            range.length === 2 ? textAt(range[1], f, root) : after,
          );
      for (const n of found) items.add(n);
    }
    for (const t of binariesNaming(targets, items, readOwnFiles(root))) out.set(t.id, t);
  }
  const mapPath = resolve(root, "scripts/test-changed-gpu.json");
  const map = existsSync(mapPath) ? JSON.parse(readFileSync(mapPath, "utf8")) : {};
  const mapped = binariesMapped(map, files);
  const unknown = mapped.filter((n) => !targets.some((t) => t.name === n));
  if (unknown.length) console.error(`test-changed: the path map names no gpu test binary: ${unknown.join(", ")}`);
  for (const t of targets.filter((t) => mapped.includes(t.name))) out.set(t.id, t);
  return [...out.values()];
}

function main(argv) {
  let profile = "quick";
  let since;
  let dryRun = false;
  let clippy = false;
  let soleOnly = false;
  let listSole = false;
  let allowSkip = false;
  let autoPick = false;
  let asked;
  let binaries;
  const passthrough = [];
  // The value after a flag; a flag that ends the arguments is a usage error.
  const value = (i) => {
    if (i + 1 >= argv.length) {
      console.error(`test-changed: ${argv[i]} needs a value`);
      process.exit(2);
    }
    return argv[i + 1];
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--") {
      passthrough.push(...argv.slice(i + 1));
      break;
    } else if (a === "--profile") profile = value(i++);
    else if (a.startsWith("--profile=")) profile = a.slice("--profile=".length);
    else if (a === "--since") since = value(i++);
    else if (a.startsWith("--since=")) since = a.slice("--since=".length);
    else if (a === "--binaries") binaries = value(i++);
    else if (a.startsWith("--binaries=")) binaries = a.slice("--binaries=".length);
    else if (a === "--adapter") asked = value(i++);
    else if (a.startsWith("--adapter=")) asked = a.slice("--adapter=".length);
    else if (a === "--clippy") clippy = true;
    else if (a === "--sole") soleOnly = true;
    else if (a === "--list-sole") listSole = true;
    else if (a === "--allow-skip") allowSkip = true;
    else if (a === "--auto-pick") autoPick = true;
    else if (a === "--dry-run") dryRun = true;
    else {
      console.error(`test-changed: unknown argument ${a}`);
      process.exit(2);
    }
  }
  if (!profile) {
    console.error("test-changed: --profile needs a tier name");
    process.exit(2);
  }
  if (asked !== undefined) {
    if (!["rtx", "lavapipe"].includes(asked)) {
      console.error(`test-changed: --adapter takes rtx or lavapipe, not ${asked || "nothing"}`);
      process.exit(2);
    }
    if (profile !== "gpu" || clippy) {
      console.error(`test-changed: --adapter picks the gpu tier's adapter only, not ${clippy ? "--clippy" : `--profile ${profile}`}'s (lavapipe)`);
      process.exit(2);
    }
  }
  const adapter = clippy ? "lavapipe" : pickAdapter({ profile, asked });
  if (binaries !== undefined) {
    if (profile !== "gpu" || clippy) {
      console.error(`test-changed: --binaries narrows the gpu tier only, not ${clippy ? "--clippy" : `--profile ${profile}`}`);
      process.exit(2);
    }
    binaries = (binaries ?? "").split(",").map((b) => b.trim()).filter(Boolean);
    if (binaries.length === 0) {
      console.error("test-changed: --binaries needs a comma-separated list of gpu_* binary names");
      process.exit(2);
    }
  }
  if (autoPick && binaries === undefined) {
    console.error("test-changed: --auto-pick widens --binaries only (gpu tier)");
    process.exit(2);
  }

  const git = (...gitArgs) =>
    execFileSync("git", gitArgs, { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] })
      .split("\n")
      .filter(Boolean);

  const metadata = readMetadata();
  const sole = soleTests(metadata);
  if (listSole) {
    for (const t of sole) console.log(`${t.pkg}  ${t.name}  (${t.file}): ${t.mechanism}`);
    console.log(`${sole.length} sole test(s): the gate's only test of each mechanism, run on a change to its package and in soak`);
    process.exit(0);
  }
  if (soleOnly && (clippy || binaries !== undefined)) {
    console.error("test-changed: --sole runs a tier's sole tests; it takes no --clippy or --binaries");
    process.exit(2);
  }
  if (binaries) {
    const targets = gpuTargets(metadata);
    const unknown = binaries.filter((b) => !targets.some((t) => t.name === b));
    if (unknown.length) {
      console.error(`test-changed: --binaries names no gpu test binary of the workspace: ${unknown.join(", ")}`);
      process.exit(2);
    }
  }

  // The changed files.
  let files = new Set([
    ...git("diff", "--name-only", "HEAD"),
    ...git("ls-files", "--others", "--exclude-standard"),
  ]);
  let described = "the working tree against HEAD";
  // The `git diff` range the files' hunks are read over.
  let range = ["HEAD"];
  if (since) {
    const base = git("merge-base", since, "HEAD")[0];
    for (const f of git("diff", "--name-only", base, "HEAD")) files.add(f);
    described += ` and the commits since ${base.slice(0, 7)} (merge base with ${since})`;
    range = [base];
  }
  if (files.size === 0) ({ files, described, range } = lastCommit());
  console.error(`test-changed: ${files.size} changed file(s), ${described}`);

  const picked = binaries ? pickBinaries(metadata, files, range, ROOT, { autoPick }) : [];

  const { runs, notes } = planRuns({
    metadata,
    files,
    profile,
    binaries,
    picked,
    clippy,
    soleOnly,
    sole,
    adapter,
    passthrough,
    root: ROOT,
  });
  for (const n of notes) console.error(`test-changed: ${n}`);
  if (runs.length === 0) process.exit(0);
  const { env, required } = runEnv({ profile, clippy, allowSkip, adapter });
  if (required) {
    console.error(`test-changed: ${REQUIRE_SOFTWARE}=1: a GPU test without a software adapter fails (--allow-skip lets it skip)`);
  }
  const onRtx = env[TEST_ADAPTER] === "rtx";
  if (onRtx) {
    console.error(`test-changed: ${TEST_ADAPTER}=rtx: the asserting GPU tests run on the RTX, one such run at a time (lane rule 6); --adapter lavapipe is the close's run`);
  }
  const shown = required ? `${REQUIRE_SOFTWARE}=1 ` : onRtx ? `${TEST_ADAPTER}=rtx ` : "";
  if (runs.some((args) => guestsMissing(args))) {
    console.error("test-changed: target/guests holds no component: svet-script-wasm's tests fail until `scripts/build-guests.sh` has run in this worktree");
  }
  let status = 0;
  for (const args of runs) {
    const isWasmTarget = args.includes("wasm32-wasip2");
    const runEnvForStep = isWasmTarget
      ? Object.fromEntries(Object.entries(env).filter(([k]) => k !== "RUSTFLAGS" && k !== "CARGO_ENCODED_RUSTFLAGS"))
      : env;
    console.error(`test-changed: ${shown}cargo ${args.join(" ")}`);
    if (dryRun) continue;
    const run = spawnSync("cargo", args, { cwd: ROOT, stdio: "inherit", env: runEnvForStep });
    if ((run.status ?? 1) !== 0) {
      if (status === 0) status = run.status ?? 1;
      continue;
    }
    if (isWasmTarget && args[0] === "rustc" && args.includes("flythrough-logic")) {
      const targetDir = process.env.CARGO_TARGET_DIR || resolve(ROOT, "target");
      const src = resolve(targetDir, "wasm32-wasip2/release/flythrough_logic.wasm");
      const dstDir = resolve(ROOT, "target/guests");
      mkdirSync(dstDir, { recursive: true });
      copyFileSync(src, resolve(dstDir, "flythrough-logic.wasm"));
    }
  }
  process.exit(status);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
