#!/usr/bin/env node
// Packs a US Government Public-Domain 1-arcsecond NASADEM_HGT v001 (or USGS SRTM1) N27E086 tile
// into the committed <= 320 KiB Upper Khumbu elevation asset (`apps/nepal/assets/khumbu_dem.bin`)
// for `apps/nepal` (Plan 0203, ADR-0142).
//
// Zero external dependencies (Node built-ins only). Accepts either:
//   - Planetary Computer / NASA LP DAAC NASADEM_HGT_n27e086.tif (3601x3601 DEFLATE-tiled i16)
//   - Raw SRTM1 / NASADEM N27E086.hgt (3601x3601 big-endian signed i16)
//
// Format (`KDEM` v1):
//   [0..4]   magic "KDEM"
//   [4]      version = 1
//   [5]      rice_k (Golomb-Rice parameter, default 2)
//   [6..8]   side: u16 LE (576)
//   [8..10]  datum_asl_m: i16 LE (4000)
//   [10..12] post_step_voxels: u16 LE (300 = 30.0 m at 10 cm voxels)
//   [12..14] min_m: i16 LE
//   [14..16] max_m: i16 LE
//   [16..20] fnv1a_32: u32 LE over the decoded i16 grid (LE bytes)
//   [20..]   LSB-first Golomb-Rice bitstream of zigzagged planar residuals:
//            pred(x, y) = a + b - c (a = left, b = south, c = south-west; seed = datum_asl_m)
//
// Usage:
//   node scripts/pack-nepal-dem.mjs <input.tif|input.hgt> [output.bin]

import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { inflateSync } from "node:zlib";

const SIDE = 576;
const DATUM_ASL_M = 4000;
const POST_STEP_VOXELS = 300;
const POST_STEP_M = 30.0;
const RICE_K = 2;
const MAX_BYTES = 327680; // 320 KiB
const VOID_VAL = -32768;

// Upper Khumbu sector centered at 27.918 deg N, 86.850 deg E:
//   lat 27.840..27.996 deg N, lon 86.762..86.938 deg E (17.28 x 17.28 km)
// Covers deep Imja Khola / Pangboche gorge (3,574 m), Dingboche (4,320 m), Chhukung (4,730 m),
// Imja Tsho (5,004 m), Cholatse (6,440 m), Taboche (6,495 m), Ama Dablam (6,726 m raw / 6,812 m
// surveyed), Nuptse (7,815 m), Lhotse (8,448 m) and Mount Everest (8,781 m) = 5,207 m real relief.
const CENTER_LAT = 27.918;
const CENTER_LON = 86.850;
const M_PER_DEG_LAT = 110815.0;
const M_PER_DEG_LON = 111320.0 * Math.cos((CENTER_LAT * Math.PI) / 180.0);

function readTile(inputPath) {
  const buf = readFileSync(inputPath);
  if (buf.length === 3601 * 3601 * 2) {
    const grid = new Int16Array(3601 * 3601);
    for (let i = 0; i < grid.length; i++) grid[i] = buf.readInt16BE(i * 2);
    return { w: 3601, h: 3601, grid, kind: "SRTM/NASADEM .hgt" };
  }
  const sig = buf.toString("ascii", 0, 2);
  if (sig !== "II" && sig !== "MM") {
    throw new Error(`unsupported DEM input ${inputPath} (${buf.length} bytes)`);
  }
  const le = sig === "II";
  const u16 = (o) => (le ? buf.readUInt16LE(o) : buf.readUInt16BE(o));
  const u32 = (o) => (le ? buf.readUInt32LE(o) : buf.readUInt32BE(o));
  const i16 = (b, o) => (le ? b.readInt16LE(o) : b.readInt16BE(o));
  const ifd = u32(4);
  const n = u16(ifd);
  const tags = {};
  for (let i = 0; i < n; i++) {
    const o = ifd + 2 + i * 12;
    tags[u16(o)] = { type: u16(o + 2), count: u32(o + 4), val: u32(o + 8) };
  }
  const w = tags[256]?.val;
  const h = tags[257]?.val;
  const bits = tags[258]?.val;
  const comp = tags[259]?.val;
  const tw = tags[322]?.val;
  const th = tags[323]?.val;
  const pred = tags[317]?.val ?? 1;
  if (!w || !h || bits !== 16 || !tw || !th) {
    throw new Error(`unsupported GeoTIFF layout w=${w} h=${h} bits=${bits} tw=${tw} th=${th}`);
  }
  const offsets = [];
  const counts = [];
  for (let i = 0; i < tags[324].count; i++) offsets.push(u32(tags[324].val + i * 4));
  for (let i = 0; i < tags[325].count; i++) counts.push(u32(tags[325].val + i * 4));
  const grid = new Int16Array(w * h);
  const tilesX = Math.ceil(w / tw);
  const tilesY = Math.ceil(h / th);
  for (let ty = 0; ty < tilesY; ty++) {
    for (let tx = 0; tx < tilesX; tx++) {
      const idx = ty * tilesX + tx;
      let raw = buf.subarray(offsets[idx], offsets[idx] + counts[idx]);
      if (comp === 8) raw = inflateSync(raw);
      else if (comp !== 1) throw new Error(`unsupported TIFF compression ${comp}`);
      for (let y = 0; y < th; y++) {
        const gy = ty * th + y;
        if (gy >= h) break;
        let acc = 0;
        for (let x = 0; x < tw; x++) {
          let v = i16(raw, (y * tw + x) * 2);
          if (pred === 2) {
            acc = ((acc + v) << 16) >> 16;
            v = acc;
          }
          const gx = tx * tw + x;
          if (gx < w) grid[gy * w + gx] = v;
        }
      }
    }
  }
  return { w, h, grid, kind: "NASADEM_HGT GeoTIFF" };
}

function repairVoids(grid, w, h) {
  let remaining = 0;
  for (let i = 0; i < grid.length; i++) if (grid[i] === VOID_VAL) remaining++;
  if (remaining === 0) return 0;
  const total = remaining;
  const next = new Int16Array(grid.length);
  for (let pass = 0; pass < 64 && remaining > 0; pass++) {
    next.set(grid);
    remaining = 0;
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const idx = y * w + x;
        if (grid[idx] !== VOID_VAL) continue;
        let sum = 0;
        let cnt = 0;
        for (let dy = -1; dy <= 1; dy++) {
          const ny = y + dy;
          if (ny < 0 || ny >= h) continue;
          for (let dx = -1; dx <= 1; dx++) {
            if (dx === 0 && dy === 0) continue;
            const nx = x + dx;
            if (nx < 0 || nx >= w) continue;
            const v = grid[ny * w + nx];
            if (v !== VOID_VAL) {
              sum += v;
              cnt++;
            }
          }
        }
        if (cnt > 0) next[idx] = Math.round(sum / cnt);
        else remaining++;
      }
    }
    grid.set(next);
  }
  if (remaining > 0) throw new Error(`${remaining} unresolved DEM void posts after 64 passes`);
  return total;
}

function resampleKhumbu(tile) {
  const { w, h, grid } = tile;
  const out = new Int16Array(SIDE * SIDE);
  let min = 32767;
  let max = -32768;
  // Post index 288 sits at world x = 0, y = 0; iy increases northward (+y).
  for (let iy = 0; iy < SIDE; iy++) {
    const lat = CENTER_LAT + ((iy - 288) * POST_STEP_M) / M_PER_DEG_LAT;
    const r = (28.0 - lat) * 3600.0;
    const r0 = Math.max(0, Math.min(h - 2, Math.floor(r)));
    const fr = Math.max(0, Math.min(1, r - r0));
    for (let ix = 0; ix < SIDE; ix++) {
      const lon = CENTER_LON + ((ix - 288) * POST_STEP_M) / M_PER_DEG_LON;
      const c = (lon - 86.0) * 3600.0;
      const c0 = Math.max(0, Math.min(w - 2, Math.floor(c)));
      const fc = Math.max(0, Math.min(1, c - c0));
      const v00 = grid[r0 * w + c0];
      const v10 = grid[r0 * w + c0 + 1];
      const v01 = grid[(r0 + 1) * w + c0];
      const v11 = grid[(r0 + 1) * w + c0 + 1];
      const v = Math.round(
        (1 - fr) * ((1 - fc) * v00 + fc * v10) + fr * ((1 - fc) * v01 + fc * v11),
      );
      out[iy * SIDE + ix] = v;
      if (v < min) min = v;
      if (v > max) max = v;
    }
  }
  return { out, min, max };
}

function fnv1a32(grid) {
  let h = 0x811c9dc5;
  for (let i = 0; i < grid.length; i++) {
    const u = grid[i] & 0xffff;
    h = Math.imul(h ^ (u & 0xff), 0x01000193) >>> 0;
    h = Math.imul(h ^ ((u >>> 8) & 0xff), 0x01000193) >>> 0;
  }
  return h >>> 0;
}

function encodeKdem(grid, min, max) {
  const bytes = [];
  let bitBuf = 0;
  let bitCnt = 0;
  const pushBits = (val, n) => {
    bitBuf |= (val << bitCnt) >>> 0;
    bitCnt += n;
    while (bitCnt >= 8) {
      bytes.push(bitBuf & 0xff);
      bitBuf >>>= 8;
      bitCnt -= 8;
    }
  };
  const mask = (1 << RICE_K) - 1;
  for (let y = 0; y < SIDE; y++) {
    for (let x = 0; x < SIDE; x++) {
      const a = x > 0 ? grid[y * SIDE + x - 1] : y > 0 ? grid[(y - 1) * SIDE + x] : DATUM_ASL_M;
      const b = y > 0 ? grid[(y - 1) * SIDE + x] : a;
      const c = x > 0 && y > 0 ? grid[(y - 1) * SIDE + x - 1] : a;
      const pred = a + b - c;
      const d = grid[y * SIDE + x] - pred;
      const u = d >= 0 ? d * 2 : -d * 2 - 1;
      const q = u >>> RICE_K;
      // Write q zeros followed by a 1-bit terminator, then RICE_K remainder bits.
      let rem = q;
      while (rem > 16) {
        pushBits(0, 16);
        rem -= 16;
      }
      if (rem > 0) pushBits(0, rem);
      pushBits(1, 1);
      pushBits(u & mask, RICE_K);
    }
  }
  if (bitCnt > 0) bytes.push(bitBuf & 0xff);

  const header = Buffer.alloc(20);
  header.write("KDEM", 0, 4, "ascii");
  header.writeUInt8(1, 4);
  header.writeUInt8(RICE_K, 5);
  header.writeUInt16LE(SIDE, 6);
  header.writeInt16LE(DATUM_ASL_M, 8);
  header.writeUInt16LE(POST_STEP_VOXELS, 10);
  header.writeInt16LE(min, 12);
  header.writeInt16LE(max, 14);
  header.writeUInt32LE(fnv1a32(grid), 16);
  return Buffer.concat([header, Buffer.from(bytes)]);
}

function decodeKdem(buf) {
  if (buf.toString("ascii", 0, 4) !== "KDEM") throw new Error("bad KDEM magic");
  const ver = buf.readUInt8(4);
  const k = buf.readUInt8(5);
  const side = buf.readUInt16LE(6);
  const datum = buf.readInt16LE(8);
  const wantHash = buf.readUInt32LE(16);
  if (ver !== 1 || side !== SIDE) throw new Error(`unexpected KDEM v${ver} side=${side}`);
  const out = new Int16Array(side * side);
  let bytePos = 20;
  let bitBuf = 0;
  let bitCnt = 0;
  const refill = () => {
    while (bitCnt <= 24 && bytePos < buf.length) {
      bitBuf |= buf[bytePos++] << bitCnt;
      bitCnt += 8;
    }
  };
  const mask = (1 << k) - 1;
  for (let y = 0; y < side; y++) {
    for (let x = 0; x < side; x++) {
      let q = 0;
      for (;;) {
        refill();
        const bit = bitBuf & 1;
        bitBuf >>>= 1;
        bitCnt -= 1;
        if (bit === 1) break;
        q++;
      }
      refill();
      const r = bitBuf & mask;
      bitBuf >>>= k;
      bitCnt -= k;
      const u = (q << k) | r;
      const d = (u & 1) === 0 ? u >>> 1 : -((u >>> 1) + 1);
      const a = x > 0 ? out[y * side + x - 1] : y > 0 ? out[(y - 1) * side + x] : datum;
      const b = y > 0 ? out[(y - 1) * side + x] : a;
      const c = x > 0 && y > 0 ? out[(y - 1) * side + x - 1] : a;
      out[y * side + x] = a + b - c + d;
    }
  }
  const gotHash = fnv1a32(out);
  if (gotHash !== wantHash) {
    throw new Error(`hash mismatch: got 0x${gotHash.toString(16)} want 0x${wantHash.toString(16)}`);
  }
  return out;
}

function main() {
  const input = process.argv[2];
  const output = resolve(process.argv[3] ?? "apps/nepal/assets/khumbu_dem.bin");
  if (!input) {
    console.error("Usage: node scripts/pack-nepal-dem.mjs <N27E086.hgt|NASADEM_HGT_n27e086.tif> [output.bin]");
    process.exit(2);
  }
  const tile = readTile(input);
  const repaired = repairVoids(tile.grid, tile.w, tile.h);
  const { out, min, max } = resampleKhumbu(tile);
  const packed = encodeKdem(out, min, max);
  if (packed.length > MAX_BYTES) {
    throw new Error(`packed size ${packed.length} B exceeds budget ${MAX_BYTES} B`);
  }
  const decoded = decodeKdem(packed);
  for (let i = 0; i < out.length; i++) {
    if (decoded[i] !== out[i]) {
      throw new Error(`round-trip mismatch at post ${i}: ${decoded[i]} != ${out[i]}`);
    }
  }
  mkdirSync(dirname(output), { recursive: true });
  writeFileSync(output, packed);
  console.log(
    `packed ${tile.kind} (${repaired} voids repaired) -> ${output}: ` +
      `${packed.length} B (${(packed.length / 1024).toFixed(1)} KiB <= 320.0 KiB), ` +
      `${SIDE}x${SIDE} posts, elevation ${min}..${max} m ASL, fnv1a 0x${fnv1a32(out).toString(16).padStart(8, "0")}`,
  );
}

main();
