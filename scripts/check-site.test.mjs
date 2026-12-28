import test from "node:test";
import assert from "node:assert/strict";
import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkSite, MAX_ASTRO_LINES, REPO_ROOT } from "./check-site.mjs";

/** Build an isolated copy of the tracked site config & sources while symlinking Rust/docs. */
function makeSiteFixture() {
  const dir = mkdtempSync(join(tmpdir(), "svet-check-site-"));
  symlinkSync(join(REPO_ROOT, "Cargo.toml"), join(dir, "Cargo.toml"));
  symlinkSync(join(REPO_ROOT, "crates"), join(dir, "crates"));
  symlinkSync(join(REPO_ROOT, "docs"), join(dir, "docs"));
  cpSync(join(REPO_ROOT, ".do"), join(dir, ".do"), { recursive: true });
  mkdirSync(join(dir, "site", "public"), { recursive: true });
  cpSync(join(REPO_ROOT, "site", "package.json"), join(dir, "site", "package.json"));
  cpSync(join(REPO_ROOT, "site", "yarn.lock"), join(dir, "site", "yarn.lock"));
  cpSync(join(REPO_ROOT, "site", "Dockerfile"), join(dir, "site", "Dockerfile"));
  cpSync(join(REPO_ROOT, "site", "src"), join(dir, "site", "src"), {
    recursive: true,
    filter: (src) => !src.includes("/generated"),
  });
  return dir;
}

test("checkSite passes on the real repository", async () => {
  const res = await checkSite(REPO_ROOT);
  assert.equal(res.ok, true, `unexpected findings:\n${res.findings.join("\n")}`);
});

test("checkSite rejects range, wildcard and git dependency specifiers in site/package.json", async () => {
  const dir = makeSiteFixture();
  try {
    const pkgPath = join(dir, "site", "package.json");
    const pkg = JSON.parse(readFileSync(pkgPath, "utf8"));
    pkg.dependencies.astro = "^5.17.3";
    pkg.devDependencies.eslint = "~9.39.5";
    pkg.devDependencies.prettier = "*";
    pkg.devDependencies.sharp = ">=0.34.0";
    pkg.devDependencies.globals = "git+https://example.com/globals.git";
    writeFileSync(pkgPath, JSON.stringify(pkg, null, 2));

    const res = await checkSite(dir);
    assert.equal(res.ok, false);
    for (const dep of ["astro", "eslint", "prettier", "sharp", "globals"]) {
      assert.ok(
        res.findings.some((f) => f.includes(`\`${dep}\``)),
        `expected finding for unpinned ${dep}, got:\n${res.findings.join("\n")}`,
      );
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("checkSite rejects .astro files over 300 lines", async () => {
  const dir = makeSiteFixture();
  try {
    const big = "---\n---\n" + "<div>x</div>\n".repeat(MAX_ASTRO_LINES);
    writeFileSync(join(dir, "site", "src", "components", "TooBig.astro"), big);
    const res = await checkSite(dir);
    assert.equal(res.ok, false);
    assert.ok(res.findings.some((f) => f.includes("TooBig.astro") && f.includes("exceeds cap")));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("checkSite rejects missing 301 redirect in .do/app.yaml", async () => {
  const dir = makeSiteFixture();
  try {
    const yamlPath = join(dir, ".do", "app.yaml");
    const broken = readFileSync(yamlPath, "utf8").replace("redirect_code: 301", "redirect_code: 302");
    writeFileSync(yamlPath, broken);
    const res = await checkSite(dir);
    assert.equal(res.ok, false);
    assert.ok(res.findings.some((f) => f.includes(".do/app.yaml") && f.includes("301 redirect")));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("checkSite rejects personal handle / personal site cross-mentions", async () => {
  const dir = makeSiteFixture();
  try {
    writeFileSync(
      join(dir, "site", "src", "components", "Leak.astro"),
      '---\n---\n<a href="https://igorkonovalov.github.io">site</a>\n<a href="https://x.com/other_handle">x</a>\n',
    );
    const res = await checkSite(dir);
    assert.equal(res.ok, false);
    assert.ok(res.findings.some((f) => f.includes("personal website cross-mention")));
    assert.ok(res.findings.some((f) => f.includes("@other_handle")));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("checkSite fails when an existing generated llms.txt on disk drifts", async () => {
  const dir = makeSiteFixture();
  try {
    writeFileSync(join(dir, "site", "public", "llms.txt"), "# stale\n");
    const res = await checkSite(dir);
    assert.equal(res.ok, false);
    assert.ok(res.findings.some((f) => f.includes("site/public/llms.txt: out of date")));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("checkSite rejects missing or incomplete site/Dockerfile", async () => {
  const dir = makeSiteFixture();
  try {
    writeFileSync(join(dir, "site", "Dockerfile"), "FROM node:22-bookworm-slim\n");
    const incomplete = await checkSite(dir);
    assert.equal(incomplete.ok, false);
    assert.ok(
      incomplete.findings.some(
        (f) => f.includes("site/Dockerfile") && f.includes("sync-site.mjs"),
      ),
    );

    rmSync(join(dir, "site", "Dockerfile"));
    const missing = await checkSite(dir);
    assert.equal(missing.ok, false);
    assert.ok(missing.findings.some((f) => f.includes("site/Dockerfile: missing")));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
