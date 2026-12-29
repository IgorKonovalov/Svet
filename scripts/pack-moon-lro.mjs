#!/usr/bin/env node
// Packs US Government Public-Domain NASA Scientific Visualization Studio CGI Moon Kit (SVS 4720)
// Lunar Reconnaissance Orbiter (LRO) WAC color albedo (`lroc_color_poles_2k.tif`) and LOLA
// laser-altimeter elevation (`ldem_4.tif`) rasters into the committed `131,088 B` near-side
// orthographic `(albedo_u8, height_u8)` hemisphere asset (`crates/svet-render/assets/moon_lro_256.bin`)
// for `svet-render` (Plan 0209, ADR-0148).
//
// Source provenance (US Government work, Public Domain under 17 U.S.C. § 105):
//   https://science.nasa.gov/svs/cgi-moon-kit/  (NASA GSFC SVS 4720)
//   - Albedo: lroc_color_poles_2k.tif (2048x1024 sRGB RGB equirectangular, 0 deg lon centered)
//   - Height: ldem_4.tif              (1440x720 f32 km LOLA elevation, 0 deg lon centered)
//
// Zero external dependencies (Node built-ins only). Supports uncompressed (1), TIFF LZW (5)
// and DEFLATE (8) strips with optional horizontal differencing predictor (2).
//
// Binary format (`MLRO` v1, 16 B header + 256 * 256 * 2 B = 131,088 B):
//   [0..4]     magic "MLRO"
//   [4]        version = 1
//   [5]        reserved = 0
//   [6..8]     res: u16 LE (256)
//   [8..12]    fnv1a_32: u32 LE over the raw payload bytes `[16..]`
//   [12..16]   reserved: u32 LE (0)
//   [16..]     row-major (y=0 north/+v to y=res-1 south/-v, x=0 west/-u to x=res-1 east/+u)
//              interleaved `[albedo_u8, height_u8]` pairs. Texels outside the unit disc (`r > 1`)
//              clamp radially onto the limb so bilinear taps and CPU mips never bleed black edges.
//
// Usage:
//   node scripts/pack-moon-lro.mjs <lroc_color_poles_2k.tif> <ldem_4.tif> [output.bin]

import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { inflateSync } from "node:zlib";

const RES = 256;
const HEADER_BYTES = 16;
const MAX_BYTES = HEADER_BYTES + RES * RES * 2; // 131,088 B
const SS = 4; // 4x4 supersampling per orthographic texel
const ELEV_MIN_KM = -4.8;
const ELEV_SPAN_KM = 9.0; // [-4.8, +4.2] km near-side LOLA range (~35.3 m / u8 step)

function decodeLzw(buf) {
  let bitPos = 0;
  const totalBits = buf.length * 8;
  const readBits = (n) => {
    let v = 0;
    for (let i = 0; i < n; i++) {
      v = (v << 1) | ((buf[bitPos >> 3] >> (7 - (bitPos & 7))) & 1);
      bitPos++;
    }
    return v;
  };
  const out = [];
  let table = [];
  const reset = () => {
    table = new Array(258);
    for (let i = 0; i < 256; i++) table[i] = [i];
  };
  let codeSize = 9;
  let prev = null;
  reset();
  while (bitPos + codeSize <= totalBits) {
    const code = readBits(codeSize);
    if (code === 256) {
      reset();
      codeSize = 9;
      prev = null;
      continue;
    }
    if (code === 257) break;
    let entry;
    if (code < table.length && table[code]) {
      entry = table[code];
    } else if (code === table.length && prev) {
      entry = prev.concat(prev[0]);
    } else {
      throw new Error(`corrupt TIFF LZW code ${code} (table=${table.length})`);
    }
    for (let i = 0; i < entry.length; i++) out.push(entry[i]);
    if (prev) {
      table.push(prev.concat(entry[0]));
      if (table.length === 511) codeSize = 10;
      else if (table.length === 1023) codeSize = 11;
      else if (table.length === 2047) codeSize = 12;
    }
    prev = entry;
  }
  return Buffer.from(out);
}

function readTiff(inputPath) {
  const b = readFileSync(inputPath);
  const sig = b.toString("ascii", 0, 2);
  if (sig !== "II" && sig !== "MM") {
    throw new Error(`unsupported TIFF signature ${sig} in ${inputPath}`);
  }
  const le = sig === "II";
  const u16 = (o) => (le ? b.readUInt16LE(o) : b.readUInt16BE(o));
  const u32 = (o) => (le ? b.readUInt32LE(o) : b.readUInt32BE(o));
  const ifd = u32(4);
  const n = u16(ifd);
  const tags = {};
  for (let i = 0; i < n; i++) {
    const o = ifd + 2 + i * 12;
    const id = u16(o);
    const type = u16(o + 2);
    const count = u32(o + 4);
    const val = type === 3 && count === 1 ? u16(o + 8) : u32(o + 8);
    tags[id] = { type, count, val };
  }
  const w = tags[256]?.val;
  const h = tags[257]?.val;
  const comp = tags[259]?.val ?? 1;
  const spp = tags[277]?.val ?? 1;
  const rps = tags[278]?.val ?? h;
  const pred = tags[317]?.val ?? 1;
  const sampleFmt = tags[339]?.val ?? 1;
  const bps = tags[258]?.count === 1 ? tags[258].val : u16(tags[258].val);
  if (!w || !h || !tags[273] || !tags[279]) {
    throw new Error(`unsupported strip TIFF layout in ${inputPath}`);
  }
  const readArr = (tag) => {
    const out = [];
    if (tag.count === 1) {
      out.push(tag.val);
    } else {
      for (let i = 0; i < tag.count; i++) {
        out.push(tag.type === 3 ? u16(tag.val + i * 2) : u32(tag.val + i * 4));
      }
    }
    return out;
  };
  const offsets = readArr(tags[273]);
  const counts = readArr(tags[279]);
  const strips = [];
  for (let i = 0; i < offsets.length; i++) {
    let raw = Buffer.from(b.subarray(offsets[i], offsets[i] + counts[i]));
    if (comp === 5) raw = decodeLzw(raw);
    else if (comp === 8) raw = inflateSync(raw);
    else if (comp !== 1) throw new Error(`unsupported TIFF compression ${comp} in ${inputPath}`);
    if (pred === 2 && bps === 8) {
      const rows = Math.min(rps, h - i * rps);
      for (let r = 0; r < rows; r++) {
        const base = r * w * spp;
        for (let x = 1; x < w; x++) {
          for (let c = 0; c < spp; c++) {
            raw[base + x * spp + c] =
              (raw[base + x * spp + c] + raw[base + (x - 1) * spp + c]) & 0xff;
          }
        }
      }
    } else if (pred !== 1) {
      throw new Error(`unsupported TIFF predictor ${pred} with bps=${bps} in ${inputPath}`);
    }
    strips.push(raw);
  }
  return { w, h, spp, bps, sampleFmt, le, data: Buffer.concat(strips) };
}

function srgbToLinear(u) {
  const s = u / 255.0;
  return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
}

function sampleColorLinY(tif, lat, lon) {
  const fx = ((lon / (2.0 * Math.PI) + 0.5) * tif.w) - 0.5;
  const fy = ((0.5 - lat / Math.PI) * tif.h) - 0.5;
  const x0 = Math.floor(fx);
  const y0 = Math.floor(fy);
  const tx = fx - x0;
  const ty = fy - y0;
  const at = (ix, iy) => {
    const wx = ((ix % tif.w) + tif.w) % tif.w;
    const wy = Math.max(0, Math.min(tif.h - 1, iy));
    const idx = (wy * tif.w + wx) * tif.spp;
    if (tif.bps !== 8 || tif.spp < 3) {
      throw new Error(`expected 8-bit RGB albedo TIFF, got bps=${tif.bps} spp=${tif.spp}`);
    }
    return (
      0.2126 * srgbToLinear(tif.data[idx]) +
      0.7152 * srgbToLinear(tif.data[idx + 1]) +
      0.0722 * srgbToLinear(tif.data[idx + 2])
    );
  };
  const v00 = at(x0, y0);
  const v10 = at(x0 + 1, y0);
  const v01 = at(x0, y0 + 1);
  const v11 = at(x0 + 1, y0 + 1);
  return (1 - ty) * ((1 - tx) * v00 + tx * v10) + ty * ((1 - tx) * v01 + tx * v11);
}

function sampleElevKm(tif, lat, lon) {
  const fx = ((lon / (2.0 * Math.PI) + 0.5) * tif.w) - 0.5;
  const fy = ((0.5 - lat / Math.PI) * tif.h) - 0.5;
  const x0 = Math.floor(fx);
  const y0 = Math.floor(fy);
  const tx = fx - x0;
  const ty = fy - y0;
  const at = (ix, iy) => {
    const wx = ((ix % tif.w) + tif.w) % tif.w;
    const wy = Math.max(0, Math.min(tif.h - 1, iy));
    const idx = wy * tif.w + wx;
    if (tif.bps === 32 && tif.sampleFmt === 3) {
      return tif.le ? tif.data.readFloatLE(idx * 4) : tif.data.readFloatBE(idx * 4);
    }
    throw new Error(`expected 32-bit float elevation TIFF, got bps=${tif.bps} fmt=${tif.sampleFmt}`);
  };
  const v00 = at(x0, y0);
  const v10 = at(x0 + 1, y0);
  const v01 = at(x0, y0 + 1);
  const v11 = at(x0 + 1, y0 + 1);
  return (1 - ty) * ((1 - tx) * v00 + tx * v10) + ty * ((1 - tx) * v01 + tx * v11);
}

function fnv1a32(buf) {
  let h = 0x811c9dc5;
  for (let i = 0; i < buf.length; i++) {
    h = Math.imul(h ^ buf[i], 0x01000193) >>> 0;
  }
  return h >>> 0;
}

function clamp(v, lo, hi) {
  return Math.max(lo, Math.min(hi, v));
}

function main() {
  const albedoPath = process.argv[2];
  const demPath = process.argv[3];
  const outputPath = resolve(process.argv[4] ?? "crates/svet-render/assets/moon_lro_256.bin");
  if (!albedoPath || !demPath) {
    console.error(
      "Usage: node scripts/pack-moon-lro.mjs <lroc_color_poles_2k.tif> <ldem_4.tif> [output.bin]",
    );
    process.exit(2);
  }

  const col = readTiff(albedoPath);
  const dem = readTiff(demPath);

  const rawY = new Float64Array(RES * RES);
  const rawH = new Float64Array(RES * RES);
  let sumY = 0;
  let cntY = 0;

  for (let iy = 0; iy < RES; iy++) {
    for (let ix = 0; ix < RES; ix++) {
      let accY = 0;
      let accH = 0;
      for (let sy = 0; sy < SS; sy++) {
        for (let sx = 0; sx < SS; sx++) {
          let dx = ((ix + (sx + 0.5) / SS) / RES) * 2.0 - 1.0;
          let dy = 1.0 - ((iy + (sy + 0.5) / SS) / RES) * 2.0;
          const r2 = dx * dx + dy * dy;
          let z = 0.0;
          if (r2 >= 1.0) {
            const invR = 1.0 / Math.sqrt(r2);
            dx *= invR;
            dy *= invR;
          } else {
            z = Math.sqrt(1.0 - r2);
          }
          const lat = Math.asin(clamp(dy, -1.0, 1.0));
          const lon = Math.atan2(dx, z);
          accY += sampleColorLinY(col, lat, lon);
          accH += sampleElevKm(dem, lat, lon);
        }
      }
      const idx = iy * RES + ix;
      const y = accY / (SS * SS);
      const h = accH / (SS * SS);
      rawY[idx] = y;
      rawH[idx] = h;
      const cx = ((ix + 0.5) / RES) * 2.0 - 1.0;
      const cy = 1.0 - ((iy + 0.5) / RES) * 2.0;
      if (cx * cx + cy * cy <= 0.96 * 0.96) {
        sumY += y;
        cntY++;
      }
    }
  }

  const meanY = sumY / cntY;
  const payload = Buffer.alloc(RES * RES * 2);
  const interior = [];
  const quadSum = [0, 0, 0, 0]; // NW, NE, SW, SE
  const quadCnt = [0, 0, 0, 0];

  for (let iy = 0; iy < RES; iy++) {
    for (let ix = 0; ix < RES; ix++) {
      const idx = iy * RES + ix;
      // Exact linear ratio up to 1.45x mean, smooth monotonic shoulder into [1.45, 2.00] so
      // bright ejecta rays (Tycho, Aristarchus) stay distinct without flat-clipping at 255.
      const r = rawY[idx] / meanY;
      const shaped = r <= 1.45 ? r : 1.45 + 0.55 * Math.tanh((r - 1.45) / 0.95);
      const a8 = Math.round(clamp(shaped * 0.5, 0.0, 1.0) * 255.0);
      const h8 = Math.round(clamp((rawH[idx] - ELEV_MIN_KM) / ELEV_SPAN_KM, 0.0, 1.0) * 255.0);
      payload[idx * 2] = a8;
      payload[idx * 2 + 1] = h8;

      const cx = ((ix + 0.5) / RES) * 2.0 - 1.0;
      const cy = 1.0 - ((iy + 0.5) / RES) * 2.0;
      if (cx * cx + cy * cy <= 0.85 * 0.85) {
        interior.push(a8);
        const qi = (cy < 0 ? 2 : 0) + (cx >= 0 ? 1 : 0);
        quadSum[qi] += a8;
        quadCnt[qi]++;
      }
    }
  }

  const hash = fnv1a32(payload);
  const header = Buffer.alloc(HEADER_BYTES);
  header.write("MLRO", 0, 4, "ascii");
  header.writeUInt8(1, 4);
  header.writeUInt8(0, 5);
  header.writeUInt16LE(RES, 6);
  header.writeUInt32LE(hash, 8);
  header.writeUInt32LE(0, 12);
  const packed = Buffer.concat([header, payload]);
  if (packed.length > MAX_BYTES) {
    throw new Error(`packed size ${packed.length} B exceeds budget ${MAX_BYTES} B`);
  }

  mkdirSync(dirname(outputPath), { recursive: true });
  writeFileSync(outputPath, packed);

  interior.sort((a, b) => a - b);
  const q = (p) => interior[Math.min(interior.length - 1, Math.floor(interior.length * p))];
  const meanA = interior.reduce((a, b) => a + b, 0) / interior.length;
  const qMeans = quadSum.map((s, i) => (s / quadCnt[i]).toFixed(1));
  console.log(
    `packed LRO WAC (${col.w}x${col.h}) + LOLA (${dem.w}x${dem.h}) -> ${outputPath}: ` +
      `${packed.length} B (<= ${MAX_BYTES} B), ${RES}x${RES}, ` +
      `albedo_u8 p10=${q(0.1)} mean=${meanA.toFixed(1)} p90=${q(0.9)} max=${q(1.0)} ` +
      `(p90/p10=${(q(0.9) / Math.max(q(0.1), 1)).toFixed(2)}x), ` +
      `quads [NW=${qMeans[0]}, NE=${qMeans[1]}, SW=${qMeans[2]}, SE=${qMeans[3]}], ` +
      `fnv1a 0x${hash.toString(16).padStart(8, "0")}`,
  );
}

main();
