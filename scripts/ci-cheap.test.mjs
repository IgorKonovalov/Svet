// Bite tests for scripts/ci-cheap.mjs: the seeded workflow's picks and run, the env it gives a
// step, and the repository's own ci.yml read on each OS.
// Run: node --test scripts/ci-cheap.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { spawnSync } from "node:child_process";
import { REPO_ROOT, envValue, plan } from "./ci-cheap.mjs";

const FIXTURE = resolve(REPO_ROOT, "scripts/fixtures/ci-cheap");
const SCRIPT = resolve(REPO_ROOT, "scripts/ci-cheap.mjs");
const workflow = (root) => readFileSync(resolve(root, ".github/workflows/ci.yml"), "utf8");

test("the_fixture_runs_the_four_cheap_steps_and_names_why_each_other_is_skipped", () => {
  const p = plan(workflow(FIXTURE), "Linux");
  assert.deepEqual(
    p.run.map((s) => s.name),
    ["Passes", "Fails", "Reads its env", "Script tests"],
  );
  assert.deepEqual(
    p.skipped.map((s) => `${s.name} (${s.why})`),
    [
      "uses: actions/checkout@v5 (no run:)",
      "Another OS only (Nowhere only)",
      "A manual run only (if: github.event_name == 'workflow_dispatch')",
      "Gate tier (not cheap)",
      "run: cargo nextest run --workspace (not cheap)",
      "run: cargo fmt --all --check (not cheap)",
    ],
  );
  assert.deepEqual(p.run[2].env, {
    SEEDED_GLOBAL: "from-workflow",
    SEEDED_STEP: "from-step",
    SEEDED_OS: "unmatched",
  });
});

test("a_failed_step_exits_1_with_its_output_and_the_others_still_run", () => {
  const r = spawnSync(process.execPath, [SCRIPT, FIXTURE], { encoding: "utf8" });
  assert.equal(r.status, 1, r.stdout + r.stderr);
  const lines = r.stdout.trimEnd().split("\n");
  assert.match(lines[0], /^ok +[\d.]+s {2}Passes$/);
  assert.match(lines[1], /^FAIL +[\d.]+s {2}Fails$/);
  assert.equal(lines[2], "       exit 3; last 1 lines:");
  assert.equal(lines[3], "       | seeded failure line");
  assert.match(lines[4], /^ok +[\d.]+s {2}Reads its env$/);
  assert.match(lines[5], /^ok +[\d.]+s {2}Script tests$/);
  assert.match(lines[6], /^3\/4 cheap steps passed in [\d.]+s \(\w+\); 6 skipped$/);
  assert.equal(lines.length, 7);
});

test("an_env_expression_it_cannot_read_is_an_error_not_a_guess", () => {
  assert.equal(envValue("-D warnings", "Linux"), "-D warnings");
  assert.equal(envValue("${{ runner.os == 'Linux' && '1' || '' }}", "Linux"), "1");
  assert.equal(envValue("${{ runner.os == 'Linux' && '1' || '' }}", "Windows"), "");
  assert.throws(() => envValue("${{ inputs.fingerprint }}", "Linux"), /unsupported env expression/);
});

test("the_repository_ci_runs_its_docs_and_node_steps_and_leaves_the_builds", () => {
  const linux = plan(workflow(REPO_ROOT), "Linux");
  const names = linux.run.map((s) => s.name);
  for (const n of ["Engine crates' docs", "Script tests", "Publish hygiene", "Surface", "Spelling", "Doc links"]) {
    assert.ok(names.includes(n), `${n} not run`);
  }
  assert.ok(names.length >= 15, `${names.length} steps`);
  for (const s of linux.run) assert.match(s.run, /^(node (scripts\/|--test )|cargo doc )/);
  const docs = linux.run.find((s) => s.name === "Engine crates' docs");
  assert.equal(docs.env.RUSTDOCFLAGS, "-D warnings");
  for (const crate of [
    "svet",
    "svet-app",
    "svet-assets",
    "svet-audio",
    "svet-dst",
    "svet-entity",
    "svet-net",
    "svet-physics",
    "svet-render",
    "svet-runtime",
    "svet-script-wasm",
    "svet-sim",
    "svet-world",
  ]) {
    assert.match(docs.run, new RegExp(`-p ${crate}\\b`));
  }
  const skipped = linux.skipped.map((s) => s.name);
  for (const n of ["Gate tier", "Build the logic components", "The one_frame example on lavapipe"]) {
    assert.ok(skipped.includes(n), `${n} not skipped`);
  }
  const windows = plan(workflow(REPO_ROOT), "Windows").run.map((s) => s.name);
  assert.ok(!windows.includes("Engine crates' docs"));
  assert.equal(windows.length, names.length - 1);

  const noCargo = plan(workflow(REPO_ROOT), "Linux", { noCargo: true });
  assert.ok(!noCargo.run.some((s) => s.run.startsWith("cargo ")));
  assert.ok(
    noCargo.skipped.some((s) => s.name === "Engine crates' docs" && s.why === "--no-cargo"),
  );
  const listed = spawnSync(process.execPath, [SCRIPT, "--no-cargo", "--list", REPO_ROOT], {
    encoding: "utf8",
  });
  assert.equal(listed.status, 0, listed.stderr);
  assert.match(listed.stdout, /^skip  check: Engine crates' docs \(--no-cargo\)$/m);
  assert.doesNotMatch(listed.stdout, /^run   check: Engine crates' docs$/m);
});
