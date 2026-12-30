#!/usr/bin/env node
// Pure-Node prebuild generator and drift check for `site/` (ADR-0147, Plan 0208).
//
// Reads Cargo.toml, crates/*/Cargo.toml, crates/*/src/**/*.rs, docs/images/shots.json and
// docs/consumer-guide.md, and emits gitignored build inputs:
//   - site/src/generated/engine-meta.json
//   - site/public/media/*.webp + site/public/media/og-card.jpg (1200x630, <= 250 KiB)
//   - site/public/llms.txt (<= 16 KiB)
//   - site/public/llms-full.txt (per-crate public API summary + consumer guide recipes)
//
// Usage:
//   node scripts/sync-site.mjs [root]          write all generated files
//   node scripts/sync-site.mjs --check [root]  validate sources in memory and fail on disk drift

import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseCargoToml, PUBLISHED_CRATES } from "./check-publish-hygiene.mjs";

export const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
export const LLMS_TXT_MAX_BYTES = 16 * 1024;
export const OG_CARD_MAX_BYTES = 250 * 1024;
export const OG_WIDTH = 1200;
export const OG_HEIGHT = 630;

/** Repository `docs/` inputs read by sync-site.mjs (verified against site/Dockerfile by check-site.mjs). */
export const SYNC_DOC_INPUTS = [
  "docs/consumer-guide.md",
  "docs/images/shots.json",
  "docs/nfr.md",
];

export const SITE_URLS = {
  homepage: "https://svetengine.com",
  repository: "https://github.com/IgorKonovalov/Svet",
  releases: "https://github.com/IgorKonovalov/Svet/releases",
  itch: "https://svetengine.itch.io/svet",
  x: "https://x.com/svet_voxel",
};

/** Topological / conceptual order and tier for all 12 published crates. */
export const CRATE_SPECS = [
  { name: "svet", tier: "umbrella" },
  { name: "svet-world", tier: "headless" },
  { name: "svet-sim", tier: "headless" },
  { name: "svet-entity", tier: "headless" },
  { name: "svet-physics", tier: "headless" },
  { name: "svet-assets", tier: "headless" },
  { name: "svet-net", tier: "headless" },
  { name: "svet-render", tier: "gpu-shell" },
  { name: "svet-app", tier: "gpu-shell" },
  { name: "svet-audio", tier: "gpu-shell" },
  { name: "svet-runtime", tier: "runtime-scripting" },
  { name: "svet-script-wasm", tier: "runtime-scripting" },
];

/** Curated gallery shots drawn from docs/images/shots.json (banner is staged as hero). */
export const CURATED_SHOTS = [
  {
    id: "nepal-tarn",
    category: "outdoors",
    title: "1:1 Khumbu Himalayas & Ama Dablam tarn",
    frozen: true,
    file: "nepal-tarn.webp",
    shows:
      "1:1 NASADEM Khumbu Himalayas Dingboche turquoise glacial tarn (4,276 m), moraine boulders, krummholz junipers and snow-draped Ama Dablam (6,812 m)",
    cli: "cargo run --release -p flythrough -- --source nepal --shot tarn --time 09:00",
  },
  {
    id: "mountains-lake",
    category: "outdoors",
    title: "1.5 km alpine mountains & glacial lake",
  },
  {
    id: "atoll-lagoon",
    category: "outdoors",
    title: "Tropical coral lagoon & Seychelles karst",
    frozen: true,
    file: "atoll-lagoon.webp",
    shows:
      "Shallow turquoise coral lagoon, palm-crowned motus, weathered Seychelles granite karst sea-stacks, cumulus clouds and 20 km open ocean horizon",
    cli: "cargo run --release -p flythrough -- --source beach --shot overlook",
  },
  {
    id: "fungal-grove",
    category: "outdoors",
    title: "Giant fungal grove & golden god-rays",
    frozen: true,
    file: "fungal-grove.webp",
    shows:
      "Towering procedural giant mushrooms backlit by dense golden 3D temporal froxel sun shafts and morning mist in a rare fungal grove biome",
    cli: "cargo run --release -p flythrough -- --source outdoor --trees forest --woods biomes --time 07:30",
  },
  {
    id: "ruins-lake",
    category: "outdoors",
    title: "Canyon basin lake & Fresnel water",
  },
  {
    id: "hills-sunset",
    category: "outdoors",
    title: "Low-sun far-field ridge shadows",
  },
  {
    id: "woods-dawn",
    category: "outdoors",
    title: "Grown multi-habit woods & dawn mist",
  },
  {
    id: "notre-dame",
    category: "architecture-light",
    title: "5 cm Notre-Dame West Front & Rose",
  },
  {
    id: "notre-dame-nave",
    category: "architecture-light",
    title: "5 cm cathedral nave clerestory shafts",
    frozen: true,
    file: "notre-dame-nave.webp",
    shows:
      "Symmetrical clerestory 3D froxel sun shafts slanting across 5 cm Notre-Dame de Paris nave piers toward the backlit West Rose",
    cli: "cargo run --release -p flythrough -- --source notre-dame --shot nave",
  },
  {
    id: "nepal-night",
    category: "architecture-light",
    title: "Moonlit Himalayas & night cirrus",
    frozen: true,
    file: "nepal-night.webp",
    shows:
      "Moonlit Khumbu Himalayan snow ridges beneath a glowing full moon, starry sky and swirling high night cirrus",
    cli: "cargo run --release -p flythrough -- --source nepal --time 00:00",
  },
  {
    id: "ruins-night",
    category: "architecture-light",
    title: "Night sky, 9,096 BSC5 stars & Milky Way",
  },
  {
    id: "castle-portal",
    category: "architecture-light",
    title: "Sunset stained-glass portal shafts",
  },
  {
    id: "castle-apse",
    category: "architecture-light",
    title: "Cave cathedral chandelier & mosaic dome",
  },
  {
    id: "castle",
    category: "architecture-light",
    title: "Crusader fortress cypress approach",
  },
  {
    id: "castle-skyline",
    category: "architecture-light",
    title: "Fortress dusk skyline & twilight mist",
  },
  {
    id: "castle-candles",
    category: "architecture-light",
    title: "Vaulted crossing & shadowed candle ring",
  },
  {
    id: "hall",
    category: "architecture-light",
    title: "Emissive ores & crystals in 72 m hall",
  },
  {
    id: "castle-collapse",
    category: "edits-entities",
    title: "Rigid-body spire breach & collapse",
    frozen: true,
    file: "castle-collapse.webp",
    shows:
      "Breached Gothic castle church spire detaching and buckling mid-air as a fixed-point compound rigid body over the rose facade",
    cli: "cargo run --release -p flythrough -- --source outdoor --castle-shot skyline --time 12:00",
  },
  {
    id: "dig",
    category: "edits-entities",
    title: "Deterministic runtime digging & re-lighting",
  },
  {
    id: "spider-walk",
    category: "edits-entities",
    title: "Surface-crawling voxel entity over hills",
  },
];

export const HERO_SHOT_ID = "fungal-grove";

const INTERACTIVE_VALUE_FLAGS = new Set([
  "--source",
  "--shot",
  "--castle-shot",
  "--eye",
  "--trees",
  "--woods",
  "--spawn",
  "--time",
  "--moon-phase",
  "--lamp",
  "--dig-at",
  "--entities",
  "--entities-walk",
  "--model",
  "--exposure",
]);
const INTERACTIVE_BOOL_FLAGS = new Set(["--hud", "--castle"]);

/** Build a reproducible interactive flythrough CLI string from shots.json flags. */
export function buildInteractiveCli(flags) {
  const out = [];
  for (let i = 0; i < flags.length; i++) {
    const f = flags[i];
    if (INTERACTIVE_BOOL_FLAGS.has(f)) {
      out.push(f);
    } else if (INTERACTIVE_VALUE_FLAGS.has(f) && i + 1 < flags.length) {
      out.push(f, flags[++i]);
    }
  }
  return `cargo run --release -p flythrough -- ${out.join(" ")}`.trim();
}

/** Read WebP canvas dimensions (VP8, VP8L, VP8X) directly from file bytes. */
export function readWebpDimensions(buf) {
  if (
    buf.length < 30 ||
    buf.toString("ascii", 0, 4) !== "RIFF" ||
    buf.toString("ascii", 8, 12) !== "WEBP"
  ) {
    return { width: 1600, height: 900 };
  }
  const chunk = buf.toString("ascii", 12, 16);
  if (chunk === "VP8X") {
    const width = 1 + (buf[24] | (buf[25] << 8) | (buf[26] << 16));
    const height = 1 + (buf[27] | (buf[28] << 8) | (buf[29] << 16));
    return { width, height };
  }
  if (chunk === "VP8L" && buf[20] === 0x2f) {
    const bits = buf.readUInt32LE(21);
    const width = (bits & 0x3fff) + 1;
    const height = ((bits >>> 14) & 0x3fff) + 1;
    return { width, height };
  }
  if (chunk === "VP8 " && buf[23] === 0x9d && buf[24] === 0x01 && buf[25] === 0x2a) {
    const width = buf.readUInt16LE(26) & 0x3fff;
    const height = buf.readUInt16LE(28) & 0x3fff;
    return { width, height };
  }
  return { width: 1600, height: 900 };
}

/** Read JPEG SOF0/SOF2 dimensions and validate SOI/EOI markers. */
export function inspectJpeg(buf) {
  if (buf.length < 4 || buf[0] !== 0xff || buf[1] !== 0xd8 || buf[2] !== 0xff) {
    return { valid: false, reason: "missing JPEG SOI (FF D8 FF)" };
  }
  if (buf[buf.length - 2] !== 0xff || buf[buf.length - 1] !== 0xd9) {
    return { valid: false, reason: "missing JPEG EOI (FF D9)" };
  }
  let pos = 2;
  while (pos + 4 < buf.length) {
    if (buf[pos] !== 0xff) {
      return { valid: false, reason: `invalid marker byte at ${pos}` };
    }
    while (pos < buf.length && buf[pos] === 0xff) pos++;
    if (pos >= buf.length) break;
    const marker = buf[pos++];
    if (marker === 0xd9 || marker === 0xda) break;
    if (marker >= 0xd0 && marker <= 0xd8) continue;
    if (pos + 2 > buf.length) break;
    const len = buf.readUInt16BE(pos);
    if (len < 2 || pos + len > buf.length) break;
    if (marker === 0xc0 || marker === 0xc1 || marker === 0xc2) {
      if (len >= 7) {
        const height = buf.readUInt16BE(pos + 3);
        const width = buf.readUInt16BE(pos + 5);
        return { valid: true, width, height };
      }
    }
    pos += len;
  }
  return { valid: false, reason: "missing SOF marker" };
}

/**
 * Pure-Node deterministic fallback encoder for a solid-dark 1200x630 baseline JPEG.
 * Used only when neither site/node_modules/sharp nor ffmpeg is available (e.g. a bare
 * container before yarn install; package.json prebuild then overwrites with sharp).
 */
export function generateMinimalJpeg(width = OG_WIDTH, height = OG_HEIGHT) {
  const out = [];
  const pushBytes = (...arr) => {
    for (const b of arr) out.push(b & 0xff);
  };
  const pushU16 = (n) => pushBytes((n >> 8) & 0xff, n & 0xff);

  // SOI
  pushBytes(0xff, 0xd8);
  // APP0 JFIF
  pushBytes(
    0xff, 0xe0, 0x00, 0x10,
    0x4a, 0x46, 0x49, 0x46, 0x00,
    0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00,
  );
  // DQT (table 0 = luminance, table 1 = chrominance, all 16)
  for (const tableId of [0, 1]) {
    pushBytes(0xff, 0xdb, 0x00, 0x43, tableId);
    for (let i = 0; i < 64; i++) pushBytes(16);
  }
  // SOF0: baseline DCT, 8-bit precision, 3 components (4:4:4, 1x1)
  pushBytes(0xff, 0xc0, 0x00, 0x11, 0x08);
  pushU16(height);
  pushU16(width);
  pushBytes(
    0x03,
    0x01, 0x11, 0x00, // Y
    0x02, 0x11, 0x01, // Cb
    0x03, 0x11, 0x01, // Cr
  );
  // Minimal canonical Huffman tables covering DC category 0 (0), DC category 6 (10 -> -63..63)
  // and AC EOB symbol 0x00 (0). Code 11 is left unassigned per JPEG Annex C.
  // DC table 0 and 1: one 1-bit code (0 = cat 0) and one 2-bit code (10 = cat 6).
  for (const clsId of [0x00, 0x01]) {
    pushBytes(
      0xff, 0xc4, 0x00, 0x15, clsId,
      1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      0x00, 0x06,
    );
  }
  // AC table 0 and 1: one 1-bit code -> 0 = EOB (0x00)
  for (const clsId of [0x10, 0x11]) {
    pushBytes(
      0xff, 0xc4, 0x00, 0x14, clsId,
      1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      0x00,
    );
  }
  // SOS
  pushBytes(
    0xff, 0xda, 0x00, 0x0c, 0x03,
    0x01, 0x00,
    0x02, 0x11,
    0x03, 0x11,
    0x00, 0x3f, 0x00,
  );

  // Bit writer with JPEG 0xFF byte stuffing.
  let bitBuf = 0;
  let bitCount = 0;
  const writeBits = (val, n) => {
    for (let i = n - 1; i >= 0; i--) {
      bitBuf = (bitBuf << 1) | ((val >>> i) & 1);
      bitCount++;
      if (bitCount === 8) {
        out.push(bitBuf);
        if (bitBuf === 0xff) out.push(0x00);
        bitBuf = 0;
        bitCount = 0;
      }
    }
  };

  const mcus = Math.ceil(width / 8) * Math.ceil(height / 8);
  // First MCU: Y DC diff = -56 (cat 6: code 10b, bits = (-56 + 63) = 7 = 000111b) -> deep slate
  // Cb DC diff = 0 (code 0), Cr DC diff = 0 (code 0); all AC = EOB (code 0).
  writeBits(2, 2);
  writeBits(7, 6);
  writeBits(0, 1); // Y AC EOB
  writeBits(0, 1); // Cb DC 0
  writeBits(0, 1); // Cb AC EOB
  writeBits(0, 1); // Cr DC 0
  writeBits(0, 1); // Cr AC EOB
  // Remaining MCUs: all 6 codes are 0 (6 zero bits per MCU).
  for (let i = 1; i < mcus; i++) {
    writeBits(0, 6);
  }
  if (bitCount > 0) {
    writeBits((1 << (8 - bitCount)) - 1, 8 - bitCount);
  }
  // EOI
  pushBytes(0xff, 0xd9);
  return Buffer.from(out);
}

/** Generate 1200x630 og-card.jpg bytes using sharp -> ffmpeg -> pure-Node fallback. */
export async function buildOgCardBytes(root, bannerPath) {
  // Strategy (a): sharp installed under site/node_modules.
  const sitePkg = join(root, "site", "package.json");
  if (existsSync(sitePkg) && existsSync(join(root, "site", "node_modules", "sharp"))) {
    try {
      const req = createRequire(sitePkg);
      const sharp = req("sharp");
      const buf = await sharp(bannerPath)
        .resize(OG_WIDTH, OG_HEIGHT, { fit: "cover", position: "centre" })
        .jpeg({ quality: 82, progressive: false })
        .toBuffer();
      const check = inspectJpeg(buf);
      if (check.valid && check.width === OG_WIDTH && check.height === OG_HEIGHT && buf.length <= OG_CARD_MAX_BYTES) {
        return { bytes: buf, encoder: "sharp" };
      }
    } catch {
      // Fall through to ffmpeg / pure-Node encoder.
    }
  }

  // Strategy (b): ffmpeg on PATH.
  const ff = spawnSync(
    "ffmpeg",
    [
      "-loglevel", "error",
      "-i", bannerPath,
      "-vf", `scale=${OG_WIDTH}:${OG_HEIGHT}:force_original_aspect_ratio=increase,crop=${OG_WIDTH}:${OG_HEIGHT}`,
      "-frames:v", "1",
      "-q:v", "4",
      "-f", "image2pipe",
      "-vcodec", "mjpeg",
      "pipe:1",
    ],
    { maxBuffer: 4 * 1024 * 1024 },
  );
  if (ff.status === 0 && Buffer.isBuffer(ff.stdout) && ff.stdout.length > 0) {
    const check = inspectJpeg(ff.stdout);
    if (check.valid && check.width === OG_WIDTH && check.height === OG_HEIGHT && ff.stdout.length <= OG_CARD_MAX_BYTES) {
      return { bytes: ff.stdout, encoder: "ffmpeg" };
    }
  }

  // Strategy (c): pure-Node deterministic baseline JPEG fallback.
  return { bytes: generateMinimalJpeg(OG_WIDTH, OG_HEIGHT), encoder: "node-fallback" };
}

/** Collect all `.rs` files under `dir` in sorted POSIX relative path order. */
function walkRustFiles(dir, baseDir = dir, out = []) {
  if (!existsSync(dir)) return out;
  const entries = readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
    a.name.localeCompare(b.name),
  );
  for (const entry of entries) {
    const abs = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "tests" || entry.name === "benches" || entry.name === "examples") continue;
      walkRustFiles(abs, baseDir, out);
    } else if (entry.isFile() && entry.name.endsWith(".rs")) {
      if (entry.name === "tests.rs") continue;
      const rel = relative(baseDir, abs).split("\\").join("/");
      out.push({ rel, abs });
    }
  }
  return out;
}

/** Count net `{` / `}` delta on a Rust source line ignoring strings, chars and comments. */
function rustBraceDelta(line, state) {
  let delta = 0;
  let i = 0;
  while (i < line.length) {
    if (state.blockComment > 0) {
      if (line[i] === "/" && line[i + 1] === "*") {
        state.blockComment++;
        i += 2;
      } else if (line[i] === "*" && line[i + 1] === "/") {
        state.blockComment--;
        i += 2;
      } else {
        i++;
      }
      continue;
    }
    if (state.inString) {
      if (line[i] === "\\") {
        i += 2;
      } else if (line[i] === '"') {
        state.inString = false;
        i++;
      } else {
        i++;
      }
      continue;
    }
    const c = line[i];
    const next = line[i + 1];
    if (c === "/" && next === "/") break;
    if (c === "/" && next === "*") {
      state.blockComment++;
      i += 2;
      continue;
    }
    if (c === '"') {
      state.inString = true;
      i++;
      continue;
    }
    if (c === "'") {
      // Skip character literal like `'}'` without tripping on lifetimes `'a`.
      if (next === "\\" && i + 3 < line.length && line[i + 3] === "'") {
        i += 4;
        continue;
      }
      if (i + 2 < line.length && line[i + 2] === "'") {
        i += 3;
        continue;
      }
      i++;
      continue;
    }
    if (c === "{") delta++;
    else if (c === "}") delta--;
    i++;
  }
  return delta;
}

/** Strip a trailing `// ...` line comment outside string literals. */
function stripLineComment(line) {
  let inString = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (inString) {
      if (c === "\\") i++;
      else if (c === '"') inString = false;
      continue;
    }
    if (c === '"') {
      inString = true;
      continue;
    }
    if (c === "/" && line[i + 1] === "/") {
      return line.slice(0, i);
    }
  }
  return line;
}

/** Check whether a Rust item header has reached its top-level terminator (`;` or `{`). */
function hasTopLevelTerminator(text, isUse) {
  let inString = false;
  let parenDepth = 0;
  let bracketDepth = 0;
  let braceDepth = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (inString) {
      if (c === "\\") i++;
      else if (c === '"') inString = false;
      continue;
    }
    if (c === '"') {
      inString = true;
      continue;
    }
    if (c === "(") parenDepth++;
    else if (c === ")" && parenDepth > 0) parenDepth--;
    else if (c === "[") bracketDepth++;
    else if (c === "]" && bracketDepth > 0) bracketDepth--;
    else if (c === "{") {
      if (!isUse && parenDepth === 0 && bracketDepth === 0 && braceDepth === 0) return true;
      braceDepth++;
    } else if (c === "}" && braceDepth > 0) {
      braceDepth--;
    } else if (c === ";" && parenDepth === 0 && bracketDepth === 0 && braceDepth === 0) {
      return true;
    }
  }
  return false;
}

/** Return true if a joined `#[...]` attribute string marks an internal or test-only item/module. */
function isHiddenAttr(attrJoined) {
  return (
    attrJoined.includes("cfg(test)") ||
    attrJoined.includes("cfg(doctest)") ||
    attrJoined.includes("doc(hidden)") ||
    /feature\s*=\s*"(?:test-support|bench-internals)"/.test(attrJoined)
  );
}

/** Collapse a Rust item header into a clean single-line signature. */
function cleanSignature(raw, { isUse = false } = {}) {
  const compact = raw
    .replace(/\s+/g, " ")
    .replace(/\(\s+/g, "(")
    .replace(/,\s*\)/g, ")")
    .replace(/\{\s+/g, "{")
    .replace(/,\s*\}/g, "}")
    .replace(/\s+\}/g, "}")
    .trim();
  if (isUse) {
    const withoutSemi = compact.replace(/\s*;$/, "");
    return withoutSemi.length > 600 ? `${withoutSemi.slice(0, 597).trimEnd()}...` : withoutSemi;
  }
  // Trim trailing opening brace or `where ...` clause for concise index rows.
  const withoutBrace = compact.replace(/\s*\{\s*$/, "").replace(/\s*;$/, "");
  const whereIdx = withoutBrace.indexOf(" where ");
  const clipped = whereIdx > 0 ? withoutBrace.slice(0, whereIdx).trim() : withoutBrace;
  return clipped.length > 320 ? `${clipped.slice(0, 317).trimEnd()}...` : clipped;
}

/** Extract crate-level `//!` first paragraph from src/lib.rs. */
function extractCrateDoc(libText) {
  const lines = [];
  let started = false;
  for (const raw of libText.split(/\r?\n/)) {
    const trimmed = raw.trim();
    if (!trimmed.startsWith("//!")) {
      if (started) break;
      if (trimmed === "" || trimmed.startsWith("//")) continue;
      break;
    }
    const body = trimmed.replace(/^\/\/!\s?/, "");
    if (body.startsWith("# ") || body.startsWith("```")) break;
    if (body === "") {
      if (started && lines.length > 0) break;
      continue;
    }
    started = true;
    lines.push(body);
  }
  return lines.join(" ").trim();
}

const PUB_ITEM_RE =
  /^pub\s+(?!\()(?:(?:async|unsafe|const)\s+)*(fn|struct|enum|trait|type|const|static|mod|use)\b/;
const MOD_DECL_RE = /^(pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z0-9_]+)\s*;/;

/** Parse top-level external `mod <name>;` declarations and their visibility/hidden attributes. */
function parseModuleDecls(text) {
  const decls = new Map();
  const lines = text.split(/\r?\n/);
  const state = { blockComment: 0, inString: false };
  let depth = 0;
  let attrs = [];
  for (const line of lines) {
    const trimmed = line.trim();
    if (depth === 0 && state.blockComment === 0 && !state.inString) {
      if (trimmed === "") {
        attrs = [];
        continue;
      }
      if (trimmed.startsWith("//")) continue;
      if (trimmed.startsWith("#[")) {
        attrs.push(trimmed);
        depth += rustBraceDelta(line, state);
        continue;
      }
      const m = MOD_DECL_RE.exec(trimmed);
      if (m) {
        const vis = (m[1] ?? "").trim();
        const name = m[2];
        const attrJoined = attrs.join(" ");
        decls.set(name, {
          isPub: vis === "pub",
          hidden: isHiddenAttr(attrJoined),
        });
      }
      attrs = [];
    }
    depth += rustBraceDelta(line, state);
    if (depth < 0) depth = 0;
  }
  return decls;
}

function fileRelToModKey(rel) {
  if (rel === "lib.rs") return "";
  return rel.replace(/\/mod\.rs$/, "").replace(/\.rs$/, "").replace(/\//g, "::");
}

// Extract deterministic public API items across crates/<crate>/src/ Rust files.
export function extractCrateApi(crateDir) {
  const srcDir = join(crateDir, "src");
  const libPath = join(srcDir, "lib.rs");
  const crateDoc = existsSync(libPath) ? extractCrateDoc(readFileSync(libPath, "utf8")) : "";
  const files = walkRustFiles(srcDir);
  // Put lib.rs first, then sorted remaining files.
  files.sort((a, b) => {
    if (a.rel === "lib.rs") return -1;
    if (b.rel === "lib.rs") return 1;
    return a.rel.localeCompare(b.rel);
  });

  // First pass: map external `mod <name>;` declarations in every file to resolve visibility & hides.
  const fileTexts = new Map();
  const declsByParent = new Map();
  for (const file of files) {
    const text = readFileSync(file.abs, "utf8");
    fileTexts.set(file.rel, text);
    const key = fileRelToModKey(file.rel);
    declsByParent.set(key, parseModuleDecls(text));
  }

  const resolveModuleMeta = (modKey) => {
    if (modKey === "") {
      return { hidden: false, isPublicPath: true, publicParent: "" };
    }
    const segs = modKey.split("::");
    let isPublicPath = true;
    let publicParent = "";
    for (let idx = 0; idx < segs.length; idx++) {
      const parentKey = segs.slice(0, idx).join("::");
      const decl = declsByParent.get(parentKey)?.get(segs[idx]);
      if (decl?.hidden) {
        return { hidden: true, isPublicPath: false, publicParent: "" };
      }
      if (isPublicPath && decl?.isPub) {
        publicParent = segs.slice(0, idx + 1).join("::");
      } else {
        isPublicPath = false;
      }
    }
    return { hidden: false, isPublicPath, publicParent };
  };

  const modules = [];
  let totalItems = 0;

  for (const file of files) {
    const modKey = fileRelToModKey(file.rel);
    const modMeta = resolveModuleMeta(modKey);
    if (modMeta.hidden) continue;

    const text = fileTexts.get(file.rel);
    const lines = text.split(/\r?\n/);
    const state = { blockComment: 0, inString: false };
    let depth = 0;
    let docLines = [];
    let attrs = [];
    let pendingMacroExport = false;
    const items = [];

    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      const trimmed = line.trim();

      if (depth === 0 && state.blockComment === 0 && !state.inString) {
        if (trimmed === "" || (trimmed.startsWith("//") && !trimmed.startsWith("///"))) {
          if (trimmed === "") {
            docLines = [];
            attrs = [];
            pendingMacroExport = false;
          }
          depth += rustBraceDelta(line, state);
          continue;
        }
        if (trimmed.startsWith("///")) {
          const body = trimmed.replace(/^\/\/\/\s?/, "").trim();
          if (body && !body.startsWith("```") && docLines.length < 2) {
            docLines.push(body);
          }
          continue;
        }
        if (trimmed.startsWith("#[")) {
          attrs.push(trimmed);
          if (trimmed.includes("macro_export")) pendingMacroExport = true;
          depth += rustBraceDelta(line, state);
          continue;
        }

        const attrJoined = attrs.join(" ");
        const hidden = isHiddenAttr(attrJoined);

        const featureMatches = [...attrJoined.matchAll(/feature\s*=\s*"([^"]+)"/g)].map(
          (m) => m[1],
        );
        const featureTag =
          featureMatches.length > 0 ? `[feature: ${[...new Set(featureMatches)].join(", ")}] ` : "";

        const isPubItem = !hidden && PUB_ITEM_RE.test(trimmed);
        const isExportedMacro = !hidden && pendingMacroExport && trimmed.startsWith("macro_rules!");

        if (isPubItem || isExportedMacro) {
          const isUse = /^pub\s+use\b/.test(trimmed);
          let header = stripLineComment(trimmed).trim();
          let j = i;
          // Gather multi-line signatures (`pub use` until `;`; other items until top-level `{` or `;`).
          if (
            !hasTopLevelTerminator(header, isUse) &&
            /^pub\s+(?:(?:async|unsafe|const)\s+)*(?:fn|use|type|const|static|struct|enum|trait)\b/.test(
              header,
            )
          ) {
            const maxLookahead = isUse ? 64 : 32;
            while (j + 1 < lines.length && j - i < maxLookahead) {
              const rawNext = lines[j + 1].trim();
              if (!rawNext) break;
              j++;
              if (rawNext.startsWith("//")) continue;
              const cleanedNext = stripLineComment(rawNext).trim();
              if (!cleanedNext) continue;
              header += " " + cleanedNext;
              if (hasTopLevelTerminator(header, isUse)) break;
            }
          }
          const sig = cleanSignature(header, { isUse });
          const doc = docLines.join(" ").replace(/\s+/g, " ").trim();
          items.push({ sig, doc, featureTag });
          totalItems++;

          for (let k = i; k <= j; k++) {
            depth += rustBraceDelta(lines[k], state);
          }
          i = j;
          docLines = [];
          attrs = [];
          pendingMacroExport = false;
          continue;
        }

        docLines = [];
        attrs = [];
        pendingMacroExport = false;
      }

      depth += rustBraceDelta(line, state);
      if (depth < 0) depth = 0;
    }

    if (items.length > 0) {
      const modName = file.rel === "lib.rs" ? "lib" : modKey;
      modules.push({
        modName,
        isPublicPath: modMeta.isPublicPath,
        publicParent: modMeta.publicParent,
        items,
      });
    }
  }

  return { crateDoc, modules, totalItems };
}

/** Strip markdown links, emphasis markers and backticks for clean JSON summaries. */
function cleanMdInline(text) {
  return text
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

/** Classify a raw markdown standing cell into a concise status token. */
function classifyStanding(raw) {
  if (/^\s*drawn on\b/i.test(raw)) return "drawn-on";
  const hasMet = /\*\*met\*\*/i.test(raw);
  const hasMissed = /\*\*missed\*\*/i.test(raw);
  const hasOver = /\*\*over\*\*/i.test(raw);
  if (hasMissed && hasMet) return "mixed";
  if (hasMissed) return "missed";
  if (hasOver && hasMet) return "mixed";
  if (hasOver) return "missed";
  if (hasMet) return "met";
  if (/not read/i.test(raw)) return "not-read";
  if (/drawn on/i.test(raw)) return "drawn-on";
  return "info";
}

/** Trim long NFR table cells at a clean clause or word boundary. */
function summarizeCell(text, maxLen = 280) {
  if (text.length <= maxLen) return text;
  const slice = text.slice(0, maxLen);
  const semi = slice.lastIndexOf("; ");
  if (semi >= Math.floor(maxLen * 0.55)) {
    return `${slice.slice(0, semi).trimEnd()}…`;
  }
  const space = slice.lastIndexOf(" ");
  return `${(space > 40 ? slice.slice(0, space) : slice).trimEnd()}…`;
}

/** Split a pipe-delimited markdown table row into trimmed cells. */
function splitPipeRow(line) {
  const trimmed = line.trim().replace(/^\|/, "").replace(/\|$/, "");
  return trimmed.split("|").map((c) => c.trim());
}

/** Parse all markdown pipe tables inside a section's lines (with 1-based line numbers). */
function extractMarkdownTables(sectionLines, startLine) {
  const tables = [];
  let i = 0;
  while (i < sectionLines.length) {
    const line = sectionLines[i].trim();
    const next = (sectionLines[i + 1] ?? "").trim();
    if (line.startsWith("|") && /^\|[\s:|-]+\|$/.test(next)) {
      const headers = splitPipeRow(line);
      const tableStartLine = startLine + i;
      i += 2;
      const rows = [];
      while (i < sectionLines.length && sectionLines[i].trim().startsWith("|")) {
        rows.push({
          line: startLine + i,
          cells: splitPipeRow(sectionLines[i]),
        });
        i++;
      }
      tables.push({ line: tableStartLine, headers, rows });
      continue;
    }
    i++;
  }
  return tables;
}

/**
 * Parse verified standings from `docs/nfr.md` structurally (ADR-0149, Plan 0211).
 * Fails loudly with section/line context if a required heading or table empties out.
 */
export function parseNfrStandings(nfrText, label = "docs/nfr.md") {
  const lines = nfrText.replace(/\r\n/g, "\n").split("\n");
  const sections = new Map();
  let curHeading = null;
  let curStart = 1;
  let curLines = [];

  const flush = () => {
    if (curHeading !== null) {
      sections.set(curHeading, { startLine: curStart, lines: curLines });
    }
  };

  for (let i = 0; i < lines.length; i++) {
    const m = /^##\s+(.+?)\s*$/.exec(lines[i]);
    if (m) {
      flush();
      curHeading = m[1];
      curStart = i + 2;
      curLines = [];
    } else if (curHeading !== null) {
      curLines.push(lines[i]);
    }
  }
  flush();

  const requireSection = (prefix) => {
    for (const [heading, sec] of sections.entries()) {
      if (heading.startsWith(prefix)) return { heading, ...sec };
    }
    throw new Error(`${label}: missing required section heading "## ${prefix}"`);
  };

  // §1. Hardware
  const sec1 = requireSection("1. Hardware");
  const hwTables = extractMarkdownTables(sec1.lines, sec1.startLine);
  if (hwTables.length === 0 || hwTables[0].rows.length === 0) {
    throw new Error(`${label}:${sec1.startLine}: missing hardware table in "## ${sec1.heading}"`);
  }
  const hardware = hwTables[0].rows.map((r) => {
    if (r.cells.length < 4) {
      throw new Error(`${label}:${r.line}: hardware row has fewer than 4 columns`);
    }
    return {
      dimension: cleanMdInline(r.cells[0]),
      baseline: cleanMdInline(r.cells[1]),
      devReference: cleanMdInline(r.cells[2]),
      portable: cleanMdInline(r.cells[3]),
    };
  });
  const gpuRow = hardware.find((h) => h.dimension === "GPU");
  const cpuRow = hardware.find((h) => h.dimension === "CPU");
  if (!gpuRow || !cpuRow) {
    throw new Error(`${label}:${sec1.startLine}: hardware table must contain GPU and CPU rows`);
  }
  const baselinePara = sec1.lines
    .filter((l) => l.trim().length > 0 && !l.trim().startsWith("|"))
    .join(" ");
  const baselineUnacquired = /baseline card is not acquired/i.test(baselinePara);
  const baselineNote = baselineUnacquired
    ? "The 6 GB discrete baseline card (GTX 1660 / RX 5600 class) is not yet acquired; every measured figure below is read on the NVIDIA RTX 3080 Laptop 8 GB + AMD Ryzen 9 5900HS dev reference."
    : cleanMdInline(baselinePara);

  // §2. Frame budget (Floor + Rich tables)
  const sec2 = requireSection("2. Frame budget");
  const frameTables = extractMarkdownTables(sec2.lines, sec2.startLine);
  const floorTable = frameTables.find((t) => /^Floor line$/i.test(cleanMdInline(t.headers[0] ?? "")));
  const richTable = frameTables.find((t) => /^Rich line$/i.test(cleanMdInline(t.headers[0] ?? "")));
  if (!floorTable || floorTable.rows.length === 0) {
    throw new Error(`${label}:${sec2.startLine}: missing or empty Floor table in "## ${sec2.heading}"`);
  }
  if (!richTable || richTable.rows.length === 0) {
    throw new Error(`${label}:${sec2.startLine}: missing or empty Rich table in "## ${sec2.heading}"`);
  }

  let seenFloorTotal = false;
  const floorFrame = floorTable.rows.map((r) => {
    if (r.cells.length < 3) {
      throw new Error(`${label}:${r.line}: Floor row has fewer than 3 columns`);
    }
    const scope = cleanMdInline(r.cells[0]);
    const budgetMs = cleanMdInline(r.cells[1]);
    const rawStanding = r.cells[2];
    const isTotal = /^The frame:/i.test(scope);
    const isPassSplit = !seenFloorTotal && (budgetMs !== "" || isTotal);
    if (isTotal) seenFloorTotal = true;
    return {
      scope,
      budgetMs,
      status: classifyStanding(rawStanding),
      summary: summarizeCell(cleanMdInline(rawStanding), 290),
      isPassSplit,
      isTotal,
    };
  });

  const richFrame = richTable.rows.map((r) => {
    if (r.cells.length < 3) {
      throw new Error(`${label}:${r.line}: Rich row has fewer than 3 columns`);
    }
    const scope = cleanMdInline(r.cells[0]);
    const budgetMs = cleanMdInline(r.cells[1]);
    const rawStanding = r.cells[2];
    return {
      scope,
      budgetMs,
      status: classifyStanding(rawStanding),
      summary: summarizeCell(cleanMdInline(rawStanding), 290),
      isTotal: /^The Rich frame/i.test(scope),
    };
  });

  // §3. Memory
  const sec3 = requireSection("3. Memory");
  const memTables = extractMarkdownTables(sec3.lines, sec3.startLine);
  if (memTables.length === 0 || memTables[0].rows.length === 0) {
    throw new Error(`${label}:${sec3.startLine}: missing or empty Memory table in "## ${sec3.heading}"`);
  }
  const memory = memTables[0].rows.map((r) => {
    if (r.cells.length < 3) {
      throw new Error(`${label}:${r.line}: Memory row has fewer than 3 columns`);
    }
    const rawStanding = r.cells[2];
    return {
      scope: cleanMdInline(r.cells[0]),
      budget: cleanMdInline(r.cells[1]),
      status: classifyStanding(rawStanding),
      summary: summarizeCell(cleanMdInline(rawStanding), 300),
    };
  });
  const portableIdx = sec3.lines.findIndex((l) => l.includes("Profile::Portable"));
  let portableVramNote = "Profile::Portable reserves ~1.26 GiB total VRAM (720p, FSR 2 2x).";
  if (portableIdx !== -1) {
    const paraLines = [];
    for (let j = portableIdx; j < sec3.lines.length; j++) {
      const trimmed = sec3.lines[j].trim();
      if (trimmed === "") break;
      paraLines.push(trimmed);
    }
    const cleaned = cleanMdInline(paraLines.join(" "));
    const sentenceMatch = /^[\s\S]*?\.(?=\s|$)/.exec(cleaned);
    portableVramNote = summarizeCell(sentenceMatch ? sentenceMatch[0] : cleaned, 220);
  }

  // §4. Edits
  const sec4 = requireSection("4. Edits");
  const edits = [];
  for (let i = 0; i < sec4.lines.length; i++) {
    const m = /^-\s+\*\*([^*]+?):\*\*\s*(.*)$/.exec(sec4.lines[i].trim());
    if (!m) continue;
    const itemLabel = cleanMdInline(m[1]);
    const parts = [m[2].trim()];
    while (
      i + 1 < sec4.lines.length &&
      sec4.lines[i + 1].trim() !== "" &&
      !sec4.lines[i + 1].trim().startsWith("- ") &&
      !/^No open miss/i.test(sec4.lines[i + 1].trim())
    ) {
      i++;
      parts.push(sec4.lines[i].trim());
    }
    const rawBody = parts.join(" ");
    edits.push({
      label: itemLabel,
      status: classifyStanding(rawBody),
      summary: summarizeCell(cleanMdInline(rawBody), 280),
    });
  }
  if (edits.length === 0) {
    throw new Error(`${label}:${sec4.startLine}: extracted 0 edit standings from "## ${sec4.heading}"`);
  }

  // Open misses across all sections (both bullet lists and inline `Open misses: ...` lines).
  const openMisses = [];
  for (const [heading, sec] of sections.entries()) {
    const sectionTitle = heading.replace(/^\d+\.\s*/, "");
    for (let i = 0; i < sec.lines.length; i++) {
      const trimmed = sec.lines[i].trim();
      if (/^Open misses:\s*$/i.test(trimmed)) {
        let j = i + 1;
        while (j < sec.lines.length && sec.lines[j].trim() === "") j++;
        while (j < sec.lines.length && sec.lines[j].trim().startsWith("- ")) {
          const itemParts = [sec.lines[j].trim().slice(2).trim()];
          while (
            j + 1 < sec.lines.length &&
            sec.lines[j + 1].trim() !== "" &&
            !sec.lines[j + 1].trim().startsWith("- ")
          ) {
            j++;
            itemParts.push(sec.lines[j].trim());
          }
          openMisses.push({
            section: sectionTitle,
            text: cleanMdInline(itemParts.join(" ")),
          });
          j++;
        }
        i = j - 1;
      } else {
        const inlineMatch = /^Open misses:\s+(.+)$/i.exec(trimmed);
        if (inlineMatch && !/^none\.?$/i.test(inlineMatch[1].trim())) {
          openMisses.push({
            section: sectionTitle,
            text: cleanMdInline(inlineMatch[1]),
          });
        }
      }
    }
  }

  return {
    source: "docs/nfr.md",
    baselineTarget: `60 fps (<= 16.6 ms) @ 1080p Floor (FSR 2 2x) on 6 GB discrete GPU (${gpuRow.baseline})`,
    devHardware: `${gpuRow.devReference} · ${cpuRow.devReference}`,
    baselineUnacquired,
    baselineNote,
    portableVramNote,
    hardware,
    floorFrame,
    richFrame,
    memory,
    edits,
    openMisses,
  };
}

/** Build all in-memory site data and generated text payloads from `root`. */
export function buildSiteData(root = REPO_ROOT) {
  const rootCargoPath = join(root, "Cargo.toml");
  if (!existsSync(rootCargoPath)) {
    throw new Error(`sync-site: missing ${rootCargoPath}`);
  }
  const rootToml = parseCargoToml(readFileSync(rootCargoPath, "utf8"));
  const wsPkg = rootToml["workspace.package"] ?? {};
  const version = wsPkg.version;
  const rustVersion = wsPkg["rust-version"] ?? "1.97";
  if (typeof version !== "string" || !/^\d+\.\d+\.\d+/.test(version)) {
    throw new Error(`sync-site: invalid [workspace.package].version: ${JSON.stringify(version)}`);
  }

  // Verify CRATE_SPECS matches PUBLISHED_CRATES exactly.
  const specNames = CRATE_SPECS.map((c) => c.name).sort();
  const pubNames = [...PUBLISHED_CRATES].sort();
  if (specNames.length !== pubNames.length || specNames.some((n, i) => n !== pubNames[i])) {
    throw new Error("sync-site: CRATE_SPECS drifted from PUBLISHED_CRATES");
  }

  const crates = [];
  const apiByCrate = new Map();
  for (const spec of CRATE_SPECS) {
    const crateDir = join(root, "crates", spec.name);
    const manifestPath = join(crateDir, "Cargo.toml");
    if (!existsSync(manifestPath)) {
      throw new Error(`sync-site: missing manifest ${manifestPath}`);
    }
    const toml = parseCargoToml(readFileSync(manifestPath, "utf8"));
    const pkg = toml.package ?? {};
    const description = typeof pkg.description === "string" ? pkg.description.trim() : "";
    if (!description) {
      throw new Error(`sync-site: empty description in crates/${spec.name}/Cargo.toml`);
    }
    const api = extractCrateApi(crateDir);
    if (api.totalItems === 0) {
      throw new Error(`sync-site: extracted 0 public API items for crate ${spec.name}`);
    }
    apiByCrate.set(spec.name, api);
    crates.push({
      name: spec.name,
      tier: spec.tier,
      description,
      cratesIoUrl: `https://crates.io/crates/${spec.name}`,
      docsRsUrl: `https://docs.rs/${spec.name}`,
    });
  }

  // Read and verify shots.json and all curated + hero media files.
  const shotsPath = join(root, "docs", "images", "shots.json");
  if (!existsSync(shotsPath)) {
    throw new Error(`sync-site: missing ${shotsPath}`);
  }
  const shotsJson = JSON.parse(readFileSync(shotsPath, "utf8"));
  const allShots = shotsJson.shots ?? {};
  const allFrozen = shotsJson.frozen ?? {};

  const resolveShot = (spec) => {
    const { id, category, title } = spec;
    if (spec.frozen) {
      if (typeof spec.file !== "string" || allFrozen[spec.file] === undefined) {
        throw new Error(
          `sync-site: frozen curated shot "${id}" (${spec.file}) missing from docs/images/shots.json frozen map`,
        );
      }
      const srcPath = join(root, "docs", "images", spec.file);
      if (!existsSync(srcPath)) {
        throw new Error(
          `sync-site: missing frozen image file docs/images/${spec.file} for shot "${id}"`,
        );
      }
      const dims = readWebpDimensions(readFileSync(srcPath));
      return {
        id,
        file: spec.file,
        kind: "still",
        category,
        title,
        src: `/media/${spec.file}`,
        width: dims.width,
        height: dims.height,
        shows: spec.shows ?? String(allFrozen[spec.file]),
        cli: spec.cli ?? "",
      };
    }
    const entry = allShots[id];
    if (!entry || typeof entry.file !== "string") {
      throw new Error(`sync-site: shot "${id}" missing from docs/images/shots.json`);
    }
    const srcPath = join(root, "docs", "images", entry.file);
    if (!existsSync(srcPath)) {
      throw new Error(`sync-site: missing image file docs/images/${entry.file} for shot "${id}"`);
    }
    const dims = readWebpDimensions(readFileSync(srcPath));
    return {
      id,
      file: entry.file,
      kind: entry.kind === "loop" ? "loop" : "still",
      category,
      title,
      src: `/media/${entry.file}`,
      width: dims.width,
      height: dims.height,
      shows: entry.shows ?? entry.note ?? title,
      cli: buildInteractiveCli(Array.isArray(entry.flags) ? entry.flags : []),
    };
  };

  const heroSpec = CURATED_SHOTS.find((s) => s.id === HERO_SHOT_ID) ?? {
    id: HERO_SHOT_ID,
    category: "outdoors",
    title: "Giant fungal grove & golden god-rays",
  };
  const hero = resolveShot(heroSpec);
  const shots = CURATED_SHOTS.map((s) => resolveShot(s));
  const stagedFiles = [...new Set([hero.file, ...shots.map((s) => s.file)])];

  const guidePath = join(root, "docs", "consumer-guide.md");
  if (!existsSync(guidePath)) {
    throw new Error(`sync-site: missing ${guidePath}`);
  }
  const consumerGuide = readFileSync(guidePath, "utf8").replace(/\r\n/g, "\n").trim();

  const nfrPath = join(root, "docs", "nfr.md");
  if (!existsSync(nfrPath)) {
    throw new Error(`sync-site: missing ${nfrPath}`);
  }
  const nfr = parseNfrStandings(readFileSync(nfrPath, "utf8"), "docs/nfr.md");

  const engineMeta = {
    version,
    rustVersion,
    repository: SITE_URLS.repository,
    homepage: SITE_URLS.homepage,
    releasesUrl: SITE_URLS.releases,
    itchUrl: SITE_URLS.itch,
    xUrl: SITE_URLS.x,
    hero: {
      id: hero.id,
      src: hero.src,
      width: hero.width,
      height: hero.height,
      shows: hero.shows,
      cli: hero.cli,
    },
    crates,
    shots: shots.map(({ file: _file, ...rest }) => rest),
    nfr,
  };

  const engineMetaText = JSON.stringify(engineMeta, null, 2) + "\n";
  const llmsTxt = buildLlmsTxt(engineMeta);
  if (Buffer.byteLength(llmsTxt, "utf8") > LLMS_TXT_MAX_BYTES) {
    throw new Error(
      `sync-site: llms.txt exceeds ${LLMS_TXT_MAX_BYTES} bytes (${Buffer.byteLength(llmsTxt, "utf8")})`,
    );
  }
  const llmsFullTxt = buildLlmsFullTxt(engineMeta, apiByCrate, consumerGuide);

  return {
    engineMeta,
    engineMetaText,
    llmsTxt,
    llmsFullTxt,
    stagedFiles,
    bannerPath: join(root, "docs", "images", hero.file),
    apiByCrate,
  };
}

function buildLlmsTxt(meta) {
  const crateLines = meta.crates
    .map((c) => `- [${c.name}](${c.docsRsUrl}) (\`${c.tier}\`): ${c.description}`)
    .join("\n");

  return [
    "# Svet",
    "",
    `> A native Rust voxel engine (v${meta.version}, Rust ${meta.rustVersion}+, MIT OR Apache-2.0), ray-marched in WGSL compute shaders via \`wgpu\`. Pick the crates you need and own your loop and entity model.`,
    "",
    "## Key Links",
    "",
    `- Website: ${meta.homepage}`,
    `- Designer & Editor Guide: ${meta.homepage}/create`,
    `- Architecture & Verified Budgets: ${meta.homepage}/architecture`,
    `- Full Public API & Recipe Digest: ${meta.homepage}/llms-full.txt`,
    `- Umbrella Crate (crates.io): https://crates.io/crates/svet`,
    `- API Documentation (docs.rs): https://docs.rs/svet`,
    `- Source Repository: ${meta.repository}`,
    `- Pre-built svet-tester (itch.io): ${meta.itchUrl}`,
    `- Pre-built Releases (GitHub): ${meta.releasesUrl}`,
    `- Updates on X: ${meta.xUrl}`,
    "",
    "## Quickstart",
    "",
    "```sh",
    "cargo add svet",
    "```",
    "",
    "Headless or server-only subset (zero GPU dependencies):",
    "",
    "```toml",
    "[dependencies]",
    `svet = { version = "${meta.version.split(".").slice(0, 2).join(".")}", default-features = false, features = ["world", "sim", "physics", "net"] }`,
    "```",
    "",
    "## Capabilities & Verified Hardware (docs/nfr.md)",
    "",
    "- 5 cm and 10 cm voxels streamed around a 5-level far-field clipmap (4.1 km at 10 cm, 2.05 km at 5 cm) plus a 4-20 km toroidal `FarSkirt` (`1:1` NASADEM Khumbu Himalayas and `5 cm` Notre-Dame de Paris).",
    "- Deterministic fixed-point integer edits, collapse, coarse/walkable grids, sweeps, rigid-body physics (`svet-physics`) and `wasm32-wasip2` logic hosting (`svet-script-wasm`).",
    "- Dev reference (NVIDIA RTX 3080 Laptop 8 GB, AMD Ryzen 9 5900HS): 1080p `Floor` (FSR 2 2x) settled GPU p50 `2.7-13.3 ms` and `Rich` `4.9-16.0 ms` across cave, castle, `5 cm` Notre-Dame, outdoor, ruins, beach and Nepal (`16.4 ms` Floor `mountains lake`); 6 GB discrete GPU baseline target (`<= 16.6 ms` at 1080p); `Portable` low-VRAM preset `<= 1.26 GiB` at 720p.",
    "- Headless CI and agent CLI: `--headless`, `--settled-start`, `--settle-far`, `--inspect 127.0.0.1:8586`, `--profiler-dump DIR`.",
    "",
    `## Published Crates (${meta.crates.length})`,
    "",
    crateLines,
    "",
  ].join("\n");
}

function buildLlmsFullTxt(meta, apiByCrate, consumerGuide) {
  const lines = [
    `# Svet — Complete Public API & Consumer Digest (v${meta.version})`,
    "",
    `Canonical website: ${meta.homepage}`,
    `Short index: ${meta.homepage}/llms.txt`,
    `Umbrella crate: https://crates.io/crates/svet | Docs: https://docs.rs/svet`,
    `Repository: ${meta.repository} | License: MIT OR Apache-2.0 | MSRV: Rust ${meta.rustVersion}`,
    "",
    "## Install",
    "",
    "```sh",
    "cargo add svet",
    "```",
    "",
    "```toml",
    "[dependencies]",
    `svet = "${meta.version.split(".").slice(0, 2).join(".")}"`,
    `# Headless subset: svet = { version = "${meta.version.split(".").slice(0, 2).join(".")}", default-features = false, features = ["world", "sim", "physics", "net"] }`,
    "```",
    "",
    `## Published Crates Public API (${meta.crates.length} crates)`,
    "",
  ];

  for (const c of meta.crates) {
    const api = apiByCrate.get(c.name);
    lines.push(`### \`${c.name}\` (${c.tier})`);
    lines.push("");
    lines.push(`- Description: ${c.description}`);
    lines.push(`- Docs: ${c.docsRsUrl} | Crates.io: ${c.cratesIoUrl}`);
    if (api.crateDoc) {
      lines.push(`- Overview: ${api.crateDoc}`);
    }
    lines.push("");
    for (const mod of api.modules) {
      if (mod.isPublicPath) {
        lines.push(`#### \`${c.name}::${mod.modName}\``);
      } else if (mod.publicParent) {
        lines.push(
          `#### \`${c.name}::${mod.publicParent}\` (items defined in private \`mod ${mod.modName}\`; import via re-export)`,
        );
      } else {
        lines.push(
          `#### \`${c.name}\` (items defined in private \`mod ${mod.modName}\`; import from crate root)`,
        );
      }
      for (const item of mod.items) {
        const docSuffix = item.doc ? ` — ${item.doc}` : "";
        lines.push(`- ${item.featureTag}\`${item.sig}\`${docSuffix}`);
      }
      lines.push("");
    }
  }

  lines.push("## Consumer Guide & Verified Recipes (`docs/consumer-guide.md`)");
  lines.push("");
  lines.push(consumerGuide);
  lines.push("");
  return lines.join("\n");
}

function writeIfChanged(filePath, content) {
  mkdirSync(dirname(filePath), { recursive: true });
  if (existsSync(filePath)) {
    const prev = readFileSync(filePath);
    const next = Buffer.isBuffer(content) ? content : Buffer.from(content, "utf8");
    if (prev.equals(next)) return false;
  }
  writeFileSync(filePath, content);
  return true;
}

/** Run sync (`checkOnly: false`) or validate in-memory + check on-disk drift (`checkOnly: true`). */
export async function syncSite(root = REPO_ROOT, { checkOnly = false } = {}) {
  const t0 = performance.now();
  const data = buildSiteData(root);

  const metaPath = join(root, "site", "src", "generated", "engine-meta.json");
  const llmsPath = join(root, "site", "public", "llms.txt");
  const llmsFullPath = join(root, "site", "public", "llms-full.txt");
  const mediaDir = join(root, "site", "public", "media");
  const ogCardPath = join(mediaDir, "og-card.jpg");

  if (checkOnly) {
    const drifts = [];
    const pairs = [
      ["site/src/generated/engine-meta.json", metaPath, data.engineMetaText],
      ["site/public/llms.txt", llmsPath, data.llmsTxt],
      ["site/public/llms-full.txt", llmsFullPath, data.llmsFullTxt],
    ];
    for (const [label, absPath, expected] of pairs) {
      if (existsSync(absPath)) {
        const actual = readFileSync(absPath, "utf8");
        if (actual !== expected) {
          drifts.push(`${label}: out of date with repo sources (run \`node scripts/sync-site.mjs\`)`);
        }
      }
    }
    if (existsSync(ogCardPath)) {
      const ogBuf = readFileSync(ogCardPath);
      const info = inspectJpeg(ogBuf);
      if (!info.valid) {
        drifts.push(`site/public/media/og-card.jpg: invalid JPEG (${info.reason})`);
      } else if (info.width !== OG_WIDTH || info.height !== OG_HEIGHT) {
        drifts.push(
          `site/public/media/og-card.jpg: expected ${OG_WIDTH}x${OG_HEIGHT}, got ${info.width}x${info.height}`,
        );
      } else if (ogBuf.length > OG_CARD_MAX_BYTES) {
        drifts.push(
          `site/public/media/og-card.jpg: ${ogBuf.length} bytes exceeds cap ${OG_CARD_MAX_BYTES}`,
        );
      }
    }
    return {
      ok: drifts.length === 0,
      drifts,
      ms: performance.now() - t0,
      crateCount: data.engineMeta.crates.length,
      shotCount: data.engineMeta.shots.length,
      llmsBytes: Buffer.byteLength(data.llmsTxt, "utf8"),
      llmsFullBytes: Buffer.byteLength(data.llmsFullTxt, "utf8"),
    };
  }

  writeIfChanged(metaPath, data.engineMetaText);
  writeIfChanged(llmsPath, data.llmsTxt);
  writeIfChanged(llmsFullPath, data.llmsFullTxt);

  mkdirSync(mediaDir, { recursive: true });
  for (const file of data.stagedFiles) {
    const src = join(root, "docs", "images", file);
    const dst = join(mediaDir, file);
    const srcBuf = readFileSync(src);
    if (!existsSync(dst) || !readFileSync(dst).equals(srcBuf)) {
      copyFileSync(src, dst);
    }
  }

  const og = await buildOgCardBytes(root, data.bannerPath);
  const ogInfo = inspectJpeg(og.bytes);
  if (!ogInfo.valid || ogInfo.width !== OG_WIDTH || ogInfo.height !== OG_HEIGHT) {
    throw new Error(`sync-site: generated og-card.jpg failed verification (${ogInfo.reason ?? `${ogInfo.width}x${ogInfo.height}`})`);
  }
  if (og.bytes.length > OG_CARD_MAX_BYTES) {
    throw new Error(`sync-site: og-card.jpg ${og.bytes.length} B exceeds ${OG_CARD_MAX_BYTES} B`);
  }
  writeIfChanged(ogCardPath, og.bytes);

  return {
    ok: true,
    drifts: [],
    ms: performance.now() - t0,
    crateCount: data.engineMeta.crates.length,
    shotCount: data.engineMeta.shots.length,
    stagedCount: data.stagedFiles.length,
    llmsBytes: Buffer.byteLength(data.llmsTxt, "utf8"),
    llmsFullBytes: Buffer.byteLength(data.llmsFullTxt, "utf8"),
    ogCardBytes: og.bytes.length,
    ogEncoder: og.encoder,
  };
}

async function main(argv) {
  let checkOnly = false;
  let root = REPO_ROOT;
  for (const arg of argv) {
    if (arg === "--check") checkOnly = true;
    else if (arg.startsWith("--")) throw new Error(`sync-site: unknown flag ${arg}`);
    else root = resolve(arg);
  }
  const res = await syncSite(root, { checkOnly });
  if (!res.ok) {
    for (const d of res.drifts) console.error(d);
    return 1;
  }
  if (checkOnly) {
    console.log(
      `sync-site --check clean (${res.crateCount} crates, ${res.shotCount} shots, llms.txt ${res.llmsBytes} B, llms-full.txt ${res.llmsFullBytes} B, ${res.ms.toFixed(0)} ms)`,
    );
  } else {
    console.log(
      `sync-site wrote ${res.crateCount} crates, ${res.stagedCount} webp + og-card.jpg (${res.ogCardBytes} B via ${res.ogEncoder}), llms.txt (${res.llmsBytes} B), llms-full.txt (${res.llmsFullBytes} B) in ${res.ms.toFixed(0)} ms`,
    );
  }
  return 0;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (err) => {
      console.error(err.message);
      process.exit(1);
    },
  );
}
