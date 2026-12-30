// Tests for scripts/close-plan.mjs (and dry-run smoke checks for scripts/lane.sh).
// Run: node --test scripts/close-plan.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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
    mkdirSync(join(dir, "crates/svet-render/src"), { recursive: true });
    writeFileSync(join(dir, "crates/svet-render/src/sky.rs"), "pub fn sky() {}\n");
    writeFileSync(
      join(dir, "docs/bugs.md"),
      [
        "<!-- next-bug: 0004 -->",
        "# Active bugs",
        "",
        "### BUG-0001 [major · svet-render · open] Untouched open bug",
        "- **Cite:** `crates/svet-render/src/sky.rs:1`",
        "- **Repro:** `cargo test -p svet-render`",
        "- **Symptom:** Stays open when plan 0147 closes.",
        "",
        "### BUG-0002 [minor · svet-render · taken:plan:0147] Fixed by closing plan 0147",
        "- **Cite:** `crates/svet-render/src/sky.rs:1`",
        "- **Repro:** `cargo test -p svet-render`",
        "- **Symptom:** Deleted silently on close.",
        "",
        "### BUG-0003 [minor · svet-render · taken:plan:0148] Taken by still-open plan 0148",
        "- **Cite:** `crates/svet-render/src/sky.rs:1`",
        "- **Repro:** `cargo test -p svet-render`",
        "- **Symptom:** Stays taken by plan 0148.",
        "",
      ].join("\n"),
    );

    writeFileSync(
      join(dir, "docs/roadmap.md"),
      "# Roadmap\n\n## M1\n\nTracks [Plan 0147](plans/0147-speed.md#phase-1) ([log](plans/logs/0147.md)).\n",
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
    writeFileSync(
      join(dir, "docs/plans/logs/0147.md"),
      "# Plan 0147 log\n\nSee [plan](../0147-speed.md), [prev](../done/0116-prev.md), and [roadmap](../../roadmap.md#m1).\n",
    );

    git("add", ".");
    git("commit", "-q", "-m", "seed");

    const res = spawnSync(process.execPath, [CLOSE_PLAN, "0147", "--root", dir], { encoding: "utf8" });
    assert.equal(res.status, 0, `${res.stdout}\n${res.stderr}`);
    assert.ok(!existsSync(join(dir, "docs/plans/0147-speed.md")));
    assert.ok(existsSync(join(dir, "docs/plans/done/0147-speed.md")));
    assert.ok(!existsSync(join(dir, "docs/plans/logs/0147.md")));
    assert.ok(existsSync(join(dir, "docs/plans/done/logs/0147.md")));

    const moved = readFileSync(join(dir, "docs/plans/done/0147-speed.md"), "utf8");
    assert.ok(moved.includes("[roadmap](../../roadmap.md#m1)"), moved);
    assert.ok(moved.includes("[0148](../0148-other.md)"), moved);
    assert.ok(moved.includes("[0116](0116-prev.md)"), moved);
    assert.ok(moved.includes("[log](logs/0147.md)"), moved);

    const movedLog = readFileSync(join(dir, "docs/plans/done/logs/0147.md"), "utf8");
    assert.ok(movedLog.includes("[plan](../0147-speed.md)"), movedLog);
    assert.ok(movedLog.includes("[prev](../0116-prev.md)"), movedLog);
    assert.ok(movedLog.includes("[roadmap](../../../roadmap.md#m1)"), movedLog);

    assert.ok(readFileSync(join(dir, "docs/plans/0148-other.md"), "utf8").includes("[0147](done/0147-speed.md)"));
    assert.ok(readFileSync(join(dir, "docs/plans/done/0116-prev.md"), "utf8").includes("[0147](0147-speed.md)"));
    assert.ok(
      readFileSync(join(dir, "docs/roadmap.md"), "utf8").includes(
        "[Plan 0147](plans/done/0147-speed.md#phase-1) ([log](plans/done/logs/0147.md))",
      ),
    );
    assert.ok(readFileSync(join(dir, "docs/adrs/0001-stack.md"), "utf8").includes("[0147](../plans/done/0147-speed.md)"));

    const readme = readFileSync(join(dir, "docs/plans/README.md"), "utf8");
    assert.ok(!readme.includes("[0147]"));
    assert.ok(readme.includes("[0148](0148-other.md)"));

    const bugsAfter = readFileSync(join(dir, "docs/bugs.md"), "utf8");
    assert.match(bugsAfter, /^<!-- next-bug: 0004 -->/m);
    assert.ok(bugsAfter.includes("BUG-0001"), "open bug preserved");
    assert.ok(!bugsAfter.includes("BUG-0002"), "taken:plan:0147 bug deleted");
    assert.ok(bugsAfter.includes("BUG-0003"), "taken:plan:0148 bug preserved");
    assert.equal(existsSync(join(dir, "docs/bugs/fixed")), false, "no archived bug files left behind");

    // git status shows both renames staged by `git mv` (and worktree M from outgoing link rewrites).
    const status = git("status", "--porcelain");
    assert.match(status, /^R[M ]\s+docs\/plans\/0147-speed\.md -> docs\/plans\/done\/0147-speed\.md/m);
    assert.match(status, /^R[M ]\s+docs\/plans\/logs\/0147\.md -> docs\/plans\/done\/logs\/0147\.md/m);

    // Sparse worktree invocation fails fast with clear instruction:
    const wt = join(dir, "sparse-wt");
    git("config", "extensions.worktreeConfig", "true");
    git("worktree", "add", "-q", "--no-checkout", "-b", "plan-0148", wt, "HEAD");
    execFileSync("git", ["sparse-checkout", "set", "--no-cone", "/*", "!/docs/plans/done/"], { cwd: wt });
    execFileSync("git", ["checkout", "-q"], { cwd: wt });
    const sparseRes = spawnSync(process.execPath, [CLOSE_PLAN, "0148", "--root", wt], { encoding: "utf8" });
    assert.equal(sparseRes.status, 1);
    assert.match(sparseRes.stderr, /sparse worktree.*git sparse-checkout disable/);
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

  const newSparse = run("new", "plan-0999");
  assert.equal(newSparse.status, 0, newSparse.stderr);
  assert.match(newSparse.stderr, /worktree add --no-checkout -b plan-0999 .*\/\.agents\/worktrees\/plan-0999 main/);
  assert.match(newSparse.stderr, /sparse-checkout set --no-cone \/\* !\/docs\/plans\/done\/ !\/docs\/reviews\/ !\/docs\/images\/ !\/site\//);
  assert.match(newSparse.stderr, /link\.sh --check voxel-engine/);

  const newFull = run("new", "arch-0999");
  assert.equal(newFull.status, 0, newFull.stderr);
  assert.match(newFull.stderr, /worktree add -b arch-0999 .*\/\.agents\/worktrees\/arch-0999 main/);
  assert.doesNotMatch(newFull.stderr, /sparse-checkout/);

  const newOptOut = run("new", "plan-0999", "plan-0213", "--full-checkout");
  assert.equal(newOptOut.status, 0, newOptOut.stderr);
  assert.match(newOptOut.stderr, /worktree add -b plan-0999 .*\/\.agents\/worktrees\/plan-0999 plan-0213/);
  assert.doesNotMatch(newOptOut.stderr, /sparse-checkout/);

  assert.equal(run("unknown").status, 2);
  assert.equal(run("soak-one", "only-one-arg").status, 2);
});

test("lane_sh_new_creates_sparse_plan_and_full_arch_worktrees_wires_link_sh_and_seeds_guests", () => {
  if (process.platform === "win32") return;
  const dir = mkdtempSync(join(tmpdir(), "lane-new-test-"));
  const repo = join(dir, "repo");
  const fakeLink = join(dir, "link.sh");
  try {
    mkdirSync(repo, { recursive: true });
    const git = (...a) =>
      execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...a], {
        cwd: repo,
        encoding: "utf8",
      });
    git("init", "-q", "-b", "main");
    for (const rel of [
      "crates/svet-world/lib.rs",
      "crates/svet-script-wasm/wit/world.wit",
      "docs/roadmap.md",
      "docs/plans/done/0001-done.md",
      "docs/reviews/2026-12-01.md",
      "docs/images/shots.json",
      "site/package.json",
    ]) {
      mkdirSync(join(repo, rel, ".."), { recursive: true });
      writeFileSync(join(repo, rel), "seed\n");
    }
    mkdirSync(join(repo, "scripts"), { recursive: true });
    writeFileSync(join(repo, "scripts/lane.sh"), readFileSync(LANE_SH, "utf8"));
    chmodSync(join(repo, "scripts/lane.sh"), 0o755);
    git("add", "crates", "docs", "site", "scripts/lane.sh");
    git("commit", "-q", "-m", "seed");

    // Seed pre-built guest wasm in main/target/guests:
    mkdirSync(join(repo, "target/guests"), { recursive: true });
    writeFileSync(join(repo, "target/guests/echo.wasm"), "wasm-bytes");

    // Stub link.sh supporting normal sync + --check (and FAIL_CHECK=1 to test non-zero exit):
    writeFileSync(
      fakeLink,
      '#!/bin/bash\nif [ "$1" = "--check" ]; then [ "${FAIL_CHECK:-0}" = 1 ] && exit 1; touch "$3/.linked-checked"; exit 0; fi\nmkdir -p "$2/.agents"\ntouch "$2/.linked"\n',
    );
    chmodSync(fakeLink, 0o755);

    const rSparse = spawnSync("bash", [join(repo, "scripts/lane.sh"), "new", "plan-0101"], {
      cwd: repo,
      encoding: "utf8",
      env: { ...process.env, SVET_LINK_SH: fakeLink },
    });
    assert.equal(rSparse.status, 0, `${rSparse.stdout}\n${rSparse.stderr}`);
    const wtSparse = join(repo, ".agents/worktrees/plan-0101");
    assert.equal(existsSync(join(wtSparse, "crates/svet-world/lib.rs")), true);
    assert.equal(existsSync(join(wtSparse, "docs/roadmap.md")), true);
    assert.equal(existsSync(join(wtSparse, "docs/plans/done/0001-done.md")), false, "done/ sparse-excluded");
    assert.equal(existsSync(join(wtSparse, "docs/reviews/2026-12-01.md")), false, "reviews/ sparse-excluded");
    assert.equal(existsSync(join(wtSparse, "docs/images/shots.json")), false, "images/ sparse-excluded");
    assert.equal(existsSync(join(wtSparse, "site/package.json")), false, "site/ sparse-excluded");
    assert.equal(existsSync(join(repo, "docs/plans/done/0001-done.md")), true, "main remains full checkout");
    assert.equal(existsSync(join(wtSparse, ".linked-checked")), true);
    assert.equal(existsSync(join(wtSparse, "target/guests/echo.wasm")), true, "unchanged guest wasm seeded");

    // arch-* defaults to full checkout:
    const rArch = spawnSync("bash", [join(repo, "scripts/lane.sh"), "new", "arch-0101"], {
      cwd: repo,
      encoding: "utf8",
      env: { ...process.env, SVET_LINK_SH: fakeLink },
    });
    assert.equal(rArch.status, 0, rArch.stderr);
    assert.equal(existsSync(join(repo, ".agents/worktrees/arch-0101/docs/plans/done/0001-done.md")), true);
    assert.equal(existsSync(join(repo, ".agents/worktrees/arch-0101/site/package.json")), true);

    // Unwired check failure exits non-zero:
    const rUnwired = spawnSync("bash", [join(repo, "scripts/lane.sh"), "new", "plan-0102"], {
      cwd: repo,
      encoding: "utf8",
      env: { ...process.env, SVET_LINK_SH: fakeLink, FAIL_CHECK: "1" },
    });
    assert.notEqual(rUnwired.status, 0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
