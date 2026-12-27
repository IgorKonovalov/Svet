# Architectural anti-patterns

A living audit checklist of architectural traps observed in long-lived voxel engines. This file
stays out of session-start context by design; audit diffs and plans against it during **weekly
reviews** and **Mode 1 plan interviews** whenever touching the affected subsystem.

Each entry names the trap, why it compounds over years, the Svet boundary that prevents it, and
the concrete smell an auditor checks. Add new entries when external teardowns or our own reviews
expose a structural trap worth guarding permanently.

## 1. Server-round-trip UI and string-concatenated UI markup

- **Source:** Luanti / Minetest (`Formspecs`, 2026-12-27 survey).
- **Why it hurts:** Building menus as concatenated string markup on the server and round-tripping
  every button click over the network makes remote UI sluggish, turns dynamic layouts into
  stateless session hacks, and invites escaping/injection bugs.
- **Svet boundary:** UI renders locally on the client (`apps/editor` `egui`, future `svet-ui`);
  `svet-net` carries semantic input commands and compact state deltas, never UI layout strings.
- **Audit smell:** Any `svet-net` wire message or `Logic` output carrying UI markup, widget trees,
  or synchronous server-gated click-to-redraw menu loops.

## 2. Untrusted remote client scripts or world-peeking client APIs

- **Source:** Luanti / Minetest (`CSM` / `SSCSM` stalemate, 2026-12-27 survey).
- **Why it hurts:** Exposing raw world or entity queries to client-side scripts enables X-ray,
  aimbots and automated exploits; pushing arbitrary server scripts to execute on clients creates a
  severe client trust and security liability.
- **Svet boundary:** Future `svet-script-lua` (`mlua`) stays strictly sandboxed and local or
  trusted-game-bundled—scoped to cosmetic, UI, camera and read-only view hooks. Hidden world or
  out-of-visibility entity data is never exposed to client scripts, and servers never push
  untrusted code to execute on clients.
- **Audit smell:** Client scripting hooks reading unrevealed chunks/entities, bypassing server
  interest culling, or executing unverified scripts fetched from a remote server.

## 3. Single-threaded GC'd scripting inside the authoritative tick

- **Source:** Luanti / Minetest (server-side Lua loop, 2026-12-27 survey).
- **Why it hurts:** Running authoritative world rules in a single-threaded garbage-collected
  scripting runtime produces GC stutter, non-deterministic float/hash behavior, and an immovable
  server tick bottleneck as content grows.
- **Svet boundary:** Authoritative server logic implements `svet_net::Logic` in deterministic Rust
  or metered `wasmtime` (`svet-script-wasm`, ADR-0010) with explicit fuel and memory caps. Client
  Lua (`svet-script-lua`) never runs authoritative simulation.
- **Audit smell:** Any GC'd runtime, wall-clock read, or unmetered script call inside `Server::tick`,
  `svet-world`, `svet-sim`, or `svet-physics`.

## 4. Per-voxel script callbacks and main-thread scripted worldgen

- **Source:** Luanti / Minetest (pre-`VoxelManip` per-node Lua calls and pre-5.9 main-thread Lua
  mapgen, 2026-12-27 survey).
- **Why it hurts:** Crossing a scripting or FFI boundary once per voxel destroys cache locality
  and caps throughput; running custom procedural generation on the main/tick thread stalls frames
  and networking.
- **Svet boundary:** Logic mutates the world through bulk `EditOp` / `Stamp` wire ops (ADR-0007,
  ADR-0010); any future scripted `WorldSource` runs isolated on `Streamer` worker threads over
  bulk brick/chunk buffers, never per-voxel on the main or server tick thread.
- **Audit smell:** Per-voxel callbacks across WIT/Lua/FFI boundaries, or procedural generation
  invoked synchronously on the frame or server tick thread.

## 5. Full-chunk periodic scans abused for sparse timed events

- **Source:** Luanti / Minetest (`ABM` overuse vs `NodeTimer`, 2026-12-27 survey).
- **Why it hurts:** Scanning every loaded chunk periodically for rare block behaviors wastes CPU
  exponentially as active radius grows and causes tick spikes in built-up worlds.
- **Svet boundary:** Budgeted cellular sweeps over active bricks (ADR-0094) handle dense local
  material dynamics (`Powder`, `Liquid`, `Decay`); sparse scheduled world events (fuses, timers,
  delayed triggers) use a separate scheduled-event/timer queue keyed by coordinate or tick.
- **Audit smell:** Adding rare or stateful one-off behaviors into an active-brick cellular scan
  instead of a sparse tick-scheduled queue.

## 6. Stop-the-world save migrations and unversioned chunk persistence

- **Source:** Luanti / Minetest (pre-`LBM` world upgrades and versioned MapBlock serialization,
  2026-12-27 survey).
- **Why it hurts:** Unversioned chunk blobs break existing worlds across engine updates, while
  eager full-world migration stalls startup for minutes on large campaigns.
- **Svet boundary:** Persistent chunk checkpoints and op logs carry explicit format versions and
  migrate lazily on chunk load through pure deterministic per-version upgrade functions tested
  against committed binary vectors.
- **Audit smell:** On-disk chunk/checkpoint records without a version header, or migration paths
  requiring a full offline rewrite of every unvisited chunk before play.

## 7. Core world or simulation types coupled to a renderer or scene graph

- **Source:** Luanti / Minetest (`Irrlicht` scene-graph coupling, 2026-12-27 survey).
- **Why it hurts:** Letting renderer scene-graph objects own or intrude into world, entity, or
  physics types makes replacing or modernizing the graphics pipeline a multi-year rewrite.
- **Svet boundary:** `svet-world`, `svet-sim`, `svet-entity`, `svet-physics`, `svet-net` and
  `svet-assets` stay strictly headless and graphics-free; `svet-render` pulls deltas unilaterally
  via `ChangeCursor` and mirrors them into GPU pools (ADR-0001, ADR-0106).
- **Audit smell:** Any `wgpu`, `winit`, `egui`, shader, or mesh handle leaking into the
  deterministic core crates or dictating world storage layout.
