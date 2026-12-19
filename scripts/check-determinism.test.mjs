// Bite tests for scripts/check-determinism.mjs: the seeded fixture's findings line for line, a
// throwaway tree for the forms the fixture keeps silent, and the repository's own scan.
// Run: node --test scripts/check-determinism.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { execFileSync } from "node:child_process";
import { REPO_ROOT, format, scan } from "./check-determinism.mjs";

test("the_fixture_names_the_spawn_the_env_read_the_floats_and_the_keys_and_nothing_else", () => {
  const { findings } = scan(resolve(REPO_ROOT, "scripts/fixtures/determinism"));
  assert.deepEqual(findings.map(format), [
    "crates/svet-net/src/lib.rs:4 -> floating point `f32`",
    "crates/svet-world/src/edit.rs:9 -> a thread spawn `thread::spawn` without the determinism marker",
    "crates/svet-world/src/edit.rs:14 -> an environment read `std::env`",
    "crates/svet-world/src/edit.rs:19 -> floating point `f32`",
    "crates/svet-world/src/stream.rs:15 -> `.keys()` over `chunks`, a RandomState map or set: its order differs per process",
  ]);
});

test("a_keys_over_a_random_state_map_exits_1", () => {
  const out = (() => {
    try {
      execFileSync(process.execPath, [resolve(REPO_ROOT, "scripts/check-determinism.mjs"), resolve(REPO_ROOT, "scripts/fixtures/determinism")], {
        encoding: "utf8",
        stdio: ["ignore", "pipe", "pipe"],
      });
      return { status: 0, stderr: "" };
    } catch (e) {
      return { status: e.status, stderr: e.stderr };
    }
  })();
  assert.equal(out.status, 1);
  assert.match(out.stderr, /stream\.rs:15 -> `\.keys\(\)` over `chunks`/);
});

test("the_repository_passes_and_reads_every_deterministic_source", () => {
  const { findings, read } = scan(REPO_ROOT);
  assert.deepEqual(findings.map(format), []);
  // A floor, not the count: a scan that lost its file list reads near zero.
  assert.ok(read >= 60, `${read} files read`);
});

/** A git tree holding `files` (path -> text), tracked, removed after `fn` runs on it. */
function withTree(files, fn) {
  const root = mkdtempSync(join(tmpdir(), "check-determinism-"));
  try {
    for (const [path, text] of Object.entries(files)) {
      mkdirSync(join(root, path, ".."), { recursive: true });
      writeFileSync(join(root, path), text);
    }
    const git = (...args) => execFileSync("git", args, { cwd: root, stdio: "ignore" });
    git("init", "-q");
    git("add", "--", ...Object.keys(files));
    return fn(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test("a_stale_marker_a_builder_chain_and_rayon_are_findings", () => {
  const src = [
    "pub fn a() {", //                                                   1
    "    // determinism: results independent of thread order, asserted by", // 2
    "    // tests/gone.rs::removed_long_ago", //                         3
    "    std::thread::spawn(|| ());", //                                 4
    "    let _ = std::thread::Builder::new()", //                        5
    '        .name("w".into())', //                                      6
    "        .spawn(|| ());", //                                         7
    "    rayon::join(|| (), || ());", //                                 8
    "}", //                                                              9
  ].join("\n");
  const got = withTree({ "crates/svet-sim/src/lib.rs": src }, (root) => scan(root).findings.map(format));
  assert.deepEqual(got, [
    "crates/svet-sim/src/lib.rs:4 -> the determinism marker names `tests/gone.rs::removed_long_ago`, which is not found",
    "crates/svet-sim/src/lib.rs:5 -> a thread spawn `thread::Builder` without the determinism marker",
    "crates/svet-sim/src/lib.rs:8 -> a thread spawn `rayon` without the determinism marker",
  ]);
});

test("float_literal_forms_are_findings_and_integer_forms_are_not", () => {
  const src = [
    "pub fn f(p: ((u32, u32), u32), x: u32) -> u32 {", // 1
    "    let a = 1e3;", //                                   2
    "    let b = 2f64;", //                                  3
    "    let c = 1_000.25;", //                              4
    "    let d = x.isqrt() + p.0.1 + 0x1e3 + 7u32;", //      5
    "    let e = (a as u32).pow(2);", //                     6
    "    for _ in 0..2 {}", //                               7
    "    let g = (x as u64).sqrt();", //                     8
    "    d + e + b as u32 + c as u32 + g as u32", //        9
    "}", //                                                 10
  ].join("\n");
  const got = withTree(
    { "crates/svet-entity/src/pose.rs": src, "crates/svet-net/src/wire.rs": "pub const R: f32 = 0.5;\n" },
    (root) => scan(root).findings.map(format),
  );
  assert.deepEqual(got, [
    "crates/svet-entity/src/pose.rs:2 -> a float literal `1e3`",
    "crates/svet-entity/src/pose.rs:3 -> a float literal `2f64`",
    "crates/svet-entity/src/pose.rs:4 -> a float literal `1_000.25`",
    "crates/svet-entity/src/pose.rs:8 -> floating point `sqrt`",
    "crates/svet-net/src/wire.rs:1 -> floating point `f32`",
    "crates/svet-net/src/wire.rs:1 -> a float literal `0.5`",
  ]);
});

test("random_state_chains_through_an_alias_a_lock_and_a_local_are_findings_and_a_fixed_hasher_is_not", () => {
  const src = [
    "use std::collections::{HashMap, HashSet};", //                                       1
    "type Seen = HashSet<u32>;", //                                                         2
    "type Fast = HashMap<u32, u32, std::hash::BuildHasherDefault<H>>;", //                  3
    "pub struct S { seen: std::sync::Mutex<Seen>, fast: Fast }", //                         4
    "impl S {", //                                                                          5
    "    pub fn a(&self) -> Vec<u32> { lock(&self.seen).drain().collect() }", //            6
    "    pub fn b(&self) -> Vec<u32> { self.fast.keys().copied().collect() }", //           7
    "    pub fn c(xs: &[u32]) -> Vec<u32> {", //                                            8
    "        let mut m = HashMap::new();", //                                              9
    "        for &x in xs { m.insert(x, x); }", //                                         10
    "        m.into_values().collect()", //                                                 11
    "    }", //                                                                            12
    "    pub fn d(m: &HashMap<u32, u32, std::collections::hash_map::RandomState>) -> Option<u32> {", // 13
    "        m.values().next().copied()", //                                                14
    "    }", //                                                                            15
    "}", //                                                                                16
  ].join("\n");
  const got = withTree({ "crates/svet-sim/src/lib.rs": src }, (root) => scan(root).findings.map(format));
  const what = (line, m, name) =>
    `crates/svet-sim/src/lib.rs:${line} -> \`.${m}()\` over \`${name}\`, a RandomState map or set: its order differs per process`;
  assert.deepEqual(got, [what(6, "drain", "seen"), what(11, "into_values", "m"), what(14, "values", "m")]);
});

test("an_env_read_after_a_use_is_a_finding_and_env_macros_are_not", () => {
  const src = [
    "use std::env;", //                                   1
    'const N: &str = env!("CARGO_PKG_NAME");', //         2
    'const O: Option<&str> = option_env!("X");', //       3
    'pub fn n() -> usize { env::args().count() }', //     4
  ].join("\n");
  const got = withTree({ "crates/svet-net/src/lib.rs": src }, (root) => scan(root).findings.map(format));
  assert.deepEqual(got, [
    "crates/svet-net/src/lib.rs:1 -> an environment read `std::env`",
    "crates/svet-net/src/lib.rs:4 -> an environment read `env::args`",
  ]);
});

test("wasm_assets_terrain_and_ruins_are_scanned_with_visual_and_cfg_test_exemptions", () => {
  const got = withTree(
    {
      "crates/svet-script-wasm/src/host.rs": "pub fn f() -> f32 { 1.0 }\n",
      "crates/svet-assets/src/rig.rs": "pub fn r() { std::thread::spawn(|| ()); }\n",
      "crates/svet-assets/src/vox.rs": "pub fn color() -> f32 { 0.5 }\n",
      "apps/terrain/src/erosion.rs": "pub fn wave(cos: i64) -> i64 { cos }\n#[cfg(test)]\nmod tests { fn t() -> f32 { 0.5 } }\n",
      "apps/terrain/src/relief.rs": "pub fn shade() -> f32 { 0.25 }\n",
      "apps/ruins/src/canyon.rs": "pub fn h() { let _ = std::env::var(\"X\"); }\n",
      "apps/ruins/src/preview.rs": "pub fn png() -> f32 { 0.5 }\n",
    },
    (root) => scan(root).findings.map(format),
  );
  assert.deepEqual(got, [
    "apps/ruins/src/canyon.rs:1 -> an environment read `std::env`",
    "crates/svet-assets/src/rig.rs:1 -> a thread spawn `thread::spawn` without the determinism marker",
    "crates/svet-script-wasm/src/host.rs:1 -> floating point `f32`",
    "crates/svet-script-wasm/src/host.rs:1 -> a float literal `1.0`",
  ]);
});

test("castle_src_glob_catches_new_files_and_bans_mul_add_and_float_minmax", () => {
  const got = withTree(
    {
      "apps/castle/src/new_wing.rs": "pub fn tower() -> f32 { 1.5 }\n",
      "apps/castle/src/clean.rs": "pub fn keep(a: i32, b: i32) -> i32 { a.min(b).max(0) }\n",
      "apps/terrain/src/relief.rs": [
        "pub fn fma(a: f64, b: f64, c: f64) -> f64 {", // 1
        "    let x = a.mul_add(b, c);", //                 2
        "    let y = f64::min(x, 0.0);", //                3
        "    let z = y.max(-0.0);", //                     4
        "    let ok = (1i32).max(0).min(255);", //         5
        "    z + f64::from(ok)", //                        6
        "}", //                                            7
      ].join("\n"),
    },
    (root) => scan(root).findings.map(format),
  );
  assert.deepEqual(got, [
    "apps/castle/src/new_wing.rs:1 -> floating point `f32`",
    "apps/castle/src/new_wing.rs:1 -> a float literal `1.5`",
    "apps/terrain/src/relief.rs:2 -> non-deterministic FMA `mul_add`",
    "apps/terrain/src/relief.rs:3 -> signed-zero-ambiguous float min/max `f64::min`",
    "apps/terrain/src/relief.rs:4 -> signed-zero-ambiguous float min/max `.max(-0.0)`",
  ]);
});
