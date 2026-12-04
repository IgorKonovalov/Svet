// Bite tests for scripts/check-budgets.mjs: the seeded fixture's counts and findings exactly,
// the exit code, and the repository's own run against floors a dead counter would fall under.
// Run: node --test scripts/check-budgets.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { execFileSync } from "node:child_process";
import { REPO_ROOT, check, counts, withoutTests } from "./check-budgets.mjs";

const FIXTURE = resolve(REPO_ROOT, "scripts/fixtures/budgets");

test("the_fixture_counts_each_seeded_quantity_exactly", () => {
  assert.deepEqual(Object.fromEntries(counts(FIXTURE)), {
    "flythrough flags": 4,
    "render settings rows": 3,
    "Lighting fields": 3,
    "AutoExposure fields": 2,
    "WGSL code lines": 5,
    "code lines: apps/flythrough": 23,
    "code lines: crates/seeded-new": 1,
    "code lines: crates/svet-render": 20,
  });
});

test("the_fixture_names_the_four_seeded_findings_and_nothing_else", () => {
  assert.deepEqual(check(FIXTURE).findings, [
    "flythrough flags -> 4, over its cap of 3",
    "code lines: crates/seeded-new -> 1, no budget in scripts/budgets.json: add one",
    'AutoExposure fields -> cap 2 over its base 1 without a "raised": "<date> <reason>, <who>" note',
    "code lines: crates/svet-gone -> budget for nothing the gate counts: remove it",
  ]);
});

test("a_count_over_its_cap_exits_1_and_prints_the_table", () => {
  let status = 0;
  let stdout = "";
  try {
    execFileSync(process.execPath, [resolve(REPO_ROOT, "scripts/check-budgets.mjs"), FIXTURE], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    });
  } catch (e) {
    status = e.status;
    stdout = e.stdout;
  }
  assert.equal(status, 1);
  assert.match(stdout, /^flythrough flags\s+4\s+3$/m);
});

test("a_cfg_test_item_is_blanked_to_its_closing_brace", () => {
  const text = 'a\n#[cfg(test)]\nmod tests {\n    fn f() { "--x" }\n}\nb\n#[cfg(test)]\nmod more;\nc';
  assert.equal(withoutTests(text), "a\n\n\n\n\nb\n\n\nc");
});

test("the_repository_is_within_its_caps_and_every_counter_reads_something", () => {
  const { findings, rows } = check(REPO_ROOT);
  assert.deepEqual(findings, []);
  const got = Object.fromEntries(rows.map(([n, c]) => [n, c]));
  // Floors, not the counts: a counter that lost its source reads near zero.
  assert.ok(got["flythrough flags"] >= 100, `${got["flythrough flags"]} flags`);
  assert.ok(got["render settings rows"] >= 50, `${got["render settings rows"]} rows`);
  assert.ok(got["Lighting fields"] >= 20, `${got["Lighting fields"]} Lighting fields`);
  assert.ok(got["AutoExposure fields"] >= 10, `${got["AutoExposure fields"]} AutoExposure fields`);
  assert.ok(got["WGSL code lines"] >= 4000, `${got["WGSL code lines"]} WGSL lines`);
  assert.ok(got["code lines: crates/svet-world"] >= 5000, "svet-world code lines");
});
