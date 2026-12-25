#!/usr/bin/env node
// The identifiers are spelled American (owner, 2026-12-03; Plan 0125's amendment): `color`,
// `center`, `meter`, `gray`, `neighbor`, `normalize`. Prose (comments, rustdoc sentences,
// docs/) keeps its spelling and is never read here.
//
//   node scripts/check-spelling.mjs [root]            every identifier, crates/ and apps/
//   node scripts/check-spelling.mjs --public [root]   the public identifiers of crates/*/src
//   node scripts/check-spelling.mjs --self-test       assert the seeded fixtures' findings
//
// With no flag (the wide check, which CI runs) it reads every `.rs` and `.wgsl` under `crates/`
// and `apps/` and names:
//   - every identifier token outside comments and strings, private ones and locals included;
//   - every string literal that is a whole flag (`"--x-y"`), a dotted settings path
//     (`"a.b_c"`) or a single word (`"x_y"`); a sentence string is prose and is not read;
//   - every path under `crates/` and `apps/` whose file or directory name has a British word.
//
// `--public` reads every `.rs` under a `crates/<crate>/src/` directory, with comments, strings
// and char literals blanked by a lexer (so prose never matches), and names:
//   - every `pub` item: fn, struct, enum, trait, type, const, static, union, mod, and the new
//     name of a `pub use ... as`;
//   - every `pub` field;
//   - every variant of a `pub enum`, and every fn, const and type of a `pub trait`.
// `pub(crate)`, `pub(super)` and `pub(in ...)` are not public. A bare `pub` is read as public
// wherever it sits: `svet-render` denies `unreachable_pub`, so there it is reachable from
// outside the crate; elsewhere a `pub` item of a private module is read too, the stricter side.
//
// An identifier is split into words at `_` and at case changes (`MaterialColour` is `material`
// and `colour`), and a word the WORDS table matches is a finding:
//   `<file>:<line> -> <identifier>: <british> -> <american>`
// Exit 0 = no finding; exit 1 = one line a finding; exit 2 = a usage error.
//
// A term kept on purpose (an external crate's name, a word the table matches by accident) is a
// row of `scripts/spelling-allow.txt`: the term first, then its reason. A term is a whole
// identifier or one word; either form silences the findings it names. A root other than this
// repository reads `<root>/spelling-allow.txt`, and scripts/fixtures/spelling holds the seeded
// trees (scripts/fixtures/README.md lists their expected findings, which `--self-test` asserts).
// Files come from `git ls-files` (the tracked and the untracked-but-not-ignored), and the
// seeded trees are skipped by path unless one is the root.

import { readFileSync, existsSync } from "node:fs";
import { dirname, resolve, join, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";

const SCRIPT = fileURLToPath(import.meta.url);
const REPO_ROOT = resolve(dirname(SCRIPT), "..");
const SEEDED = resolve(REPO_ROOT, "scripts", "fixtures");
const FIXTURES = resolve(SEEDED, "spelling");

// --- the words ---------------------------------------------------------------

/** Stems whose British `-ise`, `-ised`, `-isation` forms are `-ize`, `-ized`, `-ization`. */
const ISE_STEMS = [
  "amort", "anonym", "author", "canonical", "capital", "categor", "central", "character",
  "civil", "colon", "custom", "deserial", "digit", "discret", "emphas", "equal", "final", "general",
  "global", "harmon", "homogen", "initial", "legal", "linear", "local", "material",
  "maxim", "memor", "minim", "mobil", "neutral", "normal", "optim", "organ", "parallel",
  "parameter", "personal", "polar", "priorit", "quant", "random", "raster", "real", "recogn",
  "regular", "sanit", "serial", "spatial", "special", "stabil", "standard", "summar", "symbol",
  "synchron", "synthes", "token", "util", "vector", "visual",
];
const ISE_ENDS = "(e|es|ed|er|ers|ing|ation|ations|able)";

/** British word patterns (on the lower-cased word) and their American replacement. */
const WORDS = [
  [/^(.*)colour(.*)$/, "$1color$2"],
  [/^(.*)centre(s?)$/, "$1center$2"],
  [/^(.*)centred$/, "$1centered"],
  [/^(.*)centring$/, "$1centering"],
  [/^(.*)metre(s?)$/, "$1meter$2"],
  [/^grey(.*)$/, "gray$1"],
  [/^neighbour(.*)$/, "neighbor$1"],
  [/^(behavi|hon|fav|flav|harb|arm|lab|rum|vap|od)our(.*)$/, "$1or$2"],
  [/^storey$/, "story"],
  [/^storeys$/, "stories"],
  [/^(fib|lit|theat|calib|sab|lust)re(s?)$/, "$1er$2"],
  [/^(defen|offen|preten)ce(s?)$/, "$1se$2"],
  [/^licence(s?)$/, "license$1"],
  [/^(catalog|analog)ue(s?)$/, "$1$2"],
  [
    /^(travel|model|label|cancel|signal|level|fuel|total|channel|tunnel|marshal|dial|quarrel|shovel|jewel)l(ed|ing|er|ers)$/,
    "$1$2",
  ],
  [/^programme(s?)$/, "program$1"],
  [/^analys(e|ed|es|ing|er|ers)$/, "analyz$1"],
  [/^paralys(e|ed|es|ing)$/, "paralyz$1"],
  [new RegExp(`^(${ISE_STEMS.join("|")})is${ISE_ENDS}$`), "$1iz$2"],
  [/^aluminium$/, "aluminum"],
  [/^tyre(s?)$/, "tire$1"],
  [/^manoeuvre(s?)$/, "maneuver$1"],
  [/^judgement(s?)$/, "judgment$1"],
  [/^ageing$/, "aging"],
  [/^artefact(s?)$/, "artifact$1"],
];

/** The American form of a lower-cased British `word`, or null when the table has no match. */
export function american(word) {
  for (const [re, to] of WORDS) if (re.test(word)) return word.replace(re, to);
  return null;
}

/** The words of an identifier: split at `_` and at case changes, lower-cased. */
export function words(ident) {
  return ident
    .replace(/^r#/, "")
    .split("_")
    .flatMap((part) => part.match(/[A-Z]+(?![a-z])|[A-Z]?[a-z]+|[0-9]+/g) ?? [])
    .map((w) => w.toLowerCase());
}

/** Each British word of `ident` with its American form, as `[british, american]` pairs. */
export function britishWords(ident) {
  const out = [];
  for (const w of words(ident)) {
    const a = american(w);
    if (a !== null && a !== w) out.push([w, a]);
  }
  return out;
}

// --- the lexer ---------------------------------------------------------------

/**
 * `src` with every comment, string, byte string, raw string and char literal replaced by
 * spaces, newlines kept, so a line number and a column in the result are the source's.
 * Block comments nest, as Rust's do; a lifetime (`'a`) is code, a char (`'a'`) is not.
 */
export function blank(src) {
  return lex(src).code;
}

/** `blank`'s result as `code`, and every string literal's offset and content as `strings`. */
export function lex(src) {
  const strings = [];
  const parts = [];
  let keep = 0;
  const n = src.length;
  const isWordChar = (cc) =>
    (cc >= 65 && cc <= 90) || (cc >= 97 && cc <= 122) || (cc >= 48 && cc <= 57) || cc === 95;
  const wipe = (from, to) => {
    if (from > keep) parts.push(src.slice(keep, from));
    const end = Math.min(to, n);
    let pos = from;
    while (pos < end) {
      const nl = src.indexOf("\n", pos);
      if (nl < 0 || nl >= end) {
        parts.push(" ".repeat(end - pos));
        break;
      }
      if (nl > pos) parts.push(" ".repeat(nl - pos));
      parts.push("\n");
      pos = nl + 1;
    }
    keep = end;
  };
  let i = 0;
  while (i < n) {
    const cc = src.charCodeAt(i);
    if (cc === 47) {
      // '/'
      const d = src.charCodeAt(i + 1);
      if (d === 47) {
        const nl = src.indexOf("\n", i + 2);
        const j = nl < 0 ? n : nl;
        wipe(i, j);
        i = j;
        continue;
      }
      if (d === 42) {
        let depth = 1;
        let j = i + 2;
        while (j < n && depth > 0) {
          const a = src.charCodeAt(j);
          const b = src.charCodeAt(j + 1);
          if (a === 47 && b === 42) {
            depth++;
            j += 2;
          } else if (a === 42 && b === 47) {
            depth--;
            j += 2;
          } else j++;
        }
        wipe(i, j);
        i = j;
        continue;
      }
    } else if ((cc === 114 || cc === 98) && (i === 0 || !isWordChar(src.charCodeAt(i - 1)))) {
      // r"..", r#".."#, br"..", b"..", b'.'
      const d = src.charCodeAt(i + 1);
      if (cc === 98 && (d === 34 || d === 39)) {
        i++;
        continue;
      }
      if (d === 34 || d === 35 || (cc === 98 && d === 114)) {
        let k = cc === 98 ? i + 2 : i + 1;
        const hashStart = k;
        while (k < n && src.charCodeAt(k) === 35) k++;
        if (k < n && src.charCodeAt(k) === 34) {
          const hashes = k - hashStart;
          const close = hashes === 0 ? '"' : `"${"#".repeat(hashes)}`;
          const start = k + 1;
          const end = src.indexOf(close, start);
          const j = end < 0 ? n : end + close.length;
          strings.push({ at: i, text: src.slice(start, end < 0 ? n : end) });
          wipe(i, j);
          i = j;
          continue;
        }
      }
    } else if (cc === 34) {
      // '"'
      let j = i + 1;
      while (j < n) {
        const ch = src.charCodeAt(j);
        if (ch === 34) break;
        j += ch === 92 ? 2 : 1;
      }
      strings.push({ at: i, text: src.slice(i + 1, j) });
      wipe(i, j + 1);
      i = j + 1;
      continue;
    } else if (cc === 39) {
      // '\'' — char literal: an escape, or one code point, then a closing quote.
      const d = src.charCodeAt(i + 1);
      if (d === 92 || src.charCodeAt(i + 2) === 39 || d > 127) {
        const m = /^'(\\(x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|.)|[^\\'\n])'/u.exec(src.slice(i, i + 16));
        if (m) {
          wipe(i, i + m[0].length);
          i += m[0].length;
          continue;
        }
      }
    }
    i++;
  }
  if (keep < n) parts.push(src.slice(keep));
  return { code: parts.join(""), strings };
}

// --- the public names ----------------------------------------------------------

const ITEM =
  /\bpub\s+(?:(?:const|async|unsafe|default|extern\s*)\s+)*(fn|struct|enum|trait|type|const|static|union|mod)\s+(r#)?([A-Za-z_][A-Za-z0-9_]*)/g;
const USE_AS = /\bpub\s+use\b[^;]*;/g;
const FIELD = /(?:^|[{,(])\s*pub\s+(r#)?([A-Za-z_][A-Za-z0-9_]*)\s*:(?!:)/gm;

/** The line of offset `at` in `text`, 1-based. */
function lineOf(text, at) {
  let line = 1;
  for (let k = 0; k < at; k++) if (text.charCodeAt(k) === 10) line++;
  return line;
}

/** The offset just past the `{ ... }` body that opens at `open`, braces balanced. */
function bodyEnd(code, open) {
  let depth = 0;
  for (let k = open; k < code.length; k++) {
    if (code[k] === "{") depth++;
    else if (code[k] === "}" && --depth === 0) return k + 1;
  }
  return code.length;
}

/** The variants of the enum whose body is `code[open..end)`: each name at depth 1. */
function variants(code, open, end) {
  const out = [];
  let brace = 0;
  let paren = 0;
  let expect = true;
  for (let k = open; k < end; k++) {
    const c = code[k];
    if (c === "{") {
      brace++;
      if (brace === 1) expect = true;
      continue;
    }
    if (c === "}") brace--;
    else if (c === "(" || c === "[") paren++;
    else if (c === ")" || c === "]") paren--;
    else if (c === "," && brace === 1 && paren === 0) expect = true;
    else if (c === "#" && brace === 1 && paren === 0) {
      // An attribute: skip its brackets whole.
      let depth = 0;
      let j = k + 1;
      for (; j < end; j++) {
        if (code[j] === "[") depth++;
        else if (code[j] === "]" && --depth === 0) break;
      }
      k = j;
    } else if (expect && brace === 1 && paren === 0 && /[A-Za-z_]/.test(c)) {
      const m = /^(r#)?[A-Za-z_][A-Za-z0-9_]*/.exec(code.slice(k, k + 200));
      out.push({ name: m[0].replace(/^r#/, ""), at: k });
      k += m[0].length - 1;
      expect = false;
    }
  }
  return out;
}

/** The fns, consts and types declared at depth 1 of the trait body `code[open..end)`. */
function traitItems(code, open, end) {
  const out = [];
  const body = code.slice(open, end);
  const re = /\b(fn|const|type)\s+([A-Za-z_][A-Za-z0-9_]*)/g;
  for (const m of body.matchAll(re)) {
    let depth = 0;
    for (let k = 0; k < m.index; k++) {
      if (body[k] === "{") depth++;
      else if (body[k] === "}") depth--;
    }
    if (depth === 1) out.push({ name: m[2], at: open + m.index + m[0].length - m[2].length });
  }
  return out;
}

/** Every public identifier of the Rust source `src`, as `{ name, line }`. */
export function publicNames(src) {
  const code = blank(src);
  const found = [];
  const add = (name, at) => found.push({ name, line: lineOf(code, at) });
  for (const m of code.matchAll(ITEM)) {
    const at = m.index + m[0].length - m[3].length;
    add(m[3], at);
    if (m[1] === "enum" || m[1] === "trait") {
      const open = code.indexOf("{", at);
      const semi = code.indexOf(";", at);
      if (open < 0 || (semi >= 0 && semi < open)) continue;
      const end = bodyEnd(code, open);
      const inner = m[1] === "enum" ? variants(code, open, end) : traitItems(code, open, end);
      for (const v of inner) add(v.name, v.at);
    }
  }
  for (const m of code.matchAll(USE_AS)) {
    for (const r of m[0].matchAll(/\bas\s+([A-Za-z_][A-Za-z0-9_]*)/g)) {
      if (r[1] !== "_") add(r[1], m.index + r.index + r[0].length - r[1].length);
    }
  }
  for (const m of code.matchAll(FIELD)) {
    add(m[2], m.index + m[0].length - 1 - m[2].length);
  }
  return found;
}

// --- the wide names ------------------------------------------------------------

const FLAG = /^--[A-Za-z0-9][A-Za-z0-9-]*$/;
const DOTTED = /^[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z_][A-Za-z0-9_]*)+$/;
const WORD = /^[A-Za-z_][A-Za-z0-9_]*$/;

function machineStringsFrom(strings, lines) {
  const found = [];
  for (const { at, text } of strings) {
    let parts = [];
    if (FLAG.test(text)) parts = [text.slice(2).replace(/-/g, "_")];
    else if (DOTTED.test(text)) parts = text.split(".");
    else if (WORD.test(text)) parts = [text];
    for (const p of parts) found.push({ name: p, line: lines(at), shown: `"${text}"` });
  }
  return found;
}

/**
 * The string literals of `src` whose content is a whole flag, a dotted path or one word, as
 * `{ name, line }` (a flag's and a path's parts each a name). Raw strings are read whole.
 */
export function machineStrings(src) {
  return machineStringsFrom(lex(src).strings, lineIndex(src));
}

/** A function from an offset of `text` to its 1-based line, by binary search. */
function lineIndex(text) {
  const starts = [0];
  for (let k = 0; k < text.length; k++) if (text.charCodeAt(k) === 10) starts.push(k + 1);
  return (at) => {
    let lo = 0;
    let hi = starts.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (starts[mid] <= at) lo = mid;
      else hi = mid - 1;
    }
    return lo + 1;
  };
}

function identifiersFrom(code, lines) {
  const found = [];
  for (const m of code.matchAll(/(?<![A-Za-z0-9_])(r#)?[A-Za-z_][A-Za-z0-9_]*/g)) {
    // A number's suffix (`1.5f32`, `0x1e`) is not an identifier: the lookbehind keeps it out.
    found.push({ name: m[0].replace(/^r#/, ""), line: lines(m.index) });
  }
  return found;
}

/** Every identifier token of `src` outside comments and strings, as `{ name, line }`. */
export function identifiers(src) {
  const code = blank(src);
  return identifiersFrom(code, lineIndex(code));
}

/** Every finding of the wide check for the tree under `root`, one line each. */
export function checkWide(root) {
  const allow = allowed(root);
  const britishCache = new Map();
  const cachedBritish = (name) => {
    let hits = britishCache.get(name);
    if (hits === undefined) {
      hits = britishWords(name).filter(([w]) => !allow.has(w));
      britishCache.set(name, hits);
    }
    return hits;
  };
  const findings = [];
  const flag = (file, line, shown, name) => {
    if (allow.has(name) || allow.has(shown)) return;
    const hits = cachedBritish(name);
    if (hits.length === 0) return;
    const pairs = hits.map(([w, a]) => `${w} -> ${a}`).join(", ");
    findings.push(`${file}:${line} -> ${shown}: ${pairs}`);
  };
  for (const file of trackedFiles(root)) {
    if (!/^(crates|apps)\//.test(file)) continue;
    for (const part of file.split("/")) {
      const stem = part.replace(/\.[^.]*$/, "");
      if (cachedBritish(stem).length) flag(file, 0, part, stem);
    }
    if (!/\.(rs|wgsl)$/.test(file)) continue;
    const src = readFileSync(join(root, file), "utf8");
    const { code, strings } = lex(src);
    const lines = lineIndex(code);
    const seen = new Set();
    for (const { name, line } of identifiersFrom(code, lines)) {
      if (allow.has(name) || cachedBritish(name).length === 0) continue;
      const key = `${line} ${name} ${name}`;
      if (seen.has(key)) continue;
      seen.add(key);
      flag(file, line, name, name);
    }
    for (const { name, line, shown } of machineStringsFrom(strings, lines)) {
      if (allow.has(name) || allow.has(shown) || cachedBritish(name).length === 0) continue;
      const key = `${line} ${shown} ${name}`;
      if (seen.has(key)) continue;
      seen.add(key);
      flag(file, line, shown, name);
    }
  }
  return findings;
}

// --- the check -----------------------------------------------------------------

/** The allow-list's terms for `root`, each a whole identifier or one lower-cased word. */
function allowed(root) {
  const file =
    resolve(root) === REPO_ROOT
      ? join(REPO_ROOT, "scripts", "spelling-allow.txt")
      : join(root, "spelling-allow.txt");
  const terms = new Set();
  if (!existsSync(file)) return terms;
  for (const raw of readFileSync(file, "utf8").split("\n")) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const [term, ...reason] = line.split(/\s+/);
    if (reason.length === 0) throw new Error(`${file}: the row for ${term} gives no reason`);
    terms.add(term);
  }
  return terms;
}

/** Every file of `root` git knows (tracked, or untracked and not ignored), sorted. */
function trackedFiles(root) {
  const out = execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], {
    cwd: root,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
    maxBuffer: 64 * 1024 * 1024,
  });
  const rootAbs = resolve(root);
  const inSeeded = (abs) =>
    !(rootAbs === SEEDED || rootAbs.startsWith(SEEDED + sep)) && abs.startsWith(SEEDED + sep);
  const seen = new Set();
  for (const p of out.split("\0")) {
    if (!p) continue;
    const abs = resolve(rootAbs, p);
    if (inSeeded(abs) || !existsSync(abs)) continue;
    seen.add(p);
  }
  return [...seen].sort();
}

/** The `.rs` files under a crate's `src/` in `root`, relative paths, sorted. */
function sourceFiles(root) {
  return trackedFiles(root).filter((p) => /^crates\/[^/]+\/src\/.*\.rs$/.test(p));
}

/** Every finding of `--public` for the tree under `root`, one line each. */
export function checkPublic(root) {
  const allow = allowed(root);
  const findings = [];
  for (const file of sourceFiles(root)) {
    const src = readFileSync(join(root, file), "utf8");
    for (const { name, line } of publicNames(src)) {
      if (allow.has(name)) continue;
      const hits = britishWords(name).filter(([w]) => !allow.has(w));
      if (hits.length === 0) continue;
      const pairs = hits.map(([w, a]) => `${w} -> ${a}`).join(", ");
      findings.push(`${file}:${line} -> ${name}: ${pairs}`);
    }
  }
  return findings;
}

// --- self-test ---------------------------------------------------------------
//
// Each seeded tree's findings, pinned whole: a rule that stopped biting shows as a missing
// line, a reader that started reading prose or a private name as an extra one.
const EXPECTED = {
  "public-struct": ["crates/seeded/src/lib.rs:6 -> FooColour: colour -> color"],
  "public-field": ["crates/seeded/src/lib.rs:7 -> centre: centre -> center"],
  "public-variant": ["crates/seeded/src/lib.rs:8 -> Grey: grey -> gray"],
  "public-fn": ["crates/seeded/src/lib.rs:6 -> colonise: colonise -> colonize"],
  allowed: [],
};

/** The wide check's seeded trees and their findings. */
const EXPECTED_WIDE = {
  "wide-local": ["crates/seeded/src/lib.rs:5 -> colour_sum: colour -> color"],
  "wide-wgsl": ["crates/seeded/src/shaders/seeded.wgsl:4 -> GREY_LEVEL: grey -> gray"],
  "wide-flag": ['apps/seeded/src/main.rs:6 -> "--colour-x": colour -> color'],
  "wide-type": ["crates/seeded/src/lib.rs:5 -> Spatialiser: spatialiser -> spatializer"],
  "wide-prose": [],
  allowed: [],
};

function selfTest() {
  let ok = true;
  const runs = [
    ...Object.entries(EXPECTED).map(([t, w]) => ["--public", t, w, checkPublic]),
    ...Object.entries(EXPECTED_WIDE).map(([t, w]) => ["wide", t, w, checkWide]),
  ];
  for (const [mode, tree, want, check] of runs) {
    const got = check(join(FIXTURES, tree));
    const same = got.length === want.length && want.every((w, k) => got[k] === w);
    console.log(`${same ? "ok  " : "FAIL"} ${mode} ${tree}: ${JSON.stringify(got)}`);
    if (!same) {
      console.log(`     want ${JSON.stringify(want)}`);
      ok = false;
    }
  }
  process.exit(ok ? 0 : 1);
}

// --- main --------------------------------------------------------------------

if (resolve(process.argv[1] ?? "") === SCRIPT) {
  const args = process.argv.slice(2);
  if (args.includes("--self-test")) selfTest();
  else if (args.includes("--public")) {
    const root = resolve(args.find((a) => !a.startsWith("--")) ?? REPO_ROOT);
    const findings = checkPublic(root);
    for (const f of findings) console.log(f);
    if (findings.length) console.error(`${findings.length} public identifier(s) spelled British`);
    process.exit(findings.length === 0 ? 0 : 1);
  } else if (args.every((a) => !a.startsWith("--"))) {
    const root = resolve(args[0] ?? REPO_ROOT);
    const findings = checkWide(root);
    for (const f of findings) console.log(f);
    if (findings.length) console.error(`${findings.length} identifier(s) spelled British`);
    process.exit(findings.length === 0 ? 0 : 1);
  } else {
    console.error("usage: node scripts/check-spelling.mjs [--public] [root] | --self-test");
    process.exit(2);
  }
}
