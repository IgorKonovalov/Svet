#!/usr/bin/env node
// CI's cheap steps, run locally: every step of .github/workflows/ci.yml whose `run:` is one line
// starting `node scripts/`, `node --test ` or `cargo doc `, with the workflow's and the step's
// `env:`. The gate, GPU, guest, example, clippy and fmt steps are left to their own commands.
//
//   node scripts/ci-cheap.mjs [root]              run the cheap steps, a line each; exit 1 on a failure
//   node scripts/ci-cheap.mjs --no-cargo [root]   skip `cargo doc` steps (for `lane.sh tip`)
//   node scripts/ci-cheap.mjs --list [root]       print each step as `run` or `skip (<why>)`; run none
//   node scripts/ci-cheap.mjs --jobs N            steps at once (default 4)
//
// `root` holds `.github/workflows/ci.yml` and is each step's working directory (default this
// repository); scripts/fixtures/ci-cheap is the seeded tree its test runs. A step's `if:` is read
// in the form `[steps.changes.outputs.rust == 'true' [&& ]]runner.os == '<OS>'` (or the rust-change
// guard alone, assumed true locally); any other condition skips the step. An `env:` value is a
// literal or `${{ runner.os == '<OS>' && '<a>' || '<b>' }}`; any other expression is an error
// (exit 2), so a step never runs with an env CI does not give it.
//
// The YAML reader knows only the shapes ci.yml uses: `steps:` lists of `- key: value` items, `|`
// block scalars and one-level `env:` maps. Each step runs as GitHub's `shell: bash` does
// (`bash --noprofile --norc -eo pipefail -c`). A failed step's last 40 output lines follow its
// line, without colour codes.

import { readFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawn } from "node:child_process";

export const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const CHEAP = /^(node (scripts\/|--test )|cargo doc )/;
const TAIL = 40;

/** This machine's OS as GitHub's `runner.os` names it. */
export function runnerOs(platform = process.platform) {
  return { linux: "Linux", win32: "Windows", darwin: "macOS" }[platform] ?? platform;
}

function unquote(v) {
  const t = v.trim();
  if (t.length >= 2 && (t[0] === '"' || t[0] === "'") && t.at(-1) === t[0]) return t.slice(1, -1);
  return t;
}

const indentOf = (line) => line.length - line.trimStart().length;
const skippable = (line) => line.trim() === "" || line.trimStart().startsWith("#");

/** A block of `key: value` lines deeper than `indent`, from `i`; returns [map, next index]. */
function readMap(lines, i, indent) {
  const map = {};
  while (i < lines.length && (skippable(lines[i]) || indentOf(lines[i]) > indent)) {
    const m = lines[i].trim().match(/^([\w-]+):\s*(.*)$/);
    if (m && !skippable(lines[i])) map[m[1]] = unquote(m[2]);
    i++;
  }
  return [map, i];
}

/** A `|` block scalar's lines deeper than `indent`, from `i`, dedented; returns [text, next]. */
function readBlock(lines, i, indent) {
  const body = [];
  while (i < lines.length && (lines[i].trim() === "" || indentOf(lines[i]) > indent)) {
    body.push(lines[i++]);
  }
  while (body.length && body.at(-1).trim() === "") body.pop();
  const cut = Math.min(...body.filter((l) => l.trim()).map(indentOf));
  return [body.map((l) => l.slice(cut)).join("\n"), i];
}

/** The workflow's top-level `env:` and every job's steps, in file order. */
export function parseWorkflow(text) {
  const lines = text.split(/\r?\n/);
  let env = {};
  const steps = [];
  let job = null;
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (/^env:\s*$/.test(line)) {
      [env, i] = readMap(lines, i + 1, 0);
      continue;
    }
    const jm = line.match(/^ {2}([\w-]+):\s*$/);
    if (jm) job = jm[1];
    if (!/^\s*steps:\s*$/.test(line)) {
      i++;
      continue;
    }
    const stepsIndent = indentOf(line);
    i++;
    let step = null;
    let keyIndent = -1;
    while (i < lines.length) {
      const l = lines[i];
      if (skippable(l)) {
        i++;
        continue;
      }
      const ind = indentOf(l);
      if (ind <= stepsIndent) break;
      let rest = l.trim();
      if (rest.startsWith("- ")) {
        step = { job, env: {} };
        steps.push(step);
        keyIndent = ind + 2;
        rest = rest.slice(2);
      } else if (ind !== keyIndent || !step) {
        throw new Error(`ci-cheap: unexpected line ${i + 1}: ${l}`);
      }
      const m = rest.match(/^([\w-]+):\s*(.*)$/);
      if (!m) throw new Error(`ci-cheap: unexpected line ${i + 1}: ${l}`);
      const [, key, value] = m;
      if (/^[|>][-+]?$/.test(value)) {
        [step[key], i] = readBlock(lines, i + 1, keyIndent);
      } else if (value === "" && key === "env") {
        [step.env, i] = readMap(lines, i + 1, keyIndent);
      } else if (value === "") {
        [step[key], i] = readMap(lines, i + 1, keyIndent);
      } else {
        step[key] = unquote(value);
        i++;
      }
    }
  }
  return { env, steps };
}

/** An `env:` value as CI gives it on `os`. */
export function envValue(value, os) {
  const m = value.match(/^\$\{\{\s*(.*?)\s*\}\}$/);
  if (!m) {
    if (value.includes("${{")) throw new Error(`ci-cheap: unsupported env expression: ${value}`);
    return value;
  }
  const t = m[1].match(/^runner\.os == '([^']*)' && '([^']*)' \|\| '([^']*)'$/);
  if (!t) throw new Error(`ci-cheap: unsupported env expression: ${value}`);
  return t[1] === os ? t[2] : t[3];
}

/** `{ run: true }` for a cheap step that runs on `os`, else `{ run: false, why }`. */
export function classify(step, os, { noCargo = false } = {}) {
  if (step.run === undefined) return { run: false, why: "no run:" };
  if (step.run.includes("\n") || !CHEAP.test(step.run)) return { run: false, why: "not cheap" };
  if (noCargo && /^cargo\b/.test(step.run)) return { run: false, why: "--no-cargo" };
  if (step.if !== undefined) {
    const cond = step.if.replace(/^steps\.changes\.outputs\.rust == 'true'(?: && )?/, "");
    if (cond !== "") {
      const m = cond.match(/^runner\.os == '([^']*)'$/);
      if (!m) return { run: false, why: `if: ${step.if}` };
      if (m[1] !== os) return { run: false, why: `${m[1]} only` };
    }
  }
  return { run: true };
}

export const stepName = (step) =>
  step.name ?? (step.run !== undefined ? `run: ${step.run.split("\n")[0]}` : `uses: ${step.uses}`);

/** The steps to run on `os`, each with its full env; `skipped` holds the rest with the reason. */
export function plan(text, os, options = {}) {
  const { env, steps } = parseWorkflow(text);
  const run = [];
  const skipped = [];
  for (const step of steps) {
    const c = classify(step, os, options);
    if (!c.run) {
      skipped.push({ name: stepName(step), job: step.job, why: c.why });
      continue;
    }
    const full = {};
    for (const [k, v] of Object.entries({ ...env, ...step.env })) full[k] = envValue(v, os);
    run.push({ name: stepName(step), job: step.job, run: step.run, env: full });
  }
  return { run, skipped };
}

function runStep(step, root) {
  const t0 = performance.now();
  return new Promise((done) => {
    const simpleNode =
      step.run.startsWith("node scripts/") && !/[|&;<>()$`\\"'*?]/.test(step.run);
    const [cmd, args] = simpleNode
      ? [process.execPath, step.run.trim().split(/\s+/).slice(1)]
      : ["bash", ["--noprofile", "--norc", "-eo", "pipefail", "-c", step.run]];
    const child = spawn(cmd, args, {
      cwd: root,
      env: { ...process.env, ...step.env },
      stdio: ["ignore", "pipe", "pipe"],
    });
    let out = "";
    child.stdout.on("data", (d) => (out += d));
    child.stderr.on("data", (d) => (out += d));
    child.on("close", (code, signal) =>
      done({ ok: code === 0, code: code ?? signal, out, secs: (performance.now() - t0) / 1000 }),
    );
  });
}

/** Runs `steps` at most `jobs` at once; results in the steps' order. */
export async function runAll(steps, root, jobs) {
  const results = new Array(steps.length);
  let next = 0;
  const worker = async () => {
    while (next < steps.length) {
      const k = next++;
      results[k] = await runStep(steps[k], root);
    }
  };
  await Promise.all(Array.from({ length: Math.max(1, jobs) }, worker));
  return results;
}

async function main(argv) {
  let list = false;
  let noCargo = false;
  let jobs = Math.min(Math.max(4, availableParallelism()), 8);
  let root = REPO_ROOT;
  for (let k = 0; k < argv.length; k++) {
    if (argv[k] === "--list") list = true;
    else if (argv[k] === "--no-cargo") noCargo = true;
    else if (argv[k] === "--jobs") jobs = Number(argv[++k]);
    else if (argv[k].startsWith("--")) throw new Error(`ci-cheap: unknown flag ${argv[k]}`);
    else root = resolve(argv[k]);
  }
  if (!Number.isInteger(jobs) || jobs < 1) {
    throw new Error("ci-cheap: --jobs takes a positive integer");
  }
  const os = runnerOs();
  const p = plan(readFileSync(resolve(root, ".github/workflows/ci.yml"), "utf8"), os, { noCargo });
  if (list) {
    for (const s of p.run) console.log(`run   ${s.job}: ${s.name}`);
    for (const s of p.skipped) console.log(`skip  ${s.job}: ${s.name} (${s.why})`);
    return 0;
  }
  const t0 = performance.now();
  const results = await runAll(p.run, root, jobs);
  let failed = 0;
  p.run.forEach((s, k) => {
    const r = results[k];
    console.log(`${r.ok ? "ok  " : "FAIL"} ${r.secs.toFixed(1).padStart(6)}s  ${s.name}`);
    if (!r.ok) {
      failed++;
      // CI's CARGO_TERM_COLOR=always colours cargo's output; the tail is printed plain.
      const tail = r.out.replace(/\x1b\[[0-9;]*m/g, "").trimEnd().split("\n").slice(-TAIL);
      console.log(`       exit ${r.code}; last ${tail.length} lines:`);
      for (const line of tail) console.log(`       | ${line}`);
    }
  });
  const wall = ((performance.now() - t0) / 1000).toFixed(1);
  const passed = p.run.length - failed;
  console.log(
    `${passed}/${p.run.length} cheap steps passed in ${wall}s (${os}); ${p.skipped.length} skipped`,
  );
  return failed ? 1 : 0;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (e) => {
      console.error(e.message);
      process.exit(2);
    },
  );
}
