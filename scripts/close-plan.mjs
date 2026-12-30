#!/usr/bin/env node
// Close a plan: move `docs/plans/NNNN-*.md` to `docs/plans/done/` (and `docs/plans/logs/NNNN.md`
// to `docs/plans/done/logs/NNNN.md` when present), repair incoming and outgoing relative
// markdown links, drop its active-roster row from `docs/plans/README.md`, and run the doc gates
// once (Plan 0147 Phase 4, Plan 0213 Phase 3).
//
// Usage:  node scripts/close-plan.mjs NNNN [--root <dir>] [--skip-checks]
// Exit:   0 when the move, rewrites and four doc gates pass; 1 on a missing/ambiguous plan
//         or failing gate; 2 on a usage error.
// Tests:  node --test scripts/close-plan.test.mjs

import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, posix, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { BUGS_REL, deleteBugsForPlan } from "./bugs.mjs";

const SCRIPTS_DIR = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = resolve(SCRIPTS_DIR, "..");

const EXTERNAL = /^([a-z][a-z0-9+.-]*:|\/\/)/i;
const INLINE_LINK = /(\]\(\s*)(<?)([^)\s>]+)(>?)((?:\s+"[^"]*")?\s*\))/g;
const REF_DEF = /^(\s*\[[^\]]+\]:\s*)(<?)(\S+?)(>?)(\s*(?:"[^"]*")?\s*)$/;

// Split a line into alternating non-code and inline-code (`...`) segments so links inside code
// spans are never rewritten.
function mapNonCode(line, fn) {
  const parts = line.split(/(`[^`]*`)/g);
  for (let i = 0; i < parts.length; i += 2) parts[i] = fn(parts[i]);
  return parts.join("");
}

// Rewrite every relative markdown link target in `text` via `rewriteTarget(pathPart, fragment)`.
// Skips fenced code blocks and inline code spans.
export function rewriteMarkdownLinks(text, rewriteTarget) {
  let inFence = false;
  let changed = false;
  const transform = (raw) => {
    if (!raw || EXTERNAL.test(raw) || raw.startsWith("/") || raw.startsWith("#")) return raw;
    const hash = raw.indexOf("#");
    const pathPart = hash < 0 ? raw : raw.slice(0, hash);
    const fragment = hash < 0 ? "" : raw.slice(hash);
    if (!pathPart) return raw;
    const next = rewriteTarget(pathPart, fragment);
    if (next !== raw) changed = true;
    return next;
  };

  const lines = text.split("\n").map((line) => {
    if (/^\s*(```|~~~)/.test(line)) {
      inFence = !inFence;
      return line;
    }
    if (inFence) return line;
    const ref = REF_DEF.exec(line);
    if (ref) {
      const next = transform(ref[3]);
      return next === ref[3] ? line : `${ref[1]}${ref[2]}${next}${ref[4]}${ref[5]}`;
    }
    return mapNonCode(line, (seg) =>
      seg.replace(INLINE_LINK, (all, pre, lt, target, gt, post) => {
        const next = transform(target);
        return next === target ? all : `${pre}${lt}${next}${gt}${post}`;
      }),
    );
  });
  return { text: lines.join("\n"), changed };
}

// Rewrite every relative markdown link in a file that was at `oldRepoRel` before `moves`
// (`Map<oldRepoPath, newRepoPath>`) and is now at `newRepoRel`.
export function rewriteForMoves(text, oldRepoRel, newRepoRel, moves) {
  const oldFromDir = posix.dirname(oldRepoRel);
  const newFromDir = posix.dirname(newRepoRel);
  const fileMoved = oldRepoRel !== newRepoRel;
  return rewriteMarkdownLinks(text, (pathPart, fragment) => {
    const trailingSlash = pathPart.endsWith("/");
    const oldTarget = posix.normalize(posix.join(oldFromDir, pathPart));
    const newTarget = moves.get(oldTarget) ?? oldTarget;
    if (!fileMoved && newTarget === oldTarget) return `${pathPart}${fragment}`;
    if (newTarget === newRepoRel) return `${posix.basename(newRepoRel)}${fragment}`;
    let rel = posix.relative(newFromDir, newTarget);
    if (rel === "") rel = ".";
    if (trailingSlash && !rel.endsWith("/")) rel += "/";
    return `${rel}${fragment}`;
  });
}

// Rewrite outgoing relative links inside a plan that moved from `docs/plans/<file>` to
// `docs/plans/done/<file>`.
export function rewriteOutgoingLinks(text, filename, extraMoves = null) {
  const oldSelf = `docs/plans/${filename}`;
  const newSelf = `docs/plans/done/${filename}`;
  const moves = new Map([[oldSelf, newSelf], ...(extraMoves ?? [])]);
  return rewriteForMoves(text, oldSelf, newSelf, moves);
}

// Rewrite incoming relative links in `repoRelFile` that pointed to `docs/plans/<filename>`
// (or any extra moved files) so they point to their new paths under `docs/plans/done/`.
export function rewriteIncomingLinks(text, repoRelFile, filename, extraMoves = null) {
  const moves = new Map([
    [`docs/plans/${filename}`, `docs/plans/done/${filename}`],
    ...(extraMoves ?? []),
  ]);
  return rewriteForMoves(text, repoRelFile, repoRelFile, moves);
}

// Remove the active-roster table row `| [NNNN](...) |` from `docs/plans/README.md`.
export function removeRosterRow(readmeText, planNumber) {
  const rowRe = new RegExp(`^\\s*\\|\\s*\\[${planNumber}\\]\\([^)]+\\)\\s*\\|`);
  const lines = readmeText.split("\n");
  const kept = lines.filter((line) => !rowRe.test(line));
  return { text: kept.join("\n"), removed: lines.length - kept.length };
}

// All tracked and untracked markdown files under `root` (repo-relative POSIX paths),
// skipping `scripts/fixtures/` seeded trees when scanning the main repo.
function markdownFiles(root) {
  const out = execFileSync(
    "git",
    ["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.md"],
    { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
  );
  const seeded = resolve(REPO_ROOT, "scripts", "fixtures");
  return out
    .split("\0")
    .filter(Boolean)
    .map((p) => p.split(sep).join("/"))
    .filter((p) => {
      const abs = resolve(root, p);
      if (!existsSync(abs)) return false;
      if (root === REPO_ROOT && abs.startsWith(seeded + sep)) return false;
      return true;
    });
}

// Run the four doc gates once against `root`. Returns `{ ok, failed }`.
export function runDocGates(root = REPO_ROOT) {
  const rootArg = root === REPO_ROOT ? [] : [root];
  const gates = [
    ["check-doc-links.mjs", [join(SCRIPTS_DIR, "check-doc-links.mjs"), ...rootArg]],
    ["check-comment-hygiene.mjs", [join(SCRIPTS_DIR, "check-comment-hygiene.mjs"), ...rootArg]],
    ["check-index-rows.mjs", [join(SCRIPTS_DIR, "check-index-rows.mjs"), ...rootArg]],
    ["check-index-rows.mjs --self-test", [join(SCRIPTS_DIR, "check-index-rows.mjs"), "--self-test"]],
    ["check-plan-size.mjs", [join(SCRIPTS_DIR, "check-plan-size.mjs"), ...rootArg]],
  ];
  if (existsSync(join(root, BUGS_REL))) {
    gates.push(["bugs.mjs check", [join(SCRIPTS_DIR, "bugs.mjs"), "check", ...rootArg]]);
  }
  const failed = [];
  for (const [label, args] of gates) {
    const res = spawnSync(process.execPath, args, { cwd: root, encoding: "utf8" });
    if (res.status !== 0) {
      failed.push({ label, status: res.status ?? 1, stdout: res.stdout, stderr: res.stderr });
    }
  }
  return { ok: failed.length === 0, failed };
}

// Refuse to run inside a sparse worktree where sparse-skipped docs (`docs/plans/done/`,
// `docs/reviews/`, etc.) would be missed by incoming link rewrites.
function assertFullDocsCheckout(root) {
  let hasSkipped = false;
  try {
    const out = execFileSync("git", ["ls-files", "-t", "-z", "--", "docs"], {
      cwd: root,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
      maxBuffer: 16 * 1024 * 1024,
    });
    hasSkipped = out.split("\0").some((e) => e.startsWith("S "));
  } catch {
    hasSkipped = false;
  }
  if (hasSkipped) {
    throw Object.assign(
      new Error(
        "close-plan: refusing to run inside a sparse worktree (incoming link rewrites would miss sparse-skipped docs); run from a full checkout or run 'git sparse-checkout disable' first",
      ),
      { code: 1 },
    );
  }
}

// Execute the close move (plan + optional readings log), link rewrites, roster removal and doc gates.
export function closePlan(planNumber, { root = REPO_ROOT, skipChecks = false } = {}) {
  if (!/^\d{4}$/.test(planNumber)) {
    throw Object.assign(new Error(`close-plan: expected 4-digit plan number, got '${planNumber}'`), { code: 2 });
  }
  assertFullDocsCheckout(root);
  const plansDir = join(root, "docs", "plans");
  const doneDir = join(plansDir, "done");
  if (!existsSync(plansDir)) {
    throw Object.assign(new Error(`close-plan: missing ${plansDir}`), { code: 1 });
  }
  const matches = readdirSync(plansDir).filter((f) => f.startsWith(`${planNumber}-`) && f.endsWith(".md"));
  if (matches.length === 0) {
    const inDone = existsSync(doneDir)
      ? readdirSync(doneDir).filter((f) => f.startsWith(`${planNumber}-`) && f.endsWith(".md"))
      : [];
    const hint = inDone.length ? ` (already in docs/plans/done/${inDone[0]})` : "";
    throw Object.assign(new Error(`close-plan: no docs/plans/${planNumber}-*.md found${hint}`), { code: 1 });
  }
  if (matches.length > 1) {
    throw Object.assign(new Error(`close-plan: multiple plans match ${planNumber}: ${matches.join(", ")}`), { code: 1 });
  }

  const filename = matches[0];
  const oldRel = `docs/plans/${filename}`;
  const newRel = `docs/plans/done/${filename}`;
  const moves = new Map([[oldRel, newRel]]);

  const oldLogRel = `docs/plans/logs/${planNumber}.md`;
  const newLogRel = `docs/plans/done/logs/${planNumber}.md`;
  let logMoved = false;
  if (existsSync(join(root, oldLogRel))) {
    moves.set(oldLogRel, newLogRel);
    logMoved = true;
  }

  mkdirSync(doneDir, { recursive: true });
  execFileSync("git", ["mv", oldRel, newRel], { cwd: root, stdio: "inherit" });
  if (logMoved) {
    mkdirSync(join(doneDir, "logs"), { recursive: true });
    execFileSync("git", ["mv", oldLogRel, newLogRel], { cwd: root, stdio: "inherit" });
  }

  // Rewrite outgoing links inside the moved plan (and moved log when present).
  const movedAbs = join(root, newRel);
  const outgoing = rewriteForMoves(readFileSync(movedAbs, "utf8"), oldRel, newRel, moves);
  if (outgoing.changed) writeFileSync(movedAbs, outgoing.text, "utf8");

  let logOutgoingChanged = false;
  if (logMoved) {
    const movedLogAbs = join(root, newLogRel);
    const logOut = rewriteForMoves(readFileSync(movedLogAbs, "utf8"), oldLogRel, newLogRel, moves);
    logOutgoingChanged = logOut.changed;
    if (logOut.changed) writeFileSync(movedLogAbs, logOut.text, "utf8");
  }

  // Drop active-roster row from docs/plans/README.md.
  let rosterRemoved = 0;
  const readmePath = join(plansDir, "README.md");
  if (existsSync(readmePath)) {
    const res = removeRosterRow(readFileSync(readmePath, "utf8"), planNumber);
    rosterRemoved = res.removed;
    if (res.removed > 0) writeFileSync(readmePath, res.text, "utf8");
  }

  // Auto-delete any `taken:plan:NNNN` bug stanzas in docs/bugs.md without preflight blockers.
  const bugsRemoved = deleteBugsForPlan(root, planNumber);

  // Rewrite incoming links across every other markdown file in the tree.
  const movedTargets = new Set(moves.values());
  const updatedIncoming = [];
  for (const rel of markdownFiles(root)) {
    if (movedTargets.has(rel)) continue;
    const abs = join(root, rel);
    const rewritten = rewriteForMoves(readFileSync(abs, "utf8"), rel, rel, moves);
    if (rewritten.changed) {
      writeFileSync(abs, rewritten.text, "utf8");
      updatedIncoming.push(rel);
    }
  }

  let gates = { ok: true, failed: [] };
  if (!skipChecks) gates = runDocGates(root);

  return {
    filename,
    oldRel,
    newRel,
    logMoved,
    oldLogRel: logMoved ? oldLogRel : null,
    newLogRel: logMoved ? newLogRel : null,
    outgoingChanged: outgoing.changed,
    logOutgoingChanged,
    rosterRemoved,
    bugsRemoved,
    updatedIncoming,
    gates,
  };
}

function main(argv) {
  let planNumber;
  let root = REPO_ROOT;
  let skipChecks = false;
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--skip-checks") skipChecks = true;
    else if (a === "--root") {
      if (i + 1 >= argv.length) {
        console.error("close-plan: --root needs a directory");
        process.exit(2);
      }
      root = resolve(argv[++i]);
    } else if (a.startsWith("--root=")) root = resolve(a.slice("--root=".length));
    else if (a.startsWith("-")) {
      console.error(`close-plan: unknown flag ${a}`);
      process.exit(2);
    } else if (!planNumber) planNumber = a;
    else if (root === REPO_ROOT) root = resolve(a);
    else {
      console.error(`close-plan: unexpected argument ${a}`);
      process.exit(2);
    }
  }
  if (!planNumber) {
    console.error("usage: node scripts/close-plan.mjs NNNN [--root <dir>] [--skip-checks]");
    process.exit(2);
  }
  try {
    const res = closePlan(planNumber, { root, skipChecks });
    console.log(`close-plan: moved ${res.oldRel} -> ${res.newRel}`);
    if (res.logMoved) console.log(`close-plan: moved ${res.oldLogRel} -> ${res.newLogRel}`);
    if (res.bugsRemoved.length) console.log(`close-plan: deleted fixed bug(s): ${res.bugsRemoved.join(", ")}`);
    console.log(`close-plan: outgoing links rewritten=${res.outgoingChanged}, roster rows removed=${res.rosterRemoved}, incoming files updated=${res.updatedIncoming.length}`);
    for (const f of res.updatedIncoming) console.log(`  updated ${f}`);
    if (!res.gates.ok) {
      for (const f of res.gates.failed) {
        console.error(`close-plan: gate failed: ${f.label} (exit ${f.status})`);
        if (f.stdout) console.error(f.stdout.trimEnd());
        if (f.stderr) console.error(f.stderr.trimEnd());
      }
      process.exit(1);
    }
    if (!skipChecks) console.log("close-plan: all 4 doc gates passed.");
  } catch (err) {
    console.error(err.message);
    process.exit(err.code ?? 1);
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
