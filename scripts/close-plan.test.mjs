// Tests for scripts/close-plan.mjs (and dry-run smoke checks for scripts/lane.sh).
// Run: node --test scripts/close-plan.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { removeRosterRow, rewriteIncomingLinks, rewriteOutgoingLinks } from "./close-plan.mjs";

const CLOSE_PLAN = fileURLToPath(new URL("./close-plan.mjs", import.meta.url));
const LANE_SH = fileURLToPath(new URL("./lane.sh", import.meta.url));

test("rewrite_outgoing_links_updates_relative_links_and_skips_code", () => {
  const src = [
    "See [roadmap](../roadmap.md#m1) and [other](0148-other.md) and [old](done/0116-prev.md).",
    "Logs at [log](logs/0147.md) and self [me](0147-speed.md#top).",
    "Keep `[inline](../roadmap.md)` and [ext](https://example.com) and [frag](#local).",
    "```md",
    "[fenced](../roadmap.md)",
    "```",
  ].join("\n");
  const out = rewriteOutgoingLinks(src, "0147-speed.md");
  assert.equal(out.changed, true);
  assert.ok(out.text.includes("[roadmap](../../roadmap.md#m1)"));
  assert.ok(out.text.includes("[other](../0148-other.md)"));
  assert.ok(out.text.includes("[old](0116-prev.md)"));
  assert.ok(out.text.includes("[log](../logs/0147.md)"));
  assert.ok(out.text.includes("[me](0147-speed.md#top)"));
  assert.ok(out.text.includes("`[inline](../roadmap.md)`"));
  assert.ok(out.text.includes("[ext](https://example.com)"));
  assert.ok(out.text.includes("[frag](#local)"));
  assert.ok(out.text.includes("[fenced](../roadmap.md)"));
});

test("rewrite_incoming_links_rewrites_every_relative_depth_accurately", () => {
  const fromSibling = rewriteIncomingLinks("See [p](0147-speed.md#phase-1).", "docs/plans/0148-other.md", "0147-speed.md");
  assert.equal(fromSibling.text, "See [p](done/0147-speed.md#phase-1).");

  const fromDone = rewriteIncomingLinks("See [p](../0147-speed.md).", "docs/plans/done/0116-prev.md", "0147-speed.md");
  assert.equal(fromDone.text, "See [p](0147-speed.md).");

  const fromAdr = rewriteIncomingLinks("See [p](../plans/0147-speed.md).", "docs/adrs/0001-stack.md", "0147-speed.md");
  assert.equal(fromAdr.text, "See [p](../plans/done/0147-speed.md).");

  const fromDocs = rewriteIncomingLinks("See [p](plans/0147-speed.md).", "docs/roadmap.md", "0147-speed.md");
  assert.equal(fromDocs.text, "See [p](plans/done/0147-speed.md).");
});

test("remove_roster_row_drops_only_the_named_plan_row", () => {
  const readme = [
    "<!-- roster:begin cap=320 -->",
    "| Plan | Title | Status | Live constraint |",
    "|------|-------|--------|-----------------|",
    "| [0147](0147-speed.md) | Speed | done | None. |",
    "| [0148](0148-other.md) | Other | approved | Wave 1. |",
    "<!-- roster:end -->",
  ].join("\n");
  const res = removeRosterRow(readme, "0147");
  assert.equal(res.removed, 1);
  assert.ok(!res.text.includes("[0147]"));
  assert.ok(res.text.includes("[0148](0148-other.md)"));
});

test("close_plan_moves_rewrites_drops_roster_row_and_passes_all_doc_gates", () => {
  const dir = mkdtempSync(join(tmpdir(), "close-plan-test-"));
  try {
    const git = (...a) =>
      execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...a], {
        cwd: dir,
        encoding: "utf8",
      });
    git("init", "-q");
    mkdirSync(join(dir, "docs/plans/done"), { recursive: true });
    mkdirSync(join(dir, "docs/plans/logs"), { recursive: true });
    mkdirSync(join(dir, "docs/adrs"), { recursive: true });

    writeFileSync(
      join(dir, "docs/roadmap.md"),
      "# Roadmap\n\n## M1\n\nTracks [Plan 0147](plans/0147-speed.md#phase-1).\n",
    );
    writeFileSync(
      join(dir, "docs/adrs/0001-stack.md"),
      "# ADR-0001\n\nImplemented in [0147](../plans/0147-speed.md).\n",
    );
    writeFileSync(
      join(dir, "docs/plans/README.md"),
      [
        "# Plans index",
        "",
        "<!-- roster:begin cap=320 -->",
        "| Plan | Title | Status | Live constraint |",
        "|------|-------|--------|-----------------|",
        "| [0147](0147-speed.md) | Speed | in-progress | Wave 1. |",
        "| [0148](0148-other.md) | Other | approved | Wave 1. |",
        "<!-- roster:end -->",
        "",
      ].join("\n"),
    );
    writeFileSync(
      join(dir, "docs/plans/0147-speed.md"),
      [
        "# 0147: Speed",
        "",
        "> **Status:** done, 2026-12-18",
        "",
        "## Phase 1",
        "",
        "See [roadmap](../roadmap.md#m1), [0148](0148-other.md), [0116](done/0116-prev.md), [log](logs/0147.md).",
        "",
        "## Implementation log",
        "",
        "| phase | owner | state |",
        "|---|---|---|",
        "| 1 | dev | done |",
        "",
      ].join("\n"),
    );
    writeFileSync(
      join(dir, "docs/plans/0148-other.md"),
      "# 0148: Other\n\n> **Status:** approved, 2026-12-18\n\nRuns beside [0147](0147-speed.md).\n",
    );
    writeFileSync(
      join(dir, "docs/plans/done/0116-prev.md"),
      "# 0116: Prev\n\n> **Status:** done, 2026-12-17\n\nFollowed by [0147](../0147-speed.md).\n",
    );
    writeFileSync(join(dir, "docs/plans/logs/0147.md"), "# Plan 0147 log\n\nSee [plan](../0147-speed.md).\n");

    git("add", ".");
    git("commit", "-q", "-m", "seed");

    const res = spawnSync(process.execPath, [CLOSE_PLAN, "0147", "--root", dir], { encoding: "utf8" });
    assert.equal(res.status, 0, `${res.stdout}\n${res.stderr}`);
    assert.ok(!existsSync(join(dir, "docs/plans/0147-speed.md")));
    assert.ok(existsSync(join(dir, "docs/plans/done/0147-speed.md")));

    const moved = readFileSync(join(dir, "docs/plans/done/0147-speed.md"), "utf8");
    assert.ok(moved.includes("[roadmap](../../roadmap.md#m1)"), moved);
    assert.ok(moved.includes("[0148](../0148-other.md)"), moved);
    assert.ok(moved.includes("[0116](0116-prev.md)"), moved);
    assert.ok(moved.includes("[log](../logs/0147.md)"), moved);

    assert.ok(readFileSync(join(dir, "docs/plans/0148-other.md"), "utf8").includes("[0147](done/0147-speed.md)"));
    assert.ok(readFileSync(join(dir, "docs/plans/done/0116-prev.md"), "utf8").includes("[0147](0147-speed.md)"));
    assert.ok(readFileSync(join(dir, "docs/plans/logs/0147.md"), "utf8").includes("[plan](../done/0147-speed.md)"));
    assert.ok(readFileSync(join(dir, "docs/roadmap.md"), "utf8").includes("[Plan 0147](plans/done/0147-speed.md#phase-1)"));
    assert.ok(readFileSync(join(dir, "docs/adrs/0001-stack.md"), "utf8").includes("[0147](../plans/done/0147-speed.md)"));

    const readme = readFileSync(join(dir, "docs/plans/README.md"), "utf8");
    assert.ok(!readme.includes("[0147]"));
    assert.ok(readme.includes("[0148](0148-other.md)"));

    // git status shows the rename staged by `git mv` (and worktree M from outgoing link rewrites).
    const status = git("status", "--porcelain");
    assert.match(status, /^R[M ]\s+docs\/plans\/0147-speed\.md -> docs\/plans\/done\/0147-speed\.md/m);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("lane_sh_dry_run_dispatches_phase_soak_one_and_tip", () => {
  if (process.platform === "win32") return;
  const run = (...args) => spawnSync("bash", [LANE_SH, "--dry-run", ...args], { encoding: "utf8" });

  const phase = run("phase", "gpu_one_frame");
  assert.equal(phase.status, 0, phase.stderr);
  assert.match(phase.stderr, /cargo fmt --all --check/);
  assert.match(phase.stderr, /test-changed\.mjs --clippy/);
  assert.match(phase.stderr, /test-changed\.mjs --profile quick/);
  assert.match(phase.stderr, /gpu_one_frame/);

  const soak = run("soak-one", "flythrough", "gpu_ruins", "ruins_lake_golden");
  assert.equal(soak.status, 0, soak.stderr);
  assert.match(soak.stderr, /--profile soak --test gpu_ruins/);
  assert.match(soak.stderr, /--run-ignored only/);

  const tip = run("tip");
  assert.equal(tip.status, 0, tip.stderr);
  assert.match(tip.stderr, /lane-run\.sh: auto \(\d+ plan lanes -> (12 jobs, 16G|4 jobs, 6G) mem\)/);
  assert.match(tip.stderr, /test-changed\.mjs --profile gate --sole --since main/);
  assert.match(tip.stderr, /node scripts\/ci-cheap\.mjs --no-cargo/);

  const tipOverride = spawnSync("bash", [LANE_SH, "--dry-run", "tip"], {
    encoding: "utf8",
    env: { ...process.env, SVET_LANE_COUNT: "3" },
  });
  assert.equal(tipOverride.status, 0, tipOverride.stderr);
  assert.match(tipOverride.stderr, /lane-run\.sh: auto \(3 plan lanes -> 4 jobs, 6G mem\)/);

  assert.equal(run("unknown").status, 2);
  assert.equal(run("soak-one", "only-one-arg").status, 2);
});
