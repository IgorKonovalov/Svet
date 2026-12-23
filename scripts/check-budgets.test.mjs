// Bite tests for scripts/check-budgets.mjs: the seeded fixture's counts and findings exactly,
// the exit code, and the repository's own run against floors a dead counter would fall under.
// Run: node --test scripts/check-budgets.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { execFileSync } from "node:child_process";
import { BASE_CEILINGS, REPO_ROOT, check, counts, structFields, withoutTests } from "./check-budgets.mjs";

const FIXTURE = resolve(REPO_ROOT, "scripts/fixtures/budgets");

test("the_fixture_counts_each_seeded_quantity_exactly", () => {
  assert.deepEqual(Object.fromEntries(counts(FIXTURE)), {
    "flythrough flags": 5,
    "render settings rows": 3,
    "Lighting fields": 3,
    "AutoExposure fields": 2,
  });
});

test("the_fixture_names_the_four_seeded_findings_and_nothing_else", () => {
  assert.deepEqual(check(FIXTURE).findings, [
    "flythrough flags -> 5, over its cap of 3",
    "render settings rows -> 3, no budget in scripts/budgets.json: add one",
    'AutoExposure fields -> cap 2 over its base 1 without a "raised": "<date> <reason>, <who>" note',
    "WGSL code lines -> budget for nothing the gate counts: remove it",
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
  assert.match(stdout, /^flythrough flags\s+5\s+3$/m);
});

test("a_cfg_test_item_is_blanked_to_its_closing_brace", () => {
  const text = 'a\n#[cfg(test)]\nmod tests {\n    fn f() { "--x" }\n}\nb\n#[cfg(test)]\nmod more;\nc';
  assert.equal(withoutTests(text), "a\n\n\n\n\nb\n\n\nc");
});

test("braces_in_comments_and_literals_do_not_skew_without_tests_or_struct_fields", () => {
  const src = [
    "fn before() {}",
    "#[cfg(test)]",
    "mod tests {",
    '    const S: &str = "}}}";',
    '    const R: &str = r#"}}}"#;',
    "    const C: char = '}';",
    "    // }}} unbalanced in comment",
    "    /* {{{ nested /* }}} */ }}} */",
    '    fn f() { Flag::switch(&["--not-counted"]); }',
    "}",
    'const AFTER: &str = "--kept";',
  ].join("\n");
  const out = withoutTests(src);
  assert.ok(!out.includes("--not-counted"), out);
  assert.ok(out.includes("--kept"), out);

  const dir = mkdtempSync(join(tmpdir(), "check-budgets-struct-"));
  try {
    mkdirSync(dir, { recursive: true });
    writeFileSync(
      join(dir, "s.rs"),
      [
        "pub struct Sample {",
        '    /// doc with } at start',
        "    pub a: u32,",
        '    /* block comment with\n}\n    pub fake: u32,\n    */',
        '    #[doc = "}}"]',
        "    pub b: u32,",
        "}",
        "    pub outside: u32,",
      ].join("\n"),
    );
    assert.equal(structFields(dir, "s.rs", "Sample"), 2);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a_budget_base_over_its_pinned_ceiling_is_a_finding", () => {
  const tightened = { ...BASE_CEILINGS, "flythrough flags": 2 };
  const { findings } = check(FIXTURE, tightened);
  assert.ok(
    findings.includes("flythrough flags -> base 3 exceeds its pinned ceiling 2"),
    JSON.stringify(findings),
  );
});

test("the_repository_is_within_its_caps_and_every_counter_reads_something", () => {
  const { findings, rows } = check(REPO_ROOT);
  assert.deepEqual(findings, []);
  const got = Object.fromEntries(rows.map(([n, c]) => [n, c]));
  // Floors, not the counts: a counter that lost its source reads near zero.
  assert.ok(got["flythrough flags"] >= 100, `${got["flythrough flags"]} flags`);
  assert.ok(got["render settings rows"] >= 50, `${got["render settings rows"]} rows`);
  assert.ok(got["Lighting fields"] >= 10, `${got["Lighting fields"]} Lighting fields`);
  assert.ok(got["AutoExposure fields"] >= 10, `${got["AutoExposure fields"]} AutoExposure fields`);
});
