#!/usr/bin/env node
// Assert that the consumer guide quotes the engine's examples byte for byte, so the guide
// cannot drift from code that CI builds and runs.
//
// A quote is a marker line followed by a `rust` fence:
//
//   <!-- quoted from crates/<crate>/examples/<name>.rs, from its first use line -->
//   ```rust
//   ...the file from its first `use` line to its end...
//   ```
//
// Every such marker in docs/consumer-guide.md and README.md is checked: the fence must equal
// the file from its first line starting `use ` to its end. The guide must quote every example
// in EXAMPLES, and each of those holds fewer than MAX_CONSUMER_LINES lines of consumer code: the
// lines after its last top-level `use` line that are neither blank nor a `//` comment (the
// count `crates/svet-render/tests/one_frame.rs` makes for the render example).
//
// Usage:  node scripts/check-guide-examples.mjs           exit 0 clean, 1 with findings
//         node scripts/check-guide-examples.mjs --write   rewrites every quoted fence from
//                                                         its file, then checks
// A finding prints as `<doc>:<line> -> <what>`.

import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { dirname, resolve, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const GUIDE = "docs/consumer-guide.md";
const DOCS = [GUIDE, "README.md"];
export const MAX_CONSUMER_LINES = 60;
export const EXAMPLES = [
  "crates/svet-world/examples/edit_and_query.rs",
  "crates/svet-render/examples/one_frame.rs",
  "crates/svet-sim/examples/walk.rs",
  "crates/svet-audio/examples/knock.rs",
  "crates/svet-net/examples/solo_server.rs",
];

const MARKER = /^<!-- quoted from (\S+), from its first use line -->$/;

/** The example from its first `use` line to its end; `null` when it has none. */
export function fromFirstUse(source) {
  if (source.startsWith("use ")) return source;
  const at = source.indexOf("\nuse ");
  return at < 0 ? null : source.slice(at + 1);
}

/** Lines after the last top-level `use` line that are neither blank nor a `//` comment. */
export function consumerLines(source) {
  const lines = source.split("\n");
  let last = -1;
  lines.forEach((l, i) => {
    if (l.startsWith("use ")) last = i;
  });
  return lines
    .slice(last + 1)
    .map((l) => l.trim())
    .filter((l) => l !== "" && !l.startsWith("//")).length;
}

/**
 * The quotes in `doc`: `{ path, line, open, start, end }`, where `line` is the marker's line
 * (1-based), `start..end` the fence body's byte span, and `open` the fence's opening line.
 * A marker without a `rust` fence right after it has `start` null.
 */
export function quotes(doc) {
  const out = [];
  const lines = doc.split("\n");
  let offset = 0;
  for (let i = 0; i < lines.length; i++) {
    const m = MARKER.exec(lines[i]);
    const next = lines[i + 1] ?? "";
    if (m) {
      const fenceAt = offset + lines[i].length + 1;
      if (!/^```rust( \w+)*$/.test(next)) {
        out.push({ path: m[1], line: i + 1, open: next, start: null, end: null });
      } else {
        const start = fenceAt + next.length + 1;
        const close = doc.indexOf("\n```\n", start - 1);
        const end = close < 0 ? null : close + 1;
        out.push({ path: m[1], line: i + 1, open: next, start: end === null ? null : start, end });
      }
    }
    offset += lines[i].length + 1;
  }
  return out;
}

/** Findings for `doc` (named `name`) against `read(path)`, the example files' text. */
export function check(name, doc, read, required = []) {
  const findings = [];
  const found = quotes(doc);
  for (const q of found) {
    const source = read(q.path);
    if (source === null) {
      findings.push(`${name}:${q.line} -> quotes ${q.path}, which does not exist`);
    } else if (q.start === null) {
      findings.push(`${name}:${q.line} -> the marker for ${q.path} has no closed rust fence after it`);
    } else if (doc.slice(q.start, q.end) !== fromFirstUse(source)) {
      findings.push(
        `${name}:${q.line} -> the fence differs from ${q.path} from its first use line ` +
          `(node scripts/check-guide-examples.mjs --write rewrites it)`,
      );
    }
  }
  for (const path of required) {
    if (!found.some((q) => q.path === path)) findings.push(`${name} -> does not quote ${path}`);
    const source = read(path);
    if (source !== null) {
      const n = consumerLines(source);
      if (n >= MAX_CONSUMER_LINES) {
        findings.push(`${path} -> ${n} lines of consumer code, not under ${MAX_CONSUMER_LINES}`);
      }
    }
  }
  return findings;
}

/** `doc` with every quoted fence replaced by its file from the first use line. */
export function rewrite(doc, read) {
  let out = doc;
  for (const q of quotes(doc).reverse()) {
    const source = read(q.path);
    if (q.start === null || source === null || fromFirstUse(source) === null) continue;
    out = out.slice(0, q.start) + fromFirstUse(source) + out.slice(q.end);
  }
  return out;
}

function main() {
  const read = (p) => (existsSync(join(ROOT, p)) ? readFileSync(join(ROOT, p), "utf8") : null);
  const findings = [];
  let count = 0;
  for (const name of DOCS) {
    let doc = read(name);
    if (doc === null) {
      findings.push(`${name} -> missing`);
      continue;
    }
    if (process.argv.includes("--write")) {
      const next = rewrite(doc, read);
      if (next !== doc) writeFileSync(join(ROOT, name), next);
      doc = next;
    }
    count += quotes(doc).length;
    findings.push(...check(name, doc, read, name === GUIDE ? EXAMPLES : []));
  }
  for (const f of findings) console.log(f);
  console.log(`${count} quotes in ${DOCS.length} files, ${findings.length} findings`);
  process.exit(findings.length === 0 ? 0 : 1);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
