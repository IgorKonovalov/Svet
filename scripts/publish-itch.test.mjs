// Tests for scripts/publish-itch.sh (ADR-0145, Plan 0206).
// Seeds all four platform archives (3 .tar.gz + 1 .zip), verifies --dry-run, mocked-butler
// --live channel pushes and payload layout, and asserts non-zero failure on missing binaries,
// lost Unix executable permissions, or version mismatches.
// Run: node --test scripts/publish-itch.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const script = join(root, "scripts/publish-itch.sh");
const windows = process.platform === "win32";
const slashed = (p) => p.replaceAll("\\", "/");

// Minimal pure-Node store-only ZIP writer so tests need no external `zip`/`7z` binary.
const crcTable = (() => {
  const t = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) c = (c & 1) ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[i] = c >>> 0;
  }
  return t;
})();

function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function writeStoreZip(destPath, files) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const { name, data } of files) {
    const nameBuf = Buffer.from(name, "utf8");
    const dataBuf = Buffer.isBuffer(data) ? data : Buffer.from(data, "utf8");
    const crc = crc32(dataBuf);

    const local = Buffer.alloc(30 + nameBuf.length);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0, 6);
    local.writeUInt16LE(0, 8);
    local.writeUInt16LE(0, 10);
    local.writeUInt16LE(0, 12);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(dataBuf.length, 18);
    local.writeUInt32LE(dataBuf.length, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    local.writeUInt16LE(0, 28);
    nameBuf.copy(local, 30);
    locals.push(local, dataBuf);

    const central = Buffer.alloc(46 + nameBuf.length);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0, 8);
    central.writeUInt16LE(0, 10);
    central.writeUInt16LE(0, 12);
    central.writeUInt16LE(0, 14);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(dataBuf.length, 20);
    central.writeUInt32LE(dataBuf.length, 24);
    central.writeUInt16LE(nameBuf.length, 28);
    central.writeUInt16LE(0, 30);
    central.writeUInt16LE(0, 32);
    central.writeUInt16LE(0, 34);
    central.writeUInt16LE(0, 36);
    central.writeUInt32LE(0, 38);
    central.writeUInt32LE(offset, 42);
    nameBuf.copy(central, 46);
    centrals.push(central);

    offset += local.length + dataBuf.length;
  }
  const centralBuf = Buffer.concat(centrals);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(files.length, 8);
  eocd.writeUInt16LE(files.length, 10);
  eocd.writeUInt32LE(centralBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);

  writeFileSync(destPath, Buffer.concat([...locals, centralBuf, eocd]));
}

function seedArchives(tmp, version, opts = {}) {
  const out = join(tmp, "archives");
  mkdirSync(out, { recursive: true });
  const readmeVersion = opts.readmeVersion ?? version;
  const readmeText = `svet-tester ${readmeVersion} (commit deadbeef)\n`;
  const channels = ["linux-x86_64", "windows-x86_64", "macos-aarch64", "macos-x86_64"];

  for (const ch of channels) {
    const stem = `svet-tester-${version}-${ch}`;
    const isWin = ch === "windows-x86_64";
    const exe = isWin ? ".exe" : "";
    const skipFile = opts.omit?.[ch];

    if (isWin) {
      const entries = [
        { name: `${stem}/svet-tester${exe}`, data: "MZ-tester" },
        { name: `${stem}/flythrough${exe}`, data: "MZ-flythrough" },
        { name: `${stem}/assets/materials.txt`, data: "rock\n" },
        { name: `${stem}/README-TESTER.txt`, data: readmeText },
        { name: `${stem}/THIRD-PARTY-NOTICES.txt`, data: "MIT\n" },
      ].filter((e) => !skipFile || !e.name.endsWith(`/${skipFile}`));
      writeStoreZip(join(out, `${stem}.zip`), entries);
    } else {
      const stage = join(tmp, `seed-${ch}`);
      const dir = join(stage, stem);
      mkdirSync(join(dir, "assets"), { recursive: true });
      const files = [
        [`svet-tester`, "#!/bin/sh\necho tester\n", opts.nonExec === ch ? 0o644 : 0o755],
        [`flythrough`, "#!/bin/sh\necho flythrough\n", 0o755],
        [`assets/materials.txt`, "rock\n", 0o644],
        [`README-TESTER.txt`, readmeText, 0o644],
        [`THIRD-PARTY-NOTICES.txt`, "MIT\n", 0o644],
      ];
      for (const [rel, body, mode] of files) {
        if (skipFile === rel) continue;
        const p = join(dir, rel);
        writeFileSync(p, body);
        chmodSync(p, mode);
      }
      execFileSync("tar", ["-C", slashed(stage), "-czf", slashed(join(out, `${stem}.tar.gz`)), stem]);
    }
  }
  return out;
}

test("dry_run_validates_all_four_seeded_archives_and_prints_butler_commands", (t) => {
  if (windows) {
    t.skip("Unix executable-bit checks run on Linux/macOS");
    return;
  }
  const tmp = mkdtempSync(join(tmpdir(), "svet-itch-dry-"));
  try {
    const dir = seedArchives(tmp, "0.102.0");
    const r = spawnSync("bash", [slashed(script), "--dry-run", "--dir", slashed(dir), "--version", "0.102.0"], {
      encoding: "utf8",
    });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    for (const ch of ["linux-x86_64", "windows-x86_64", "macos-aarch64", "macos-x86_64"]) {
      assert.ok(r.stdout.includes(`svetengine/svet:${ch}`), r.stdout);
      assert.ok(r.stdout.includes(`--userversion "0.102.0"`), r.stdout);
      assert.ok(r.stdout.includes(`svet-tester-0.102.0-${ch}`), r.stdout);
    }
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("live_mode_pushes_unpacked_payload_directories_via_mocked_butler", (t) => {
  if (windows) {
    t.skip("mock shell butler test runs on Linux/macOS");
    return;
  }
  const tmp = mkdtempSync(join(tmpdir(), "svet-itch-live-"));
  try {
    const dir = seedArchives(tmp, "0.102.0");
    const logFile = join(tmp, "butler.log");
    const mockButler = join(tmp, "mock-butler");
    writeFileSync(
      mockButler,
      `#!/usr/bin/env bash
set -euo pipefail
# butler push <dir> <target:channel> --userversion <ver>
cmd="$1"; payload="$2"; dest="$3"; flag="$4"; ver="$5"
test "$cmd" = "push"
test "$flag" = "--userversion"
test -f "$payload/assets/materials.txt"
test -f "$payload/README-TESTER.txt"
test -f "$payload/THIRD-PARTY-NOTICES.txt"
case "$dest" in
  *:windows-x86_64)
    test -f "$payload/svet-tester.exe"
    test -f "$payload/flythrough.exe"
    ;;
  *)
    test -x "$payload/svet-tester"
    test -x "$payload/flythrough"
    ;;
esac
printf '%s %s %s\\n' "$(basename "$payload")" "$dest" "$ver" >> "${logFile}"
`,
    );
    chmodSync(mockButler, 0o755);

    const r = spawnSync("bash", [slashed(script), "--live", "--dir", slashed(dir), "--version", "0.102.0"], {
      env: { ...process.env, SVET_BUTLER_BIN: mockButler, SVET_ITCH_TARGET: "svet-engine/svet" },
      encoding: "utf8",
    });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const lines = readFileSync(logFile, "utf8").trim().split("\n");
    assert.deepEqual(lines, [
      "svet-tester-0.102.0-linux-x86_64 svet-engine/svet:linux-x86_64 0.102.0",
      "svet-tester-0.102.0-windows-x86_64 svet-engine/svet:windows-x86_64 0.102.0",
      "svet-tester-0.102.0-macos-aarch64 svet-engine/svet:macos-aarch64 0.102.0",
      "svet-tester-0.102.0-macos-x86_64 svet-engine/svet:macos-x86_64 0.102.0",
    ]);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("fails_on_missing_binary_lost_exec_bit_or_version_mismatch", (t) => {
  if (windows) {
    t.skip("Unix checks run on Linux/macOS");
    return;
  }
  const tmp = mkdtempSync(join(tmpdir(), "svet-itch-fail-"));
  try {
    // 1. Missing binary in Windows zip.
    const missingBin = seedArchives(join(tmp, "a"), "0.102.0", {
      omit: { "windows-x86_64": "flythrough.exe" },
    });
    const r1 = spawnSync("bash", [slashed(script), "--dry-run", "--dir", slashed(missingBin), "--version", "0.102.0"], {
      encoding: "utf8",
    });
    assert.notEqual(r1.status, 0);
    assert.match(r1.stderr, /missing required file: flythrough\.exe/);

    // 2. Non-executable Unix binary.
    const nonExec = seedArchives(join(tmp, "b"), "0.102.0", { nonExec: "macos-aarch64" });
    const r2 = spawnSync("bash", [slashed(script), "--dry-run", "--dir", slashed(nonExec), "--version", "0.102.0"], {
      encoding: "utf8",
    });
    assert.notEqual(r2.status, 0);
    assert.match(r2.stderr, /not executable: svet-tester/);

    // 3. Version mismatch in README-TESTER.txt.
    const badReadme = seedArchives(join(tmp, "c"), "0.102.0", { readmeVersion: "0.101.0" });
    const r3 = spawnSync("bash", [slashed(script), "--dry-run", "--dir", slashed(badReadme), "--version", "0.102.0"], {
      encoding: "utf8",
    });
    assert.notEqual(r3.status, 0);
    assert.match(r3.stderr, /README-TESTER\.txt version mismatch/);

    // 4. Requested version mismatches archive filenames.
    const good = seedArchives(join(tmp, "d"), "0.102.0");
    const r4 = spawnSync("bash", [slashed(script), "--dry-run", "--dir", slashed(good), "--version", "0.103.0"], {
      encoding: "utf8",
    });
    assert.notEqual(r4.status, 0);
    assert.match(r4.stderr, /missing expected archive/);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});
