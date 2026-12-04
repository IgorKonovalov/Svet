#!/usr/bin/env node
// Assert the growth budgets: the counts that grow one "cheap" knob or one more mode at a time
// stay at or under the caps in scripts/budgets.json.
//
// More code is less performance and more bugs (owner, 2026-12-04). The two overcomplication
// reviews of that day (docs/reviews/2026-12-04-overcomplication-*.md) found the fly-through's
// flags, the render settings, the lighting knobs and the shaders had each grown by small steps
// no one step looked wrong in. A budget nobody re-reads regrows unnoticed, so it is a gate:
//
//   flythrough flags      distinct flags the fly-through's flag table reads: every
//                         `Flag::switch|value|optional` row under apps/flythrough/src/ (its
//                         first name; an alias is the same flag), the `#[cfg(test)]` items and
//                         the tests.rs files left out, refused (removed) rows not counted
//   render settings rows  rows of `RenderSettings::FIELDS` (crates/svet-render/src/settings.rs)
//   Lighting fields       fields of `pub struct Lighting` (crates/svet-render/src/frame/settings.rs)
//   AutoExposure fields   fields of `pub struct AutoExposure` (crates/svet-render/src/exposure.rs)
//   WGSL code lines       non-blank, non-comment lines of the .wgsl files under
//                         crates/svet-render/src/shaders/
//   code lines: <area>    each crate's and app's Rust code lines as scripts/loc.mjs counts
//                         them (not tests, comments or blank lines); every crates/ or apps/
//                         area with code needs a budget, so a new crate arrives with one
//
// RAISING A CAP. Each budget is `{ "base": N, "cap": N }`: `base` is the count the budget was
// set at, `cap` the most the gate allows. A raise is an edit to budgets.json that lifts `cap`
// and adds `"raised": "<YYYY-MM-DD> <reason>, <who approved it>"`, e.g.
// `"raised": "2026-12-20 the far field's two shaders, owner"`. The gate fails a cap over its
// base that carries no such note, so a raise is a reviewed line in a diff, never a silent
// bump. A later raise replaces the note. Lowering
// the cap to lock in a removal is an edit too, and needs no note.
//
// Usage:  node scripts/check-budgets.mjs [root]
// Prints one row per budget, `count / cap`. Exit 0 = every count is within its cap. Exit 1 =
// one line per finding on stderr, `<budget> -> N, over its cap of C` (or a missing budget, a
// raise without a note, a source the counter could not find). The optional `root` scans
// another tree with its own scripts/budgets.json: scripts/fixtures/budgets is the seeded one,
// scripts/fixtures/README.md names its findings and scripts/check-budgets.test.mjs asserts them.

import { readFileSync } from "node:fs";
import { dirname, resolve, join } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";
import { measure } from "./loc.mjs";

export const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const FLAG_DIR = "apps/flythrough/src/";
const FIELDS_FILE = "crates/svet-render/src/settings.rs";
const LIGHTING_FILE = "crates/svet-render/src/frame/settings.rs";
const EXPOSURE_FILE = "crates/svet-render/src/exposure.rs";
const SHADER_DIR = "crates/svet-render/src/shaders/";
const RAISED = /^\d{4}-\d{2}-\d{2} \S.*, \S.*$/;

function tracked(root, prefix) {
  return execFileSync("git", ["ls-files", "-z", "--", prefix], {
    cwd: root,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
    maxBuffer: 64 * 1024 * 1024,
  })
    .split("\0")
    .filter(Boolean);
}

/** `text` with every `#[cfg(test)]` item blanked: from the attribute to its closing brace. */
export function withoutTests(text) {
  const lines = text.split("\n");
  for (let i = 0; i < lines.length; i++) {
    if (!lines[i].trim().startsWith("#[cfg(test)]")) continue;
    let depth = 0;
    let opened = false;
    let j = i;
    for (; j < lines.length; j++) {
      for (const c of lines[j]) {
        if (c === "{") (depth++, (opened = true));
        else if (c === "}") depth--;
      }
      if (!opened && lines[j].trim().endsWith(";")) break; // `#[cfg(test)] mod tests;`
      if (opened && depth <= 0) break;
    }
    for (let k = i; k <= j && k < lines.length; k++) lines[k] = "";
    i = j;
  }
  return lines.join("\n");
}

/** The fly-through's distinct flags: the first name of each row the table reads. */
export function flythroughFlags(root) {
  const names = new Set();
  const files = tracked(root, FLAG_DIR).filter(
    (p) => p.endsWith(".rs") && !p.endsWith("/tests.rs") && !p.includes("/tests/"),
  );
  for (const file of files) {
    const text = withoutTests(readFileSync(join(root, file), "utf8"));
    // A row may name a const (`const NAMES: &[&str] = &["--x"]`); a file can declare one per
    // function under the same name, so a row takes the nearest declaration above it.
    const consts = [...text.matchAll(/const ([A-Z_]+): &\[&str\] = &\[\s*"(--[a-z0-9-]+)"/g)];
    const resolve = (name, at) => consts.filter((c) => c[1] === name && c.index < at).at(-1)?.[2];
    for (const m of text.matchAll(/Flag::(?:switch|value|optional)\(\s*(?:&\[\s*"(--[a-z0-9-]+)"|([A-Z_]+)\b)/g)) {
      const name = m[1] ?? resolve(m[2], m.index);
      if (!name) throw new Error(`${file}: a flag row names \`${m[2]}\`, which no const above it holds`);
      names.add(name);
    }
  }
  return names.size;
}

/** Rows of `pub const FIELDS` in the render settings. */
export function settingsRows(root) {
  const text = readFileSync(join(root, FIELDS_FILE), "utf8");
  const start = text.search(/pub const FIELDS\b/);
  if (start < 0) throw new Error(`${FIELDS_FILE}: no \`pub const FIELDS\``);
  const end = text.indexOf("];", start);
  return text.slice(start, end).split("\n").filter((l) => /^\s*\("/.test(l)).length;
}

/** Fields of `pub struct <name> { .. }` in `file`: the lines one indent in that declare one. */
export function structFields(root, file, name) {
  const lines = readFileSync(join(root, file), "utf8").split("\n");
  const start = lines.findIndex((l) => new RegExp(`^pub struct ${name}\\s*\\{`).test(l));
  if (start < 0) throw new Error(`${file}: no \`pub struct ${name} {\``);
  let n = 0;
  for (let i = start + 1; i < lines.length && !/^\}/.test(lines[i]); i++) {
    if (/^ {4}(pub(\([^)]*\))? )?[a-z_][a-z0-9_]*\s*:/.test(lines[i])) n++;
  }
  return n;
}

/** Non-blank, non-comment lines of the shaders, as scripts/loc.mjs counts WGSL. */
export function wgslLines(root) {
  let n = 0;
  for (const file of tracked(root, SHADER_DIR).filter((p) => p.endsWith(".wgsl"))) {
    for (const l of readFileSync(join(root, file), "utf8").split("\n")) {
      const s = l.trim();
      if (s && !s.startsWith("//")) n++;
    }
  }
  return n;
}

/** Every counted quantity under `root`, by budget name. */
export function counts(root) {
  const out = new Map([
    ["flythrough flags", flythroughFlags(root)],
    ["render settings rows", settingsRows(root)],
    ["Lighting fields", structFields(root, LIGHTING_FILE, "Lighting")],
    ["AutoExposure fields", structFields(root, EXPOSURE_FILE, "AutoExposure")],
    ["WGSL code lines", wgslLines(root)],
  ]);
  const { stats } = measure(root);
  for (const [area, s] of [...stats.entries()].sort(([a], [b]) => a.localeCompare(b))) {
    if (/^(crates|apps)\//.test(area) && s.code) out.set(`code lines: ${area}`, s.code);
  }
  return out;
}

/** The findings and the table rows of `root` against its scripts/budgets.json. */
export function check(root = REPO_ROOT) {
  const budgets = JSON.parse(readFileSync(join(root, "scripts/budgets.json"), "utf8")).budgets;
  const findings = [];
  const rows = [];
  for (const [name, count] of counts(root)) {
    const b = budgets[name];
    if (!b) {
      findings.push(`${name} -> ${count}, no budget in scripts/budgets.json: add one`);
      rows.push([name, count, "-"]);
      continue;
    }
    rows.push([name, count, b.cap]);
    if (count > b.cap) findings.push(`${name} -> ${count}, over its cap of ${b.cap}`);
  }
  for (const [name, b] of Object.entries(budgets)) {
    if (!rows.some(([n]) => n === name)) findings.push(`${name} -> budget for nothing the gate counts: remove it`);
    if (b.cap > b.base && !RAISED.test(b.raised ?? "")) {
      findings.push(`${name} -> cap ${b.cap} over its base ${b.base} without a "raised": "<date> <reason>, <who>" note`);
    }
  }
  return { findings, rows };
}

function main(args) {
  const root = resolve(args[0] ?? REPO_ROOT);
  const { findings, rows } = check(root);
  const width = Math.max(...rows.map(([n]) => n.length)) + 2;
  console.log(`${"budget".padEnd(width)}${"count".padStart(8)}${"cap".padStart(8)}`);
  for (const [name, count, cap] of rows) {
    console.log(`${name.padEnd(width)}${String(count).padStart(8)}${String(cap).padStart(8)}`);
  }
  if (findings.length) {
    for (const f of findings) console.error(f);
    console.error(`${findings.length} budget finding(s)`);
    process.exit(1);
  }
  console.log(`budgets: ${rows.length} counts within their caps (scripts/budgets.json)`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
