#!/usr/bin/env node
// Pure-Node website hygiene gate (ADR-0147, Plan 0208).
//
// Runs in < 200 ms without site/node_modules:
//   - exact three-component semver pins in site/package.json (no ^, ~, *, >, <, =, git)
//   - Node engine floor >= 22 and committed site/yarn.lock
//   - <= 300 lines per .astro file under site/src/
//   - existence of every curated/hero shots.json key and its docs/images/*.webp file
//   - .do/app.yaml static site config, canonical domain and 301 redirect rules
//   - @svet_voxel channel boundary (no personal website or non-@svet_voxel X/Twitter handles)
//   - clean sync-site.mjs --check (12 crates API extraction, llms.txt cap, zero disk drift)
//
// Usage: node scripts/check-site.mjs [root]
// Exit:  0 = clean, 1 = findings printed one per line.

import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { CURATED_SHOTS, HERO_SHOT_ID, readWebpDimensions, syncSite } from "./sync-site.mjs";

export const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
export const MAX_ASTRO_LINES = 300;
export const SHOWCASE_CAP_BYTES = 220_000;
const EXACT_SEMVER = /^\d+\.\d+\.\d+$/;
const REQUIRED_SHOWCASE_PLATES = [
  "mountains-lake-steps",
  "mountains-lake-normals",
  "castle-portal-steps",
  "svet-editor-specimens",
];

const REQUIRED_ALIAS_DOMAINS = [
  "www.svetengine.com",
  "svetengine.org",
  "www.svetengine.org",
];

/** Recursively collect files under `dir` matching `predicate`. */
function walkFiles(dir, predicate, out = []) {
  if (!existsSync(dir)) return out;
  const entries = readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
    a.name.localeCompare(b.name),
  );
  for (const entry of entries) {
    const abs = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "node_modules" || entry.name === "dist" || entry.name === ".astro") {
        continue;
      }
      walkFiles(abs, predicate, out);
    } else if (entry.isFile() && predicate(entry.name)) {
      out.push(abs);
    }
  }
  return out;
}

/** Check site/package.json exact semver pins, engines and lockfile. */
function checkPackageJson(root, findings) {
  const pkgPath = join(root, "site", "package.json");
  if (!existsSync(pkgPath)) {
    findings.push("site/package.json: missing");
    return;
  }
  let pkg;
  try {
    pkg = JSON.parse(readFileSync(pkgPath, "utf8"));
  } catch (err) {
    findings.push(`site/package.json: invalid JSON (${err.message})`);
    return;
  }

  const nodeEngine = pkg.engines?.node;
  if (typeof nodeEngine !== "string" || !nodeEngine.includes("22")) {
    findings.push(`site/package.json: engines.node must pin Node >=22 (got ${JSON.stringify(nodeEngine)})`);
  }

  for (const section of ["dependencies", "devDependencies"]) {
    const table = pkg[section];
    if (!table || typeof table !== "object") continue;
    for (const [dep, spec] of Object.entries(table)) {
      if (typeof spec !== "string" || !EXACT_SEMVER.test(spec)) {
        findings.push(
          `site/package.json [${section}]: \`${dep}\` must use an exact three-component pin "X.Y.Z" (got ${JSON.stringify(spec)})`,
        );
      }
    }
  }

  if (!existsSync(join(root, "site", "yarn.lock"))) {
    findings.push("site/yarn.lock: missing committed Yarn lockfile");
  }
}

/** Check every .astro file under site/src/ is <= MAX_ASTRO_LINES and respects channel boundary. */
function checkSiteSources(root, findings) {
  const srcDir = join(root, "site", "src");
  if (!existsSync(srcDir)) {
    findings.push("site/src: missing directory");
    return;
  }

  const astroFiles = walkFiles(srcDir, (name) => name.endsWith(".astro"));
  if (astroFiles.length === 0) {
    findings.push("site/src: no .astro files found");
  }
  for (const abs of astroFiles) {
    const rel = relative(root, abs).split("\\").join("/");
    const text = readFileSync(abs, "utf8");
    const lines = text.length === 0 ? 0 : text.replace(/\r?\n$/, "").split(/\r?\n/).length;
    if (lines > MAX_ASTRO_LINES) {
      findings.push(`${rel}: ${lines} lines exceeds cap of ${MAX_ASTRO_LINES}`);
    }
  }

  const textFiles = walkFiles(srcDir, (name) => /\.(astro|ts|js|mjs|css)$/.test(name));
  const syncSitePath = join(root, "scripts", "sync-site.mjs");
  if (existsSync(syncSitePath)) textFiles.push(syncSitePath);
  for (const abs of textFiles) {
    const rel = relative(root, abs).split("\\").join("/");
    if (rel.startsWith("site/src/generated/")) continue;
    const text = readFileSync(abs, "utf8");
    if (/igorkonovalov\.github\.io/i.test(text)) {
      findings.push(`${rel}: personal website cross-mention violates @svet_voxel channel boundary`);
    }
    for (const m of text.matchAll(/https?:\/\/(?:x\.com|twitter\.com)\/([A-Za-z0-9_]+)/gi)) {
      const handle = m[1].toLowerCase();
      if (handle !== "svet_voxel") {
        findings.push(
          `${rel}: X/Twitter link targets @${m[1]} instead of @svet_voxel`,
        );
      }
    }
  }
}

/** Verify every curated/hero shot key exists in docs/images/shots.json and on disk. */
function checkShots(root, findings) {
  const shotsPath = join(root, "docs", "images", "shots.json");
  if (!existsSync(shotsPath)) {
    findings.push("docs/images/shots.json: missing");
    return null;
  }
  let parsed;
  try {
    parsed = JSON.parse(readFileSync(shotsPath, "utf8"));
  } catch (err) {
    findings.push(`docs/images/shots.json: invalid JSON (${err.message})`);
    return null;
  }
  const shots = parsed.shots ?? {};
  const frozen = parsed.frozen ?? {};
  const heroRow = shots[HERO_SHOT_ID];
  if (!heroRow || typeof heroRow.file !== "string") {
    findings.push(`docs/images/shots.json: missing referenced shot key "${HERO_SHOT_ID}"`);
  } else if (!existsSync(join(root, "docs", "images", heroRow.file))) {
    findings.push(`docs/images/${heroRow.file}: missing image file for shot "${HERO_SHOT_ID}"`);
  }

  for (const spec of CURATED_SHOTS) {
    if (spec.frozen) {
      if (typeof spec.file !== "string" || frozen[spec.file] === undefined) {
        findings.push(
          `docs/images/shots.json: frozen curated shot "${spec.id}" (${spec.file}) missing from frozen map`,
        );
        continue;
      }
      if (typeof spec.cli !== "string" || !spec.cli.includes("cargo run")) {
        findings.push(`scripts/sync-site.mjs: frozen curated shot "${spec.id}" missing CLI metadata`);
      }
      const imgPath = join(root, "docs", "images", spec.file);
      if (!existsSync(imgPath)) {
        findings.push(`docs/images/${spec.file}: missing frozen image file for shot "${spec.id}"`);
      }
      continue;
    }
    const row = shots[spec.id];
    if (!row || typeof row.file !== "string") {
      findings.push(`docs/images/shots.json: missing referenced shot key "${spec.id}"`);
      continue;
    }
    const imgPath = join(root, "docs", "images", row.file);
    if (!existsSync(imgPath)) {
      findings.push(`docs/images/${row.file}: missing image file for shot "${spec.id}"`);
    }
  }
  return parsed;
}

/** Verify site/showcase.json plates, byte caps, reproduce commands and paired shot dimensions. */
function checkShowcase(root, shotsJson, findings) {
  const showcasePath = join(root, "site", "showcase.json");
  if (!existsSync(showcasePath)) {
    findings.push("site/showcase.json: missing showcase plate manifest");
    return;
  }
  let parsed;
  try {
    parsed = JSON.parse(readFileSync(showcasePath, "utf8"));
  } catch (err) {
    findings.push(`site/showcase.json: invalid JSON (${err.message})`);
    return;
  }
  const plates = parsed.plates;
  if (!plates || typeof plates !== "object" || Array.isArray(plates)) {
    findings.push("site/showcase.json: missing `plates` object");
    return;
  }

  for (const reqId of REQUIRED_SHOWCASE_PLATES) {
    if (!plates[reqId]) {
      findings.push(`site/showcase.json: missing required plate "${reqId}"`);
    }
  }

  const declaredFiles = new Set();
  const shots = shotsJson?.shots ?? {};
  const showcaseDir = join(root, "site", "public", "showcase");

  for (const [id, plate] of Object.entries(plates)) {
    if (!plate || typeof plate.file !== "string" || !/^[a-z0-9-]+\.webp$/.test(plate.file)) {
      findings.push(`site/showcase.json [${id}]: invalid file name ${JSON.stringify(plate?.file)}`);
      continue;
    }
    declaredFiles.add(plate.file);
    if (typeof plate.reproduce !== "string" || plate.reproduce.trim().length === 0) {
      findings.push(`site/showcase.json [${id}]: missing non-empty \`reproduce\` command`);
    }
    const cap = Number.isInteger(plate.cap_bytes) ? plate.cap_bytes : SHOWCASE_CAP_BYTES;
    if (cap > SHOWCASE_CAP_BYTES) {
      findings.push(
        `site/showcase.json [${id}]: cap_bytes ${cap} exceeds showcase limit ${SHOWCASE_CAP_BYTES}`,
      );
    }
    const filePath = join(showcaseDir, plate.file);
    if (!existsSync(filePath)) {
      findings.push(`site/public/showcase/${plate.file}: missing showcase plate for "${id}"`);
      continue;
    }
    const size = statSync(filePath).size;
    if (size > Math.min(cap, SHOWCASE_CAP_BYTES)) {
      findings.push(
        `site/public/showcase/${plate.file}: ${size} bytes exceeds cap of ${Math.min(cap, SHOWCASE_CAP_BYTES)}`,
      );
    }
    const plateDims = readWebpDimensions(readFileSync(filePath));
    if (typeof plate.matches_shot === "string") {
      const baseShot = shots[plate.matches_shot];
      if (!baseShot || typeof baseShot.file !== "string") {
        findings.push(
          `site/showcase.json [${id}]: matches_shot "${plate.matches_shot}" not found in docs/images/shots.json`,
        );
      } else {
        const basePath = join(root, "docs", "images", baseShot.file);
        if (!existsSync(basePath)) {
          findings.push(
            `site/showcase.json [${id}]: paired shot image docs/images/${baseShot.file} missing`,
          );
        } else {
          const baseDims = readWebpDimensions(readFileSync(basePath));
          if (plateDims.width !== baseDims.width || plateDims.height !== baseDims.height) {
            findings.push(
              `site/public/showcase/${plate.file}: dimensions ${plateDims.width}x${plateDims.height} do not match paired docs/images/${baseShot.file} (${baseDims.width}x${baseDims.height})`,
            );
          }
        }
      }
    } else if (Number.isInteger(plate.width) && Number.isInteger(plate.height)) {
      if (plateDims.width !== plate.width || plateDims.height !== plate.height) {
        findings.push(
          `site/public/showcase/${plate.file}: dimensions ${plateDims.width}x${plateDims.height} do not match declared ${plate.width}x${plate.height}`,
        );
      }
    } else {
      findings.push(
        `site/showcase.json [${id}]: must declare either \`matches_shot\` or \`width\`/\`height\``,
      );
    }
  }

  if (existsSync(showcaseDir)) {
    for (const entry of readdirSync(showcaseDir, { withFileTypes: true })) {
      if (entry.isFile() && /\.(webp|png|jpe?g)$/i.test(entry.name) && !declaredFiles.has(entry.name)) {
        findings.push(
          `site/public/showcase/${entry.name}: undeclared showcase image (add to site/showcase.json or delete)`,
        );
      }
    }
  }
}

/** Verify .do/app.yaml static site config, domains and 301 redirect rules. */
function checkAppYaml(root, findings) {
  const yamlPath = join(root, ".do", "app.yaml");
  if (!existsSync(yamlPath)) {
    findings.push(".do/app.yaml: missing DigitalOcean App Platform spec");
    return;
  }
  const text = readFileSync(yamlPath, "utf8").replace(/\r\n/g, "\n");

  const requiredSnippets = [
    ["name: svet-website", "missing static site name `svet-website`"],
    ["source_dir: /", "missing `source_dir: /`"],
    ["dockerfile_path: site/Dockerfile", "missing `dockerfile_path: site/Dockerfile`"],
    ["output_dir: /app/site/dist", "missing `output_dir: /app/site/dist`"],
    ["domain: svetengine.com", "missing primary domain `svetengine.com`"],
  ];
  for (const [needle, msg] of requiredSnippets) {
    if (!text.includes(needle)) findings.push(`.do/app.yaml: ${msg}`);
  }
  if (!/error_document:\s*404\.html/.test(text)) {
    findings.push(".do/app.yaml: missing `error_document: 404.html`");
  }

  const dockerfilePath = join(root, "site", "Dockerfile");
  if (!existsSync(dockerfilePath)) {
    findings.push("site/Dockerfile: missing Dockerfile referenced by .do/app.yaml");
  } else {
    const dockerText = readFileSync(dockerfilePath, "utf8").replace(/\r\n/g, "\n");
    const dockerSnippets = [
      [
        "yarn --cwd site install --frozen-lockfile",
        "must run `yarn --cwd site install --frozen-lockfile`",
      ],
      ["node scripts/sync-site.mjs", "must run `node scripts/sync-site.mjs`"],
      ["yarn --cwd site build", "must run `yarn --cwd site build`"],
    ];
    for (const [needle, msg] of dockerSnippets) {
      if (!dockerText.includes(needle)) findings.push(`site/Dockerfile: ${msg}`);
    }
  }
  if (!/domain:\s*svetengine\.com\s*\n\s*type:\s*PRIMARY/.test(text)) {
    findings.push(".do/app.yaml: `svetengine.com` must be declared with `type: PRIMARY`");
  }

  for (const alias of REQUIRED_ALIAS_DOMAINS) {
    const escaped = alias.replace(/\./g, "\\.");
    if (!new RegExp(`domain:\\s*${escaped}\\s*\\n\\s*type:\\s*ALIAS`).test(text)) {
      findings.push(`.do/app.yaml: missing ALIAS domain \`${alias}\``);
    }
    const ruleRe = new RegExp(
      `exact:\\s*${escaped}\\s*\\n\\s*redirect:\\s*\\n\\s*authority:\\s*svetengine\\.com\\s*\\n\\s*redirect_code:\\s*301`,
    );
    if (!ruleRe.test(text)) {
      findings.push(
        `.do/app.yaml: missing 301 redirect ingress rule from \`${alias}\` to \`svetengine.com\``,
      );
    }
  }

  if (
    !/exact:\s*svetengine\.com\s*\n\s*path:\s*\n\s*prefix:\s*\/\s*\n\s*component:\s*\n\s*name:\s*svet-website/.test(
      text,
    )
  ) {
    findings.push(".do/app.yaml: missing ingress route from `svetengine.com` (`/`) to `svet-website`");
  }
}

/** Run all website hygiene checks against `root`. */
export async function checkSite(root = REPO_ROOT) {
  const t0 = performance.now();
  const findings = [];
  checkPackageJson(root, findings);
  checkSiteSources(root, findings);
  const shotsJson = checkShots(root, findings);
  checkShowcase(root, shotsJson, findings);
  checkAppYaml(root, findings);

  try {
    const syncRes = await syncSite(root, { checkOnly: true });
    if (!syncRes.ok) {
      findings.push(...syncRes.drifts);
    }
  } catch (err) {
    findings.push(`sync-site --check: ${err.message}`);
  }

  return { ok: findings.length === 0, findings, ms: performance.now() - t0 };
}

async function main(argv) {
  const root = resolve(argv[0] ?? REPO_ROOT);
  const res = await checkSite(root);
  if (!res.ok) {
    for (const f of res.findings) console.error(f);
    console.error(`${res.findings.length} finding(s)`);
    return 1;
  }
  console.log(`site hygiene clean (${res.ms.toFixed(0)} ms)`);
  return 0;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (err) => {
      console.error(err.message);
      process.exit(2);
    },
  );
}
