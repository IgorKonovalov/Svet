// Bite tests for scripts/check-plan-size.mjs: the seeded fixture's findings and warnings on
// each side of FAIL_FROM, the paragraph readers on their edges, and the repository's own run.
// Run: node --test scripts/check-plan-size.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { REPO_ROOT, FAIL_FROM, check, statusWords, whatParagraphs } from "./check-plan-size.mjs";

const FIXTURE = resolve(REPO_ROOT, "scripts/fixtures/plan-size");
const LOG = [
  "docs/plans/0099-seeded-log-dump.md -> Implementation log is 153 lines, cap 150: move readings to docs/plans/logs/",
  "docs/plans/0099-seeded-log-dump.md:160 -> resume notes in the plan body: they go to docs/plans/logs/NNNN.md",
];
const PLAN = "docs/plans/0097-seeded-long-active-plan.md -> 801 lines, over the active plan cap of 800: cut it or close it";
const STATUS = "docs/plans/0097-seeded-long-active-plan.md:3 -> status line is 41 words, cap 40: a status and a date";
const WHAT =
  "docs/plans/0097-seeded-long-active-plan.md -> 1 What paragraph(s) over 60 words, at line (words) 11 (61): at most three sentences";

test("before_the_fail_date_the_plan_and_status_caps_warn", () => {
  const r = check(FIXTURE, "2026-12-10");
  assert.deepEqual(r.findings, LOG);
  assert.deepEqual(r.warnings, [PLAN, STATUS, WHAT]);
  assert.equal(r.active, 3);
});

test("from_the_fail_date_the_plan_and_status_caps_fail_and_the_what_cap_still_warns", () => {
  assert.equal(FAIL_FROM, "2026-12-11");
  const r = check(FIXTURE, FAIL_FROM);
  assert.deepEqual(r.findings, [...LOG, PLAN, STATUS]);
  assert.deepEqual(r.warnings, [WHAT]);
});

test("the_status_line_runs_over_its_continuation_lines_to_the_next_field", () => {
  const lines = ["# T", "", "> **Status:** one two", "> three", "> **Source:** four five", "", "> six"];
  assert.deepEqual(statusWords(lines), { line: 3, words: 3 });
  assert.equal(statusWords(["# no status"]), null);
});

test("a_what_paragraph_ends_at_a_bullet_a_field_or_a_blank_line", () => {
  const lines = [
    "- **What:** a b",
    "  c",
    "- **Done when:** d",
    "**What:** e f g",
    "**Files touched:** h",
    "  **What:** i",
    "",
    "j",
  ];
  assert.deepEqual(whatParagraphs(lines), [
    { line: 1, words: 3 },
    { line: 4, words: 3 },
    { line: 6, words: 1 },
  ]);
});

test("the_repository_has_no_finding_before_the_fail_date_and_measures_its_active_plans", () => {
  const r = check(REPO_ROOT, "2026-12-04");
  assert.deepEqual(r.findings, []);
  // A floor: a scan that lost its file list reads near zero.
  assert.ok(r.active >= 5, `${r.active} active plans`);
  assert.ok(r.logged >= 50, `${r.logged} plans from 0055 on`);
});
