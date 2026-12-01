// Tests for scripts/profile-top.mjs on the fixture dumps under scripts/fixtures/profile-top/
// (the fly-through's profiler test writes both trees byte for byte: 100 frames, `encode`
// 2.0 ms a frame, `sync` 1.0 ms with two 20 ms frames; `halved` has `sync` at half).
// Run: node --test scripts/profile-top.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { REPO_ROOT } from "./check-determinism.mjs";
import { diff, hotList, parseTree } from "./profile-top.mjs";

const SCRIPT = resolve(REPO_ROOT, "scripts/profile-top.mjs");
const BASE = resolve(REPO_ROOT, "scripts/fixtures/profile-top/base");
const HALVED = resolve(REPO_ROOT, "scripts/fixtures/profile-top/halved");
const run = (...args) => execFileSync("node", [SCRIPT, ...args], { encoding: "utf8" }).split("\n");

test("the_tree_parses_into_paths_with_their_columns", () => {
  const tree = parseTree(readFileSync(resolve(BASE, "tree.txt"), "utf8"));
  assert.equal(tree.frames, 100);
  assert.deepEqual(
    tree.rows.map((r) => [r.thread, r.path, r.calls, r.totalMs, r.selfMs, r.maxMs, r.p50, r.p99]),
    [
      ["main", "frame", 100, 338, 0, 22, 0, 0],
      ["main", "frame / encode", 100, 200, 200, 2, 2, 2],
      ["main", "frame / sync", 100, 138, 138, 20, 1, 20],
    ],
  );
});

test("the_hot_list_puts_encode_first_at_self_p50_2_and_sync_second", () => {
  const out = run(BASE);
  assert.equal(out[0], `profile-top: ${BASE}, 100 frames`);
  assert.deepEqual(out.slice(2, 4), [
    "     200.000      2.000      2.000         1.00  [main] frame / encode",
    "     138.000      1.000     20.000         1.00  [main] frame / sync",
  ]);
  assert.deepEqual(run(BASE, "--top", "1").slice(2), [
    "     200.000      2.000      2.000         1.00  [main] frame / encode",
    "",
  ]);
});

test("against_the_halved_copy_sync_comes_first_with_a_negative_delta", () => {
  const out = run(BASE, "--against", HALVED);
  assert.equal(out[0], `profile-top: ${HALVED} against ${BASE}, 100 and 100 frames`);
  assert.deepEqual(out.slice(1), [
    "  delta_p50   base_p50    new_p50  scope",
    "     -0.500      1.000      0.500  [main] frame / sync",
    "     +0.000      0.000      0.000  [main] frame",
    "     +0.000      2.000      2.000  [main] frame / encode",
    "",
  ]);
});

test("a_thread_filter_keeps_that_threads_scopes_and_a_path_in_one_dump_counts_0_in_the_other", () => {
  const text = (bakeP50) =>
    [
      "profiler tree: 10 frames, 2 threads; wgpu's scopes folded into the scope that called them",
      "",
      "thread main",
      "     calls     total_ms      self_ms     max_ms   self_p50   self_p99  scope",
      "        10       30.000       10.000      3.000      1.000      1.000  frame",
      "        10       20.000       20.000      2.000      2.000      2.000    encode",
      "",
      "thread svet bake",
      "     calls     total_ms      self_ms     max_ms   self_p50   self_p99  scope",
      `        10       40.000       40.000      4.000  ${bakeP50.toFixed(3).padStart(9)}      4.000  bake step`,
      "",
      "hot list: the 25 scopes by self total",
      "     200.000      2.000      2.000         1.00  [main] frame / encode",
    ].join("\n");
  const tree = parseTree(text(4));
  assert.deepEqual(hotList(tree, { thread: "svet bake" }).slice(1), [
    "      40.000      4.000      4.000         1.00  [svet bake] bake step",
  ]);
  assert.deepEqual(hotList(tree, { top: 2 }).slice(1), [
    "      40.000      4.000      4.000         1.00  [svet bake] bake step",
    "      20.000      2.000      2.000         1.00  [main] frame / encode",
  ]);
  const gone = { frames: 10, rows: tree.rows.filter((r) => r.thread === "main") };
  assert.deepEqual(diff(tree, gone).slice(1, 2), ["     -4.000      4.000      0.000  [svet bake] bake step"]);
  assert.deepEqual(diff(tree, parseTree(text(3)), { thread: "svet bake" }).slice(1), [
    "     -1.000      4.000      3.000  [svet bake] bake step",
  ]);
});

test("a_directory_without_a_tree_exits_2", () => {
  const r = spawnSync("node", [SCRIPT, resolve(REPO_ROOT, "scripts/fixtures")], { encoding: "utf8" });
  assert.equal(r.status, 2);
  assert.match(r.stderr, /^profile-top: /);
});
