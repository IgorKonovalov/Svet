# Svet — itch.io Project Page Copy

Ready-to-paste copy and screenshot manifest for the `svet-tester` itch.io project page
(`https://svetengine.itch.io/svet`, ADR-0145).

## Tagline (<= 120 characters)

`Native Rust voxel engine demo & benchmark: 5–10 cm ray-marched worlds, 1.5 km peaks, real-time digging & GI`

*(107 characters)*

## Project Links

- **Website:** https://svetengine.com (and https://svetengine.org)
- **itch.io:** https://svetengine.itch.io/svet
- **Source & Releases:** https://github.com/IgorKonovalov/Svet
- **Rust Crates:** https://crates.io/crates/svet · https://docs.rs/svet
- **Updates:** https://x.com/svet_voxel

## Overview (Page Description)

**Svet** is a native Rust + WGSL compute (`wgpu`) voxel engine built for dense 5–10 cm worlds
you can dig, fill and stamp in real time. Near geometry ray-marches directly on the GPU with
background-baked global illumination, metallic/GGX specular, daylight-transmitting stained
glass, rippled Fresnel water and 3D temporal froxel volumetrics; distant land up to 1 km draws
through a three-level far-field clipmap spanning up to 1.5 km of alpine relief.

This download ships **`svet-tester`** — a self-contained launcher and interactive scene viewer
with no installer and no Rust toolchain required. Explore six voxel worlds freely, carve holes
into rock with real-time re-lighting, or run the fixed camera-path benchmark suite and export a
local performance report zip.

## Included Scenes

Launch `svet-tester` and pick **Tour** (looping flight; move or look at any moment to fly
yourself and dig) or **Benchmark** (identical fixed flight across machines):

1. **cave** — Unbounded streamed cavern with subterranean passages and headlamp lighting.
2. **showcase** — 72 m cavern hall lit by emissive amber ores and metallic cyan, violet and
   emerald crystals.
3. **castle** — Gothic church and fortress inside a vaulted cavern with candlelit apse and
   stained-glass shafts.
4. **outdoor** — Rolling hills, multi-habit woods and a cave mouth under volumetric sky and
   1 km far-field terrain.
5. **woods** — Grown grove of giant conifers and broadleaves with 4-tier undergrowth and dawn
   froxel mist.
6. **ruins** — Eroded red-rock canyon with stratified cliffs, lakeside pines, ruined tower and
   rippled Fresnel water.

The extracted folder also includes the standalone `flythrough` testbed binary for direct CLI
scenes such as `./flythrough --source mountains --shot lake --time 09:30`,
`./flythrough --source notre-dame --shot parvis --time 16:45`, and `./flythrough --source beach`.

## Controls

| Input | Action |
|---|---|
| `W A S D` | Fly / move |
| `Mouse` | Look |
| `Space` / `C` | Up / down |
| `Shift` | Move faster |
| `Left click` | Dig (free flight in Tour mode) |
| `T` | Resume tour flight |
| `F1` | Toggle in-window help panel |
| `Esc` | Exit current run (or quit launcher) |

In the launcher menu, use arrow keys + `Enter` (or press row numbers `1`–`9`).

## Hardware Baseline & Profiles

- **Target baseline:** 60 fps (`<= 16.6 ms`) at **1080p** on the **`floor`** profile (FSR 2
  upscaling) on a **6 GB discrete GPU** (GTX 1660 / RX 5600 class or newer).
- **Low-VRAM / lighter GPUs:** Switch profile to **`portable`** (720p class, `<= 1.26 GiB`
  VRAM budget). Integrated GPUs and macOS Metal builds run the scenes interactively without a
  60 fps frame-time gate.
- **High-end GPUs:** Try **`high`** (native resolution) or **`rich`** (full color & lighting
  layers).
- **OS requirements:** 64-bit Linux (Vulkan driver + loader, Wayland or X11, glibc from Ubuntu
  22.04+), Windows 10/11 (DirectX 12 or Vulkan), or macOS 13+ (Apple Silicon `macos-aarch64`
  or Intel `macos-x86_64`, Metal).

## Unsigned Binary Launch Notes

Releases are open-source pre-alpha builds and are not commercially code-signed yet:

- **macOS (Apple Silicon & Intel):** Archives are ad-hoc signed, not notarized. After
  unpacking, open Terminal in the extracted folder and clear the browser quarantine attribute
  once before launching:
  ```sh
  xattr -cr .
  ./svet-tester
  ```
- **Windows:** SmartScreen may show *"Windows protected your PC"* for an unrecognized app.
  Click **More info**, then **Run anyway** to start `svet-tester.exe`.
- **Linux:** Extract and run `./svet-tester` (executable permissions are preserved on the
  itch.io `linux-x86_64` channel and app installs).

## Local Report Privacy

`svet-tester` **never phones home or uploads anything automatically**. Choosing **Save report**
writes a local plain-text archive (`svet-report-<version>-<os>-<utc>.zip`) under `reports/`
containing only `system.json` (OS version, CPU model/cores, RAM, display size, GPU adapter and
driver), `tester.log`, and per-scene `run.json` frame-time percentiles. It records no username,
hostname, home-directory paths or hardware serial numbers — inspect any file before sharing it.

## Cover & Gallery Screenshot Manifest (`docs/images/`)

![Morning panorama over grown voxel woods, conifer spires, valley mist and 4.1 km hills](../docs/images/banner.webp)

Upload directly from the repository's reproducible `docs/images/` stills:

| Slot | Path | Caption |
|---|---|---|
| **Cover (630x500 crop)** | [`../docs/images/banner.webp`](../docs/images/banner.webp) | Morning panorama over grown voxel woods, conifer spires, valley mist and 1 km far field |
| **Gallery 1** | [`../docs/images/mountains-lake.webp`](../docs/images/mountains-lake.webp) | 1.5 km alpine granite peaks, couloir snow pockets and glacial lake reflections |
| **Gallery 2** | [`../docs/images/notre-dame.webp`](../docs/images/notre-dame.webp) | 5 cm Notre-Dame de Paris: West Bell Towers, Rose bar tracery and Petit Bras Seine |
| **Gallery 3** | [`../docs/images/ruins-lake.webp`](../docs/images/ruins-lake.webp) | Eroded red-rock canyon lake with rippled Fresnel water and valley haze |
| **Gallery 4** | [`../docs/images/ruins-night.webp`](../docs/images/ruins-night.webp) | Midnight canyon lake reflecting 9,096 BSC5 stars and the Milky Way |
| **Gallery 5** | [`../docs/images/castle-portal.webp`](../docs/images/castle-portal.webp) | Sunset portal shaft through Gothic stained glass and rose window |
| **Gallery 6** | [`../docs/images/hall.webp`](../docs/images/hall.webp) | 72 m cavern hall lit by emissive ores and metallic crystals |
| **Gallery 7** | [`../docs/images/dig.webp`](../docs/images/dig.webp) | Deterministic sphere digging with live per-material counts and re-lighting |
| **Gallery 8** | [`../docs/images/hud.webp`](../docs/images/hud.webp) | Stats HUD (`F2`) with frame percentiles, GPU pass timings and memory counters |
