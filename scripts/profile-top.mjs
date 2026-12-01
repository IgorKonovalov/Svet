#!/usr/bin/env node
// Rank a frame profiler dump's scopes, or diff two dumps.
//
// `flythrough --features profiler -- --profiler-dump DIR` writes DIR/trace.json (every scope,
// for Perfetto) and DIR/tree.txt (the engine view: wgpu's scopes folded into their callers,
// one row per scope path with calls, total, self and max ms over the dumped frames and the
// per-frame self p50 and p99). This script reads tree.txt only, never the trace (hundreds of
// MB on a streamed scene), and prints:
//   - the hot list: the scope paths by self total, largest first, as tree.txt's own list;
//   - with --against DIR2, the change per scope path of the per-frame self p50, DIR2 less DIR
//     (DIR the base, DIR2 the change: a fix that halves a scope reads negative), largest
//     change first; a path missing from one dump counts 0 there.
//
// Usage:  node scripts/profile-top.mjs DIR [--against DIR2] [--top n] [--thread name]
//   --top n        rows printed (default 25)
//   --thread name  only the scopes of that thread (tree.txt's `thread NAME` lines)
// Exit 0 = printed. Exit 2 = bad arguments or a missing or unreadable tree.txt.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

// A tree row: calls, total, self, max, self p50, self p99, two spaces, the indent (two
// spaces a depth) and the scope's name.
const ROW = /^\s*(\d+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)  ( *)(\S.*)$/;

/** tree.txt's text as `{frames, rows}`; a row is `{thread, path, calls, totalMs, selfMs,
 * maxMs, p50, p99}` with `path` the names from the thread's outermost scope, " / " joined. */
export function parseTree(text) {
  const head = /^profiler tree: (\d+) frames/.exec(text);
  if (!head) throw new Error("not a profiler tree.txt (no `profiler tree:` header)");
  const frames = Number(head[1]);
  const rows = [];
  let thread = null;
  let stack = [];
  for (const line of text.split("\n")) {
    if (line.startsWith("hot list:")) break;
    if (line.startsWith("thread ")) {
      thread = line.slice("thread ".length);
      stack = [];
      continue;
    }
    const m = ROW.exec(line);
    if (!m || thread === null) continue;
    const depth = m[7].length / 2;
    stack.length = depth;
    stack.push(m[8]);
    rows.push({
      thread,
      path: stack.join(" / "),
      calls: Number(m[1]),
      totalMs: Number(m[2]),
      selfMs: Number(m[3]),
      maxMs: Number(m[4]),
      p50: Number(m[5]),
      p99: Number(m[6]),
    });
  }
  return { frames, rows };
}

const key = (r) => `[${r.thread}] ${r.path}`;
const byThread = (thread) => (r) => thread === undefined || r.thread === thread;
const pad = (v, w, d) => v.toFixed(d).padStart(w);

/** The hot list's lines: the rows by self total, largest first (ties by name). */
export function hotList(tree, { top = 25, thread } = {}) {
  const rows = tree.rows
    .filter(byThread(thread))
    .sort((a, b) => b.selfMs - a.selfMs || key(a).localeCompare(key(b)))
    .slice(0, top);
  const perFrame = (r) => (tree.frames > 0 ? r.calls / tree.frames : 0);
  return [
    "     self_ms   self_p50   self_p99  calls/frame  scope",
    ...rows.map(
      (r) =>
        `${pad(r.selfMs, 12, 3)} ${pad(r.p50, 10, 3)} ${pad(r.p99, 10, 3)} ${pad(perFrame(r), 12, 2)}  ${key(r)}`,
    ),
  ];
}

/** The diff's lines: per scope path, the self p50 of `next` less `base`, largest change
 * first (ties by name). */
export function diff(base, next, { top = 25, thread } = {}) {
  const p50 = new Map();
  for (const r of base.rows.filter(byThread(thread))) p50.set(key(r), [r.p50, 0]);
  for (const r of next.rows.filter(byThread(thread))) {
    p50.set(key(r), [p50.get(key(r))?.[0] ?? 0, r.p50]);
  }
  const rows = [...p50]
    .map(([name, [a, b]]) => ({ name, a, b, d: b - a }))
    .sort((x, y) => Math.abs(y.d) - Math.abs(x.d) || x.name.localeCompare(y.name))
    .slice(0, top);
  return [
    "  delta_p50   base_p50    new_p50  scope",
    ...rows.map((r) => `${(r.d >= 0 ? "+" : "") + r.d.toFixed(3)}`.padStart(11) + ` ${pad(r.a, 10, 3)} ${pad(r.b, 10, 3)}  ${r.name}`),
  ];
}

function readTree(dir) {
  return parseTree(readFileSync(join(dir, "tree.txt"), "utf8"));
}

function main(argv) {
  let dir;
  let against;
  const opts = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--against") against = argv[++i];
    else if (a === "--top") opts.top = Number(argv[++i]);
    else if (a === "--thread") opts.thread = argv[++i];
    else if (!dir && !a.startsWith("--")) dir = a;
    else throw new Error(`unexpected argument ${a}`);
  }
  if (!dir) throw new Error("usage: profile-top.mjs DIR [--against DIR2] [--top n] [--thread name]");
  if (against === undefined && argv.includes("--against")) throw new Error("--against needs a DIR2");
  if (opts.top !== undefined && !(Number.isInteger(opts.top) && opts.top > 0)) {
    throw new Error("--top needs a positive integer");
  }
  const base = readTree(dir);
  if (against === undefined) {
    console.log(`profile-top: ${dir}, ${base.frames} frames`);
    for (const l of hotList(base, opts)) console.log(l);
  } else {
    const next = readTree(against);
    console.log(`profile-top: ${against} against ${dir}, ${next.frames} and ${base.frames} frames`);
    for (const l of diff(base, next, opts)) console.log(l);
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (e) {
    console.error(`profile-top: ${e.message}`);
    process.exit(2);
  }
}
