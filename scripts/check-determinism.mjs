#!/usr/bin/env node
// The deterministic crates' sources hold no thread spawn whose order could reach a result, no
// environment read, and no floating point in the integer paths (ADR-0073; the rules CLAUDE.md
// names for svet-world), and no iteration over a std `RandomState` map or set whose order could
// reach a result. clippy carries the other half: `iter_over_hash_type` is denied in the same
// four crates (it sees `for` loops only; the `hash` rule below reads method chains), and
// `clippy.toml` bans the wall clock.
//
// Read: the tracked `.rs` files under `crates/svet-world/src`, `crates/svet-net/src`,
// `crates/svet-sim/src`, `crates/svet-entity/src`, `crates/svet-physics/src`,
// `crates/svet-script-wasm/src`, `crates/svet-assets/src`, `apps/terrain/src`,
// `apps/notre-dame/src` and `apps/ruins/src`, plus the fly-through's generation sources (FLY_GENERATION below). Comments, string/char literals and `#[cfg(test)]`
// blocks are blanked first, so a doc line, message or unit test naming a token is not a use.
// Not read, being not deterministic: svet-render, svet-audio, and svet-runtime (ADR-0107: its
// rules read the GPU mirror's occupancy, which follows the adapter's reservation).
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
//   hash   `.iter()`, `.iter_mut()`, `.keys()`, `.values()`, `.values_mut()`, `.drain()`,
//          `.into_iter()`, `.into_keys()` or `.into_values()` on a name whose type is a std
//          `HashMap` or `HashSet` on `RandomState` (no hasher parameter, or a `type` alias of
//          one), in the four crates. std seeds `RandomState` per process, so such an order
//          differs from run to run. A bare name takes the type of its nearest declaration above
//          in the file (`name: T`, `let name = ..`); a field (`x.name`) is read only when every
//          `name:` in its crate declares such a map, so a name the crate also gives another
//          type is not read. Not a finding: a chain that ends in an order-free reduction (`any`,
//          `all`, `count`, `sum`, `product`, `min`, `max`); one collected into a name (`let v =
//          ..` or `v.extend(..)`) that is sorted (`v.sort..(`) before the next `fn`; and a site
//          whose comment block above (or its line) carries the marker
//            determinism: hash order not read
//          A map on a fixed hasher (`svet_world::hash::ChunkHasher`) is not read: its order is
//          the same on every run.
//   float  the words `f32`, `f64`, `sin`, `cos`, `exp`, `powf` and `sqrt`, and a float literal
//          (`1.5`, `2e3`, `1f32`), in every file of svet-world's src except FLOAT_EXEMPT, in
//          all of svet-sim's, svet-entity's and svet-net's, and in FLY_GENERATION.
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

const CRATES = [
  "crates/svet-world/",
  "crates/svet-net/",
  "crates/svet-sim/",
  "crates/svet-entity/",
  "crates/svet-physics/",
  "crates/svet-script-wasm/",
  "crates/svet-assets/",
  "apps/terrain/",
  "apps/notre-dame/",
  "apps/ruins/",
  "apps/atoll/",
  "apps/flora/",
  "apps/nepal/",
];
const FLOAT_CRATES = CRATES.map((c) => `${c}src/`);
// Albedo, census statistics, residency ratios and visual/preview modules are not integer edit/gen math.
const FLOAT_EXEMPT = [
  "crates/svet-world/src/material.rs",
  "crates/svet-world/src/census.rs",
  "crates/svet-world/src/stream/",
  "crates/svet-sim/src/scale.rs",
  "crates/svet-assets/src/vox.rs",
  "crates/svet-assets/src/materials.rs",
  "crates/svet-assets/src/rows.rs",
  "crates/svet-assets/src/sines.rs",
  "apps/terrain/src/relief.rs",
  "apps/ruins/src/preview.rs",
  "apps/atoll/src/preview.rs",
  "apps/nepal/src/preview.rs",
];
// The fly-through's world generation: its vectors are pinned in apps/flythrough/tests/determinism.rs.
const FLY_GENERATION = [
  "apps/flythrough/src/cave.rs",
  "apps/flythrough/src/crystals/mod.rs",
  "apps/flythrough/src/crystals/prism.rs",
  "apps/flythrough/src/crystals/habits.rs",
  "apps/flythrough/src/crystals/source.rs",
  "apps/flythrough/src/crystals/tests.rs",
  "apps/flythrough/src/mountains.rs",
  "apps/flythrough/src/outdoor.rs",
  "apps/flythrough/src/trees.rs",
  "apps/flythrough/src/showcase/mod.rs",
  "apps/flythrough/src/showcase/field.rs",
  "apps/flythrough/src/showcase/source.rs",
  "apps/flythrough/src/showcase/tests.rs",
];
// Directory prefixes whose tracked `.rs` files are all integer-only generation sources.
const FLY_GENERATION_DIRS = ["apps/castle/src/"];

const SPAWN = [
  /\bthread::(?:spawn|scope|Builder)\b/g,
  /\bBuilder::new\s*\(\s*\)(?:\s*\.\s*\w+\s*\([^;{}]*?\))*\s*\.\s*spawn\b/g,
  /\brayon\b/g,
];
const ENV = /\bstd::env\b|(?<![\w:])env::\w+/g;
const FLOAT_WORD = /\b(?:f32|f64|(?:sin|cos|exp|powf|sqrt)(?=\s*\())\b/g;
const FLOAT_LITERAL =
  /(?<![\w.])\d[\d_]*(?:\.\d[\d_]*(?:[eE][+-]?\d[\d_]*)?(?:_?f(?:32|64))?|[eE][+-]?\d[\d_]*(?:_?f(?:32|64))?|_?f(?:32|64))(?!\w)/g;
// Cross-target non-deterministic float operations, banned even in FLOAT_EXEMPT files:
// `mul_add` (FMA vs non-FMA rounding) and IEEE-754 signed-zero-ambiguous float `min`/`max`.
const MUL_ADD = /\bmul_add\s*\(/g;
const FLOAT_MINMAX =
  /\bf(?:32|64)::(?:min|max)\b|\.\s*(?:min|max)\s*\(\s*[+-]?\d[\d_]*(?:\.\d[\d_]*(?:[eE][+-]?\d[\d_]*)?(?:_?f(?:32|64))?|[eE][+-]?\d[\d_]*(?:_?f(?:32|64))?|_?f(?:32|64))\s*\)/g;
const MARKER = /determinism: results independent of thread order, asserted by (\S+?)::(\w+)/;
const HASH_MARKER = /determinism: hash order not read/;
const HASH_ITER = /(\.\s*)?\b(\w+)\s*\)?\s*\.\s*(iter|iter_mut|keys|values|values_mut|drain|into_iter|into_keys|into_values)\s*\(/g;
const ORDER_FREE = new Set(["any", "all", "count", "sum", "product", "min", "max"]);
// `name: T` (a field, a parameter, an annotated `let`, a struct literal's field) and `let name =`.
const DECL = /(?<![\w:])(\w+)\s*:(?!:)\s*|\blet\s+(?:mut\s+)?(\w+)\s*=\s*/g;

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

/** The text of a type or an expression from `at`, up to a `,`, `;`, `=`, `{` or `}` at depth 0, or
 * a bracket that closes one opened before `at`. */
function itemAt(src, at) {
  let d = 0;
  let i = at;
  for (; i < src.length; i++) {
    const c = src[i];
    if (c === "<" || c === "(" || c === "[") d++;
    else if (c === ">" && src[i - 1] === "-") continue;
    else if (c === ">" || c === ")" || c === "]") {
      if (d === 0) break;
      d--;
    } else if (d === 0 && ",;={}".includes(c)) break;
  }
  return src.slice(at, i);
}

/** Whether the type or expression `t` holds a std `HashMap` or `HashSet` on `RandomState`: one
 * without its hasher parameter, one naming `RandomState`, a `new` or `with_capacity` (which
 * only `RandomState` has), or one of `aliases`. */
function onRandomState(t, aliases) {
  for (const m of t.matchAll(/\bHash(Map|Set)\s*</g)) {
    let d = 0;
    let commas = 0;
    let last = m.index + m[0].length;
    let i = last;
    for (; i < t.length; i++) {
      const c = t[i];
      if (c === "<" || c === "(" || c === "[") d++;
      else if ((c === ">" || c === ")" || c === "]") && d-- === 0) break;
      else if (c === "," && d === 0) (commas++, (last = i + 1));
    }
    if (commas < (m[1] === "Map" ? 2 : 1) || /\bRandomState\s*$/.test(t.slice(last, i))) return true;
  }
  if (/\bHash(?:Map|Set)\s*::\s*(?:new|with_capacity)\s*\(/.test(t)) return true;
  return aliases.some((a) => new RegExp(`\\b${a}\\b`).test(t));
}

/** Every declaration in `src`: its name, offset, whether it is a `let` and whether it is a
 * `RandomState` map or set. */
function declarations(src, aliases) {
  const out = [];
  for (const m of src.matchAll(DECL)) {
    const name = m[1] ?? m[2];
    const local = m[2] !== undefined || /\blet\s+(?:mut\s+)?$/.test(src.slice(Math.max(0, m.index - 12), m.index));
    out.push({ name, at: m.index, local, random: onRandomState(itemAt(src, m.index + m[0].length), aliases) });
  }
  return out;
}

/** The last method a chain calls, from just inside the parentheses of its first call at `at`. */
function lastCall(src, at, first) {
  let d = 1;
  let last = first;
  for (let i = at; i < src.length; i++) {
    const c = src[i];
    if ("([{".includes(c)) d++;
    else if (")]}".includes(c)) {
      if (--d < 0) break;
    } else if (d === 0 && ";,".includes(c)) break;
    else if (d === 0 && c === ".") {
      const m = /^\.\s*(\w+)\s*(?:::<[^>]*>\s*)?\(/.exec(src.slice(i, i + 80));
      if (m) last = m[1];
    }
  }
  return last;
}

/** Whether the chain at `at` is collected into a name that is sorted before the next `fn`. */
function sortedAfter(src, at) {
  const start = Math.max(src.lastIndexOf(";", at), src.lastIndexOf("{", at), src.lastIndexOf("}", at)) + 1;
  const head = src.slice(start, at);
  const m = /^\s*let\s+(?:mut\s+)?(\w+)/.exec(head) ?? /\b(\w+)\s*\.\s*extend\s*\([\w\s.&()]*$/.exec(head);
  if (!m) return false;
  const next = src.slice(at).search(/\bfn\b/);
  const rest = src.slice(at, next < 0 ? src.length : at + next);
  return new RegExp(`\\b${m[1]}\\s*\\.\\s*sort\\w*\\s*\\(`).test(rest);
}

/** Blank every `#[cfg(test)]` item in already-`blanked` source `src`, keeping newlines so
 * line numbers are unchanged. */
export function blankCfgTests(src) {
  const out = src.split("");
  const attr = /#\[\s*cfg\s*\(\s*test\s*\)\s*\]/g;
  let m;
  while ((m = attr.exec(src))) {
    let i = m.index + m[0].length;
    let depth = 0;
    let opened = false;
    for (; i < src.length; i++) {
      const ch = src[i];
      if (ch === "{") (depth++, (opened = true));
      else if (ch === "}" && --depth <= 0 && opened) break;
      else if (ch === ";" && !opened) break;
    }
    const end = Math.min(src.length, i + 1);
    for (let k = m.index; k < end; k++) if (out[k] !== "\n") out[k] = " ";
    attr.lastIndex = end;
  }
  return out.join("");
}

/** Every finding of `root`, sorted by file and line, and the number of files read. */
export function scan(root = REPO_ROOT) {
  const files = trackedFiles(root).filter((f) => f.endsWith(".rs"));
  const inCrateSrc = (f) => CRATES.some((c) => f.startsWith(c) && f.slice(c.length).startsWith("src/"));
  const floatScope = (f) =>
    FLY_GENERATION.includes(f) ||
    FLY_GENERATION_DIRS.some((d) => f.startsWith(d)) ||
    (FLOAT_CRATES.some((c) => f.startsWith(c)) && !FLOAT_EXEMPT.some((e) => f === e || (e.endsWith("/") && f.startsWith(e))));
  const crateOf = (f) => CRATES.find((c) => f.startsWith(c));
  const crateSrc = new Map(
    files.filter(inCrateSrc).map((f) => [f, blankCfgTests(blanked(readFileSync(resolve(root, f), "utf8")))]),
  );
  // `type` aliases of a `RandomState` map or set, across the scanned crates.
  const aliases = [];
  for (const src of crateSrc.values()) {
    for (const m of src.matchAll(/\btype\s+(\w+)\s*(?:<[^=;]*>)?\s*=\s*/g)) {
      if (onRandomState(itemAt(src, m.index + m[0].length), [])) aliases.push(m[1]);
    }
  }
  // Per crate, each name declared outside a `let`: whether every such declaration of it is a
  // `RandomState` map or set.
  const fields = new Map();
  for (const [f, src] of crateSrc) {
    const names = fields.get(crateOf(f)) ?? new Map();
    fields.set(crateOf(f), names);
    for (const d of declarations(src, aliases)) {
      if (!d.local) names.set(d.name, (names.get(d.name) ?? true) && d.random);
    }
  }
  const findings = [];
  let read = 0;
  for (const file of files) {
    const crate = inCrateSrc(file);
    const floats = floatScope(file);
    if (!crate && !floats) continue;
    read++;
    const text = readFileSync(resolve(root, file), "utf8");
    const src = crateSrc.get(file) ?? blankCfgTests(blanked(text));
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
      const decls = declarations(src, aliases);
      for (const m of src.matchAll(HASH_ITER)) {
        const [whole, dot, name, method] = m;
        const at = m.index + (dot?.length ?? 0);
        const random = dot
          ? fields.get(crateOf(file)).get(name) === true
          : (decls.findLast((d) => d.name === name && d.at < at) ?? decls.find((d) => d.name === name))?.random;
        if (!random) continue;
        if (ORDER_FREE.has(lastCall(src, m.index + whole.length, method))) continue;
        if (sortedAfter(src, at)) continue;
        const line = lineOf(src, at);
        const stmt = lineOf(src, Math.max(src.lastIndexOf(";", at), src.lastIndexOf("{", at), src.lastIndexOf("}", at)) + 1);
        const firstCode = lines.findIndex((l, k) => k + 1 >= stmt && l.trim() && !l.trim().startsWith("//")) + 1;
        if (HASH_MARKER.test(commentAbove(lines, line)) || HASH_MARKER.test(commentAbove(lines, firstCode || line))) continue;
        add(at, `\`.${method}()\` over \`${name}\`, a RandomState map or set: its order differs per process`);
      }
    }
    if (floats) {
      for (const m of src.matchAll(FLOAT_WORD)) add(m.index, `floating point \`${m[0]}\``);
      for (const m of src.matchAll(FLOAT_LITERAL)) add(m.index, `a float literal \`${m[0]}\``);
    }
    for (const m of src.matchAll(MUL_ADD)) add(m.index, "non-deterministic FMA `mul_add`");
    for (const m of src.matchAll(FLOAT_MINMAX)) {
      add(m.index, `signed-zero-ambiguous float min/max \`${m[0].trim()}\``);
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
  console.log(
    `determinism: ${read} files read, no spawn without its marker, no environment read, no RandomState order, no float`,
  );
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
