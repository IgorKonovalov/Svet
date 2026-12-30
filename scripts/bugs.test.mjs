// Tests for scripts/bugs.mjs (ADR-0153, Plan 0225).
// Run: node --test scripts/bugs.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { BUGS_WORD_CAP, REPO_ROOT, checkBugs, deleteBugsForPlan } from "./bugs.mjs";

const BUGS_CLI = fileURLToPath(new URL("./bugs.mjs", import.meta.url));

function runCli(...args) {
  return spawnSync(process.execPath, [BUGS_CLI, ...args], { encoding: "utf8" });
}

function makeFixture() {
  const dir = mkdtempSync(join(tmpdir(), "bugs-test-"));
  mkdirSync(join(dir, "docs/plans/done"), { recursive: true });
  mkdirSync(join(dir, "crates/svet-render/src"), { recursive: true });
  mkdirSync(join(dir, "apps/flythrough/src"), { recursive: true });
  writeFileSync(join(dir, "crates/svet-render/src/sky.rs"), "pub fn sky() {}\n");
  writeFileSync(join(dir, "apps/flythrough/src/main.rs"), "fn main() {}\n");
  writeFileSync(
    join(dir, "docs/bugs.md"),
    "<!-- next-bug: 0001 -->\n# Active bugs\n\nActive defect ledger.\n",
  );
  return dir;
}

test("add_allocates_monotonic_ids_increments_next_bug_and_never_reuses_deleted_ids", () => {
  const dir = makeFixture();
  try {
    const r1 = runCli(
      "add",
      "--root",
      dir,
      "--severity",
      "major",
      "--area",
      "svet-render",
      "--title",
      "Sky turns black after profile toggle",
      "--cite",
      "crates/svet-render/src/sky.rs:1",
      "--repro",
      "cargo run --release -p flythrough -- --source outdoor",
      "--symptom",
      "Toggling 1 off profile leaves the sky black until view change.",
      "--found",
      "2026-12-30",
      "--commit",
      "de6d7453d",
    );
    assert.equal(r1.status, 0, r1.stderr);
    assert.equal(r1.stdout.trim(), "BUG-0001");
    assert.match(readFileSync(join(dir, "docs/bugs.md"), "utf8"), /^<!-- next-bug: 0002 -->/m);

    // Fix/delete BUG-0001, then add another bug: must allocate BUG-0002, never reusing BUG-0001.
    const fix1 = runCli("fix", "0001", "--root", dir);
    assert.equal(fix1.status, 0, fix1.stderr);
    assert.ok(!readFileSync(join(dir, "docs/bugs.md"), "utf8").includes("BUG-0001"));
    assert.deepEqual(readdirSync(join(dir, "docs")).sort(), ["bugs.md", "plans"]);

    const r2 = runCli(
      "add",
      "--root",
      dir,
      "--severity",
      "minor",
      "--area",
      "flythrough",
      "--title",
      "Inspect socket undrained during pre-roll",
      "--cite",
      "apps/flythrough/src/main.rs:1",
      "--repro",
      "cargo run --release -p flythrough -- --headless --inspect",
      "--still",
      "~/Work/svet-live-archive/owner-stills/bugs/BUG-0002.png",
      "--symptom",
      "Client commands block until settled-start finishes.",
    );
    assert.equal(r2.status, 0, r2.stderr);
    assert.equal(r2.stdout.trim(), "BUG-0002");

    const text = readFileSync(join(dir, "docs/bugs.md"), "utf8");
    assert.match(text, /^<!-- next-bug: 0003 -->/m);
    assert.ok(!text.includes("BUG-0001"));
    assert.ok(text.includes("### BUG-0002 [minor · flythrough · open]"));
    assert.equal(checkBugs(dir).ok, true);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("list_filters_by_area_and_status_in_compact_one_line_and_json_modes", () => {
  const dir = makeFixture();
  try {
    assert.equal(
      runCli(
        "add",
        "--root",
        dir,
        "--severity",
        "major",
        "--area",
        "svet-render",
        "--title",
        "Render bug A",
        "--cite",
        "crates/svet-render/src/sky.rs:1",
        "--repro",
        "cargo test -p svet-render",
        "--symptom",
        "First render symptom.",
      ).status,
      0,
    );
    assert.equal(
      runCli(
        "add",
        "--root",
        dir,
        "--severity",
        "minor",
        "--area",
        "flythrough",
        "--title",
        "Flythrough bug B",
        "--cite",
        "apps/flythrough/src/main.rs:1",
        "--repro",
        "cargo run -p flythrough -- --headless",
        "--symptom",
        "Flythrough symptom.",
      ).status,
      0,
    );
    assert.equal(
      runCli(
        "add",
        "--root",
        dir,
        "--severity",
        "minor",
        "--area",
        "svet-render",
        "--title",
        "Render bug C",
        "--cite",
        "crates/svet-render/src/sky.rs:1",
        "--repro",
        "cargo test -p svet-render sky",
        "--still",
        "~/Work/svet-live-archive/owner-stills/bugs/BUG-0003.png",
        "--symptom",
        "Second render symptom.",
      ).status,
      0,
    );

    const takeRes = runCli("take", "0003", "0217", "--root", dir);
    assert.equal(takeRes.status, 0, takeRes.stderr);

    const renderLines = runCli("list", "--area", "svet-render", "--root", dir);
    assert.equal(renderLines.status, 0, renderLines.stderr);
    const lines = renderLines.stdout.trim().split("\n");
    assert.equal(lines.length, 2);
    assert.match(lines[0], /^BUG-0001 \[major · svet-render · open\] Render bug A \(crates\/svet-render\/src\/sky\.rs:1\)$/);
    assert.match(lines[1], /^BUG-0003 \[minor · svet-render · taken:plan:0217\] Render bug C \(crates\/svet-render\/src\/sky\.rs:1\)$/);

    const takenJson = runCli("list", "--status", "taken", "--json", "--root", dir);
    assert.equal(takenJson.status, 0, takenJson.stderr);
    const parsed = JSON.parse(takenJson.stdout);
    assert.equal(parsed.length, 1);
    assert.equal(parsed[0].id, "BUG-0003");
    assert.equal(parsed[0].area, "svet-render");
    assert.equal(parsed[0].severity, "minor");
    assert.equal(parsed[0].status, "taken:plan:0217");
    assert.equal(parsed[0].cite, "crates/svet-render/src/sky.rs:1");
    assert.equal(parsed[0].repro, "cargo test -p svet-render sky");
    assert.equal(parsed[0].still, "~/Work/svet-live-archive/owner-stills/bugs/BUG-0003.png");
    assert.equal(parsed[0].symptom, "Second render symptom.");
    assert.equal(parsed[0].lines, 4);

    // Untake back to open and fix:
    assert.equal(runCli("take", "BUG-0003", "open", "--root", dir).status, 0);
    assert.equal(runCli("fix", "0003", "--root", dir).status, 0);
    assert.equal(existsSync(join(dir, "docs/bugs/fixed")), false);
    // Closing a plan with zero taken bugs is a silent no-op:
    assert.deepEqual(deleteBugsForPlan(dir, "0999"), []);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("check_convicts_over_8_line_stanzas_bad_area_or_severity_missing_cite_regressed_or_duplicate_ids_closed_plans_and_word_cap", () => {
  const dir = makeFixture();
  try {
    writeFileSync(join(dir, "docs/plans/done/0210-closed.md"), "# 0210: Closed\n");
    writeFileSync(
      join(dir, "docs/bugs.md"),
      [
        "<!-- next-bug: 0004 -->",
        "",
        "### BUG-0001 [critical · unknown-crate · open] Overlong and invalid metadata",
        "- **Cite:** `crates/svet-render/src/missing.rs:10`",
        "- **Repro:** `cargo test`",
        "- **Symptom:** Line 4 of stanza.",
        "  Line 5 of stanza.",
        "  Line 6 of stanza.",
        "  Line 7 of stanza.",
        "  Line 8 of stanza.",
        "  Line 9 pushes stanza past the 8-line cap.",
        "",
        "### BUG-0001 [major · svet-render · taken:plan:0210] Duplicate ID and orphaned closed plan",
        "- **Cite:** `crates/svet-render/src/sky.rs:1`",
        "- **Repro:** `cargo test`",
        "- **Symptom:** Points to closed plan 0210.",
        "",
        "### BUG-0004 [minor · flythrough · open] ID equals next-bug counter",
        "- **Cite:** `apps/flythrough/src/main.rs:1`",
        "- **Repro:** `cargo run -p flythrough`",
        "- **Symptom:** Regressed counter.",
        "",
      ].join("\n"),
    );

    const res = runCli("check", "--root", dir);
    assert.equal(res.status, 1);
    assert.match(res.stderr, /9 lines exceeds per-bug cap of 8/);
    assert.match(res.stderr, /unknown severity 'critical'/);
    assert.match(res.stderr, /unknown area 'unknown-crate'/);
    assert.match(res.stderr, /cited file missing: crates\/svet-render\/src\/missing\.rs/);
    assert.match(res.stderr, /duplicate bug ID BUG-0001/);
    assert.match(res.stderr, /orphaned taken:plan:0210 \(plan 0210 is already in docs\/plans\/done\/\)/);
    assert.match(res.stderr, /ID BUG-0004 must be < next-bug 0004/);

    // Also convict > 2,500-word ledger ceiling:
    const filler = Array(BUGS_WORD_CAP + 10).fill("word").join(" ");
    writeFileSync(join(dir, "docs/bugs.md"), `<!-- next-bug: 0001 -->\n# Active bugs\n\n${filler}\n`);
    const overWords = checkBugs(dir);
    assert.equal(overWords.ok, false);
    assert.ok(overWords.findings.some((f) => f.includes(`over cap ${BUGS_WORD_CAP}`)));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("repo_bugs_ledger_passes_check_under_20ms", () => {
  const res = checkBugs(REPO_ROOT);
  assert.equal(res.ok, true, res.findings.join("\n"));
  assert.ok(res.ms < 20, `expected < 20 ms, got ${res.ms.toFixed(2)} ms`);
});
