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
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { PUBLISHED_CRATES, parseCargoToml } from "./check-publish-hygiene.mjs";
import { isSparsePrefixSkipped } from "./check-images.mjs";
import {
  buildSiteData,
  generateMinimalJpeg,
  inspectJpeg,
  LLMS_TXT_MAX_BYTES,
  OG_CARD_MAX_BYTES,
  OG_HEIGHT,
  OG_WIDTH,
  parseNfrStandings,
  REPO_ROOT,
  syncSite,
} from "./sync-site.mjs";

const repoHasSparseSiteOrImages = () =>
  isSparsePrefixSkipped(REPO_ROOT, "site/") ||
  isSparsePrefixSkipped(REPO_ROOT, "docs/images/") ||
  !existsSync(join(REPO_ROOT, "docs", "images", "shots.json"));

/** Create an isolated temp repo root symlinking read-only repo inputs and fresh `site/`. */
function makeIsolatedRoot() {
  const dir = mkdtempSync(join(tmpdir(), "svet-sync-site-"));
  symlinkSync(join(REPO_ROOT, "Cargo.toml"), join(dir, "Cargo.toml"));
  symlinkSync(join(REPO_ROOT, "crates"), join(dir, "crates"));
  if (repoHasSparseSiteOrImages()) {
    mkdirSync(join(dir, "docs"), { recursive: true });
    for (const doc of ["consumer-guide.md", "nfr.md"]) {
      symlinkSync(join(REPO_ROOT, "docs", doc), join(dir, "docs", doc));
    }
    mkdirSync(join(dir, "site"), { recursive: true });
    const ex = spawnSync(
      "bash",
      [
        "-c",
        'git -C "$1" archive --format=tar HEAD -- docs/images site/package.json | tar -xf - -C "$2"',
        "_",
        REPO_ROOT,
        dir,
      ],
      { encoding: "utf8" },
    );
    assert.equal(ex.status, 0, ex.stderr);
    return dir;
  }
  symlinkSync(join(REPO_ROOT, "docs"), join(dir, "docs"));
  mkdirSync(join(dir, "site"), { recursive: true });
  // Link package.json / node_modules if present so sharp path is exercised when installed.
  if (existsSync(join(REPO_ROOT, "site", "package.json"))) {
    cpSync(join(REPO_ROOT, "site", "package.json"), join(dir, "site", "package.json"));
  }
  if (existsSync(join(REPO_ROOT, "site", "node_modules"))) {
    symlinkSync(join(REPO_ROOT, "site", "node_modules"), join(dir, "site", "node_modules"));
  }
  return dir;
}

test("buildSiteData matches Cargo.toml version and extracts non-empty API for all 12 crates", () => {
  const rootToml = parseCargoToml(readFileSync(join(REPO_ROOT, "Cargo.toml"), "utf8"));
  const expectedVersion = rootToml["workspace.package"].version;

  const tempRoot = repoHasSparseSiteOrImages() ? makeIsolatedRoot() : null;
  try {
    const data = buildSiteData(tempRoot ?? REPO_ROOT);
    assert.equal(data.engineMeta.version, expectedVersion);
    assert.match(data.engineMeta.version, /^\d+\.\d+\.\d+$/);
  assert.equal(data.engineMeta.crates.length, PUBLISHED_CRATES.length);

  const names = data.engineMeta.crates.map((c) => c.name).sort();
  assert.deepEqual(names, [...PUBLISHED_CRATES].sort());

  for (const name of PUBLISHED_CRATES) {
    const api = data.apiByCrate.get(name);
    assert.ok(api, `missing API extraction for ${name}`);
    assert.ok(api.totalItems > 0, `expected non-empty public API items for ${name}`);
    assert.ok(
      data.llmsFullTxt.includes(`### \`${name}\``),
      `llms-full.txt must contain section for ${name}`,
    );
  }

  // Zero dangling `pub use foo::` stubs from truncated multi-line re-exports.
  assert.equal(
    /`pub use [^`]*::`/.test(data.llmsFullTxt),
    false,
    "llms-full.txt must not contain truncated `pub use ...::` stubs",
  );
  // Hidden / test-only modules must never leak into llms-full.txt.
  assert.equal(
    data.llmsFullTxt.includes("svet-world::packed"),
    false,
    "llms-full.txt must exclude #[doc(hidden)] svet-world::packed",
  );
  assert.equal(
    data.llmsFullTxt.includes("svet-render::test_support"),
    false,
    "llms-full.txt must exclude test-support svet-render::test_support",
  );
  // Multi-line root re-exports must be preserved in full.
  for (const sym of ["MaterialTable", "Frame", "CharacterController"]) {
    assert.ok(
      data.llmsFullTxt.includes(sym),
      `llms-full.txt must include re-exported symbol ${sym}`,
    );
  }
  // Interactive CLI commands must preserve --eye viewpoints from shots.json.
  const notreDame = data.engineMeta.shots.find((s) => s.id === "notre-dame");
  assert.ok(notreDame, "missing notre-dame shot");
  assert.match(notreDame.cli, /--eye\s+/);

  // Frozen curated v0.103.0 worlds stage with explicit CLI metadata; retired/duplicate shots dropped.
  const nepalTarn = data.engineMeta.shots.find((s) => s.id === "nepal-tarn");
  const nepalNight = data.engineMeta.shots.find((s) => s.id === "nepal-night");
  assert.ok(nepalTarn, "missing frozen nepal-tarn shot");
  assert.ok(nepalNight, "missing frozen nepal-night shot");
  assert.match(nepalTarn.cli, /--source nepal/);
  assert.match(nepalNight.cli, /--source nepal/);
  assert.equal(nepalTarn.width, 1600);
  assert.equal(nepalTarn.height, 900);
  assert.equal(nepalNight.width, 1600);
  assert.equal(nepalNight.height, 900);
  assert.equal(
    data.engineMeta.shots.some((s) => s.id === "ruins-canyon" || s.id === "hud"),
    false,
    "retired ruins-canyon and duplicate hud must not be in CURATED_SHOTS",
  );

  assert.ok(
    Buffer.byteLength(data.llmsTxt, "utf8") <= LLMS_TXT_MAX_BYTES,
    "llms.txt must stay <= 16 KiB",
  );
  assert.ok(
    data.llmsTxt.includes("https://svetengine.com/create"),
    "llms.txt must list /create route",
  );
  assert.ok(
    data.llmsTxt.includes("https://svetengine.com/architecture"),
    "llms.txt must list /architecture route",
  );
  assert.ok(data.llmsFullTxt.includes("## Consumer Guide & Verified Recipes"));

  // Verified NFR standings extracted from docs/nfr.md.
  const nfr = data.engineMeta.nfr;
  assert.ok(nfr, "engine-meta.json must include nfr standings");
  assert.equal(nfr.source, "docs/nfr.md");
  assert.match(nfr.devHardware, /RTX 3080 Laptop/);
  assert.match(nfr.devHardware, /Ryzen 9 5900HS/);
  assert.equal(nfr.baselineUnacquired, true);
  assert.ok(nfr.hardware.length >= 4, "expected >= 4 hardware rows");
  assert.ok(nfr.floorFrame.length >= 8, "expected >= 8 Floor frame rows");
  assert.ok(nfr.richFrame.length >= 4, "expected >= 4 Rich frame rows");
  assert.ok(nfr.memory.length >= 3, "expected >= 3 Memory rows");
  assert.ok(nfr.edits.length >= 8, "expected >= 8 Edits standings");
    assert.ok(nfr.openMisses.length >= 2, "expected non-empty openMisses");
    assert.match(nfr.portableVramNote, /ADR-0136\)\./);
  } finally {
    if (tempRoot) rmSync(tempRoot, { recursive: true, force: true });
  }
});

test("parseNfrStandings is deterministic and fails loudly on missing or emptied tables", () => {
  const nfrMd = readFileSync(join(REPO_ROOT, "docs", "nfr.md"), "utf8");
  const a = parseNfrStandings(nfrMd);
  const b = parseNfrStandings(nfrMd);
  assert.deepEqual(a, b);

  assert.throws(
    () => parseNfrStandings("# NFR\n\n## 1. Hardware\n\nno table here\n", "fixture/nfr.md"),
    /fixture\/nfr\.md:\d+: missing hardware table/,
  );

  const withoutRich = nfrMd.replace(/\| Rich line \|[\s\S]*?(?=\n## 3\. Memory)/, "\n");
  assert.throws(
    () => parseNfrStandings(withoutRich, "fixture/nfr.md"),
    /fixture\/nfr\.md:\d+: missing or empty Rich table/,
  );
});

test("generateMinimalJpeg emits a valid 1200x630 baseline JPEG under budget", async () => {
  const buf = generateMinimalJpeg(OG_WIDTH, OG_HEIGHT);
  const info = inspectJpeg(buf);
  assert.equal(info.valid, true, info.reason);
  assert.equal(info.width, OG_WIDTH);
  assert.equal(info.height, OG_HEIGHT);
  assert.ok(buf.length <= OG_CARD_MAX_BYTES);
  assert.equal(buf[0], 0xff);
  assert.equal(buf[1], 0xd8);
  assert.equal(buf[2], 0xff);

  const sitePkg = join(REPO_ROOT, "site", "package.json");
  if (existsSync(sitePkg) && existsSync(join(REPO_ROOT, "site", "node_modules", "sharp"))) {
    const req = createRequire(sitePkg);
    const sharp = req("sharp");
    const meta = await sharp(buf).metadata();
    assert.equal(meta.format, "jpeg");
    assert.equal(meta.width, OG_WIDTH);
    assert.equal(meta.height, OG_HEIGHT);
    // Decode pixels to confirm libjpeg-turbo accepts the Huffman tables cleanly.
    const raw = await sharp(buf).raw().toBuffer();
    assert.equal(raw.length, OG_WIDTH * OG_HEIGHT * 3);
  }
});

test("syncSite is byte-identical across back-to-back runs and --check detects disk drift", async () => {
  const root = makeIsolatedRoot();
  try {
    // Fresh checkout (no gitignored generated files on disk yet): --check passes in memory.
    const freshCheck = await syncSite(root, { checkOnly: true });
    assert.equal(freshCheck.ok, true, `fresh check failed: ${freshCheck.drifts.join("; ")}`);

    // First write.
    const run1 = await syncSite(root, { checkOnly: false });
    assert.equal(run1.ok, true);
    assert.ok(run1.ogCardBytes <= OG_CARD_MAX_BYTES);

    const files = [
      join(root, "site", "src", "generated", "engine-meta.json"),
      join(root, "site", "public", "llms.txt"),
      join(root, "site", "public", "llms-full.txt"),
      join(root, "site", "public", "media", "og-card.jpg"),
    ];
    const snap1 = files.map((f) => readFileSync(f));

    // Validate og-card.jpg bytes directly.
    const ogInfo = inspectJpeg(snap1[3]);
    assert.equal(ogInfo.valid, true, ogInfo.reason);
    assert.equal(ogInfo.width, OG_WIDTH);
    assert.equal(ogInfo.height, OG_HEIGHT);

    // Second write must be byte-identical.
    const run2 = await syncSite(root, { checkOnly: false });
    assert.equal(run2.ok, true);
    const snap2 = files.map((f) => readFileSync(f));
    for (let i = 0; i < files.length; i++) {
      assert.ok(snap1[i].equals(snap2[i]), `back-to-back mismatch in ${files[i]}`);
    }

    // --check passes after sync.
    const cleanCheck = await syncSite(root, { checkOnly: true });
    assert.equal(cleanCheck.ok, true);

    // Mutate generated llms.txt on disk -> CLI --check must exit 1.
    writeFileSync(files[1], `${readFileSync(files[1], "utf8")}\n# drifted\n`);
    const cli = spawnSync(
      process.execPath,
      [join(REPO_ROOT, "scripts", "sync-site.mjs"), "--check", root],
      { encoding: "utf8" },
    );
    assert.equal(cli.status, 1, `expected exit 1 on drifted llms.txt, got ${cli.status}`);
    assert.match(cli.stderr, /llms\.txt: out of date/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
