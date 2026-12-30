// Bite tests for scripts/check-plan-size.mjs: the seeded fixture's findings and warnings on
// each side of FAIL_FROM, the paragraph readers on their edges, and the repository's own run.
// Run: node --test scripts/check-plan-size.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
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

test("the_repository_has_no_finding_and_skips_untouched_done_plans_unless_all_or_touched", () => {
  const def = check(REPO_ROOT, "2026-12-04");
  assert.deepEqual(def.findings, []);
  assert.ok(def.active >= 1, `${def.active} active plans`);

  const full = check(REPO_ROOT, "2026-12-04", { all: true });
  assert.deepEqual(full.findings, []);
  if (existsSync(join(REPO_ROOT, "docs/plans/done"))) {
    assert.ok(full.logged >= 50, `${full.logged} plans from 0055 on under --all`);
  }

  // Verify default skips clean done/ plans, while --all and git status / HEAD~1..HEAD cover done/ plans:
  const dir = mkdtempSync(join(tmpdir(), "plan-size-done-"));
  try {
    const git = (...a) =>
      execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...a], {
        cwd: dir,
        encoding: "utf8",
      });
    git("init", "-q");
    mkdirSync(join(dir, "docs/plans/done"), { recursive: true });
    const badDone = ["# 0099: Old", "", "## Implementation log", "### Resume notes", "bad"].join("\n") + "\n";
    writeFileSync(join(dir, "docs/plans/done/0099-old.md"), badDone);
    writeFileSync(join(dir, "docs/plans/0100-active.md"), "# 0100: Active\n\n> **Status:** approved 2026-12-30\n");
    git("add", "docs/plans/done/0099-old.md", "docs/plans/0100-active.md");
    git("commit", "-q", "-m", "c1");
    // Second commit that touches only active plan so 0099-old.md is NOT in HEAD~1..HEAD or git status:
    writeFileSync(join(dir, "docs/plans/0100-active.md"), "# 0100: Active\n\n> **Status:** in-progress\n");
    git("add", "docs/plans/0100-active.md");
    git("commit", "-q", "-m", "c2");

    const skipped = check(dir, FAIL_FROM);
    assert.deepEqual(skipped.findings, []);
    assert.equal(skipped.logged, 1);

    const allRes = check(dir, FAIL_FROM, { all: true });
    assert.equal(allRes.findings.length, 1);
    assert.match(allRes.findings[0], /0099-old\.md.*resume notes/);

    // Modifying a done/ file in the working tree re-activates checking without --all:
    writeFileSync(join(dir, "docs/plans/done/0099-old.md"), badDone + "\n");
    const dirtyRes = check(dir, FAIL_FROM);
    assert.equal(dirtyRes.findings.length, 1);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
