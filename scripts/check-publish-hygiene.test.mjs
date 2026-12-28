// Bite tests for scripts/check-publish-hygiene.mjs (ADR-0145, Plan 0206).
// Run: node --test scripts/check-publish-hygiene.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { REPO_ROOT, check } from "./check-publish-hygiene.mjs";

function makeWorkspace(overrides = {}) {
  const root = mkdtempSync(join(tmpdir(), "svet-publish-hygiene-"));
  writeFileSync(join(root, "README.md"), "# Svet\n");
  mkdirSync(join(root, "crates/svet-world"), { recursive: true });
  mkdirSync(join(root, "crates/svet-dst"), { recursive: true });
  mkdirSync(join(root, "apps/demo"), { recursive: true });

  const rootToml =
    overrides.rootToml ??
    `[workspace]
members = ["crates/*", "apps/*"]

[workspace.package]
version = "0.102.0"
edition = "2024"
license = "MIT OR Apache-2.0"
repository = "https://github.com/IgorKonovalov/Svet"
homepage = "https://svetengine.com"
readme = "README.md"
rust-version = "1.97"

[workspace.dependencies]
log = "0.4.34"
svet-world = { path = "crates/svet-world", version = "0.102.0" }
svet-dst = { path = "crates/svet-dst" }
`;

  const worldToml =
    overrides.worldToml ??
    `[package]
name = "svet-world"
version.workspace = true
edition.workspace = true
license.workspace = true
repository.workspace = true
homepage.workspace = true
readme.workspace = true
rust-version.workspace = true
documentation = "https://docs.rs/svet-world"
description = "Deterministic voxel world"
keywords = ["voxel", "game-engine"]
categories = ["game-engines", "simulation"]
exclude = ["tests/**", "guests/**", "assets/*.py", "live/**"]

[package.metadata.docs.rs]
targets = ["x86_64-unknown-linux-gnu"]

[dependencies]
log.workspace = true

[dev-dependencies]
svet-world = { path = "." }
svet-dst = { path = "../svet-dst" }
`;

  const dstToml =
    overrides.dstToml ??
    `[package]
name = "svet-dst"
version.workspace = true
publish = false
`;

  const demoToml =
    overrides.demoToml ??
    `[package]
name = "demo"
version.workspace = true
publish = false
`;

  writeFileSync(join(root, "Cargo.toml"), rootToml);
  writeFileSync(join(root, "crates/svet-world/Cargo.toml"), worldToml);
  writeFileSync(join(root, "crates/svet-dst/Cargo.toml"), dstToml);
  writeFileSync(join(root, "apps/demo/Cargo.toml"), demoToml);
  return root;
}

test("repository_passes_publish_hygiene_under_budget", () => {
  const t0 = performance.now();
  const findings = check(REPO_ROOT);
  const elapsedMs = performance.now() - t0;
  assert.deepEqual(findings, []);
  assert.ok(elapsedMs < 200, `expected < 200 ms, took ${elapsedMs.toFixed(1)} ms`);
});

test("clean_synthetic_workspace_passes", () => {
  const root = makeWorkspace();
  try {
    assert.deepEqual(check(root), []);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("rejects_exact_pins_wildcards_version_drift_and_versioned_svet_dst", () => {
  const root = makeWorkspace({
    rootToml: `[workspace]
members = ["crates/*", "apps/*"]

[workspace.package]
version = "0.102.0"
edition = "2024"
license = "MIT OR Apache-2.0"
repository = "https://github.com/IgorKonovalov/Svet"
homepage = "https://svetengine.com"
readme = "README.md"
rust-version = "1.97"

[workspace.dependencies]
log = "=0.4.34"
png = "*"
svet-world = { path = "crates/svet-world", version = "0.101.0" }
svet-dst = { path = "crates/svet-dst", version = "0.102.0" }
`,
  });
  try {
    const findings = check(root);
    assert.ok(findings.some((f) => f.includes("`log`") && f.includes("exact pin")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("`png`") && f.includes("wildcard")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("`svet-world`") && f.includes("must match")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("`svet-dst`") && f.includes("must not carry a version")), findings.join("\n"));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("rejects_missing_publish_false_on_apps_and_svet_dst", () => {
  const root = makeWorkspace({
    dstToml: `[package]\nname = "svet-dst"\nversion.workspace = true\n`,
    demoToml: `[package]\nname = "demo"\nversion.workspace = true\n`,
  });
  try {
    const findings = check(root);
    assert.ok(findings.some((f) => f.includes("svet-dst") && f.includes("publish = false")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("demo") && f.includes("publish = false")), findings.join("\n"));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("rejects_versioned_workspace_dev_dependencies_and_bad_metadata", () => {
  const root = makeWorkspace({
    worldToml: `[package]
name = "svet-world"
version.workspace = true
edition.workspace = true
license.workspace = true
repository.workspace = true
rust-version.workspace = true
description = "Deterministic voxel world"
keywords = ["voxel", "two", "three", "four", "five", "six"]
categories = ["not-a-real-crates-io-category"]

[dependencies]
log.workspace = true

[dev-dependencies]
svet-world = { workspace = true }
`,
  });
  try {
    const findings = check(root);
    assert.ok(findings.some((f) => f.includes("missing `homepage`")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("missing `readme`")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("`documentation`")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("`keywords` must hold 1..=5")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("invalid crates.io category slug")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("`exclude` must include")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("[package.metadata.docs.rs]")), findings.join("\n"));
    assert.ok(findings.some((f) => f.includes("workspace dev-dependency `svet-world`")), findings.join("\n"));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
