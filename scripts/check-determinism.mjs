#!/usr/bin/env node
// The deterministic crates' sources hold no thread spawn whose order could reach a result, no
// environment read, and no floating point in the integer paths (ADR-0073; the rules CLAUDE.md
// names for svet-world). clippy carries the other half: `iter_over_hash_type` is denied in the
// same four crates, and `clippy.toml` bans the wall clock.
//
// Read: the tracked `.rs` files under `crates/svet-world/src`, `crates/svet-net/src`,
// `crates/svet-sim/src` and `crates/svet-entity/src`, plus the fly-through's generation
// sources (FLY_GENERATION below). Comments and string and char literals are blanked first, so
// a doc line or a message naming a token is not a use.
//
// The rules, each site reported as `file:line -> what`:
//
//   spawn  `thread::spawn`, `thread::scope`, `thread::Builder`, `Builder::new()` .. `.spawn(`
//          and `rayon`, in the four crates. A site is allowed when the comment block directly
//          above its line (or the line itself) carries the marker
//            determinism: results independent of thread order, asserted by <file>::<test>
//          where <file> is relative to the crate (`tests/edits.rs`) and holds `fn <test>`. A
//          marker naming a test that is gone is itself a finding, so it cannot outlive its proof.
//   env    `std::env` and `env::<name>` (a runtime environment read), in the four crates.
//          `env!` and `option_env!` are compile-time and not read as a use.
//   float  the words `f32`, `f64`, `sin`, `cos`, `exp`, `powf` and `sqrt`, and a float literal
//          (`1.5`, `2e3`, `1f32`), in every file of svet-world's src except FLOAT_EXEMPT, in
//          all of svet-sim's and svet-entity's, and in FLY_GENERATION. svet-net is not read for
//          floats.
//
// Usage:  node scripts/check-determinism.mjs [root]
// Exit 0 = no finding. Exit 1 = one line a finding, then a count line. The optional `root`
// scans another tree laid out like this one; scripts/fixtures/determinism is the seeded one,
// scripts/fixtures/README.md names its findings, and scripts/check-determinism.test.mjs
// asserts them.

import { readFileSync } from "node:fs";
import { dirname, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";

export const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SEEDED = resolve(REPO_ROOT, "scripts", "fixtures");

const CRATES = ["svet-world", "svet-net", "svet-sim", "svet-entity"].map((c) => `crates/${c}/`);
const FLOAT_CRATES = ["crates/svet-world/src/", "crates/svet-sim/src/", "crates/svet-entity/src/"];
// Albedo, census statistics and the residency's ratios are not edit math.
const FLOAT_EXEMPT = [
  "crates/svet-world/src/material.rs",
  "crates/svet-world/src/census.rs",
  "crates/svet-world/src/stream/",
];
// The fly-through's world generation: its vectors are pinned in apps/flythrough/tests/determinism.rs.
const FLY_GENERATION = [
  "apps/flythrough/src/cave.rs",
  "apps/flythrough/src/outdoor.rs",
  "apps/flythrough/src/trees.rs",
  "apps/flythrough/src/castle.rs",
  "apps/flythrough/src/showcase/mod.rs",
  "apps/flythrough/src/showcase/field.rs",
  "apps/flythrough/src/showcase/source.rs",
  "apps/flythrough/src/showcase/tests.rs",
];

const SPAWN = [
  /\bthread::(?:spawn|scope|Builder)\b/g,
  /\bBuilder::new\s*\(\s*\)(?:\s*\.\s*\w+\s*\([^;{}]*?\))*\s*\.\s*spawn\b/g,
  /\brayon\b/g,
];
const ENV = /\bstd::env\b|(?<![\w:])env::\w+/g;
const FLOAT_WORD = /\b(?:f32|f64|sin|cos|exp|powf|sqrt)\b/g;
const FLOAT_LITERAL =
  /(?<![\w.])\d[\d_]*(?:\.\d[\d_]*(?:[eE][+-]?\d[\d_]*)?(?:_?f(?:32|64))?|[eE][+-]?\d[\d_]*(?:_?f(?:32|64))?|_?f(?:32|64))(?!\w)/g;
const MARKER = /determinism: results independent of thread order, asserted by (\S+?)::(\w+)/;

/** Tracked files under `root`, relative to it, skipping seeded trees that are not the root. */
function trackedFiles(root) {
  const out = execFileSync("git", ["ls-files", "-z"], {
    cwd: root,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
    maxBuffer: 64 * 1024 * 1024,
  });
  const inSeeded = (abs) =>
    !(root === SEEDED || root.startsWith(SEEDED + sep)) && abs.startsWith(SEEDED + sep);
  return out.split("\0").filter((p) => p && !inSeeded(resolve(root, p)));
}

/** Rust source with comments, string and char literals turned to spaces, offsets and newlines
 * kept. Block comments nest, as in Rust; a lifetime is not a char literal. */
export function blanked(text) {
  const out = text.split("");
  const blank = (from, to) => {
    for (let k = from; k < to && k < out.length; k++) if (out[k] !== "\n") out[k] = " ";
  };
  let i = 0;
  while (i < text.length) {
    const two = text.slice(i, i + 2);
    const raw = /^b?r(#*)"/.exec(text.slice(i, i + 12));
    if (two === "//") {
      const e = text.indexOf("\n", i);
      const end = e < 0 ? text.length : e;
      blank(i, end);
      i = end;
    } else if (two === "/*") {
      let depth = 0;
      let j = i;
      for (; j < text.length; j++) {
        if (text.startsWith("/*", j)) (depth++, j++);
        else if (text.startsWith("*/", j) && --depth === 0) break;
        else if (text.startsWith("*/", j)) j++;
      }
      const end = Math.min(text.length, j + 2);
      blank(i, end);
      i = end;
    } else if (raw && !/\w/.test(text[i - 1] ?? "")) {
      const close = `"${raw[1]}`;
      const e = text.indexOf(close, i + raw[0].length);
      const end = e < 0 ? text.length : e + close.length;
      blank(i, end);
      i = end;
    } else if (text[i] === '"') {
      let j = i + 1;
      while (j < text.length && text[j] !== '"') j += text[j] === "\\" ? 2 : 1;
      blank(i, j + 1);
      i = j + 1;
    } else if (/^'(\\.|[^\\'])'/.test(text.slice(i, i + 4))) {
      const len = /^'(\\.|[^\\'])'/.exec(text.slice(i, i + 4))[0].length;
      blank(i, i + len);
      i += len;
    } else i++;
  }
  return out.join("");
}

const lineOf = (src, at) => src.slice(0, at).split("\n").length;

/** The text of the `//` comment block directly above line `n` (1-based) and on it. */
function commentAbove(lines, n) {
  const parts = [];
  const own = lines[n - 1].indexOf("//");
  if (own >= 0) parts.push(lines[n - 1].slice(own + 2));
  for (let k = n - 2; k >= 0; k--) {
    const t = lines[k].trim();
    if (!t.startsWith("//")) break;
    parts.unshift(t.replace(/^\/\/[/!]?/, ""));
  }
  return parts.map((p) => p.trim()).join(" ");
}

/** Every finding of `root`, sorted by file and line, and the number of files read. */
export function scan(root = REPO_ROOT) {
  const files = trackedFiles(root).filter((f) => f.endsWith(".rs"));
  const inCrateSrc = (f) => CRATES.some((c) => f.startsWith(c) && f.slice(c.length).startsWith("src/"));
  const floatScope = (f) =>
    FLY_GENERATION.includes(f) ||
    (FLOAT_CRATES.some((c) => f.startsWith(c)) && !FLOAT_EXEMPT.some((e) => f === e || (e.endsWith("/") && f.startsWith(e))));
  const findings = [];
  let read = 0;
  for (const file of files) {
    const crate = inCrateSrc(file);
    const floats = floatScope(file);
    if (!crate && !floats) continue;
    read++;
    const text = readFileSync(resolve(root, file), "utf8");
    const src = blanked(text);
    const lines = text.split("\n");
    const seen = new Set();
    // One spawn finding per line: `thread::Builder::new().spawn(` matches two patterns.
    const spawnLines = new Set();
    const add = (at, what) => {
      const line = lineOf(src, at);
      const key = `${line} ${what}`;
      if (seen.has(key)) return;
      seen.add(key);
      findings.push({ file, line, what });
    };
    if (crate) {
      for (const re of SPAWN) {
        for (const m of src.matchAll(re)) {
          const token = m[0].replace(/\s+/g, "").replace(/\(\).*\./, "().").trim();
          const line = lineOf(src, m.index);
          if (spawnLines.has(line)) continue;
          spawnLines.add(line);
          const marker = MARKER.exec(commentAbove(lines, line));
          if (!marker) {
            add(m.index, `a thread spawn \`${token}\` without the determinism marker`);
            continue;
          }
          const [, testFile, testFn] = marker;
          const crateDir = file.slice(0, file.indexOf("/src/") + 1);
          let proof = "";
          try {
            proof = blanked(readFileSync(resolve(root, crateDir, testFile), "utf8"));
          } catch {
            // A missing file reads as an empty one: the test is not found.
          }
          if (!new RegExp(`\\bfn\\s+${testFn}\\s*\\(`).test(proof)) {
            add(m.index, `the determinism marker names \`${testFile}::${testFn}\`, which is not found`);
          }
        }
      }
      for (const m of src.matchAll(ENV)) add(m.index, `an environment read \`${m[0]}\``);
    }
    if (floats) {
      for (const m of src.matchAll(FLOAT_WORD)) add(m.index, `floating point \`${m[0]}\``);
      for (const m of src.matchAll(FLOAT_LITERAL)) add(m.index, `a float literal \`${m[0]}\``);
    }
  }
  findings.sort((a, b) => (a.file === b.file ? a.line - b.line : a.file < b.file ? -1 : 1));
  return { findings, read };
}

export const format = (f) => `${f.file}:${f.line} -> ${f.what}`;

function main(args) {
  const root = resolve(args.find((a) => !a.startsWith("--")) ?? REPO_ROOT);
  const { findings, read } = scan(root);
  if (findings.length) {
    for (const f of findings) console.error(format(f));
    console.error(`${findings.length} finding(s) across ${read} files`);
    process.exit(1);
  }
  console.log(`determinism: ${read} files read, no spawn without its marker, no environment read, no float`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
