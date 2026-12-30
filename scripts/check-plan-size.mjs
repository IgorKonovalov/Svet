#!/usr/bin/env node
// Assert that a plan stays a plan: its `## Implementation log` a log, not a readings dump, and
// the active plan as a whole short enough to be read.
//
// Readings, attempts and resume notes belong in docs/plans/logs/NNNN.md; the plan body keeps
// one row per phase and the close block. Nothing in a markdown file stops the log from
// growing back (Plan 0054's reached a thousand lines, and every fresh agent read it), so this
// gate does: for every plan numbered 0055 or higher, under docs/plans/ or docs/plans/done/,
// the `## Implementation log` section (to the next `## ` heading or the end of file) is at
// most LOG_CAP lines and holds no `### Resume notes` heading.
//
// The active plans (docs/plans/NNNN-*.md, not done/) are also measured whole, because every
// agent that starts or closes a plan reads it in full (docs/reviews/2026-12-04-verbosity-docs.md):
//   - the file is at most PLAN_CAP lines;
//   - the status line (`> **Status:** ...` and the `> ` lines that continue it, up to the next
//     `> **Field:**` or a line without `>`) is at most STATUS_CAP words: a status and a date,
//     not the drafting story;
//   - a phase's `**What:**` paragraph (to the next bullet, `**Field:**` or blank line) over
//     WHAT_CAP words is a warning only, never a finding: the owner reads two plans written to
//     the three-sentence rule before deciding on a gate (2026-12-04).
// The plan and status caps warn until FAIL_FROM and fail from that date on, so the plans
// over them today are cut in that week rather than in the commit that adds the gate.
//
// Usage:  node scripts/check-plan-size.mjs [root] [--today YYYY-MM-DD] [--all]
// By default, skips `docs/plans/done/` files unless `--all` is passed, `root` is a seeded
// fixture, or a `done/` file appears in `git status --porcelain` or `HEAD~1..HEAD`.
// Exit 0 = no finding; warnings, if any, are printed as `warning: <file> -> ...` (the What
// paragraphs over the cap one line per plan, naming each one's line and words). Exit 1 = one
// line per finding:
//   <file> -> Implementation log is N lines, cap LOG_CAP: move readings to docs/plans/logs/
//   <file>:<line> -> resume notes in the plan body: they go to docs/plans/logs/NNNN.md
//   <file> -> N lines, over the active plan cap of PLAN_CAP: cut it or close it
//   <file>:<line> -> status line is N words, cap STATUS_CAP: a status and a date
// The optional `root` scans another tree; scripts/fixtures/plan-size is the seeded one, and
// scripts/fixtures/README.md names its expected findings. Fixture trees are skipped by path
// on an ordinary run. `--today` stands in for the date (the self-test reads both sides of
// FAIL_FROM); scripts/check-plan-size.test.mjs asserts the fixture's findings and warnings.

import { existsSync, readFileSync } from "node:fs";
import { dirname, resolve, sep, basename } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";

export const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SEEDED = resolve(REPO_ROOT, "scripts", "fixtures");
const LOG_CAP = 150;
const FIRST_PLAN = 55;
export const PLAN_CAP = 800;
export const STATUS_CAP = 40;
export const WHAT_CAP = 60;
export const FAIL_FROM = "2026-12-11";

const words = (text) => text.split(/\s+/).filter(Boolean).length;

/** Today as `YYYY-MM-DD` in local time. */
export function localDate(d = new Date()) {
  const p = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

function touchedDonePlans(root) {
  const touched = new Set();
  try {
    const status = execFileSync("git", ["status", "--porcelain", "-z", "--", "docs/plans/done/"], {
      cwd: root,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    });
    const parts = status.split("\0").filter(Boolean);
    for (let i = 0; i < parts.length; i++) {
      const entry = parts[i];
      const xy = entry.slice(0, 2);
      const p = entry.slice(3);
      if (/^docs\/plans\/done\/\d{4}-[^/]+\.md$/.test(p)) touched.add(p);
      if (xy.startsWith("R") || xy.startsWith("C")) i++; // skip old path in porcelain -z
    }
  } catch {
    // ignore
  }
  try {
    const headDiff = execFileSync(
      "git",
      ["diff", "--name-only", "HEAD~1", "HEAD", "--", "docs/plans/done/"],
      { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] },
    );
    for (const p of headDiff.split("\n").filter(Boolean)) {
      if (/^docs\/plans\/done\/\d{4}-[^/]+\.md$/.test(p)) touched.add(p);
    }
  } catch {
    // single-commit repo or shallow clone without HEAD~1
  }
  return touched;
}

function planFiles(root, { all = false } = {}) {
  const rootIsSeeded = root === SEEDED || root.startsWith(SEEDED + sep);
  const scanAllDone = all || rootIsSeeded;
  const touchedDone = scanAllDone ? null : touchedDonePlans(root);
  return execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], {
    cwd: root,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
    maxBuffer: 64 * 1024 * 1024,
  })
    .split("\0")
    .filter((p) => p && /^docs\/plans\/(done\/)?\d{4}-[^/]+\.md$/.test(p))
    .filter((p) => {
      if (!scanAllDone && p.startsWith("docs/plans/done/") && !touchedDone.has(p)) return false;
      const abs = resolve(root, p);
      if (!existsSync(abs)) return false;
      return rootIsSeeded || !abs.startsWith(SEEDED + sep);
    })
    .sort();
}

/** The status line's words and its line number, or null for a plan with none. */
export function statusWords(lines) {
  const start = lines.findIndex((l) => /^>\s*\*\*Status:\*\*/.test(l));
  if (start < 0) return null;
  let text = lines[start].replace(/^>\s*\*\*Status:\*\*/, "");
  for (let i = start + 1; i < lines.length; i++) {
    const l = lines[i];
    if (!/^>/.test(l) || /^>\s*$/.test(l) || /^>\s*\*\*[^*]+:\*\*/.test(l)) break;
    text += " " + l.replace(/^>\s*/, "");
  }
  return { line: start + 1, words: words(text) };
}

/** Each `**What:**` paragraph's line number and words. */
export function whatParagraphs(lines) {
  const out = [];
  for (let i = 0; i < lines.length; i++) {
    const m = lines[i].match(/^\s*(?:[-*]\s+)?\*\*What:\*\*(.*)$/);
    if (!m) continue;
    let text = m[1];
    for (let j = i + 1; j < lines.length; j++) {
      const l = lines[j];
      if (!l.trim() || /^\s*[-*]\s/.test(l) || /^\s*\*\*[^*]+:\*\*/.test(l) || /^#/.test(l)) break;
      text += " " + l;
    }
    out.push({ line: i + 1, words: words(text) });
  }
  return out;
}

/** The findings and warnings of `root` on `today`. */
export function check(root = REPO_ROOT, today = localDate(), { all = false } = {}) {
  const failing = today >= FAIL_FROM;
  const files = planFiles(root, { all });
  const findings = [];
  const warnings = [];
  const dated = (msg) => (failing ? findings : warnings).push(msg);
  const logged = files.filter((p) => Number(basename(p).slice(0, 4)) >= FIRST_PLAN);
  for (const file of logged) {
    const lines = readFileSync(resolve(root, file), "utf8").split("\n");
    const start = lines.findIndex((l) => /^## Implementation log\s*$/.test(l));
    if (start < 0) continue;
    let end = lines.findIndex((l, i) => i > start && /^## /.test(l));
    if (end < 0) end = lines.length;
    const length = end - start;
    if (length > LOG_CAP) {
      findings.push(`${file} -> Implementation log is ${length} lines, cap ${LOG_CAP}: move readings to docs/plans/logs/`);
    }
    for (let i = start; i < end; i++) {
      if (/^###\s+Resume notes\b/.test(lines[i])) {
        findings.push(`${file}:${i + 1} -> resume notes in the plan body: they go to docs/plans/logs/NNNN.md`);
      }
    }
  }
  const active = files.filter((p) => !p.startsWith("docs/plans/done/"));
  for (const file of active) {
    const text = readFileSync(resolve(root, file), "utf8");
    const lines = text.split("\n");
    const n = text.endsWith("\n") ? lines.length - 1 : lines.length;
    if (n > PLAN_CAP) dated(`${file} -> ${n} lines, over the active plan cap of ${PLAN_CAP}: cut it or close it`);
    const status = statusWords(lines);
    if (status && status.words > STATUS_CAP) {
      dated(`${file}:${status.line} -> status line is ${status.words} words, cap ${STATUS_CAP}: a status and a date`);
    }
    const long = whatParagraphs(lines).filter((w) => w.words > WHAT_CAP);
    if (long.length) {
      const at = long.map((w) => `${w.line} (${w.words})`).join(", ");
      warnings.push(`${file} -> ${long.length} What paragraph(s) over ${WHAT_CAP} words, at line (words) ${at}: at most three sentences`);
    }
  }
  return { findings, warnings, logged: logged.length, active: active.length, failing };
}

function main(args) {
  let root = REPO_ROOT;
  let today = localDate();
  let all = false;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--today") today = args[++i];
    else if (args[i] === "--all") all = true;
    else root = resolve(args[i]);
  }
  const { findings, warnings, logged, active, failing } = check(root, today, { all });
  for (const w of warnings) console.log(`warning: ${w}`);
  if (warnings.length && !failing) {
    console.log(`(the plan and status caps fail from ${FAIL_FROM}; the What cap only warns)`);
  }
  if (findings.length) {
    for (const f of findings) console.error(f);
    console.error(`${findings.length} finding(s) across ${logged} plan(s)`);
    process.exit(1);
  }
  console.log(
    `plan size: ${logged} plan(s) from ${String(FIRST_PLAN).padStart(4, "0")} on, every Implementation log within ${LOG_CAP} lines, no resume notes in a plan body; ${active} active plan(s), ${warnings.length} warning(s)`,
  );
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
