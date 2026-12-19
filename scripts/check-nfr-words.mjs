#!/usr/bin/env node
// Assert that docs/nfr.md stays a compact standings table rather than regrowing
// inline close narratives (Plan 0168).
//
// Historical readings and multi-plan close write-ups belong in docs/nfr/0N-*.md;
// docs/nfr.md keeps only the current standings and pointers. A manual cut alone
// regrew 21% in three days before index caps landed, so this gate enforces
// NFR_WORD_CAP (5,500 whitespace-separated words) in CI and scripts/ci-cheap.mjs.
//
// Usage:  node scripts/check-nfr-words.mjs [root]
//         node scripts/check-nfr-words.mjs --self-test
// Exit 0 = docs/nfr.md exists and is within NFR_WORD_CAP words.
// Exit 1 = docs/nfr.md is missing or exceeds NFR_WORD_CAP words.

import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
export const NFR_PATH = "docs/nfr.md";
export const NFR_WORD_CAP = 5500;
const REPO_WORD_FLOOR = 500;

export function countWords(text) {
  return text.split(/\s+/).filter(Boolean).length;
}

export function check(root = REPO_ROOT) {
  const full = resolve(root, NFR_PATH);
  if (!existsSync(full)) {
    return {
      words: 0,
      findings: [`${NFR_PATH} -> missing`],
    };
  }
  const words = countWords(readFileSync(full, "utf8"));
  const findings = [];
  if (words > NFR_WORD_CAP) {
    findings.push(
      `${NFR_PATH} -> ${words} words, cap ${NFR_WORD_CAP}: move historical close narratives to docs/nfr/0N-*.md`,
    );
  }
  return { words, findings };
}

function selfTest() {
  const tmp = mkdtempSync(join(tmpdir(), "check-nfr-words-"));
  try {
    const missing = check(tmp);
    if (missing.findings.length !== 1) {
      throw new Error(`expected 1 finding for missing file, got ${missing.findings.length}`);
    }

    mkdirSync(join(tmp, "docs"), { recursive: true });
    const atCap = Array(NFR_WORD_CAP).fill("word").join(" ");
    writeFileSync(join(tmp, NFR_PATH), atCap + "\n");
    const ok = check(tmp);
    if (ok.words !== NFR_WORD_CAP || ok.findings.length !== 0) {
      throw new Error(`expected pass at ${NFR_WORD_CAP} words, got ${ok.words} / ${ok.findings.length}`);
    }

    writeFileSync(join(tmp, NFR_PATH), atCap + " extra\n");
    const over = check(tmp);
    if (over.words !== NFR_WORD_CAP + 1 || over.findings.length !== 1) {
      throw new Error(`expected 1 finding at ${NFR_WORD_CAP + 1} words, got ${over.words} / ${over.findings.length}`);
    }
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }

  const repo = check(REPO_ROOT);
  if (repo.findings.length !== 0) {
    throw new Error(`repo check failed: ${repo.findings.join("; ")}`);
  }
  if (repo.words < REPO_WORD_FLOOR) {
    throw new Error(`repo ${NFR_PATH} word count ${repo.words} below non-vacuity floor ${REPO_WORD_FLOOR}`);
  }
  console.log(`check-nfr-words self-test ok (repo ${NFR_PATH}: ${repo.words}/${NFR_WORD_CAP} words)`);
}

function main(args) {
  if (args.includes("--self-test")) {
    selfTest();
    return;
  }
  const root = args[0] ? resolve(args[0]) : REPO_ROOT;
  const { words, findings } = check(root);
  if (findings.length) {
    for (const f of findings) console.error(f);
    process.exit(1);
  }
  console.log(`nfr words: ${NFR_PATH} ${words}/${NFR_WORD_CAP}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
