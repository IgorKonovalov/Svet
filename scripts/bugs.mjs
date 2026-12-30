#!/usr/bin/env node
// Ephemeral single-file active bug ledger CLI and anti-rot gate (ADR-0153, Plan 0225).
//
// Usage:
//   node scripts/bugs.mjs list [--area <area[,area]>] [--status <state>] [--severity <sev>] [--json] [--root <dir>]
//   node scripts/bugs.mjs add --severity <blocker|major|minor> --area <area> --title <text> --cite <path[:line]> --repro <cmd> --symptom <text> [--still <path>] [--found <YYYY-MM-DD>] [--commit <sha>] [--status <state>] [--root <dir>]
//   node scripts/bugs.mjs take <id> <MMMM|plan:MMMM|taken:plan:MMMM|open> [--root <dir>]
//   node scripts/bugs.mjs fix <id>... [--root <dir>]
//   node scripts/bugs.mjs check [root] [--root <dir>]
//
// Tests: node --test scripts/bugs.test.mjs

import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPTS_DIR = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = resolve(SCRIPTS_DIR, "..");
export const BUGS_REL = "docs/bugs.md";
export const MAX_STANZA_LINES = 8;
export const BUGS_WORD_CAP = 2500;
export const SEVERITIES = new Set(["blocker", "major", "minor"]);

const NEXT_BUG_RE = /^<!--\s*next-bug:\s*(\d{4})\s*-->$/;
const NEXT_BUG_ANY_RE = /<!--\s*next-bug:/i;
const HEADING_RE =
  /^###\s+BUG-(\d{4})\s+\[([^\]·]+?)\s*·\s*([^\]·]+?)\s*·\s*([^\]·]+?)\]\s+(\S.*)$/;
const STATUS_RE = /^(?:open|taken:plan:(\d{4}))$/;
const TRAILING_STILL_RE = /^(.*?)\s+\(`([^`]+)`\)\s*$/;

export function countWords(text) {
  return text.split(/\s+/).filter(Boolean).length;
}

export function formatBugNum(n) {
  return String(n).padStart(4, "0");
}

export function normalizeBugId(raw) {
  const m = /^(?:bug-)?(\d{1,4})$/i.exec(String(raw ?? "").trim());
  if (!m) return null;
  const num = Number(m[1]);
  if (!Number.isInteger(num) || num < 1 || num > 9999) return null;
  return `BUG-${formatBugNum(num)}`;
}

export function normalizeTakeState(raw) {
  const s = String(raw ?? "").trim();
  if (s === "open") return "open";
  const m = /^(?:taken:plan:|plan[-:])?(\d{1,4})$/i.exec(s);
  if (!m) return null;
  const num = Number(m[1]);
  if (!Number.isInteger(num) || num < 1 || num > 9999) return null;
  return `taken:plan:${formatBugNum(num)}`;
}

function localDate(d = new Date()) {
  const p = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

function discoverAreasIn(baseRoot) {
  const out = new Set(["site", "scripts"]);
  for (const parent of ["crates", "apps"]) {
    const dir = join(baseRoot, parent);
    if (!existsSync(dir)) continue;
    for (const ent of readdirSync(dir, { withFileTypes: true })) {
      if (ent.isDirectory()) out.add(ent.name);
    }
  }
  return out;
}

let cachedRepoAreas = null;

/** Allowed crate/app/top-level area names under `root`. */
export function allowedAreas(root = REPO_ROOT) {
  if (existsSync(join(root, "Cargo.toml"))) {
    return discoverAreasIn(root);
  }
  if (!cachedRepoAreas) cachedRepoAreas = discoverAreasIn(REPO_ROOT);
  const union = new Set(cachedRepoAreas);
  for (const a of discoverAreasIn(root)) union.add(a);
  return union;
}

function parseCiteAndFound(raw) {
  let citePart = raw;
  let foundPart = "";
  const splitIdx = raw.indexOf("**Found:**");
  if (splitIdx >= 0) {
    citePart = raw.slice(0, splitIdx).replace(/\s*·\s*$/, "").trim();
    foundPart = raw.slice(splitIdx + "**Found:**".length).trim();
  }
  const cites = [];
  for (const m of citePart.matchAll(/`([^`]+)`/g)) {
    if (m[1].trim()) cites.push(m[1].trim());
  }
  if (cites.length === 0 && citePart.trim()) {
    for (const tok of citePart.split(",")) {
      if (tok.trim()) cites.push(tok.trim());
    }
  }
  let found = null;
  let commit = null;
  if (foundPart) {
    const dm = /(\d{4}-\d{2}-\d{2})/.exec(foundPart);
    if (dm) found = dm[1];
    const cm = /\(`?([0-9a-f]{7,40})`?\)/i.exec(foundPart);
    if (cm) commit = cm[1];
  }
  return { cites, found, commit };
}

function parseReproAndStill(raw) {
  let body = raw.trim();
  let still = null;
  const sm = TRAILING_STILL_RE.exec(body);
  if (sm && (sm[2].includes("/") || /\.(?:png|webp|jpe?g|mp4)$/i.test(sm[2]))) {
    body = sm[1].trim();
    still = sm[2].trim();
  }
  const singleTick = /^`([^`]+)`$/.exec(body);
  const repro = singleTick ? singleTick[1].trim() : body;
  return { repro, still };
}

/** Parse `docs/bugs.md` text into `{ nextBug, preambleLines, entries, parseErrors }`. */
export function parseLedger(text) {
  const normalized = text.replace(/\r\n/g, "\n");
  const allLines = normalized.endsWith("\n")
    ? normalized.slice(0, -1).split("\n")
    : normalized.length === 0
      ? []
      : normalized.split("\n");

  const parseErrors = [];
  let nextBug = null;
  let nextBugLineIdx = -1;
  let firstStanzaIdx = -1;

  for (let i = 0; i < allLines.length; i++) {
    const line = allLines[i];
    if (NEXT_BUG_ANY_RE.test(line)) {
      const m = NEXT_BUG_RE.exec(line.trim());
      if (!m) {
        parseErrors.push(
          `${BUGS_REL}:${i + 1} -> malformed next-bug counter (expected '<!-- next-bug: NNNN -->')`,
        );
      } else if (nextBug !== null) {
        parseErrors.push(`${BUGS_REL}:${i + 1} -> duplicate next-bug counter`);
      } else {
        nextBug = Number(m[1]);
        nextBugLineIdx = i;
      }
    }
    if (firstStanzaIdx < 0 && /^#{2,6}\s/.test(line)) {
      firstStanzaIdx = i;
    }
  }

  if (nextBug === null) {
    parseErrors.push(`${BUGS_REL}:1 -> missing '<!-- next-bug: NNNN -->' header`);
  } else if (nextBug < 1) {
    parseErrors.push(
      `${BUGS_REL}:${nextBugLineIdx + 1} -> next-bug must be >= 0001 (got ${formatBugNum(nextBug)})`,
    );
  } else if (firstStanzaIdx >= 0 && nextBugLineIdx > firstStanzaIdx) {
    parseErrors.push(
      `${BUGS_REL}:${nextBugLineIdx + 1} -> next-bug header must appear before the first bug stanza`,
    );
  }

  const preambleEnd = firstStanzaIdx < 0 ? allLines.length : firstStanzaIdx;
  const preambleLines = [];
  for (let i = 0; i < preambleEnd; i++) {
    if (i === nextBugLineIdx) continue;
    preambleLines.push(allLines[i]);
  }
  while (preambleLines.length > 0 && preambleLines[0].trim() === "") preambleLines.shift();
  while (preambleLines.length > 0 && preambleLines.at(-1).trim() === "") preambleLines.pop();

  const entries = [];
  if (firstStanzaIdx >= 0) {
    const starts = [];
    for (let i = firstStanzaIdx; i < allLines.length; i++) {
      if (/^#{2,6}\s/.test(allLines[i])) starts.push(i);
    }
    for (let s = 0; s < starts.length; s++) {
      const start = starts[s];
      const endExclusive = s + 1 < starts.length ? starts[s + 1] : allLines.length;
      const block = allLines.slice(start, endExclusive);
      while (block.length > 0 && block.at(-1).trim() === "") block.pop();
      const head = HEADING_RE.exec(block[0]);
      if (!head) {
        parseErrors.push(
          `${BUGS_REL}:${start + 1} -> malformed bug heading '${block[0]}' (expected '### BUG-NNNN [severity · area · state] Title')`,
        );
        continue;
      }
      const [, numStr, severity, area, status, title] = head;
      let cites = [];
      let found = null;
      let commit = null;
      let repro = "";
      let still = null;
      let symptom = "";
      let activeField = null;

      for (let k = 1; k < block.length; k++) {
        const line = block[k];
        const bm = /^-\s+\*\*([A-Za-z]+):\*\*\s*(.*)$/.exec(line);
        if (bm) {
          const field = bm[1].toLowerCase();
          const rest = bm[2];
          activeField = field;
          if (field === "cite") {
            const parsed = parseCiteAndFound(rest);
            cites = parsed.cites;
            if (parsed.found) found = parsed.found;
            if (parsed.commit) commit = parsed.commit;
          } else if (field === "found") {
            const parsed = parseCiteAndFound(`**Found:** ${rest}`);
            if (parsed.found) found = parsed.found;
            if (parsed.commit) commit = parsed.commit;
          } else if (field === "repro") {
            const parsed = parseReproAndStill(rest);
            repro = parsed.repro;
            still = parsed.still;
          } else if (field === "symptom") {
            symptom = rest.trim();
          } else {
            parseErrors.push(`${BUGS_REL}:${start + k + 1} -> unknown bullet field '${bm[1]}'`);
          }
        } else if (line.trim() !== "") {
          if (activeField === "symptom") {
            symptom = symptom ? `${symptom} ${line.trim()}` : line.trim();
          } else if (activeField === "repro") {
            const parsed = parseReproAndStill(`${repro} ${line.trim()}`);
            repro = parsed.repro;
            if (parsed.still) still = parsed.still;
          } else {
            parseErrors.push(
              `${BUGS_REL}:${start + k + 1} -> unexpected line outside Cite/Repro/Symptom bullets`,
            );
          }
        }
      }

      entries.push({
        id: `BUG-${numStr}`,
        number: Number(numStr),
        severity: severity.trim(),
        area: area.trim(),
        status: status.trim(),
        title: title.trim(),
        cite: cites[0] ?? "",
        cites,
        found,
        commit,
        repro,
        still,
        symptom,
        lines: block.length,
        line: start + 1,
        rawLines: block,
      });
    }
  }

  return {
    nextBug: nextBug ?? 1,
    preambleLines,
    entries,
    parseErrors,
  };
}

/** Serialize `{ nextBug, preambleLines, entries }` back to canonical `docs/bugs.md` text. */
export function serializeLedger({ nextBug, preambleLines = [], entries = [] }) {
  const chunks = [`<!-- next-bug: ${formatBugNum(nextBug)} -->`];
  if (preambleLines.length > 0) {
    chunks.push(preambleLines.join("\n"));
  }
  for (const entry of entries) {
    chunks.push(entry.rawLines.join("\n"));
  }
  // Keep header and title block adjacent when preamble starts with `# `, separated by blank lines before stanzas.
  if (preambleLines.length > 0 && preambleLines[0].startsWith("# ")) {
    const head = `${chunks[0]}\n${chunks[1]}`;
    const rest = chunks.slice(2);
    return (rest.length > 0 ? `${head}\n\n${rest.join("\n\n")}` : head) + "\n";
  }
  return chunks.join("\n\n") + "\n";
}

function formatStanza({
  id,
  severity,
  area,
  status = "open",
  title,
  cite,
  found,
  commit,
  repro,
  still,
  symptom,
}) {
  const citeTicks = cite.includes("`") ? cite : `\`${cite}\``;
  const foundSuffix = found
    ? ` · **Found:** ${found}${commit ? ` (\`${commit}\`)` : ""}`
    : "";
  const reproTicks = repro.includes("`") ? repro : `\`${repro}\``;
  const stillSuffix = still ? ` (\`${still}\`)` : "";
  return [
    `### ${id} [${severity} · ${area} · ${status}] ${title}`,
    `- **Cite:** ${citeTicks}${foundSuffix}`,
    `- **Repro:** ${reproTicks}${stillSuffix}`,
    `- **Symptom:** ${symptom}`,
  ];
}

function closedPlansIn(root) {
  const closed = new Set();
  const doneDir = join(root, "docs", "plans", "done");
  if (existsSync(doneDir)) {
    for (const name of readdirSync(doneDir)) {
      const m = /^(\d{4})-.*\.md$/.exec(name);
      if (m) closed.add(m[1]);
    }
  }
  if (closed.size === 0 && existsSync(join(root, ".git"))) {
    try {
      const out = execFileSync("git", ["ls-files", "--", "docs/plans/done/*.md"], {
        cwd: root,
        encoding: "utf8",
        stdio: ["ignore", "pipe", "ignore"],
      });
      for (const line of out.split("\n")) {
        const m = /^docs\/plans\/done\/(\d{4})-.*\.md$/.exec(line.trim());
        if (m) closed.add(m[1]);
      }
    } catch {
      // Non-git fixture tree; disk scan above is authoritative.
    }
  }
  return closed;
}

export function validateCitePath(root, rawCite) {
  const m = /^(.*?)(?::(\d+)(?:-(\d+))?)?$/.exec(rawCite.trim());
  if (!m || !m[1]) return { ok: false, reason: `invalid cite '${rawCite}'` };
  const filePart = m[1];
  const lineStart = m[2] !== undefined ? Number(m[2]) : null;
  const lineEnd = m[3] !== undefined ? Number(m[3]) : null;
  if (filePart.startsWith("/") || filePart.startsWith("~") || filePart.includes("\\")) {
    return { ok: false, reason: `cite must be a POSIX repo-relative path: '${rawCite}'` };
  }
  const abs = resolve(root, filePart);
  const rel = relative(root, abs);
  if (rel.startsWith("..") || rel.includes(`..${sep}`)) {
    return { ok: false, reason: `cite escapes repo root: '${rawCite}'` };
  }
  if (!existsSync(abs) || !statSync(abs).isFile()) {
    return { ok: false, reason: `cited file missing: ${filePart}` };
  }
  if (lineStart !== null && lineStart < 1) {
    return { ok: false, reason: `invalid line number in cite '${rawCite}'` };
  }
  if (lineEnd !== null && lineEnd < lineStart) {
    return { ok: false, reason: `invalid line range in cite '${rawCite}'` };
  }
  return { ok: true, filePart };
}

/** Validate `docs/bugs.md` under `root`. Returns `{ ok, findings, entries, nextBug, words, ms }`. */
export function checkBugs(root = REPO_ROOT) {
  const t0 = performance.now();
  const bugsPath = join(root, BUGS_REL);
  if (!existsSync(bugsPath)) {
    return {
      ok: false,
      findings: [`${BUGS_REL} -> missing`],
      entries: [],
      nextBug: 0,
      words: 0,
      ms: performance.now() - t0,
    };
  }
  const text = readFileSync(bugsPath, "utf8");
  const words = countWords(text);
  const ledger = parseLedger(text);
  const findings = [...ledger.parseErrors];

  if (words > BUGS_WORD_CAP) {
    findings.push(
      `${BUGS_REL} -> ${words} words, over cap ${BUGS_WORD_CAP}: prune stale prose or split closed items`,
    );
  }

  const areas = allowedAreas(root);
  const seenIds = new Set();
  const hasTaken = ledger.entries.some((e) => e.status.startsWith("taken:plan:"));
  const closedPlans = hasTaken ? closedPlansIn(root) : new Set();

  for (const entry of ledger.entries) {
    const loc = `${BUGS_REL}:${entry.line} (${entry.id})`;
    if (entry.lines > MAX_STANZA_LINES) {
      findings.push(
        `${loc} -> ${entry.lines} lines exceeds per-bug cap of ${MAX_STANZA_LINES}`,
      );
    }
    if (!SEVERITIES.has(entry.severity)) {
      findings.push(
        `${loc} -> unknown severity '${entry.severity}' (expected blocker|major|minor)`,
      );
    }
    if (!areas.has(entry.area)) {
      findings.push(
        `${loc} -> unknown area '${entry.area}' (expected workspace crate/app, site, or scripts)`,
      );
    }
    const sm = STATUS_RE.exec(entry.status);
    if (!sm) {
      findings.push(
        `${loc} -> invalid status '${entry.status}' (expected 'open' or 'taken:plan:MMMM')`,
      );
    } else if (sm[1] && closedPlans.has(sm[1])) {
      findings.push(
        `${loc} -> orphaned ${entry.status} (plan ${sm[1]} is already in docs/plans/done/)`,
      );
    }
    if (seenIds.has(entry.id)) {
      findings.push(`${loc} -> duplicate bug ID ${entry.id}`);
    }
    seenIds.add(entry.id);

    if (entry.number < 1 || entry.number >= ledger.nextBug) {
      findings.push(
        `${loc} -> ID ${entry.id} must be < next-bug ${formatBugNum(ledger.nextBug)}`,
      );
    }

    if (entry.cites.length === 0) {
      findings.push(`${loc} -> missing '- **Cite:**' repo path`);
    } else {
      for (const rawCite of entry.cites) {
        const res = validateCitePath(root, rawCite);
        if (!res.ok) findings.push(`${loc} -> ${res.reason}`);
      }
    }
    if (!entry.repro) {
      findings.push(`${loc} -> missing '- **Repro:**' command`);
    }
    if (!entry.symptom) {
      findings.push(`${loc} -> missing '- **Symptom:**' description`);
    }
  }

  return {
    ok: findings.length === 0,
    findings,
    entries: ledger.entries,
    nextBug: ledger.nextBug,
    words,
    ms: performance.now() - t0,
  };
}

/** List entries from `docs/bugs.md` matching optional `area`, `status`, and `severity` filters. */
export function listBugs(root = REPO_ROOT, { area = null, status = null, severity = null } = {}) {
  const bugsPath = join(root, BUGS_REL);
  if (!existsSync(bugsPath)) {
    throw Object.assign(new Error(`bugs: missing ${bugsPath}`), { code: 1 });
  }
  const ledger = parseLedger(readFileSync(bugsPath, "utf8"));
  if (ledger.parseErrors.length > 0) {
    throw Object.assign(new Error(ledger.parseErrors.join("\n")), { code: 1 });
  }
  const areaSet = area
    ? new Set(
        String(area)
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
      )
    : null;
  const statusFilter = status ? String(status).trim() : null;
  const sevFilter = severity ? String(severity).trim() : null;

  return ledger.entries.filter((e) => {
    if (areaSet && !areaSet.has(e.area)) return false;
    if (sevFilter && e.severity !== sevFilter) return false;
    if (statusFilter) {
      if (statusFilter === "taken") {
        if (!e.status.startsWith("taken:")) return false;
      } else if (statusFilter.startsWith("plan:")) {
        if (e.status !== `taken:${statusFilter}`) return false;
      } else if (e.status !== statusFilter) {
        return false;
      }
    }
    return true;
  });
}

function headShortSha(root) {
  try {
    return execFileSync("git", ["rev-parse", "--short", "HEAD"], {
      cwd: root,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim();
  } catch {
    return null;
  }
}

/** Allocate the next `BUG-NNNN`, increment `next-bug`, and append the validated stanza. */
export function addBug(
  root,
  {
    severity,
    area,
    title,
    cite,
    repro,
    symptom,
    still = null,
    found = localDate(),
    commit = undefined,
    status = "open",
  },
) {
  if (!SEVERITIES.has(severity)) {
    throw Object.assign(
      new Error(`bugs add: invalid --severity '${severity}' (expected blocker|major|minor)`),
      { code: 2 },
    );
  }
  const areas = allowedAreas(root);
  if (!areas.has(area)) {
    throw Object.assign(new Error(`bugs add: unknown --area '${area}'`), { code: 2 });
  }
  if (!STATUS_RE.test(status)) {
    throw Object.assign(
      new Error(`bugs add: invalid --status '${status}' (expected open or taken:plan:MMMM)`),
      { code: 2 },
    );
  }
  for (const field of [
    ["--title", title],
    ["--cite", cite],
    ["--repro", repro],
    ["--symptom", symptom],
  ]) {
    if (!field[1] || !String(field[1]).trim()) {
      throw Object.assign(new Error(`bugs add: missing required ${field[0]}`), { code: 2 });
    }
  }
  const parsedCites = parseCiteAndFound(
    cite.includes("`") ? cite : `\`${String(cite).trim()}\``,
  ).cites;
  for (const c of parsedCites) {
    const v = validateCitePath(root, c);
    if (!v.ok) throw Object.assign(new Error(`bugs add: ${v.reason}`), { code: 1 });
  }

  const bugsPath = join(root, BUGS_REL);
  if (!existsSync(bugsPath)) {
    throw Object.assign(new Error(`bugs add: missing ${bugsPath}`), { code: 1 });
  }
  const ledger = parseLedger(readFileSync(bugsPath, "utf8"));
  if (ledger.parseErrors.length > 0) {
    throw Object.assign(new Error(ledger.parseErrors.join("\n")), { code: 1 });
  }

  const id = `BUG-${formatBugNum(ledger.nextBug)}`;
  const resolvedCommit = commit === undefined ? headShortSha(root) : commit;
  const rawLines = formatStanza({
    id,
    severity: severity.trim(),
    area: area.trim(),
    status: status.trim(),
    title: title.trim(),
    cite: cite.trim(),
    found,
    commit: resolvedCommit,
    repro: repro.trim(),
    still: still ? still.trim() : null,
    symptom: symptom.trim(),
  });
  if (rawLines.length > MAX_STANZA_LINES) {
    throw Object.assign(
      new Error(`bugs add: stanza is ${rawLines.length} lines (cap ${MAX_STANZA_LINES})`),
      { code: 1 },
    );
  }

  ledger.nextBug += 1;
  ledger.entries.push({ id, rawLines });
  writeFileSync(bugsPath, serializeLedger(ledger), "utf8");
  return id;
}

/** Mark `bugId` as `taken:plan:MMMM` (or `open`). */
export function takeBug(root, bugIdRaw, planOrStateRaw) {
  const id = normalizeBugId(bugIdRaw);
  if (!id) {
    throw Object.assign(new Error(`bugs take: invalid bug ID '${bugIdRaw}'`), { code: 2 });
  }
  const nextStatus = normalizeTakeState(planOrStateRaw);
  if (!nextStatus) {
    throw Object.assign(
      new Error(`bugs take: expected 4-digit plan number or 'open', got '${planOrStateRaw}'`),
      { code: 2 },
    );
  }
  const bugsPath = join(root, BUGS_REL);
  const ledger = parseLedger(readFileSync(bugsPath, "utf8"));
  if (ledger.parseErrors.length > 0) {
    throw Object.assign(new Error(ledger.parseErrors.join("\n")), { code: 1 });
  }
  const target = ledger.entries.find((e) => e.id === id);
  if (!target) {
    throw Object.assign(new Error(`bugs take: ${id} not found in ${BUGS_REL}`), { code: 1 });
  }
  target.status = nextStatus;
  target.rawLines[0] = `### ${target.id} [${target.severity} · ${target.area} · ${nextStatus}] ${target.title}`;
  writeFileSync(bugsPath, serializeLedger(ledger), "utf8");
  return { id, status: nextStatus };
}

/** Delete one or more fixed `BUG-NNNN` stanzas without decrementing `next-bug`. */
export function fixBugs(root, bugIdsRaw) {
  if (!bugIdsRaw || bugIdsRaw.length === 0) {
    throw Object.assign(new Error("bugs fix: expected at least one bug ID"), { code: 2 });
  }
  const wanted = [];
  for (const raw of bugIdsRaw) {
    const id = normalizeBugId(raw);
    if (!id) throw Object.assign(new Error(`bugs fix: invalid bug ID '${raw}'`), { code: 2 });
    wanted.push(id);
  }
  const bugsPath = join(root, BUGS_REL);
  const ledger = parseLedger(readFileSync(bugsPath, "utf8"));
  if (ledger.parseErrors.length > 0) {
    throw Object.assign(new Error(ledger.parseErrors.join("\n")), { code: 1 });
  }
  const byId = new Set(ledger.entries.map((e) => e.id));
  for (const id of wanted) {
    if (!byId.has(id)) {
      throw Object.assign(new Error(`bugs fix: ${id} not found in ${BUGS_REL}`), { code: 1 });
    }
  }
  const drop = new Set(wanted);
  ledger.entries = ledger.entries.filter((e) => !drop.has(e.id));
  writeFileSync(bugsPath, serializeLedger(ledger), "utf8");
  return wanted;
}

/** Silently delete any `taken:plan:MMMM` entries when closing plan `MMMM` (no-op if none or no `docs/bugs.md`). */
export function deleteBugsForPlan(root, planNumber) {
  const bugsPath = join(root, BUGS_REL);
  if (!existsSync(bugsPath)) return [];
  const ledger = parseLedger(readFileSync(bugsPath, "utf8"));
  if (ledger.parseErrors.length > 0) return [];
  const targetStatus = `taken:plan:${planNumber}`;
  const removed = ledger.entries.filter((e) => e.status === targetStatus).map((e) => e.id);
  if (removed.length === 0) return [];
  ledger.entries = ledger.entries.filter((e) => e.status !== targetStatus);
  writeFileSync(bugsPath, serializeLedger(ledger), "utf8");
  return removed;
}

function toJsonEntry(e) {
  return {
    id: e.id,
    number: e.number,
    severity: e.severity,
    area: e.area,
    status: e.status,
    title: e.title,
    cite: e.cite,
    cites: e.cites,
    found: e.found,
    commit: e.commit,
    repro: e.repro,
    still: e.still,
    symptom: e.symptom,
    lines: e.lines,
  };
}

function parseFlags(argv) {
  const flags = new Map();
  const positionals = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--json" || a === "--open") {
      flags.set(a.slice(2), true);
    } else if (a.startsWith("--") && a.includes("=")) {
      const eq = a.indexOf("=");
      flags.set(a.slice(2, eq), a.slice(eq + 1));
    } else if (a.startsWith("--")) {
      const key = a.slice(2);
      if (i + 1 >= argv.length) {
        throw Object.assign(new Error(`bugs: flag ${a} requires a value`), { code: 2 });
      }
      flags.set(key, argv[++i]);
    } else {
      positionals.push(a);
    }
  }
  return { flags, positionals };
}

function main(argv) {
  const verb = argv[0];
  if (!verb || verb === "-h" || verb === "--help") {
    console.log(
      "usage: node scripts/bugs.mjs <list|add|take|fix|check> [options] [--root <dir>]",
    );
    process.exit(verb ? 0 : 2);
  }
  try {
    const { flags, positionals } = parseFlags(argv.slice(1));
    const root = flags.has("root")
      ? resolve(flags.get("root"))
      : verb === "check" && positionals[0]
        ? resolve(positionals[0])
        : REPO_ROOT;

    if (verb === "list") {
      const entries = listBugs(root, {
        area: flags.get("area") ?? null,
        status: flags.get("status") ?? null,
        severity: flags.get("severity") ?? null,
      });
      if (flags.get("json")) {
        console.log(JSON.stringify(entries.map(toJsonEntry), null, 2));
      } else {
        for (const e of entries) {
          console.log(`${e.id} [${e.severity} · ${e.area} · ${e.status}] ${e.title} (${e.cite})`);
        }
      }
      return;
    }

    if (verb === "add") {
      const status = flags.has("plan")
        ? normalizeTakeState(flags.get("plan"))
        : (flags.get("status") ?? "open");
      const id = addBug(root, {
        severity: flags.get("severity"),
        area: flags.get("area"),
        title: flags.get("title"),
        cite: flags.get("cite"),
        repro: flags.get("repro"),
        symptom: flags.get("symptom"),
        still: flags.get("still") ?? null,
        found: flags.get("found") ?? localDate(),
        commit: flags.has("commit") ? flags.get("commit") : undefined,
        status,
      });
      console.log(id);
      return;
    }

    if (verb === "take") {
      const bugId = positionals[0];
      const planArg = flags.get("open")
        ? "open"
        : (flags.get("plan") ?? positionals[1]);
      if (!bugId || !planArg) {
        throw Object.assign(
          new Error("usage: node scripts/bugs.mjs take <id> <MMMM|open> [--root <dir>]"),
          { code: 2 },
        );
      }
      const res = takeBug(root, bugId, planArg);
      console.log(`${res.id} -> ${res.status}`);
      return;
    }

    if (verb === "fix") {
      const removed = fixBugs(root, positionals);
      console.log(`fixed ${removed.join(", ")}`);
      return;
    }

    if (verb === "check") {
      const res = checkBugs(root);
      if (!res.ok) {
        for (const f of res.findings) console.error(f);
        console.error(`bugs: ${res.findings.length} finding(s)`);
        process.exit(1);
      }
      const openCount = res.entries.filter((e) => e.status === "open").length;
      const takenCount = res.entries.length - openCount;
      console.log(
        `bugs: ${res.entries.length} active (${openCount} open, ${takenCount} taken), next-bug ${formatBugNum(res.nextBug)}, ${res.words}/${BUGS_WORD_CAP} words (${res.ms.toFixed(1)} ms)`,
      );
      return;
    }

    throw Object.assign(
      new Error(`bugs: unknown verb '${verb}' (expected list|add|take|fix|check)`),
      { code: 2 },
    );
  } catch (err) {
    console.error(err.message);
    process.exit(err.code ?? 1);
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
