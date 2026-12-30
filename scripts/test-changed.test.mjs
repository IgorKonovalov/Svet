// Tests for scripts/test-changed.mjs's package resolution, against the workspace's own
// `cargo metadata --no-deps` (read once; no build). Run: node --test scripts/test-changed.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { execFile, execFileSync } from "node:child_process";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";

const execFileAsync = promisify(execFile);
import {
  binariesMapped, binariesNaming, buildCommand, changedItems, ciClippyFeatures, crossReads, enclosingItems, gpuTargets, guestsMissing, lastCommit, pickBinaries, planRuns, publicItems, readMetadata,
  GOLDENS, pickAdapter, readOwnFiles, REQUIRE_SOFTWARE, runEnv, selectPackages, soleCommand, soleTests, TEST_ADAPTER, wasmLogicCommands, withDependents,
} from "./test-changed.mjs";

const metadata = readMetadata();

const pFlags = (args) => args.flatMap((a, i) => (args[i - 1] === "-p" ? [a] : []));
const testFlags = (args) => args.flatMap((a, i) => (args[i - 1] === "--test" ? [a] : []));

test("a_sim_change_builds_sim_and_its_dependents_only", () => {
  const files = new Set(["crates/svet-sim/src/body.rs"]);
  assert.deepEqual(withDependents(metadata, ["svet-sim"]), ["castle", "flythrough", "notre-dame", "svet", "svet-app", "svet-dst", "svet-editor", "svet-physics", "svet-render", "svet-runtime", "svet-sim", "svet-tester"]);

  const tests = buildCommand({ metadata, files, profile: "quick" }).args;
  assert.deepEqual(pFlags(tests), ["castle", "flythrough", "notre-dame", "svet", "svet-app", "svet-dst", "svet-editor", "svet-physics", "svet-render", "svet-runtime", "svet-sim", "svet-tester"]);
  assert.equal(tests.filter((a) => a === "-p").length, 12);
  assert.ok(!tests.includes("--workspace"));
  assert.deepEqual(tests.slice(tests.indexOf("-E"), tests.indexOf("-E") + 2), ["-E", "rdeps(svet-sim)"]);

  const lint = buildCommand({ metadata, files, clippy: true }).args;
  assert.deepEqual(lint, [
    "clippy", "-p", "castle", "-p", "flythrough", "-p", "notre-dame", "-p", "svet", "-p", "svet-app", "-p", "svet-dst", "-p", "svet-editor", "-p", "svet-physics", "-p", "svet-render", "-p", "svet-runtime", "-p", "svet-sim", "-p", "svet-tester",
    "--all-targets", "--features", "flythrough/profiler,flythrough/flight-trace", "--", "-D", "warnings",
  ]);
});

test("a_root_manifest_change_selects_the_workspace", () => {
  const files = new Set(["Cargo.toml", "crates/svet-sim/src/body.rs"]);
  const tests = buildCommand({ metadata, files, profile: "quick" }).args;
  assert.ok(tests.includes("--workspace"));
  assert.equal(tests.indexOf("-p"), -1);
  assert.equal(tests.indexOf("-E"), -1);
  const lint = buildCommand({ metadata, files, clippy: true }).args;
  assert.deepEqual(lint, ["clippy", "--workspace", "--all-targets", "--features", "flythrough/wasm,flythrough/profiler,flythrough/flight-trace", "--", "-D", "warnings"]);
});

// CI lints the fly-through's `required-features` targets (tests/profiler.rs, tests/component.rs)
// by turning the features on; `--clippy` reads the same list, and passes only the features of
// packages in its set (cargo refuses a `pkg/feature` of an unselected package).
test("clippy_turns_on_ci_features_of_the_packages_in_the_set", () => {
  assert.deepEqual(ciClippyFeatures(), ["flythrough/wasm", "flythrough/profiler", "flythrough/flight-trace"]);
  const files = new Set(["apps/tester/src/menu.rs"]);
  const lint = buildCommand({ metadata, files, clippy: true }).args;
  assert.deepEqual(pFlags(lint), ["svet-tester"]);
  assert.ok(!lint.includes("--features"));
});

test("a_docs_only_change_runs_nothing", () => {
  const files = new Set(["docs/nfr.md", "scripts/test-changed.mjs"]);
  assert.equal(buildCommand({ metadata, files, profile: "quick" }).args, null);
  assert.equal(buildCommand({ metadata, files, clippy: true }).args, null);
});

test("an_asset_another_package_reads_selects_that_package", () => {
  // svet-assets' tests read the fly-through's material table and chapel by path; svet-assets
  // is no dependent of flythrough, so only the read itself selects it — directly as
  // `package(=svet-assets)` without widening to `rdeps(svet-assets)` (Plan 0189 Phase 4).
  const reads = crossReads(metadata);
  assert.ok(reads.some((r) => r.path === "apps/flythrough/assets/materials.txt" && r.pkg === "svet-assets" && r.kind === "test"));
  assert.ok(reads.some((r) => r.path === "apps/flythrough/assets/structures/chapel/chapel.vox" && r.pkg === "svet-assets" && r.kind === "test"));
  assert.ok(!reads.some((r) => r.path === "." || r.path.startsWith("target/") || r.path.startsWith("live/")));

  const files = new Set(["apps/flythrough/assets/materials.txt"]);
  const args = buildCommand({ metadata, files, profile: "quick" }).args;
  assert.deepEqual(pFlags(args), ["flythrough", "svet-assets", "svet-editor"]);
  assert.deepEqual(args.slice(args.indexOf("-E"), args.indexOf("-E") + 2), ["-E", "rdeps(flythrough) | package(=svet-assets)"]);
  // A sibling asset nobody outside the fly-through reads stays the fly-through's.
  const other = selectPackages(metadata, new Set(["apps/flythrough/assets/entities/walker/walker.rig"]));
  assert.deepEqual([...other.selected], ["flythrough"]);
});

test("readme_and_castle_asset_edits_do_not_emit_workspace_wide_rdeps", () => {
  // Touching README.md: svet-app reads it from tests/ (`package(=svet-app)`), svet-world reads
  // it via `#[doc = include_str!(...)]` (`cargo test --doc -p svet-world`). Neither emits rdeps.
  const readmePlan = planRuns({ metadata, files: new Set(["README.md"]), profile: "quick" });
  assert.equal(readmePlan.runs.length, 2);
  assert.deepEqual(pFlags(readmePlan.runs[0]), ["svet-app"]);
  assert.deepEqual(
    readmePlan.runs[0].slice(readmePlan.runs[0].indexOf("-E"), readmePlan.runs[0].indexOf("-E") + 2),
    ["-E", "package(=svet-app)"],
  );
  assert.ok(!readmePlan.runs[0].join(" ").includes("rdeps(svet-world)"));
  assert.ok(!readmePlan.runs[0].join(" ").includes("rdeps(svet-app)"));
  assert.deepEqual(readmePlan.runs[1], ["test", "--doc", "-p", "svet-world"]);

  // Touching apps/castle/assets/materials.txt: castle + dependents + direct svet-assets only
  // (no `rdeps(svet-assets)` pulling in ruins, svet-render, svet-runtime, svet-tester).
  const castleArgs = buildCommand({
    metadata,
    files: new Set(["apps/castle/assets/materials.txt"]),
    profile: "quick",
  }).args;
  assert.deepEqual(pFlags(castleArgs), ["castle", "flythrough", "svet-assets", "svet-editor"]);
  assert.deepEqual(
    castleArgs.slice(castleArgs.indexOf("-E"), castleArgs.indexOf("-E") + 2),
    ["-E", "rdeps(castle) | package(=svet-assets)"],
  );
  assert.ok(!castleArgs.join(" ").includes("rdeps(svet-assets)"));

  // A file read only by benches (clock.rs) does not pull bench-only readers into nextest quick.
  const benchReads = [
    { path: "docs/bench_fixture.txt", pkg: "svet-script-wasm", kind: "bench" },
    { path: "docs/bench_fixture.txt", pkg: "svet-net", kind: "bench" },
  ];
  const sel = selectPackages(metadata, new Set(["docs/bench_fixture.txt"]), undefined, benchReads);
  assert.equal(sel.selected.size, 0);
  assert.equal(sel.directOnly.size, 0);
  assert.deepEqual([...sel.benches].sort(), ["svet-net", "svet-script-wasm"]);
});

test("a_read_marks_a_docs_file_and_reaches_only_its_reader", () => {
  const reads = [{ path: "docs/quoted", pkg: "svet-sim" }];
  const hit = selectPackages(metadata, new Set(["docs/quoted/a.txt", "docs/nfr.md"]), undefined, reads);
  assert.deepEqual([...hit.selected], ["svet-sim"]);
  assert.equal(hit.everything, false);
  assert.deepEqual(hit.ignored, ["docs/nfr.md"]);
  assert.deepEqual(hit.read, [{ file: "docs/quoted/a.txt", pkg: "svet-sim" }]);
  // A prefix of a path segment is no read: `docs/quotedness` is not under `docs/quoted`.
  assert.equal(selectPackages(metadata, new Set(["docs/quotedness.txt"]), undefined, reads).selected.size, 0);
});

test("quick_emits_lib_bins_and_cpu_test_targets_only", () => {
  const files = new Set(["crates/svet-sim/src/body.rs"]);
  const args = buildCommand({ metadata, files, profile: "quick" }).args;
  assert.ok(args.includes("--lib") && args.includes("--bins"));
  assert.ok(!args.includes("--examples") && !args.includes("--all-targets"));
  const tests = testFlags(args);
  assert.deepEqual(tests, [
    "buckle",
    "buoyancy",
    "carve",
    "constitutive",
    "cpu",
    "crush",
    "fracture",
    "media",
    "paging",
    "physics",
    "replay",
    "solver",
    "stacking",
    "zero_alloc",
  ]);
  // Zero gpu_* binaries and no required-features targets without their feature enabled.
  assert.deepEqual(tests.filter((t) => t.startsWith("gpu_")), []);
  assert.ok(!tests.includes("component") && !tests.includes("profiler"));

  // Enabling features in passthrough includes matching required-features CPU targets.
  const withWasm = buildCommand({ metadata, files, profile: "quick", passthrough: ["--features", "flythrough/wasm"] }).args;
  assert.ok(testFlags(withWasm).includes("component"));
  assert.ok(!testFlags(withWasm).includes("profiler"));
  const withAll = buildCommand({ metadata, files, profile: "quick", passthrough: ["--all-features"] }).args;
  assert.ok(testFlags(withAll).includes("component") && testFlags(withAll).includes("profiler"));
});

test("clippy_omits_flythrough_wasm_unless_wasm_logic_component_or_root_changed", () => {
  const feats = (files) => {
    const args = buildCommand({ metadata, files: new Set(files), clippy: true }).args;
    const i = args.indexOf("--features");
    return i === -1 ? [] : args[i + 1].split(",");
  };
  assert.deepEqual(feats(["apps/flythrough/src/main.rs"]), ["flythrough/profiler", "flythrough/flight-trace"]);
  assert.deepEqual(feats(["crates/svet-render/src/lib.rs"]), ["flythrough/profiler", "flythrough/flight-trace"]);
  assert.ok(feats(["crates/svet-script-wasm/src/lib.rs"]).includes("flythrough/wasm"));
  assert.ok(feats(["apps/flythrough/logic/src/lib.rs"]).includes("flythrough/wasm"));
  assert.ok(feats(["apps/flythrough/tests/component.rs"]).includes("flythrough/wasm"));
  assert.ok(feats(["Cargo.toml"]).includes("flythrough/wasm"));
});

test("named_gpu_binaries_build_their_owning_packages_and_gpu_targets_only", () => {
  const files = new Set(["crates/svet-render/src/lib.rs"]);
  const args = buildCommand({ metadata, files, profile: "gpu", binaries: ["gpu_exposure"] }).args;
  // `gpu_exposure` is a binary name two packages share; both are built, and no lib/bin/CPU tests.
  assert.deepEqual(pFlags(args), ["flythrough", "svet-render"]);
  assert.ok(!args.includes("--lib") && !args.includes("--bins"));
  assert.deepEqual(testFlags(args), ["gpu_exposure"]);
  assert.deepEqual(args.slice(args.indexOf("-E"), args.indexOf("-E") + 2), ["-E", "binary(=gpu_exposure)"]);

  // A touched subdirectory file of a multi-file gpu_* binary joins that binary's --test flag.
  const sub = buildCommand({
    metadata,
    files: new Set(["apps/flythrough/tests/gpu_far_field/clip.rs"]),
    profile: "gpu",
    binaries: ["gpu_one_frame"],
  }).args;
  assert.deepEqual(testFlags(sub), ["gpu_far_field", "gpu_one_frame"]);
});

test("sole_command_emits_test_flags_only_for_owning_binaries", () => {
  const realSole = [
    { pkg: "flythrough", name: "a_gpu_one", file: "apps/flythrough/tests/gpu_loading.rs", gpu: true },
    { pkg: "flythrough", name: "a_nested_one", file: "apps/flythrough/tests/gpu_outdoor/sun.rs", gpu: true },
    { pkg: "svet-render", name: "a_render_one", file: "crates/svet-render/tests/gpu_color.rs", gpu: true },
  ];
  const cmd = soleCommand({ metadata, files: new Set(["crates/svet-render/src/lib.rs"]), profile: "gate", sole: realSole });
  assert.ok(!cmd.args.includes("--lib") && !cmd.args.includes("--bins"));
  assert.deepEqual(testFlags(cmd.args), ["gpu_color", "gpu_loading", "gpu_outdoor"]);
});

test("pick_binaries_is_strict_by_default_and_uses_path_map_only_without_auto_pick", () => {
  // Without autoPick, path-map entries still match and src diffs do not invoke binariesNaming.
  const shaderPick = pickBinaries(metadata, new Set(["crates/svet-render/src/shaders/hud.wgsl"]), ["HEAD"]);
  assert.deepEqual(shaderPick.map((t) => t.name).sort(), ["gpu_hud", "gpu_hud_golden", "gpu_shader_portability"]);
  // A non-shader src file picks nothing when autoPick is false (even with a broad range).
  const strict = pickBinaries(metadata, new Set(["crates/svet-render/src/frame/pipelines.rs"]), ["HEAD"]);
  assert.deepEqual(strict, []);
});

test("main_runs_sole_only_on_sole_or_gate_and_validates_auto_pick", async () => {
  const files = new Set(["crates/svet-render/src/lib.rs"]);
  const renderSole = [
    { pkg: "flythrough", name: "a_gpu_one", file: "apps/flythrough/tests/gpu_loading.rs", gpu: true },
    { pkg: "svet-render", name: "a_cpu_one", file: "crates/svet-render/tests/cpu_check.rs", gpu: false },
  ];

  // Per-phase quick run: single nextest command (no sole pass), with --lib --bins and CPU --test only.
  const quickPlan = planRuns({ metadata, files, profile: "quick", sole: renderSole });
  assert.equal(quickPlan.runs.length, 1);
  assert.ok(quickPlan.runs[0].includes("--lib") && quickPlan.runs[0].includes("--bins"));
  assert.ok(!quickPlan.runs[0].includes("--run-ignored"));

  // Per-phase gpu --binaries run: single nextest command (no sole pass), with --test only.
  const gpuPlan = planRuns({ metadata, files, profile: "gpu", binaries: ["gpu_one_frame"], sole: renderSole });
  assert.equal(gpuPlan.runs.length, 1);
  assert.deepEqual(testFlags(gpuPlan.runs[0]), ["gpu_one_frame"]);
  assert.ok(!gpuPlan.runs[0].includes("--lib") && !gpuPlan.runs[0].includes("--bins") && !gpuPlan.runs[0].includes("--run-ignored"));

  // --profile gate --sole runs only the sole pass with --run-ignored only and owning --test flags.
  const solePlan = planRuns({ metadata, files, profile: "gate", soleOnly: true, sole: renderSole });
  assert.equal(solePlan.runs.length, 1);
  assert.deepEqual(solePlan.runs[0].slice(solePlan.runs[0].indexOf("--run-ignored"), solePlan.runs[0].indexOf("--run-ignored") + 2), ["--run-ignored", "only"]);
  assert.deepEqual(testFlags(solePlan.runs[0]), ["cpu_check", "gpu_loading"]);

  // --profile gate runs both the gate pass and the sole pass.
  const gatePlan = planRuns({ metadata, files, profile: "gate", sole: renderSole });
  assert.equal(gatePlan.runs.length, 2);
  assert.ok(!gatePlan.runs[0].includes("--run-ignored"));
  assert.deepEqual(gatePlan.runs[1].slice(gatePlan.runs[1].indexOf("--run-ignored"), gatePlan.runs[1].indexOf("--run-ignored") + 2), ["--run-ignored", "only"]);
  assert.deepEqual(testFlags(gatePlan.runs[1]), ["cpu_check", "gpu_loading"]);

  // Clippy never runs sole tests; docs-only changes plan zero runs.
  assert.equal(planRuns({ metadata, files, profile: "gate", clippy: true, sole: renderSole }).runs.length, 1);
  assert.deepEqual(planRuns({ metadata, files: new Set(["docs/nfr.md"]), profile: "gate", sole: renderSole }).runs, []);
  assert.deepEqual(planRuns({ metadata, files: new Set(["docs/nfr.md"]), profile: "gate", soleOnly: true, sole: renderSole }).runs, []);

  // Subprocess --dry-run checks: explicit --binaries (no --since main) and --auto-pick validation.
  const script = fileURLToPath(new URL("./test-changed.mjs", import.meta.url));
  const env = { ...process.env };
  delete env[REQUIRE_SOFTWARE];
  const runAsync = async (...extra) => {
    try {
      const { stdout, stderr } = await execFileAsync(process.execPath, [script, "--dry-run", ...extra], { encoding: "utf8", env });
      return { status: 0, stdout, stderr };
    } catch (e) {
      return { status: e.code ?? 1, stdout: e.stdout ?? "", stderr: e.stderr ?? "" };
    }
  };
  const cargoLines = (res) =>
    res.stderr.split("\n").filter((l) => l.startsWith("test-changed: ") && l.includes("cargo nextest run"));

  const [gpu, badGpu, badQuick] = await Promise.all([
    runAsync("--profile", "gpu", "--binaries", "gpu_one_frame"),
    runAsync("--profile", "gpu", "--auto-pick"),
    runAsync("--profile", "quick", "--auto-pick"),
  ]);

  assert.equal(gpu.status, 0, gpu.stderr);
  const gpuCmds = cargoLines(gpu);
  assert.equal(gpuCmds.length, 1, gpu.stderr);
  assert.ok(gpuCmds[0].includes("--test gpu_one_frame") && !gpuCmds[0].includes("--run-ignored"), gpuCmds[0]);

  // --auto-pick is rejected without --binaries.
  assert.equal(badGpu.status, 2);
  assert.equal(badQuick.status, 2);
});

const sole = [
  { pkg: "flythrough", name: "a_gpu_one", gpu: true },
  { pkg: "flythrough", name: "a_cpu_one", gpu: false },
  { pkg: "svet-sim", name: "a_sim_one", gpu: false },
  { pkg: "svet-audio", name: "an_audio_one", gpu: false },
];
const ids = (r) => r?.tests.map((t) => `${t.pkg}::${t.name}`) ?? null;

test("a_change_runs_the_sole_tests_its_tier_keeps_in_reach", () => {
  const files = new Set(["crates/svet-sim/src/body.rs"]);
  // svet-sim reaches flythrough, not svet-audio.
  assert.deepEqual(ids(soleCommand({ metadata, files, profile: "quick", sole })), ["flythrough::a_cpu_one", "svet-sim::a_sim_one"]);
  assert.deepEqual(ids(soleCommand({ metadata, files, profile: "gpu", sole })), ["flythrough::a_gpu_one"]);
  const gate = soleCommand({ metadata, files, profile: "gate", sole });
  assert.deepEqual(ids(gate), ["flythrough::a_gpu_one", "flythrough::a_cpu_one", "svet-sim::a_sim_one"]);
  assert.deepEqual(pFlags(gate.args), ["flythrough", "svet-sim"]);
  assert.deepEqual(gate.args.slice(gate.args.indexOf("--run-ignored"), gate.args.indexOf("--run-ignored") + 2), ["--run-ignored", "only"]);
  assert.ok(gate.args[gate.args.indexOf("-E") + 1].includes("(package(=svet-sim) & test(/(^|::)a_sim_one$/))"));
  // Soak and full run every ignored test already; a docs change reaches no package.
  assert.equal(soleCommand({ metadata, files, profile: "soak", sole }), null);
  assert.equal(soleCommand({ metadata, files: new Set(["docs/nfr.md"]), profile: "gate", sole }), null);
  // A root change reaches every package.
  assert.equal(soleCommand({ metadata, files: new Set(["Cargo.lock"]), profile: "quick", sole }).tests.length, 3);
});

test("the_workspace_sole_marks_name_a_package_a_test_and_a_mechanism", () => {
  for (const t of soleTests(metadata)) {
    assert.ok(t.pkg && /^[a-z_][a-z0-9_]*$/.test(t.name) && t.mechanism.length > 0, JSON.stringify(t));
  }
});

test("a_world_change_reaches_every_member_that_depends_on_it", () => {
  const set = withDependents(metadata, ["svet-world"]);
  // svet-app by its dev-dependency (the minimal window example and its test).
  for (const p of ["svet-world", "svet-sim", "svet-render", "svet-net", "svet-script-wasm", "flythrough", "svet-tester", "svet-app"]) {
    assert.ok(set.includes(p), p);
  }
});

const RUST = `pub struct Queue {
    order: u8,
}

impl Queue {
    pub fn drain_some(&mut self) -> u8 {
        let a = 1;
        a + self.order
    }

    fn private_step(&self) {
        let b = 2;
    }
}

pub(crate) fn crate_only() {}

pub const QUEUE_MARGIN: u32 = 4;
`;

test("the_public_items_of_a_file_are_its_pub_declarations", () => {
  assert.deepEqual(publicItems(RUST), ["Queue", "drain_some", "QUEUE_MARGIN"]);
});

test("a_line_inside_a_pub_method_names_the_method_and_its_impl_type", () => {
  const lines = RUST.split("\n");
  // `a + self.order`, line 8 (0-based 7), in `pub fn drain_some` in `impl Queue`.
  assert.deepEqual(enclosingItems(lines, 7), ["drain_some", "Queue"]);
  // `let b = 2;` in the private `fn private_step`: no public item encloses it.
  assert.deepEqual(enclosingItems(lines, 11), []);
  // A field of `pub struct Queue`.
  assert.deepEqual(enclosingItems(lines, 1), ["Queue"]);
});

test("a_diff_names_the_items_its_hunks_touch_and_declare", () => {
  const diff = [
    "diff --git a/x.rs b/x.rs",
    "--- a/x.rs",
    "+++ b/x.rs",
    "@@ -8 +8 @@ impl Queue {",
    "-        a",
    "+        a + self.order",
    "@@ -12,0 +13 @@ impl Queue {",
    "+        let b = 2;",
    "@@ -20 +19,0 @@",
    "-pub fn removed_entry() {}",
  ].join("\n");
  // The removal sits after line 19, the blank line under `QUEUE_MARGIN`, which the walk up
  // reaches first: a removal between items names the one above it too.
  assert.deepEqual([...changedItems(diff, RUST)].sort(), ["QUEUE_MARGIN", "Queue", "drain_some", "removed_entry"]);
});

test("generic_and_short_names_pick_no_binary", () => {
  const targets = [{ id: "p::gpu_a", name: "gpu_a" }, { id: "p::gpu_b", name: "gpu_b" }];
  const text = { gpu_a: "w.tick(); let q = Queue::new(); f(QUEUE_MARGIN)", gpu_b: "w.tick(); x.new()" };
  const read = (t) => text[t.name];
  assert.deepEqual(binariesNaming(targets, new Set(["tick", "new", "f"]), read), []);
  assert.deepEqual(binariesNaming(targets, new Set(["tick", "QUEUE_MARGIN"]), read).map((t) => t.id), ["p::gpu_a"]);
  // A word match only: `Queue` is not in `QueueOrder`.
  assert.deepEqual(binariesNaming(targets, new Set(["Queue"]), () => "QueueOrder").length, 0);
});

test("the_path_map_adds_the_binaries_of_a_prefix", () => {
  const map = { "crates/svet-render/src/shaders/": ["gpu_shader_portability"], "apps/x/": ["gpu_x"] };
  assert.deepEqual(binariesMapped(map, new Set(["crates/svet-render/src/shaders/frame.wgsl"])), ["gpu_shader_portability"]);
  assert.deepEqual(binariesMapped(map, new Set(["crates/svet-render/src/lib.rs"])), []);
});

test("a_renderer_item_picks_the_gpu_binaries_that_name_it_on_top_of_the_named_ones", () => {
  const targets = gpuTargets(metadata);
  // `QueueOrder` is the bake queue's order, which `apps/flythrough/tests/gpu_queue.rs` names.
  const picked = binariesNaming(targets, new Set(["QueueOrder"]), readOwnFiles());
  const ids = picked.map((t) => t.id);
  assert.ok(ids.includes("flythrough::gpu_queue"), ids.join(", "));
  // A binary's own directory is read: `gpu_sun/` holds the sun's tests.
  assert.ok(readOwnFiles()(targets.find((t) => t.id === "svet-render::gpu_sun")).length > readFileSync(new URL("../crates/svet-render/tests/gpu_sun.rs", import.meta.url), "utf8").length);
  const files = new Set(["crates/svet-render/src/bake/order.rs"]);
  const args = buildCommand({ metadata, files, profile: "gpu", binaries: ["gpu_frame"], picked }).args;
  const expr = args[args.indexOf("-E") + 1];
  assert.ok(expr.startsWith("binary(=gpu_frame) | "), expr);
  // Two packages own a `gpu_queue` binary (`svet-render` and the fly-through), so the picked
  // one is named by its id.
  assert.ok(expr.includes("binary_id(=flythrough::gpu_queue)"), expr);
  assert.ok(pFlags(args).includes("flythrough") && pFlags(args).includes("svet-render"));
});

test("a_tier_with_gpu_tests_requires_the_software_adapter_unless_skips_are_allowed", () => {
  const env = { PATH: "/bin", [REQUIRE_SOFTWARE]: "0" };
  for (const profile of ["gpu", "gate", "soak", "full"]) {
    const run = runEnv({ profile, env });
    assert.equal(run.required, true, profile);
    assert.equal(run.env[REQUIRE_SOFTWARE], "1", profile);
    assert.equal(run.env.PATH, "/bin", profile);
    const allowed = runEnv({ profile, allowSkip: true, env });
    assert.equal(allowed.required, false, profile);
    assert.equal(allowed.env[REQUIRE_SOFTWARE], "0", `${profile}: the caller's value stands`);
  }
  assert.equal(runEnv({ profile: "quick", env: {} }).env[REQUIRE_SOFTWARE], undefined);
  assert.equal(runEnv({ profile: "gpu", clippy: true, env: {} }).env[REQUIRE_SOFTWARE], undefined);
  assert.equal(env[REQUIRE_SOFTWARE], "0", "the caller's environment is not mutated");
});

// The gpu tier's adapter: the rtx for a phase, lavapipe for whoever asks or already requires
// the software adapter (a wrapper under the shared lock), and for every other tier.
test("the_gpu_tier_takes_the_rtx_unless_lavapipe_is_asked_for_or_required", () => {
  assert.equal(pickAdapter({ profile: "gpu", env: {} }), "rtx");
  assert.equal(pickAdapter({ profile: "gpu", env: { [REQUIRE_SOFTWARE]: "1" } }), "lavapipe");
  assert.equal(pickAdapter({ profile: "gpu", asked: "rtx", env: { [REQUIRE_SOFTWARE]: "1" } }), "rtx");
  assert.equal(pickAdapter({ profile: "gpu", asked: "lavapipe", env: {} }), "lavapipe");
  for (const profile of ["quick", "gate", "soak", "full"]) assert.equal(pickAdapter({ profile, env: {} }), "lavapipe", profile);
});

// On the rtx the tests read SVET_TEST_ADAPTER and must not see the require variable, which
// outranks it; on lavapipe a leftover SVET_TEST_ADAPTER is taken out.
test("an_rtx_run_names_the_adapter_and_drops_the_software_requirement", () => {
  const env = { PATH: "/bin", [REQUIRE_SOFTWARE]: "1", [TEST_ADAPTER]: "radeon" };
  const rtx = runEnv({ profile: "gpu", adapter: "rtx", env });
  assert.equal(rtx.required, false);
  assert.equal(rtx.env[TEST_ADAPTER], "rtx");
  assert.equal(REQUIRE_SOFTWARE in rtx.env, false);
  const soft = runEnv({ profile: "gpu", adapter: "lavapipe", env });
  assert.equal(soft.required, true);
  assert.equal(soft.env[REQUIRE_SOFTWARE], "1");
  assert.equal(TEST_ADAPTER in soft.env, false);
  // The quick tier opens no device: its environment is the caller's.
  assert.equal(runEnv({ profile: "quick", adapter: "rtx", env }).env[TEST_ADAPTER], "radeon");
  assert.equal(env[TEST_ADAPTER], "radeon", "the caller's environment is not mutated");
});

// Goldens are blessed on lavapipe: an rtx run's filter leaves them out, in the named
// binaries' form, the package form, the workspace form and the sole run.
test("an_rtx_run_leaves_the_goldens_out_of_every_filter", () => {
  const exprOf = (args) => args[args.indexOf("-E") + 1];
  const files = new Set(["crates/svet-render/src/lib.rs"]);
  const named = buildCommand({ metadata, files, profile: "gpu", binaries: ["gpu_exposure"], adapter: "rtx" }).args;
  assert.equal(exprOf(named), `(binary(=gpu_exposure)) & not ${GOLDENS}`);
  const tier = buildCommand({ metadata, files, profile: "gpu", adapter: "rtx" }).args;
  assert.equal(exprOf(tier), `(rdeps(svet-render)) & not ${GOLDENS}`);
  const all = buildCommand({ metadata, files: new Set(["Cargo.lock"]), profile: "gpu", adapter: "rtx" }).args;
  assert.equal(exprOf(all), `not ${GOLDENS}`);
  const second = soleCommand({ metadata, files, profile: "gpu", sole, adapter: "rtx" }).args;
  assert.equal(exprOf(second), `((package(=flythrough) & test(/(^|::)a_gpu_one$/))) & not ${GOLDENS}`);
  // Lavapipe keeps them.
  assert.equal(exprOf(buildCommand({ metadata, files, profile: "gpu", binaries: ["gpu_exposure"], adapter: "lavapipe" }).args), "binary(=gpu_exposure)");
  assert.equal(GOLDENS, "(binary(/golden/) | test(/golden/))");
});

// One failure or timeout must not hide the tests behind it: every test run is --no-fail-fast
// unless the caller's own arguments set the policy; clippy takes none.
test("a_test_run_does_not_stop_at_the_first_failure", () => {
  const files = new Set(["crates/svet-sim/src/body.rs"]);
  for (const profile of ["quick", "gpu", "gate", "soak"]) {
    assert.ok(buildCommand({ metadata, files, profile }).args.includes("--no-fail-fast"), profile);
  }
  assert.ok(soleCommand({ metadata, files, profile: "quick", sole }).args.includes("--no-fail-fast"));
  for (const own of [["--fail-fast"], ["--max-fail=3"], ["--max-fail", "3"], ["--no-fail-fast"]]) {
    const args = buildCommand({ metadata, files, profile: "quick", passthrough: own }).args;
    assert.equal(args.filter((a) => a === "--no-fail-fast").length, own[0] === "--no-fail-fast" ? 1 : 0, own.join(" "));
    assert.equal(soleCommand({ metadata, files, profile: "quick", sole, passthrough: own }).args.filter((a) => a === "--no-fail-fast").length, own[0] === "--no-fail-fast" ? 1 : 0);
  }
  assert.ok(!buildCommand({ metadata, files, clippy: true }).args.includes("--no-fail-fast"));
});

// nextest refuses `--no-run` beside a fail policy: a build-only run (lane-check.sh's first
// step) carries `--no-run` and no `--no-fail-fast`.
test("a_build_only_run_takes_no_fail_policy", () => {
  const files = new Set(["crates/svet-sim/src/body.rs"]);
  for (const profile of ["quick", "gpu", "gate"]) {
    const args = buildCommand({ metadata, files, profile, passthrough: ["--no-run"] }).args;
    assert.ok(args.includes("--no-run") && !args.includes("--no-fail-fast"), profile);
  }
  const own = soleCommand({ metadata, files, profile: "quick", sole, passthrough: ["--no-run"] }).args;
  assert.ok(own.includes("--no-run") && !own.includes("--no-fail-fast"));
});

// The script's own run line: the gpu tier's cargo command carries the variable, and with
// `--allow-skip` it does not (a dry run; nothing builds).
test("the_gpu_tier_runs_with_the_variable_and_allow_skip_runs_without_it", async () => {
  const script = fileURLToPath(new URL("./test-changed.mjs", import.meta.url));
  const baseEnv = { ...process.env };
  delete baseEnv[REQUIRE_SOFTWARE];
  const runAsync = async (env, ...extra) => {
    try {
      const { stderr } = await execFileAsync(process.execPath, [script, "--dry-run", ...extra], { encoding: "utf8", env });
      return { status: 0, stderr };
    } catch (e) {
      return { status: e.code ?? 1, stderr: e.stderr ?? "" };
    }
  };
  const gpuLines = (res) => {
    assert.equal(res.status, 0, res.stderr);
    return res.stderr.split("\n").filter((l) => l.startsWith("test-changed: ") && l.includes("cargo nextest run"));
  };
  const gpuArgs = ["--profile", "gpu", "--binaries", "gpu_one_frame"];
  const softEnv = { ...baseEnv, [REQUIRE_SOFTWARE]: "1" };
  const [reqRes, allowRes, rtxRes, softRes, badGate, badQuick, badRadeon, badMissing] = await Promise.all([
    runAsync(baseEnv, ...gpuArgs, "--adapter", "lavapipe"),
    runAsync(baseEnv, ...gpuArgs, "--adapter", "lavapipe", "--allow-skip"),
    runAsync(baseEnv, ...gpuArgs),
    runAsync(softEnv, ...gpuArgs),
    runAsync(baseEnv, "--profile", "gate", "--adapter", "rtx"),
    runAsync(baseEnv, "--profile", "quick", "--adapter", "lavapipe"),
    runAsync(baseEnv, "--profile", "gpu", "--adapter", "radeon"),
    runAsync(baseEnv, "--profile", "gpu", "--adapter"),
  ]);
  const required = gpuLines(reqRes);
  assert.ok(required.length > 0);
  for (const l of required) assert.ok(l.startsWith(`test-changed: ${REQUIRE_SOFTWARE}=1 cargo nextest run`), l);
  const allowed = gpuLines(allowRes);
  assert.ok(allowed.length > 0);
  for (const l of allowed) assert.ok(!l.includes(REQUIRE_SOFTWARE), l);
  // No flag: the rtx, with the goldens out; a caller that requires the software adapter
  // (lane-check under the shared lock) stays on lavapipe.
  const rtx = gpuLines(rtxRes);
  assert.ok(rtx.length > 0);
  for (const l of rtx) {
    assert.ok(l.startsWith(`test-changed: ${TEST_ADAPTER}=rtx cargo nextest run`), l);
    assert.ok(l.includes(`& not ${GOLDENS}`) && l.includes("--no-fail-fast"), l);
  }
  for (const l of gpuLines(softRes)) {
    assert.ok(l.startsWith(`test-changed: ${REQUIRE_SOFTWARE}=1 cargo nextest run`) && !l.includes("& not"), l);
  }
  // The flag is the gpu tier's alone, and takes two names.
  assert.equal(badGate.status, 2);
  assert.equal(badQuick.status, 2);
  assert.equal(badRadeon.status, 2);
  assert.equal(badMissing.status, 2);
});

// A fresh worktree has no built guests: a run that takes svet-script-wasm is told before it
// fails 20 tests on the missing files.
test("a_run_of_the_wasm_host_without_built_guests_is_named", () => {
  const root = mkdtempSync(join(tmpdir(), "test-changed-guests-"));
  try {
    const wasm = ["nextest", "run", "-p", "svet-script-wasm", "--profile", "quick"];
    assert.equal(guestsMissing(wasm, root), true, "no target/guests at all");
    assert.equal(guestsMissing(["nextest", "run", "--workspace"], root), true);
    assert.equal(guestsMissing(["nextest", "run", "-p", "svet-sim"], root), false, "the package is not taken");
    assert.equal(guestsMissing(["clippy", "--workspace"], root), false, "clippy loads no guest");
    mkdirSync(join(root, "target/guests"), { recursive: true });
    assert.equal(guestsMissing(wasm, root), true, "an empty directory");
    writeFileSync(join(root, "target/guests/echo.wasm"), "");
    assert.equal(guestsMissing(wasm, root), false);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("a_head_without_a_parent_takes_no_files_and_a_second_commit_takes_its_own", () => {
  const dir = mkdtempSync(join(tmpdir(), "test-changed-root-"));
  try {
    const git = (...a) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...a], { cwd: dir, stdio: "ignore" });
    git("init", "-q");
    writeFileSync(join(dir, "a.txt"), "a\n");
    git("add", "a.txt");
    git("commit", "-q", "-m", "root");
    const root = lastCommit(dir);
    assert.equal(root.files.size, 0);
    assert.deepEqual(root.range, ["HEAD"]);
    assert.match(root.described, /no parent/);
    writeFileSync(join(dir, "b.txt"), "b\n");
    git("add", "b.txt");
    git("commit", "-q", "-m", "second");
    const second = lastCommit(dir);
    assert.deepEqual([...second.files], ["b.txt"]);
    assert.deepEqual(second.range, ["HEAD~1", "HEAD"]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("touching_flythrough_logic_triggers_wasm_component_build_and_export_verification", () => {
  const logicFiles = new Set(["apps/flythrough/logic/src/lib.rs"]);
  const quick = planRuns({ metadata, files: logicFiles, profile: "quick" });
  assert.equal(quick.runs.length, 3);
  assert.deepEqual(quick.runs[1], [
    "rustc", "-p", "flythrough-logic", "--target", "wasm32-wasip2", "--release",
    "--features", "component", "--crate-type", "cdylib",
  ]);
  assert.deepEqual(quick.runs[2], [
    "nextest", "run", "-p", "flythrough", "--features", "wasm", "--profile", "quick",
    "--test", "component", "-E", "binary(component)", "--no-fail-fast",
  ]);

  const clippy = planRuns({ metadata, files: logicFiles, clippy: true });
  assert.equal(clippy.runs.length, 2);
  assert.deepEqual(clippy.runs[1], [
    "clippy", "-p", "flythrough-logic", "--features", "component", "--target", "wasm32-wasip2", "--", "-D", "warnings",
  ]);

  // Unrelated changes do not trigger wasm32-wasip2 builds.
  const other = planRuns({ metadata, files: new Set(["crates/svet-sim/src/body.rs"]), profile: "quick" });
  assert.equal(other.runs.length, 1);
  assert.deepEqual(wasmLogicCommands({ files: new Set(["apps/flythrough/src/main.rs"]), profile: "quick" }), []);
});
