#!/usr/bin/env node
// Assert the marks the test tiers in .config/nextest.toml select by: every test binary that
// reaches a GPU device carries the `gpu_` prefix, and every `#[ignore]` is a soak mark or a
// reading.
//
// The test tiers split the suite into `quick` (CPU only, no perf lock) and `gpu` by one mark,
// the binary's name: `binary(/^gpu_/)` is the gpu tier, `not binary(/^gpu_/)` the quick tier.
// A test file that opens a device without the prefix lands in the quick tier: it runs on
// lavapipe without the perf lock, on every dev phase of every lane. Nothing in nextest notices.
// This gate does.
//
// A test file is GPU when it (or any submodule under `tests/<stem>/**/*.rs`), a `support`
// module it declares (`mod support;`), or a GPU helper/submodule it imports from
// `<pkg>::test_support` names a device entry point. Two more kinds of test binary are scanned,
// by their `#[cfg(test)]` items alone (their other code runs as the program, not under the test
// harness): an example a manifest marks `test = true`, whose name must carry the prefix too,
// and a binary crate's `src/main.rs` with the modules it declares, whose binary is named after
// its package and so cannot carry it: a device there is always a finding. The entry points:
//
//   software_device    the tests' shared helper that opens the software adapter
//   reading_device     the readings' adapter helper
//   adapter_device     explicit adapter helper
//   SceneRig           shared GPU test rig in flythrough::test_support
//   wgpu::Instance     opening an instance directly
//   request_adapter    asking an instance for an adapter
//   fn device(         a crate-local `device()` helper, or a call to one: `device()`
//   --headless         spawning a headless render of an app binary (it opens a device); in a
//                      binary's or an example's own test items, only beside `Command::new`
//
// A file may carry the prefix without opening a device (a test the gpu tier keeps for another
// reason, such as a shader compile check); only the converse is a finding.
//
// Every `#[ignore]` in a tracked `.rs` file under crates/ or apps/ (comments and string
// literals blanked) must be `#[ignore = "soak"]`, a long series only the soak tier runs,
// `#[ignore = "sole: <mechanism>"]`, a test over the line that is the gate's only test of its
// mechanism (soak runs it too, and `scripts/test-changed.mjs` whenever its package changes), or
// sit inside a `mod reading` block, a measurement run by hand that soak and full leave out by
// `test(/(^|::)reading::/)`. Any other ignored test would run in the soak tier unasked.
//
// Each test binary under a crate's or app's `tests/` (its root `tests/<stem>.rs` plus every
// `tests/<stem>/**/*.rs` submodule tree) names at most ENV_CAP distinct `SVET_*` environment
// variables, counted as string literals outside comments, so splitting into submodules or using
// a wrapper (`env`, `env_or`, `on_off`, `list`) does not hide one. A reading with more switches
// than that is a tool: an example whose flags print under `--help` (Plan 0045).
//
// The profiles are read too: the `lavapipe` override's filter must be `binary(/^gpu_/)`, the
// `quick`, `ci-windows` and `ci-macos` profiles' default-filter `not binary(/^gpu_/)`, the `gpu` profile's
// `binary(/^gpu_/)`, `gate` none, and `soak` and `full` `not test(/(^|::)reading::/)`.
//
// A test the config names (`test(=a::b::name)` in an override's filter, the quick tier's
// heavy CPU group) must still be declared: some tracked `.rs` file under crates/ or apps/ holds
// `fn name`. A renamed or removed test otherwise drops out of its group without a word.
//
// Usage:  node scripts/check-test-tiers.mjs [root]
// Exit 0 = every device-opening test binary carries the prefix. Exit 1 = one line per finding:
//   <file> -> opens a GPU device but its test binary `<id>` lacks the gpu_ prefix: rename it ...
//   <file>:<line> -> an #[ignore] that is neither "soak", "sole: <mechanism>" nor inside `mod reading`: ...
//   <file> -> names N SVET_* environment variables, over the cap of 4: ...
//   .config/nextest.toml -> names the test `<name>`, which no tracked source declares: ...
// The optional `root` scans another tree; scripts/fixtures/test-tiers is the seeded one, and
// scripts/fixtures/README.md names its expected findings. Fixture trees are skipped by path
// on an ordinary run.

import { readFileSync, existsSync } from "node:fs";
import { dirname, resolve, join, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const ROOT = resolve(process.argv[2] ?? REPO_ROOT);
const SEEDED = resolve(REPO_ROOT, "scripts", "fixtures");
const CONFIG = ".config/nextest.toml";
const PREFIX = "gpu_";
const GPU = "binary(/^gpu_/)";
const NOT_READING = "not test(/(^|::)reading::/)";
const ENV_CAP = 4;

const ENTRY_POINTS = [
  /\bsoftware_device\b/,
  /\breading_device\b/,
  /\badapter_device\b/,
  /\bSceneRig\b/,
  /\bwgpu::Instance\b/,
  /\brequest_adapter\b/,
  /\bfn device\s*\(|\bdevice\(\)/,
  /"--headless"/,
];

const findings = [];

/** Tracked files under the root, relative to it, skipping seeded trees that are not the root. */
function trackedFiles() {
  const out = execFileSync("git", ["ls-files", "-z"], {
    cwd: ROOT,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
    maxBuffer: 64 * 1024 * 1024,
  });
  const inSeeded = (abs) =>
    !(ROOT === SEEDED || ROOT.startsWith(SEEDED + sep)) && abs.startsWith(SEEDED + sep);
  return out.split("\0").filter((p) => p && !inSeeded(resolve(ROOT, p)));
}

/** Rust source with line and block comments removed, so a doc comment naming a device is not a use. */
function code(path) {
  return readFileSync(join(ROOT, path), "utf8")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/\/\/.*$/gm, "");
}

/** Rust source with comments and string and char literals turned to spaces, offsets and
 * newlines kept, so braces and attributes are read from code alone. */
function blanked(text) {
  const parts = [];
  let keep = 0;
  const n = text.length;
  const isWordChar = (cc) =>
    (cc >= 65 && cc <= 90) || (cc >= 97 && cc <= 122) || (cc >= 48 && cc <= 57) || cc === 95;
  const wipe = (from, to) => {
    if (from > keep) parts.push(text.slice(keep, from));
    const end = Math.min(to, n);
    let pos = from;
    while (pos < end) {
      const nl = text.indexOf("\n", pos);
      if (nl < 0 || nl >= end) {
        parts.push(" ".repeat(end - pos));
        break;
      }
      if (nl > pos) parts.push(" ".repeat(nl - pos));
      parts.push("\n");
      pos = nl + 1;
    }
    keep = end;
  };
  let i = 0;
  while (i < n) {
    const cc = text.charCodeAt(i);
    if (cc === 47) {
      const d = text.charCodeAt(i + 1);
      if (d === 47) {
        const e = text.indexOf("\n", i + 2);
        const end = e < 0 ? n : e;
        wipe(i, end);
        i = end;
        continue;
      }
      if (d === 42) {
        const e = text.indexOf("*/", i + 2);
        const end = e < 0 ? n : e + 2;
        wipe(i, end);
        i = end;
        continue;
      }
    } else if (cc === 114 && (i === 0 || !isWordChar(text.charCodeAt(i - 1)))) {
      const d = text.charCodeAt(i + 1);
      if (d === 34 || d === 35) {
        let k = i + 1;
        while (k < n && text.charCodeAt(k) === 35) k++;
        if (k < n && text.charCodeAt(k) === 34) {
          const close = `"${"#".repeat(k - (i + 1))}`;
          const e = text.indexOf(close, k + 1);
          const end = e < 0 ? n : e + close.length;
          wipe(i, end);
          i = end;
          continue;
        }
      }
    } else if (cc === 34) {
      let j = i + 1;
      while (j < n) {
        const ch = text.charCodeAt(j);
        if (ch === 34) break;
        j += ch === 92 ? 2 : 1;
      }
      wipe(i, j + 1);
      i = j + 1;
      continue;
    } else if (cc === 39) {
      const d = text.charCodeAt(i + 1);
      if (d === 92 || text.charCodeAt(i + 2) === 39) {
        const m = /^'(\\.|[^\\'])'/.exec(text.slice(i, i + 4));
        if (m) {
          wipe(i, i + m[0].length);
          i += m[0].length;
          continue;
        }
      }
    }
    i++;
  }
  if (keep < n) parts.push(text.slice(keep));
  return parts.join("");
}

const reachesDevice = (src) => ENTRY_POINTS.some((re) => re.test(src));

/** As `reachesDevice`, for a binary's or an example's own test items: there `--headless` is
 * also an argument its parser is tested on, so it counts only beside a spawned process. */
const itemsReachDevice = (src) =>
  ENTRY_POINTS.slice(0, -1).some((re) => re.test(src)) ||
  (ENTRY_POINTS.at(-1).test(src) && /\bCommand::new\b/.test(src));

/** The `#[cfg(test)]` items of comment-free source `src`: each attribute's item through its
 * matching close brace, or through its `;` for a `mod name;` declaration. */
function testItems(src) {
  const out = [];
  const attr = /#\[cfg\(test\)\]/g;
  let m;
  while ((m = attr.exec(src))) {
    let i = m.index + m[0].length;
    let depth = 0;
    for (; i < src.length; i++) {
      const ch = src[i];
      if (ch === "{") depth++;
      else if (ch === "}" && --depth === 0) break;
      else if (ch === ";" && depth === 0) break;
    }
    out.push(src.slice(m.index, i + 1));
    attr.lastIndex = i + 1;
  }
  return out.join("\n");
}

/** The package name in a Cargo.toml, its `[[test]]` path -> name map and the `[[example]]`
 * paths marked `test = true`, path -> name. */
function manifest(dir) {
  const text = readFileSync(join(ROOT, dir, "Cargo.toml"), "utf8");
  const name = /^\[package\][\s\S]*?^name\s*=\s*"([^"]+)"/m.exec(text)?.[1];
  const targets = (kind, dirName, keep) => {
    const map = new Map();
    for (const block of text.split(new RegExp(`^\\[\\[${kind}\\]\\]\\s*$`, "m")).slice(1)) {
      const body = block.split(/^\[/m)[0];
      const tname = /^name\s*=\s*"([^"]+)"/m.exec(body)?.[1];
      const tpath = /^path\s*=\s*"([^"]+)"/m.exec(body)?.[1] ?? `${dirName}/${tname}.rs`;
      if (tname && keep(body)) map.set(tpath, tname);
    }
    return map;
  };
  const tests = targets("test", "tests", () => true);
  const examples = targets("example", "examples", (body) => /^test\s*=\s*true\s*$/m.test(body));
  return { name, tests, examples };
}

/** The `lavapipe` override's filter and each profile's default-filter. */
function configFilters(text) {
  let lavapipe;
  const defaults = new Map();
  for (const block of text.split(/^(?=\[)/m)) {
    const header = /^\[\[?([^\]]+)\]\]?/.exec(block)?.[1];
    if (header === "profile.default.overrides") {
      const f = /^filter\s*=\s*'([^']*)'/m.exec(block)?.[1];
      if (/test-group\s*=\s*['"]lavapipe['"]/.test(block)) lavapipe = f;
    }
    const prof = /^profile\.([^.]+)$/.exec(header ?? "")?.[1];
    const df = /^default-filter\s*=\s*'([^']*)'/m.exec(block)?.[1];
    if (prof && df) defaults.set(prof, df);
  }
  return { lavapipe, defaults };
}

if (!existsSync(join(ROOT, CONFIG))) {
  console.error(`${CONFIG} -> missing under ${ROOT}`);
  process.exit(1);
}
const { lavapipe, defaults } = configFilters(readFileSync(join(ROOT, CONFIG), "utf8"));
if (lavapipe !== GPU) {
  findings.push(`${CONFIG} -> the lavapipe override's filter is not '${GPU}'`);
}

// Each profile's default-filter, `undefined` for none; the readings' filter in soak and full.
for (const [profile, expected] of [
  ["quick", `not ${GPU}`],
  ["gpu", GPU],
  ["gate", undefined],
  ["soak", NOT_READING],
  ["full", NOT_READING],
  ["ci-windows", `not ${GPU}`],
  ["ci-macos", `not ${GPU}`],
]) {
  if (defaults.get(profile) !== expected) {
    const want = expected === undefined ? "no default-filter" : `default-filter '${expected}'`;
    findings.push(`${CONFIG} -> [profile.${profile}] does not have ${want}`);
  }
}

// Every integration-test file: tests/*.rs of a crate or app.
const files = trackedFiles();

// Every test the config names exists: `fn <last path segment>` in a tracked source.
{
  const config = readFileSync(join(ROOT, CONFIG), "utf8").replace(/^\s*#.*$/gm, "");
  const named = [...new Set([...config.matchAll(/\btest\(=([A-Za-z0-9_:]+)\)/g)].map((m) => m[1]))];
  const sources = named.length
    ? files.filter((p) => /^(crates|apps)\/.*\.rs$/.test(p)).map((p) => readFileSync(join(ROOT, p), "utf8"))
    : [];
  for (const name of named) {
    const declared = new RegExp(`\\bfn\\s+${name.split("::").at(-1)}\\b`);
    if (!sources.some((text) => declared.test(text))) {
      findings.push(
        `${CONFIG} -> names the test \`${name}\`, which no tracked source declares: drop it, or name the test it became`,
      );
    }
  }
}
const testFiles = files.filter((p) => /^(crates|apps)\/[^/]+\/tests\/[^/]+\.rs$/.test(p));
const manifests = new Map();
const manifestOf = (dir) => {
  if (!manifests.has(dir)) manifests.set(dir, manifest(dir));
  return manifests.get(dir);
};
/** For a package `dir` with `src/test_support/`, find whether its root (`mod.rs`/`shared.rs`)
 * reaches a GPU device and which named submodules under `src/test_support/` reach a GPU device. */
function testSupportGpuInfo(dir) {
  const prefix = `${dir}/src/test_support/`;
  const supportFiles = files.filter((p) => p.startsWith(prefix) && p.endsWith(".rs"));
  if (supportFiles.length === 0) return null;
  const subTexts = new Map();
  let rootGpu = false;
  for (const f of supportFiles) {
    const rest = f.slice(prefix.length);
    const seg = rest.split("/")[0].replace(/\.rs$/, "");
    const src = code(f);
    if (seg === "mod" || seg === "shared") {
      if (reachesDevice(src)) rootGpu = true;
    } else if (seg !== "unit") {
      subTexts.set(seg, (subTexts.get(seg) ?? "") + "\n" + src);
    }
  }
  const gpuSubs = new Set();
  for (const [sub, src] of subTexts) {
    if (reachesDevice(src)) gpuSubs.add(sub);
  }
  // Propagate transitive `super::<gpu_sub>` references between test_support submodules.
  let changed = true;
  while (changed) {
    changed = false;
    for (const [sub, src] of subTexts) {
      if (gpuSubs.has(sub)) continue;
      for (const g of gpuSubs) {
        if (new RegExp(`\\bsuper::${g}\\b`).test(src)) {
          gpuSubs.add(sub);
          changed = true;
          break;
        }
      }
    }
  }
  // Public items declared directly in `shared.rs` that use GPU devices (re-exported at root).
  const rootHelpers = new Set([
    "software_device",
    "reading_device",
    "adapter_device",
    "has_software_adapter",
    "SceneRig",
    "bake_around",
  ]);
  return { rootGpu, gpuSubs, rootHelpers };
}

/** Whether `src` imports a GPU helper or GPU submodule from `<crateIdent>::test_support`. */
function usesTestSupportGpu(src, crateIdent, info) {
  if (!info) return false;
  const esc = crateIdent.replace(/[-]/g, "_");
  // Whole-module import (`use flythrough::test_support as support;` or `use flythrough::test_support::*;` or `use flythrough::test_support;`).
  const whole = new RegExp(`\\buse\\s+${esc}::test_support\\s*(?:as\\s+\\w+;|;|::\\*;)`);
  if (info.rootGpu && whole.test(src)) return true;
  // Braced import `use flythrough::test_support::{a, b::c};`
  const braced = new RegExp(`\\buse\\s+${esc}::test_support::\\{([^}]*)\\}`, "g");
  for (const m of src.matchAll(braced)) {
    for (const item of m[1].split(",")) {
      const head = item.trim().split(/::|\s+as\s+/)[0].trim();
      if (head === "self" && info.rootGpu) return true;
      if (info.gpuSubs.has(head) || info.rootHelpers.has(head)) return true;
    }
  }
  // Direct path or single use: `flythrough::test_support::<ident>`
  const direct = new RegExp(`\\b${esc}::test_support::([A-Za-z_][A-Za-z0-9_]*)`, "g");
  for (const m of src.matchAll(direct)) {
    const head = m[1];
    if (info.gpuSubs.has(head) || info.rootHelpers.has(head)) return true;
  }
  return false;
}

const supportInfoCache = new Map();
const supportInfoOf = (dir) => {
  if (!supportInfoCache.has(dir)) supportInfoCache.set(dir, testSupportGpuInfo(dir));
  return supportInfoCache.get(dir);
};

for (const file of testFiles.sort()) {
  const dir = file.split("/").slice(0, 2).join("/");
  const { name: pkg, tests } = manifestOf(dir);
  const rel = file.slice(dir.length + 1);
  const stem = rel.slice("tests/".length, -".rs".length);
  const bin = tests.get(rel) ?? stem;
  if (bin.startsWith(PREFIX)) continue;
  const subPrefix = `${dir}/tests/${stem}/`;
  const binFiles = [file, ...files.filter((p) => p.startsWith(subPrefix) && p.endsWith(".rs"))];
  const combined = binFiles.map(code).join("\n");
  let gpuFile = reachesDevice(combined);
  if (!gpuFile && /^\s*(pub\s+)?mod\s+support\s*;/m.test(combined)) {
    for (const s of [`${dir}/tests/support/mod.rs`, `${dir}/tests/support.rs`]) {
      if (files.includes(s) && reachesDevice(code(s))) gpuFile = true;
    }
  }
  if (!gpuFile && pkg) {
    if (usesTestSupportGpu(combined, pkg, supportInfoOf(dir))) gpuFile = true;
  }
  if (gpuFile) {
    findings.push(
      `${file} -> opens a GPU device but its test binary \`${pkg}::${bin}\` lacks the ${PREFIX} prefix: rename it to tests/${PREFIX}${bin}.rs`,
    );
  }
}
// Test binaries scanned by their `#[cfg(test)]` items: examples marked `test = true`, and a
// binary crate's `src/main.rs` with the modules it declares.
let units = 0;
for (const file of files.filter((p) => /^(crates|apps)\/[^/]+\/Cargo\.toml$/.test(p)).sort()) {
  const dir = file.split("/").slice(0, 2).join("/");
  const { name: pkg, examples } = manifestOf(dir);
  for (const [rel, ex] of examples) {
    const src = `${dir}/${rel}`;
    if (!files.includes(src)) continue;
    units++;
    if (!ex.startsWith(PREFIX) && itemsReachDevice(testItems(code(src)))) {
      findings.push(
        `${src} -> its tests open a GPU device but the example \`${pkg}::example/${ex}\` lacks the ${PREFIX} prefix: rename it to ${PREFIX}${ex}`,
      );
    }
  }
  const main = `${dir}/src/main.rs`;
  if (!files.includes(main)) continue;
  units++;
  const mods = [...code(main).matchAll(/^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([a-z_][a-z0-9_]*)\s*;/gm)]
    .map((m) => [`${dir}/src/${m[1]}.rs`, `${dir}/src/${m[1]}/mod.rs`].find((f) => files.includes(f)))
    .filter(Boolean);
  for (const src of [main, ...mods]) {
    if (itemsReachDevice(testItems(code(src)))) {
      findings.push(
        `${src} -> its tests open a GPU device inside the binary \`${pkg}::bin/${pkg}\`, which cannot carry the ${PREFIX} prefix: move them to a tests/${PREFIX}*.rs file`,
      );
    }
  }
}

// Every `#[ignore]`: `"soak"`, or inside a `mod reading` block.
let ignores = 0;
for (const file of files.filter((p) => /^(crates|apps)\/.*\.rs$/.test(p)).sort()) {
  const text = readFileSync(join(ROOT, file), "utf8");
  if (!text.includes("ignore")) continue;
  const src = blanked(text);
  const readings = [];
  for (const m of src.matchAll(/\bmod\s+reading\s*\{/g)) {
    let depth = 0;
    let i = m.index + m[0].length - 1;
    for (; i < src.length; i++) {
      if (src[i] === "{") depth++;
      else if (src[i] === "}" && --depth === 0) break;
    }
    readings.push([m.index, i]);
  }
  for (const m of src.matchAll(/#\[\s*ignore\b[^\]]*\]/g)) {
    ignores++;
    const soak = /^#\[\s*ignore\s*=\s*"(soak|sole:\s*[^"\s][^"]*)"\s*\]$/.test(text.slice(m.index, m.index + m[0].length));
    const inReading = readings.some(([s, e]) => m.index > s && m.index < e);
    if (!soak && !inReading) {
      const line = src.slice(0, m.index).split("\n").length;
      findings.push(
        `${file}:${line} -> an #[ignore] that is neither "soak", "sole: <mechanism>" nor inside \`mod reading\`: mark a long series #[ignore = "soak"], or move a reading into the file's \`mod reading\``,
      );
    }
  }
}

// Every test binary under a `tests/` directory (`tests/<stem>.rs` plus `tests/<stem>/**/*.rs`):
// at most ENV_CAP distinct `SVET_*` names across the binary's entire tree.
const envByBinary = new Map();
for (const file of files.filter((p) => /^(crates|apps)\/[^/]+\/tests\/.*\.rs$/.test(p)).sort()) {
  const m = /^((?:crates|apps)\/[^/]+\/tests\/)([^/]+?)(?:\.rs|\/.*)$/.exec(file);
  if (!m) continue;
  const rootFile = `${m[1]}${m[2]}.rs`;
  const key = files.includes(rootFile) ? rootFile : `${m[1]}${m[2]}/`;
  const set = envByBinary.get(key) ?? new Set();
  for (const hit of code(file).matchAll(/"(SVET_[A-Z0-9_]+)"/g)) set.add(hit[1]);
  envByBinary.set(key, set);
}
let envFiles = 0;
for (const [key, names] of [...envByBinary.entries()].sort(([a], [b]) => a.localeCompare(b))) {
  if (names.size > 0) envFiles++;
  if (names.size > ENV_CAP) {
    findings.push(
      `${key} -> names ${names.size} SVET_* environment variables, over the cap of ${ENV_CAP}: a reading with more switches is an example with flags (${[...names].sort().join(", ")})`,
    );
  }
}

if (findings.length) {
  for (const f of findings) console.error(f);
  console.error(`${findings.length} finding(s) across ${testFiles.length + units} test binaries`);
  process.exit(1);
}
const gpuCount = testFiles.filter((f) => f.split("/").pop().startsWith(PREFIX)).length;
console.log(
  `test tiers: ${testFiles.length} test files (${gpuCount} ${PREFIX}) and ${units} example and binary test modules, every device behind the prefix; ${ignores} #[ignore]s, each soak, sole or a reading; ${envFiles} files naming SVET_* variables, each at most ${ENV_CAP}`,
);
