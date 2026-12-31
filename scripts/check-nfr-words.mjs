#!/usr/bin/env node
// Assert that docs/nfr.md and docs/backlog.md stay compact standings / index
// tables rather than regrowing inline historical narratives (Plans 0168, 0220).
//
// Historical readings and multi-plan close write-ups belong in docs/nfr/0N-*.md;
// detailed parked proposals belong in docs/backlog/*.md. This gate enforces
// NFR_WORD_CAP (5,500 whitespace-separated words) on docs/nfr.md and
// BACKLOG_WORD_CAP (3,000 whitespace-separated words) on docs/backlog.md in CI
// and scripts/ci-cheap.mjs.
//
// Usage:  node scripts/check-nfr-words.mjs [root]
//         node scripts/check-nfr-words.mjs --self-test
// Exit 0 = docs/nfr.md and docs/backlog.md exist and are within their word caps.
// Exit 1 = either file is missing or exceeds its word cap.

import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
export const NFR_PATH = "docs/nfr.md";
export const NFR_WORD_CAP = 5500;
export const BACKLOG_PATH = "docs/backlog.md";
export const BACKLOG_WORD_CAP = 3000;

export const DOC_CAPS = [
  {
    path: NFR_PATH,
    cap: NFR_WORD_CAP,
    floor: 500,
    remedy: "move historical close narratives to docs/nfr/0N-*.md",
  },
  {
    path: BACKLOG_PATH,
    cap: BACKLOG_WORD_CAP,
    floor: 200,
    remedy: "move parked detail to docs/backlog/*.md or delete retired items",
  },
];

export function countWords(text) {
  return text.split(/\s+/).filter(Boolean).length;
}

export function check(root = REPO_ROOT) {
  const counts = {};
  const findings = [];
  for (const { path, cap, remedy } of DOC_CAPS) {
    const full = resolve(root, path);
    if (!existsSync(full)) {
      counts[path] = 0;
      findings.push(`${path} -> missing`);
      continue;
    }
    const words = countWords(readFileSync(full, "utf8"));
    counts[path] = words;
    if (words > cap) {
      findings.push(`${path} -> ${words} words, cap ${cap}: ${remedy}`);
    }
  }
  return {
    words: counts[NFR_PATH],
    backlogWords: counts[BACKLOG_PATH],
    counts,
    findings,
  };
}

function selfTest() {
  const tmp = mkdtempSync(join(tmpdir(), "check-nfr-words-"));
  try {
    const missing = check(tmp);
    if (missing.findings.length !== 2) {
      throw new Error(`expected 2 findings for missing files, got ${missing.findings.length}`);
    }

    mkdirSync(join(tmp, "docs"), { recursive: true });
    const nfrAtCap = Array(NFR_WORD_CAP).fill("word").join(" ");
    const backlogAtCap = Array(BACKLOG_WORD_CAP).fill("word").join(" ");
    writeFileSync(join(tmp, NFR_PATH), nfrAtCap + "\n");
    writeFileSync(join(tmp, BACKLOG_PATH), backlogAtCap + "\n");
    const ok = check(tmp);
    if (
      ok.words !== NFR_WORD_CAP ||
      ok.backlogWords !== BACKLOG_WORD_CAP ||
      ok.findings.length !== 0
    ) {
      throw new Error(
        `expected pass at caps, got nfr=${ok.words} backlog=${ok.backlogWords} findings=${ok.findings.length}`,
      );
    }

    writeFileSync(join(tmp, NFR_PATH), nfrAtCap + " extra\n");
    const overNfr = check(tmp);
    if (overNfr.words !== NFR_WORD_CAP + 1 || overNfr.findings.length !== 1) {
      throw new Error(
        `expected 1 finding at ${NFR_WORD_CAP + 1} nfr words, got ${overNfr.words} / ${overNfr.findings.length}`,
      );
    }

    writeFileSync(join(tmp, NFR_PATH), nfrAtCap + "\n");
    writeFileSync(join(tmp, BACKLOG_PATH), backlogAtCap + " extra\n");
    const overBacklog = check(tmp);
    if (overBacklog.backlogWords !== BACKLOG_WORD_CAP + 1 || overBacklog.findings.length !== 1) {
      throw new Error(
        `expected 1 finding at ${BACKLOG_WORD_CAP + 1} backlog words, got ${overBacklog.backlogWords} / ${overBacklog.findings.length}`,
      );
    }
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }

  const repo = check(REPO_ROOT);
  if (repo.findings.length !== 0) {
    throw new Error(`repo check failed: ${repo.findings.join("; ")}`);
  }
  for (const { path, floor } of DOC_CAPS) {
    if (repo.counts[path] < floor) {
      throw new Error(`repo ${path} word count ${repo.counts[path]} below non-vacuity floor ${floor}`);
    }
  }
  console.log(
    `check-nfr-words self-test ok (repo ${NFR_PATH}: ${repo.words}/${NFR_WORD_CAP}, ${BACKLOG_PATH}: ${repo.backlogWords}/${BACKLOG_WORD_CAP} words)`,
  );
}

function main(args) {
  if (args.includes("--self-test")) {
    selfTest();
    return;
  }
  const root = args[0] ? resolve(args[0]) : REPO_ROOT;
  const { counts, findings } = check(root);
  if (findings.length) {
    for (const f of findings) console.error(f);
    process.exit(1);
  }
  const summary = DOC_CAPS.map(({ path, cap }) => `${path} ${counts[path]}/${cap}`).join(", ");
  console.log(`doc words: ${summary}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
