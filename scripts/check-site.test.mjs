import test from "node:test";
import assert from "node:assert/strict";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { isSparsePrefixSkipped } from "./check-images.mjs";
import { checkSite, MAX_ASTRO_LINES, REPO_ROOT } from "./check-site.mjs";

/** Build an isolated copy of the tracked site config & sources while symlinking Rust/docs. */
function makeSiteFixture() {
  const dir = mkdtempSync(join(tmpdir(), "svet-check-site-"));
  symlinkSync(join(REPO_ROOT, "Cargo.toml"), join(dir, "Cargo.toml"));
  symlinkSync(join(REPO_ROOT, "crates"), join(dir, "crates"));
  const sparse =
    isSparsePrefixSkipped(REPO_ROOT, "site/") ||
    isSparsePrefixSkipped(REPO_ROOT, "docs/images/") ||
    !existsSync(join(REPO_ROOT, "site", "package.json")) ||
    !existsSync(join(REPO_ROOT, "docs", "images", "shots.json"));
  if (sparse) {
    mkdirSync(join(dir, "docs"), { recursive: true });
    for (const doc of ["consumer-guide.md", "nfr.md"]) {
      symlinkSync(join(REPO_ROOT, "docs", doc), join(dir, "docs", doc));
    }
    const ex = spawnSync(
      "bash",
      [
        "-c",
        'git -C "$1" archive --format=tar HEAD -- .do docs/images site | tar -xf - -C "$2"',
        "_",
        REPO_ROOT,
        dir,
      ],
      { encoding: "utf8" },
    );
    assert.equal(ex.status, 0, ex.stderr);
    rmSync(join(dir, "site", "src", "generated"), { recursive: true, force: true });
    return dir;
  }
  symlinkSync(join(REPO_ROOT, "docs"), join(dir, "docs"));
  cpSync(join(REPO_ROOT, ".do"), join(dir, ".do"), { recursive: true });
  mkdirSync(join(dir, "site", "public"), { recursive: true });
  cpSync(join(REPO_ROOT, "site", "package.json"), join(dir, "site", "package.json"));
  cpSync(join(REPO_ROOT, "site", "yarn.lock"), join(dir, "site", "yarn.lock"));
  cpSync(join(REPO_ROOT, "site", "Dockerfile"), join(dir, "site", "Dockerfile"));
  cpSync(join(REPO_ROOT, "site", "showcase.json"), join(dir, "site", "showcase.json"));
  cpSync(
    join(REPO_ROOT, "site", "public", "showcase"),
    join(dir, "site", "public", "showcase"),
    { recursive: true },
  );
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

test("checkSite verifies site/Dockerfile COPYs every docs/* input read by sync-site.mjs", async () => {
  const dir = makeSiteFixture();
  try {
    const dockerPath = join(dir, "site", "Dockerfile");
    const withoutNfr = readFileSync(dockerPath, "utf8").replace(
      /^COPY docs\/nfr\.md[^\n]*\n/m,
      "",
    );
    writeFileSync(dockerPath, withoutNfr);
    const res = await checkSite(dir);
    assert.equal(res.ok, false);
    assert.ok(
      res.findings.some(
        (f) => f.includes("site/Dockerfile") && f.includes("docs/nfr.md") && f.includes("COPY"),
      ),
      `expected missing COPY docs/nfr.md finding, got:\n${res.findings.join("\n")}`,
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("checkSite validates site/showcase.json dimension parity, byte caps and undeclared files", async () => {
  const dir = makeSiteFixture();
  try {
    // 1. Dimension mismatch against declared width/height.
    const showcasePath = join(dir, "site", "showcase.json");
    const parsed = JSON.parse(readFileSync(showcasePath, "utf8"));
    parsed.plates["svet-editor-specimens"].width = 1280;
    writeFileSync(showcasePath, JSON.stringify(parsed, null, 2));
    const dimRes = await checkSite(dir);
    assert.equal(dimRes.ok, false);
    assert.ok(
      dimRes.findings.some((f) => f.includes("svet-editor-specimens.webp") && f.includes("dimensions")),
      `expected dimension mismatch finding, got:\n${dimRes.findings.join("\n")}`,
    );

    // 2. Restore manifest, add an undeclared stray file and blow a byte cap.
    parsed.plates["svet-editor-specimens"].width = 1600;
    parsed.plates["mountains-lake-steps"].cap_bytes = 100;
    writeFileSync(showcasePath, JSON.stringify(parsed, null, 2));
    writeFileSync(join(dir, "site", "public", "showcase", "stray.webp"), Buffer.alloc(64));
    const capRes = await checkSite(dir);
    assert.equal(capRes.ok, false);
    assert.ok(capRes.findings.some((f) => f.includes("mountains-lake-steps.webp") && f.includes("exceeds cap")));
    assert.ok(capRes.findings.some((f) => f.includes("stray.webp") && f.includes("undeclared")));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("checkSite rejects hardcoded #hex, rgb(, hsl( and literal font names outside tokens/fonts.css", async () => {
  const dir = makeSiteFixture();
  try {
    writeFileSync(
      join(dir, "site", "src", "components", "BadTheme.astro"),
      [
        "---",
        "---",
        '<svg><rect fill="#f2b44b" /></svg>',
        '<div style="color: rgb(255, 0, 0)">x</div>',
        "<style>",
        "  .bad-hex { color: #ff00aa; }",
        "  .bad-hsl { background: hsl(210, 40%, 10%); }",
        '  .bad-font { font-family: "Space Grotesk", sans-serif; }',
        "</style>",
        "",
      ].join("\n"),
    );
    const res = await checkSite(dir);
    assert.equal(res.ok, false);
    assert.ok(
      res.findings.some((f) => f.includes("BadTheme.astro") && f.includes("color attribute")),
      `expected SVG fill hex finding, got:\n${res.findings.join("\n")}`,
    );
    assert.ok(
      res.findings.some((f) => f.includes("BadTheme.astro") && f.includes("inline style")),
      `expected inline rgb() finding, got:\n${res.findings.join("\n")}`,
    );
    assert.ok(
      res.findings.some((f) => f.includes("BadTheme.astro") && f.includes("hardcoded #hex")),
      `expected style #hex finding, got:\n${res.findings.join("\n")}`,
    );
    assert.ok(
      res.findings.some((f) => f.includes("BadTheme.astro") && f.includes("rgb()/hsl()")),
      `expected style hsl() finding, got:\n${res.findings.join("\n")}`,
    );
    assert.ok(
      res.findings.some((f) => f.includes("BadTheme.astro") && f.includes("font-family")),
      `expected literal font-family finding, got:\n${res.findings.join("\n")}`,
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("checkSite rejects eager YouTube iframes and oversized inline scripts", async () => {
  const dir = makeSiteFixture();
  try {
    writeFileSync(
      join(dir, "site", "src", "components", "HeavyEmbed.astro"),
      `---\n---\n<iframe src="https://www.youtube.com/embed/abc"></iframe>\n<script is:inline>${"x".repeat(13000)}</script>\n`,
    );
    const res = await checkSite(dir);
    assert.equal(res.ok, false);
    assert.ok(res.findings.some((f) => f.includes("eager YouTube <iframe>")));
    assert.ok(res.findings.some((f) => f.includes("inline <script> total")));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("checkSite rejects guide route inline <script> totals over 8 KiB", async () => {
  const dir = makeSiteFixture();
  try {
    writeFileSync(
      join(dir, "site", "src", "components", "create", "HeavyGuideScript.astro"),
      `---\n---\n<script is:inline>${"x".repeat(9000)}</script>\n`,
    );
    const res = await checkSite(dir);
    assert.equal(res.ok, false);
    assert.ok(
      res.findings.some(
        (f) => f.includes("route /create") && f.includes("guide route cap"),
      ),
      `expected guide route script cap finding, got:\n${res.findings.join("\n")}`,
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
