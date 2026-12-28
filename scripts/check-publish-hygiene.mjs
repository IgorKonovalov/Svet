#!/usr/bin/env node
// Pure-Node crates.io manifest hygiene gate (ADR-0145, Plan 0206).
//
// Runs in < 0.2 s without invoking cargo: verifies every published crate's crates.io and
// docs.rs metadata, `publish = false` on every other workspace member, three-component semver
// caret requirements (`"X.Y.Z"`, no `"="` or `"*"`), matching workspace versions across
// `svet*` entries, versionless workspace `[dev-dependencies]` in published crates, and valid
// crates.io keyword/category slugs.
//
// Usage: node scripts/check-publish-hygiene.mjs [root]
// Exit:  0 = clean, 1 = findings printed one per line.

import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

export const PUBLISHED_CRATES = [
  "svet",
  "svet-app",
  "svet-assets",
  "svet-audio",
  "svet-entity",
  "svet-net",
  "svet-physics",
  "svet-render",
  "svet-runtime",
  "svet-script-wasm",
  "svet-sim",
  "svet-world",
];

const DOCS_RS_ALL_FEATURES = new Set(["svet", "svet-runtime", "svet-script-wasm"]);

// Official crates.io category slugs (https://crates.io/categories).
export const VALID_CATEGORIES = new Set([
  "accessibility",
  "aerospace",
  "aerospace::drones",
  "aerospace::protocols",
  "aerospace::simulation",
  "aerospace::space-protocols",
  "aerospace::unmanned-aerial-vehicles",
  "algorithms",
  "api-bindings",
  "asynchronous",
  "authentication",
  "caching",
  "command-line-interface",
  "command-line-utilities",
  "compilers",
  "compression",
  "computer-vision",
  "concurrency",
  "config",
  "cryptography",
  "cryptography::cryptocurrencies",
  "data-structures",
  "database",
  "database-implementations",
  "date-and-time",
  "development-tools",
  "development-tools::build-utils",
  "development-tools::cargo-plugins",
  "development-tools::debugging",
  "development-tools::ffi",
  "development-tools::procedural-macro-helpers",
  "development-tools::profiling",
  "development-tools::testing",
  "email",
  "embedded",
  "emulators",
  "encoding",
  "external-ffi-bindings",
  "filesystem",
  "finance",
  "game-development",
  "game-engines",
  "games",
  "graphics",
  "gui",
  "hardware-support",
  "internationalization",
  "localization",
  "mathematics",
  "memory-management",
  "multimedia",
  "multimedia::audio",
  "multimedia::encoding",
  "multimedia::images",
  "multimedia::video",
  "network-programming",
  "no-std",
  "no-std::no-alloc",
  "os",
  "os::freebsd-apis",
  "os::linux-apis",
  "os::macos-apis",
  "os::unix-apis",
  "os::windows-apis",
  "parser-implementations",
  "parsing",
  "rendering",
  "rendering::data-formats",
  "rendering::engine",
  "rendering::graphics-api",
  "science",
  "science::bioinformatics",
  "science::geo",
  "science::neuroscience",
  "science::robotics",
  "simulation",
  "template-engine",
  "text-editors",
  "text-processing",
  "value-formatting",
  "visualization",
  "wasm",
  "web-programming",
  "web-programming::http-client",
  "web-programming::http-server",
  "web-programming::websocket",
]);

const SEMVER_CARET = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;
const KEYWORD_RE = /^[a-zA-Z0-9][a-zA-Z0-9_-]*$/;

/** Strip `# ...` comments outside quoted strings on a single line. */
function stripComment(line) {
  let quote = null;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quote) {
      if (c === "\\" && quote === '"') {
        i++;
      } else if (c === quote) {
        quote = null;
      }
    } else if (c === '"' || c === "'") {
      quote = c;
    } else if (c === "#") {
      return line.slice(0, i);
    }
  }
  return line;
}

/** Count net `[`/`]` and `{`/`}` nesting outside quoted strings. */
function bracketDelta(text) {
  let quote = null;
  let delta = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quote) {
      if (c === "\\" && quote === '"') i++;
      else if (c === quote) quote = null;
    } else if (c === '"' || c === "'") {
      quote = c;
    } else if (c === "[" || c === "{") {
      delta++;
    } else if (c === "]" || c === "}") {
      delta--;
    }
  }
  return delta;
}

/** Split `body` by top-level commas outside quotes, brackets and braces. */
function splitTopLevel(body) {
  const parts = [];
  let quote = null;
  let depth = 0;
  let start = 0;
  for (let i = 0; i < body.length; i++) {
    const c = body[i];
    if (quote) {
      if (c === "\\" && quote === '"') i++;
      else if (c === quote) quote = null;
    } else if (c === '"' || c === "'") {
      quote = c;
    } else if (c === "[" || c === "{") {
      depth++;
    } else if (c === "]" || c === "}") {
      depth--;
    } else if (c === "," && depth === 0) {
      const part = body.slice(start, i).trim();
      if (part) parts.push(part);
      start = i + 1;
    }
  }
  const tail = body.slice(start).trim();
  if (tail) parts.push(tail);
  return parts;
}

/** Parse a TOML literal value (string, bool, number, array, inline table). */
function parseValue(raw) {
  const s = raw.trim();
  if (s === "true") return true;
  if (s === "false") return false;
  if (/^-?\d+(?:\.\d+)?$/.test(s)) return Number(s);
  if ((s.startsWith('"') && s.endsWith('"')) || (s.startsWith("'") && s.endsWith("'"))) {
    return s.startsWith('"') ? JSON.parse(s) : s.slice(1, -1);
  }
  if (s.startsWith("[") && s.endsWith("]")) {
    return splitTopLevel(s.slice(1, -1)).map(parseValue);
  }
  if (s.startsWith("{") && s.endsWith("}")) {
    const obj = {};
    for (const entry of splitTopLevel(s.slice(1, -1))) {
      const eq = entry.indexOf("=");
      if (eq < 0) continue;
      const key = entry.slice(0, eq).trim().replace(/^["']|["']$/g, "");
      obj[key] = parseValue(entry.slice(eq + 1));
    }
    return obj;
  }
  return s;
}

/** Minimal TOML section reader covering Cargo.toml manifests. */
export function parseCargoToml(text) {
  const sections = {};
  let current = "";
  sections[current] = {};
  const lines = text.split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    const clean = stripComment(lines[i]).trim();
    if (!clean) continue;
    if (clean.startsWith("[[")) {
      current = "__array__";
      continue;
    }
    if (clean.startsWith("[") && clean.endsWith("]")) {
      current = clean.slice(1, -1).trim();
      if (!sections[current]) sections[current] = {};
      continue;
    }
    if (current === "__array__") continue;
    const eq = clean.indexOf("=");
    if (eq < 0) continue;
    const key = clean.slice(0, eq).trim();
    let val = clean.slice(eq + 1).trim();
    let depth = bracketDelta(val);
    while (depth > 0 && i + 1 < lines.length) {
      const next = stripComment(lines[++i]).trim();
      val += " " + next;
      depth += bracketDelta(next);
    }
    const target = sections[current];
    const parsed = parseValue(val);
    if (key.includes(".") && !key.startsWith('"') && !key.startsWith("'")) {
      const [head, ...rest] = key.split(".").map((k) => k.trim());
      if (typeof target[head] !== "object" || target[head] === null || Array.isArray(target[head])) {
        target[head] = {};
      }
      target[head][rest.join(".")] = parsed;
    } else {
      target[key.replace(/^["']|["']$/g, "")] = parsed;
    }
  }
  return sections;
}

/** Expand workspace member patterns (exact paths or trailing `/*` globs). */
function expandMembers(root, patterns) {
  const dirs = [];
  for (const pat of patterns) {
    if (pat.endsWith("/*")) {
      const base = pat.slice(0, -2);
      const absBase = join(root, base);
      if (!existsSync(absBase)) continue;
      for (const entry of readdirSync(absBase, { withFileTypes: true })) {
        if (!entry.isDirectory()) continue;
        const rel = `${base}/${entry.name}`;
        if (existsSync(join(root, rel, "Cargo.toml"))) dirs.push(rel);
      }
    } else if (existsSync(join(root, pat, "Cargo.toml"))) {
      dirs.push(pat);
    }
  }
  return [...new Set(dirs)].sort();
}

function depVersion(spec) {
  if (typeof spec === "string") return spec;
  if (spec && typeof spec === "object" && typeof spec.version === "string") return spec.version;
  return null;
}

function checkVersionReq(where, depName, version, findings) {
  if (version.startsWith("=")) {
    findings.push(`${where}: dependency \`${depName}\` uses exact pin "${version}"; use three-component semver caret "X.Y.Z"`);
  } else if (version.includes("*")) {
    findings.push(`${where}: dependency \`${depName}\` uses wildcard "${version}"`);
  } else if (!SEMVER_CARET.test(version)) {
    findings.push(`${where}: dependency \`${depName}\` version "${version}" is not a three-component semver caret "X.Y.Z"`);
  }
}

function isUnpublishedPath(relDir, pkgName) {
  return (
    relDir.startsWith("apps/") ||
    relDir.includes("/guests/") ||
    pkgName === "svet-dst"
  );
}

/** Check a workspace root and return an array of finding lines. */
export function check(root = REPO_ROOT) {
  const findings = [];
  const rootPath = join(root, "Cargo.toml");
  if (!existsSync(rootPath)) {
    return [`Cargo.toml: missing workspace manifest`];
  }
  const rootToml = parseCargoToml(readFileSync(rootPath, "utf8"));
  const ws = rootToml.workspace ?? {};
  const wsPkg = rootToml["workspace.package"] ?? {};
  const wsDeps = rootToml["workspace.dependencies"] ?? {};

  const wsVersion = wsPkg.version;
  if (typeof wsVersion !== "string" || !SEMVER_CARET.test(wsVersion)) {
    findings.push(`Cargo.toml: [workspace.package].version must be "X.Y.Z", got ${JSON.stringify(wsVersion)}`);
  }
  if (typeof wsPkg.homepage !== "string" || !wsPkg.homepage.startsWith("https://")) {
    findings.push(`Cargo.toml: [workspace.package].homepage must be an https:// URL`);
  }
  if (typeof wsPkg.readme !== "string" || !existsSync(join(root, wsPkg.readme))) {
    findings.push(`Cargo.toml: [workspace.package].readme must point to an existing file (got ${JSON.stringify(wsPkg.readme)})`);
  }

  const memberDirs = expandMembers(root, Array.isArray(ws.members) ? ws.members : []);
  const members = new Map();
  for (const dir of memberDirs) {
    const manifestRel = `${dir}/Cargo.toml`;
    const toml = parseCargoToml(readFileSync(join(root, manifestRel), "utf8"));
    const pkg = toml.package ?? {};
    const name = pkg.name;
    if (typeof name !== "string") {
      findings.push(`${manifestRel}: missing [package].name`);
      continue;
    }
    members.set(name, { dir, manifestRel, toml, pkg, publish: pkg.publish !== false });
  }

  // Validate [workspace.dependencies].
  for (const [depName, spec] of Object.entries(wsDeps)) {
    const ver = depVersion(spec);
    if (ver !== null) {
      checkVersionReq("Cargo.toml [workspace.dependencies]", depName, ver, findings);
    }
    const member = members.get(depName);
    if (member) {
      if (member.publish) {
        if (ver !== wsVersion) {
          findings.push(
            `Cargo.toml [workspace.dependencies]: published crate \`${depName}\` version ${JSON.stringify(ver)} must match [workspace.package].version ${JSON.stringify(wsVersion)}`,
          );
        }
      } else if (ver !== null) {
        findings.push(
          `Cargo.toml [workspace.dependencies]: unpublished crate \`${depName}\` must not carry a version (found "${ver}")`,
        );
      }
    }
  }

  // Partition and validate every workspace member.
  const publishedNames = [];
  for (const [name, m] of members) {
    const { dir, manifestRel, toml, pkg, publish } = m;
    if (isUnpublishedPath(dir, name)) {
      if (publish) {
        findings.push(`${manifestRel}: non-library member \`${name}\` must declare \`publish = false\``);
      }
      continue;
    }
    if (!publish) continue;
    publishedNames.push(name);

    // Inherited workspace package fields.
    for (const field of ["version", "edition", "license", "repository", "homepage", "readme", "rust-version"]) {
      const val = pkg[field];
      const inherited = val && typeof val === "object" && val.workspace === true;
      const explicit = typeof val === "string" && val.trim().length > 0;
      if (!inherited && !explicit) {
        findings.push(`${manifestRel}: missing \`${field}\` (inherit via \`${field}.workspace = true\`)`);
      }
    }

    if (typeof pkg.description !== "string" || pkg.description.trim().length === 0) {
      findings.push(`${manifestRel}: missing non-empty \`description\``);
    }
    const expectedDoc = `https://docs.rs/${name}`;
    if (pkg.documentation !== expectedDoc) {
      findings.push(`${manifestRel}: \`documentation\` must be "${expectedDoc}", got ${JSON.stringify(pkg.documentation)}`);
    }

    // Keywords: 1..=5, each 1..=20 valid ASCII chars.
    if (!Array.isArray(pkg.keywords) || pkg.keywords.length === 0 || pkg.keywords.length > 5) {
      findings.push(`${manifestRel}: \`keywords\` must hold 1..=5 strings`);
    } else {
      for (const kw of pkg.keywords) {
        if (typeof kw !== "string" || kw.length === 0 || kw.length > 20 || !KEYWORD_RE.test(kw)) {
          findings.push(`${manifestRel}: invalid crates.io keyword ${JSON.stringify(kw)}`);
        }
      }
    }

    // Categories: 1..=5 valid crates.io slugs.
    if (!Array.isArray(pkg.categories) || pkg.categories.length === 0 || pkg.categories.length > 5) {
      findings.push(`${manifestRel}: \`categories\` must hold 1..=5 valid crates.io slugs`);
    } else {
      for (const cat of pkg.categories) {
        if (typeof cat !== "string" || !VALID_CATEGORIES.has(cat)) {
          findings.push(`${manifestRel}: invalid crates.io category slug ${JSON.stringify(cat)}`);
        }
      }
    }

    // Exclude rules: must exclude tests/**.
    if (!Array.isArray(pkg.exclude) || !pkg.exclude.includes("tests/**")) {
      findings.push(`${manifestRel}: \`exclude\` must include "tests/**"`);
    }

    // [package.metadata.docs.rs].
    const docsRs = toml["package.metadata.docs.rs"];
    if (!docsRs) {
      findings.push(`${manifestRel}: missing [package.metadata.docs.rs]`);
    } else if (DOCS_RS_ALL_FEATURES.has(name) && docsRs["all-features"] !== true) {
      findings.push(`${manifestRel}: [package.metadata.docs.rs] must set \`all-features = true\``);
    }

    // Check [dependencies], [build-dependencies], [dev-dependencies] and target-scoped equivalents.
    for (const [secName, table] of Object.entries(toml)) {
      const isNormal =
        secName === "dependencies" ||
        secName === "build-dependencies" ||
        (secName.startsWith("target.") && (secName.endsWith(".dependencies") || secName.endsWith(".build-dependencies")));
      const isDev =
        secName === "dev-dependencies" ||
        (secName.startsWith("target.") && secName.endsWith(".dev-dependencies"));
      if (!isNormal && !isDev) continue;

      for (const [depKey, spec] of Object.entries(table)) {
        const pkgAlias = spec && typeof spec === "object" && typeof spec.package === "string" ? spec.package : depKey;
        const ver = depVersion(spec);
        if (ver !== null) {
          checkVersionReq(`${manifestRel} [${secName}]`, pkgAlias, ver, findings);
        }
        const usesWs = spec && typeof spec === "object" && spec.workspace === true;
        const targetMember = members.get(pkgAlias);
        const isWorkspaceDep = Boolean(targetMember) || pkgAlias === name || pkgAlias.startsWith("svet-") || pkgAlias === "svet";
        if (!isWorkspaceDep) continue;

        if (isNormal) {
          if (targetMember && !targetMember.publish) {
            findings.push(`${manifestRel} [${secName}]: published crate cannot depend on unpublished \`${pkgAlias}\``);
          } else if (usesWs) {
            const wsSpec = wsDeps[pkgAlias];
            if (!wsSpec || depVersion(wsSpec) !== wsVersion) {
              findings.push(`${manifestRel} [${secName}]: workspace dep \`${pkgAlias}\` missing matching version in [workspace.dependencies]`);
            }
          } else if (ver !== wsVersion) {
            findings.push(`${manifestRel} [${secName}]: workspace dep \`${pkgAlias}\` must carry version "${wsVersion}"`);
          }
        } else if (isDev) {
          if (ver !== null) {
            findings.push(
              `${manifestRel} [${secName}]: workspace dev-dependency \`${pkgAlias}\` must be a versionless path dep (found version "${ver}")`,
            );
          }
          if (usesWs) {
            const wsSpec = wsDeps[pkgAlias];
            if (!wsSpec || depVersion(wsSpec) !== null) {
              findings.push(
                `${manifestRel} [${secName}]: workspace dev-dependency \`${pkgAlias}\` must not use versioned \`workspace = true\`; use \`path = "..."\` without version`,
              );
            }
          }
        }
      }
    }
  }

  // On the real repository, assert the exact 12 published crates.
  if (resolve(root) === REPO_ROOT) {
    const got = [...publishedNames].sort();
    const want = [...PUBLISHED_CRATES].sort();
    for (const p of want) {
      if (!got.includes(p)) findings.push(`workspace: expected published crate \`${p}\` is missing`);
    }
    for (const p of got) {
      if (!want.includes(p)) findings.push(`workspace: unexpected published crate \`${p}\` (add publish = false or update PUBLISHED_CRATES)`);
    }
  }

  return findings;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(process.argv[2] ?? REPO_ROOT);
  const findings = check(root);
  if (findings.length > 0) {
    for (const f of findings) console.error(f);
    console.error(`${findings.length} finding(s)`);
    process.exit(1);
  }
  console.log(`publish hygiene clean (${PUBLISHED_CRATES.length} published crates)`);
}
