# ADR-0125: Runtime vox import appends rows to a fixed-capacity material slab without reloading the world

> **Status:** proposed
> **Date:** 2026-12-19
> **Related plan(s):** [Plan 0170](../plans/0170-live-vox-import-and-3d-ghost-placement.md). Refines [ADR-0065](0065-materials-are-data-a-table-file-in-the-rig-grammar-and-every-vox-palette-entry-becomes-a-row.md), [ADR-0066](0066-a-large-prefab-is-stored-as-bricks-and-its-stamp-is-a-placement-the-world-finishes-as-chunks-arrive.md), [ADR-0106](0106-the-world-is-written-through-a-writer-it-was-moved-into-and-each-reader-follows-its-changes-by-its-own-cursor.md) and [ADR-0115](0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md).

## Context

Under ADR-0065 (Plan 0083), every used palette entry of a MagicaVoxel `.vox` file resolves to a `Material` row (carrying sRGB-to-linear albedo and `MATL` glass transparency, emission and roughness). However, `World::new(&MaterialTable)` freezes the world's `MaterialTable` before generation, and `GpuWorld::rewrite_materials` asserts that the row count never grows after the first sync. As a result, `svet-editor` can only open a `.vox` outside the startup library by tearing down and restarting the entire run (`open\t<path>` -> `--vox`), losing camera, entity and unsaved edit state.

An interactive voxel editor requires importing arbitrary `.vox` models from disk mid-session—by file browser, OS drag-and-drop, or agent command—and immediately previewing and placing them either as stamped world voxels (`Op::Stamp`) or as movable `svet-entity` props without adding heavy OS dialog crate trees (`GTK`, `zbus`, `ashpd`) to `Cargo.lock`.

## Decision

We support live, zero-reload `.vox` import through append-only runtime material registration and an in-tree import flow:

- **Append-only runtime `MaterialTable` up to `MAX_MATERIALS = 4096`:** `World` stores its material rows behind synchronized append-only access mutated exclusively through `WorldWriter::append_materials` (preserving ADR-0106's single-writer rule and keeping all existing `MaterialId`s `1..len` immutable and deterministic). `GpuWorld` pre-allocates its GPU material buffer to `MAX_MATERIALS` rows once (`4096 × 64 B = 256 KiB` VRAM) and uploads newly appended rows incrementally on `sync` without reallocating bindings. Save logs record appended runtime material rows beside registered prefabs so deterministic replay reconstructs identical `MaterialId`s.
- **Zero-dependency import entry points over one protocol verb:** `svet-editor` imports `.vox` files via (1) an in-editor `egui` file-browser modal (`File -> Import .vox...`, showing model dimensions, placement count and palette rows, with an optional "Copy to `assets/structures/`" toggle), (2) OS window drag-and-drop (`WindowEvent::DroppedFile`), and (3) the `svet-inspect` verb `import\t<path>[\tcopy]`. All three parse the `.vox` through `svet-assets`, deduplicate or append its `PaletteRows` live, add the entry and its rendered icon to the session's asset palette, and activate 3D ghost placement in the viewport with a mode toggle between **World Stamp (`Op::Stamp`)** and **Entity Prop (`svet-entity`)**.

## Consequences

### Positive
- Any MagicaVoxel `.vox` model drops straight into a running `svet-editor` session with exact `MATL` glass, emission and albedo colors, zero scene reload, and immediate 3D ghost preview for world stamping or entity prop placement.
- Pre-allocating `4096` GPU material rows costs a fixed `256 KiB` of VRAM (`< 0.02 %` of the 1.5 GB budget) and requires zero bind-group rebuilds when materials are appended.
- Adds zero external dependencies to `Cargo.lock` / `deny.toml` and keeps 100 % parity between human GUI import and headless/agent `import\t<path>` tests.

### Negative
- A single session cannot exceed `MAX_MATERIALS = 4096` distinct material rows (`Air` + world rows + imported `.vox` rows); an import that would cross `4096` fails cleanly with an explicit capacity error before mutating the table.
- Concurrent `World` readers (`Streamer`, `svet-audio`, `GpuWorld`) read material rows through an `Arc`/snapshot or append-safe slice view rather than a bare `&MaterialTable` borrow tied to a mutable `Vec`.

## Alternatives considered

### Alternative A: Copy `.vox` into `assets/structures/` and restart the world (`switch_source`)
Keep `MaterialTable` immutable and trigger an in-process run switch on import. Rejected because a 1–2 s world teardown resets live entities, camera state and streaming caches on every imported prop.

### Alternative B: Map imported `.vox` colors onto the nearest existing `MaterialTable` row
Quantize palette colors to existing scene materials at import time. Rejected because nearest-color matching ruins authored MagicaVoxel palettes and drops `MATL` glass and emission properties when the active scene lacks matching rows.

### Alternative C: Link `rfd` for native OS file dialogs
Use `rfd` instead of an `egui` directory browser. Rejected because on Linux `rfd` pulls in either GTK C bindings or ~60 `ashpd`/`zbus` async portal crates, and native modal OS dialogs cannot be exercised in headless `gpu_editor` tests.

## Outcome

_(Added only at acceptance if implementation falsified something above. Dated. Never rewrite the body.)_
