# 0198: Unified creative belt, asset palette and chrome

> **Status:** done 2026-12-27 (All 6 phases and Mode-4 UTF-8/viewport polish landed cleanly: 9-slot pixel-card belt, Cursor::Free Unified Asset Palette with drag-and-drop, MMB eyedropper, left-docked Tab settings drawer and svet-editor belt parity proved on lavapipe goldens and RTX 3080 ABBA within NFR §2/§3 budgets at +0 knobs.)
> **Created:** 2026-12-25
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0140, ADR-0009, ADR-0061, ADR-0075, ADR-0115, ADR-0124
> **Runs:** Tools lane, beside or after Plans 0186, 0193 and 0073

## TL;DR

Replace the hidden, modal ASCII-pipe belt and split text choosers with one intuitive 9-slot visual creative belt, a pointer-driven Unified Asset Palette (`B` or `` ` ``) with drag-and-drop to belt slots, Middle-Click (`MMB`) world eyedropper picking, and a clean left-docked `Cursor::Free` `Tab` settings drawer in `flythrough` — mirrored by a persistent 9-slot `egui` thumbnail belt with `Project` drag-and-drop in `svet-editor` (`+0` dependencies, `+0` knobs). Humans see at a glance whether they are **filling the belt** (**Cyan** drop-target frames + unlocked cursor + open Palette), **placing in the world** (**Amber** active slot + non-expiring `PLACING: <name>` action pill + live 3D ghost, or **Red** on refusal), or **sculpting / flying** (**Slate** holstered belt).

## Context & decision

Today a human cannot tell whether clicking or pressing a key assigns an entity/structure to a belt slot or places it in the world (`belt.on` hides the belt out of placement mode, fades its label after `3 s`, keeps `Cursor::Grabbed` inside menus so `LMB` immediately closes the chooser and overwrites the active slot, splits Entities/Structures/Lights/Props across separate mechanisms, and lacks a visual hotbar in `svet-editor`). We build the two-mode pointer and pixel-card architecture recorded in [ADR-0140](../../adrs/0140-unified-creative-belt-pointer-asset-palette-and-free-fly-chrome.md), extending `svet-app` with cursor coordinates and `svet-render::HudOverlay` with single-word pixel borders, semantic card tints, a `64`-tile icon atlas and a pixel-smooth `drag_tile` sprite while keeping `crates/` game-agnostic and `flythrough` zero-UI-library.

## Implementation phases

### Phase 1: Walking skeleton — pixel-card `HudOverlay`, cursor tracking and unified 9-slot belt
- **Owner skill:** dev
- **What:** Add `Input::cursor_pos` in `svet-app`, add 4-bit pixel card borders, semantic colors, `64`-tile atlas and smooth `drag_tile` sprite to `HudOverlay` in `svet-render`, and ship an always-visible 9-slot pixel-card belt (`Entity`, `Structure`, `Light`, `Prop`) in `flythrough` with direct `1..9` equipping, `MMB` eyedropper pick, and a persistent Amber/Slate action pill.
- **Files touched:** `crates/svet-app/src/{input,cursor,shell,shell_tests}.rs`, `crates/svet-render/src/hud.rs`, `crates/svet-render/src/shaders/hud.wgsl`, `crates/svet-render/tests/gpu_hud.rs`, `apps/flythrough/src/entities/{belt,icon,picker,placed}.rs`, `apps/flythrough/src/entities/placed/tests.rs`, `apps/flythrough/src/lights.rs`, `apps/flythrough/src/toggles.rs`, `apps/flythrough/src/toggles/actions.rs`, `apps/flythrough/src/run/{placement,keys,frame,frame_prepare,hud_feed,picker_tests,picker_belt_tests,structure_belt_tests}.rs`
- **Done when:** `svet-app` unit tests prove `CursorMoved`/`CursorLeft` update `Input::cursor_pos()` without adding `mouse_delta` under `Cursor::Free`; `gpu_hud` (`< 5 s` lavapipe) verifies 4-bit pixel borders, card fills, `64`-tile indexing (`CELL_BYTES == 131_072`), `drag_tile` sprite positioning, and `0` steady-frame allocations; and `flythrough` CPU tests verify free-fly (`!headless && !tester`) draws the 9-slot card belt (Slate in `SCULPT`, non-expiring Amber `PLACING: <name>` or Red `CANNOT PLACE` pill when `1..9` or `Wheel` arms a slot), pressing the armed digit, `RMB` or `Esc` holsters to `SCULPT`, and `MMB` on an aimed entity, prop or stamped structure picks its `BeltItem` onto the belt.

### Phase 2: Pointer-driven Unified Asset Palette (`B` / `` ` ``) with drag-and-drop to belt
- **Owner skill:** dev
- **What:** Replace `PageId::Entities` and `PageId::Structures` with one `Cursor::Free` Unified Asset Palette (`B` or `` ` ``) featuring category tabs (`All`, `Entities`, `Structures`, `Lights & Props`), a 3D-icon card grid, asset-scoped search, mouse drag-and-drop (plus click-slot and hover+`1..9`) into cyan-highlighted belt targets without closing, and explicit `[Place]` / double-click / `Enter` world placement.
- **Files touched:** `apps/flythrough/src/app.rs`, `apps/flythrough/src/toggles/actions.rs`, `apps/flythrough/src/hud/menu/{mod,page,route,write,filter}.rs`, `apps/flythrough/src/entities/{belt,picker}.rs`, `apps/flythrough/src/structures/words.rs`, `apps/flythrough/src/run/{keys,placement,frame,menu_tests,picker_tests}.rs`, `apps/flythrough/tests/cpu/{menu,picker}.rs`
- **Done when:** Opening the palette switches `Flythrough::cursor()` to `Cursor::Free`, pauses `MouseLook` and world dig/place clicks, and switches the belt to Cyan `FILLING BELT` drop targets; single-clicking a card selects and previews its options (`Clip`, `Stamp/Prop`, `Scale`, `Snap`, `Clear box`) without closing; dragging a card `>= 6 px` onto slot `1..9` (rendering `drag_tile` at `cursor_pos`), clicking slot `1..9`, or hovering/focusing a card and pressing `1..9` assigns that slot while keeping the palette open (including under an active asset filter when search input is unfocused); slot-to-slot drag swaps and drag-outside clears; and `[Place]`, double-click or `Enter` closes the palette, restores `Cursor::Grabbed`, and enters Amber `PLACING`.

### Phase 3: Free-Fly `Tab` Settings Drawer and lavapipe HUD goldens
- **Owner skill:** dev
- **What:** Upgrade `flythrough`'s `Tab` menu from a full-screen locked-cursor ASCII sheet into a left-docked `Cursor::Free` two-column settings drawer over `TOGGLES` and `ACTIONS` with clickable category tabs, `[ON]`/`[OFF]` pill switches, clickable/draggable numeric bars and a collapsed `Diagnostics` group, and bless pixel-exact lavapipe `gpu_hud_golden` baselines.
- **Files touched:** `apps/flythrough/src/hud/menu/{mod,entries,page,route,write}.rs`, `apps/flythrough/src/run/{frame_prepare,hud_feed,menu_tests,menu_edit_tests}.rs`, `apps/flythrough/tests/cpu/menu.rs`, `apps/flythrough/tests/gpu_hud_golden.rs`, `apps/flythrough/tests/golden/`, `docs/flythrough.md`
- **Done when:** `Tab` unlocks `Cursor::Free`, pauses `MouseLook`, and renders a left-docked drawer (`<= 56` cols wide at `>= 1280x720`, leaving the live 3D viewport visible on the right) generated 100% from `TOGGLES` and `ACTIONS` (`unlisted_keys` and reachability tests exit `0`); mouse clicks switch category tabs, flip `[ON]`/`[OFF]` pills and scrub numeric bars; keyboard/gamepad navigation and type-to-search keep full parity; and `gpu_hud_golden` (`< 8 s` lavapipe) passes with `0` differing bytes across the holstered belt, armed belt, asset palette + drag ghost, and settings drawer.

### Phase 4: Protocol-driven 9-slot visual belt and drag-and-drop in `svet-editor`
- **Owner skill:** dev
- **What:** Add game-agnostic `belt` query/assign verbs to `svet_runtime::inspect::Host` and `64x64` RGBA8 tile access on `InspectApp`, replace `svet-editor`'s text-only `draw_placement_bar` with a persistent 9-slot `egui` thumbnail belt (`Slate` free-fly, `Amber` placing, `Cyan` drop-target), and wire `Project` drag-and-drop plus quick-`MMB` eyedropper picking.
- **Files touched:** `crates/svet-runtime/src/inspect/session.rs`, `apps/flythrough/src/inspect/{session,verbs,tests}.rs`, `apps/editor/src/{inspect_app,chrome,app_viewport}.rs`, `apps/editor/src/ui/{mod,bottom,belt}.rs`, `apps/editor/tests/cpu.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/flythrough.md`
- **Done when:** `svet-inspect` tests verify `belt` reports all 9 slots and `belt\tassign\t<1..9>\t<item|none>` / `belt\tselect\t<1..9|off>` mutate slots deterministically without naming game items in `svet-runtime` or `svet-editor`; `apps/editor/tests/cpu.rs` (`< 3 s`) proves steady frames upload `0` duplicate icon textures, dragging a `.vox` or asset row onto slot `4` assigns slot `4` without entering `Latched` placement, clicking a slot or `[Place]` arms Amber `PLACING` with contextual controls above the belt, quick `MMB` (`< 180 ms`, `< 4 px`) runs eyedropper pick without breaking hold-`MMB` pan, and `gpu_editor` (`< 8 s` lavapipe) renders with finite pixels.

### Phase 5: Owner Linux window check in `flythrough` and `svet-editor`
- **Owner skill:** human
- **What:** Run `flythrough --source ruins` and `svet-editor --source ruins` in Linux windows; test `1..9` equipping, `B` / `` ` `` palette drag-and-drop onto belt slots, `MMB` eyedropper picking, `RMB` / `Esc` holstering, and the `Tab` settings drawer; judge visual clarity between `FILLING BELT` and `PLACING`.
- **Files touched:** `docs/plans/logs/0198.md`
- **Done when:** The owner confirms in `docs/plans/logs/0198.md` that filling the belt vs placing in the world is immediately obvious, drag-and-drop and `1..9` / `MMB` workflows feel effortless, and belt, palette and `Tab` drawer visuals read cleanly in both apps.

### Phase 6: Post-window polish, lavapipe golden check and RTX 3080 budget reading
- **Owner skill:** dev
- **What:** Apply Phase 5 visual adjustments, re-verify pixel-exact lavapipe `gpu_hud_golden` and `gpu_editor` baselines, measure 2-pair interleaved RTX 3080 Laptop ABBA (`HudOverlay` GPU ms and `0` steady-frame allocations in `flythrough`, plus `svet-editor` `gpu:egui` overhead against `docs/nfr.md` §2), and record close readings.
- **Files touched:** `apps/flythrough/src/entities/belt.rs`, `apps/flythrough/src/hud/menu/write.rs`, `apps/editor/src/ui/belt.rs`, `apps/flythrough/tests/gpu_hud_golden.rs`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/plans/logs/0198.md`
- **Done when:** Workspace `gate` and `node scripts/ci-cheap.mjs` exit `0`, steady-frame HUD allocation tests assert `0` allocations after frame 1, RTX 3080 ABBA (`ruins` Floor `1920x1080`) confirms `gpu:hud < 0.10 ms` and `svet-editor` stays within `docs/nfr.md` §2 (`+0.3–1.0 ms` CPU, `< +0.3 ms` GPU), and all readings carry hardware and commit SHA.

## Data shapes

```rust
// illustrative: crates/svet-render/src/hud.rs
pub const MAX_TILES: u32 = 64; // 1 MiB RGBA8 atlas (bits 18..24 index, 24..28 sub-cell)
pub const BORDER_TOP: u8 = 1 << 0; // bits 28..32 of each cell u32
pub const BORDER_RIGHT: u8 = 1 << 1;
pub const BORDER_BOTTOM: u8 = 1 << 2;
pub const BORDER_LEFT: u8 = 1 << 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HudColor {
    #[default]
    White = 0,
    Amber = 1, // active world placement
    Red = 2,   // refusal / invalid placement
    Gray = 3,  // muted hints / unavailable
    Cyan = 4,  // palette open / belt drop target / active switch
    Green = 5, // valid / enabled pill
    Slate = 6, // card border / neutral chrome
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragSprite {
    pub tile: u32,
    pub origin_px: [u32; 2],
}
```

```rust
// illustrative: apps/flythrough/src/entities/belt.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeltItem {
    Entity(usize),
    Structure(usize),
    Light(crate::lights::LightPlaceKind),
    Prop(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeltVisualMode {
    SculptHolstered, // Slate cards; LMB carve, RMB fill, 1..9 equips
    WorldPlacing,    // Amber (or Red refused) active card + non-expiring action pill
    PaletteAssign,   // Cyan drop-target cards + unlocked cursor drag-and-drop
}
```

## Budgets

- **`docs/nfr.md` §2 (`HudOverlay` & `svet-editor` frame overhead):** `HudOverlay` remains one fullscreen fragment pass (`gpu:hud < 0.10 ms` at `1920x1080` on RTX 3080 Laptop, `0` heap allocations after frame 1, `0` `queue.write_buffer` uploads on unchanged frames); `svet-editor`'s 9-slot belt reuses cached `64x64` textures (`0` per-frame texture uploads) within §2's `< +0.3 ms` GPU and `+0.3–1.0 ms` CPU budget, verified via 2-pair RTX 3080 ABBA (`ruins` Floor `1920x1080`).
- **`docs/nfr.md` §3 (Memory):** `HudOverlay` cell buffer stays `128 KiB` (`256 x 128 x 4 B`); tile atlas grows `+512 KiB` (`512 KiB -> 1,024 KiB` for `MAX_TILES = 64`), well inside the `1.5 GB` non-world VRAM budget.

## Risks & open questions

- **Headless stills, `--take` and `--tester` purity:** Persistent free-fly belt and mode pill render strictly when `!args.headless && !args.tester && !embedded` (mirrors `fps_meter.rs`), so `shoot-images.mjs`, `--still-at`, `--take` and `svet-tester` runs stay untouched; unit and `gpu_hud_golden` tests invoke belt/palette layout directly.
- **Wayland cursor grab/ungrab transitions & `1,200`-line `shell.rs` cap (`1,192` lines today):** Switching `App::cursor()` between `Cursor::Grabbed` and `Cursor::Free` on `Tab` / `B` / `` ` `` already uses `CursorState::sync` in `crates/svet-app/src/shell.rs` (proven in `svet-editor`, ADR-0124); extract `CursorState` + `grab` into `crates/svet-app/src/cursor.rs` (re-exported by `shell.rs`) in Phase 1 so `shell.rs` shrinks under the `1,200`-line cap (`run/frame.rs` at `1,036` lines likewise delegates new helpers to `run/{placement,hud_feed}.rs`), and use `Input::release_all()` or delta suppression on mode flip to prevent a stray camera jump on close.
- **Search typing vs `1..9` quick-bind in the Asset Palette:** Clicking the search field (or pressing `/`) focuses text entry so digits filter names; when hovering or arrow-navigating asset cards outside the search box, `1..9` binds the hovered/focused card straight to belt slot `1..9`.

## What this plan does NOT do

- Multi-hotbar preset banks (`Alt + 1..0` hotbar pages) or persistent TOML belt loadouts across restarts (can layer onto Plan 0073's `settings.toml` if desired).
- 3D transform gizmos (translate/rotate/scale handles) on *already-placed* scene entities or structures (tracked separately under `Full editor placing interface and asset browser` in `docs/backlog/later-apps.md`).
- Sculpting CSG brush shapes or op-log undo (`Editor sculpting` in `docs/backlog/later-apps.md`).

## What this removes

- Removes ASCII `+------+` and `|` belt slot framing in `apps/flythrough/src/entities/belt.rs` and the 3-second fading slot label during active placement.
- Removes the split `PageId::Entities` and `PageId::Structures` text-list chooser pages (consolidated into `PageId::Palette`) and retires top-row digits `1`, `4`, `6` as non-belt light shortcuts so `1..9` always address belt slots `1..9`.
- Removes `svet-editor`'s hidden text-only `Chrome::draw_placement_bar` (`apps/editor/src/chrome.rs`), superseded by the persistent 9-slot visual thumbnail belt + contextual controls strip.

**Knob growth:** none (`+0` flythrough CLI flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-26 | architect | 1, 2, 3 | Pre-lane drift check against `026bd147`: split `1,192`-line `crates/svet-app/src/shell.rs` via `cursor.rs`, add `toggles/actions.rs`, `run/hud_feed.rs` and `entities/placed/tests.rs` to `Files touched`, and fix `tests/goldens/` path typo to `tests/golden/`. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Pixel-card `HudOverlay`, cursor tracking & unified 9-slot belt | dev | done (2026-12-26) |
| 2: Pointer-driven Unified Asset Palette with drag-and-drop | dev | done (2026-12-26) |
| 3: Free-Fly `Tab` Settings Drawer & lavapipe HUD goldens | dev | done (2026-12-26) |
| 4: Protocol-driven 9-slot visual belt & drag-and-drop in `svet-editor` | dev | done (2026-12-26) |
| 5: Owner Linux window check in `flythrough` and `svet-editor` | human | done (2026-12-26) |
| 6: Post-window polish, golden check & RTX 3080 budget reading | dev | done (2026-12-26) |

### Notes

- Phase 1: registered `HudOverlay::set_drag_sprite` in `crates/svet-render/src/settings.rs` (`NOT_SETTINGS`), listed `drag_tile`/`drag_origin`/`BORDER_SHIFT`/`MAX_TILES` in `crates/svet-render/src/layout_tests.rs`, extended `color_name` in `crates/svet-runtime/src/inspect/session.rs` and `apps/flythrough/tests/cpu/inspect.rs` for `Cyan`/`Green`/`Slate`, and updated `hud_live_tests`/`menu.rs` shortcut assertions for retired digits `1`/`4`/`6`. `shell.rs` shrunk to 1,136 lines (< 1,200).
- Phase 2: added `apps/flythrough/src/hud/menu/palette.rs` for the `Cursor::Free` Unified Asset Palette (`B` / `` ` ``) replacing `PageId::Entities` and `PageId::Structures`; kept `ACTIONS` labels `"choose an entity"` and `"choose a structure"` for `svet-inspect`/`svet-editor` compatibility; removed `KeyCode::KeyB` from `FORMER_KEYS` in `run/menu_tests.rs` and updated `tests/cpu/menu.rs` `MouseLook` route assertion to paused-while-open.
- Phase 3: added `apps/flythrough/src/hud/menu/drawer.rs` for the left-docked `56`-col `Tab` Settings Drawer (leaving right `30%` live 3D viewport visible at `>= 1280x720`), consolidated Plan 0198's 5 `640x360` (`80x45`-cell) lavapipe goldens (`menu.png`, `belt_holstered.png`, `belt.png`, `chooser.png`, `structures.png`) into `plan_0198_belt_palette_and_settings_drawer_goldens` sharing one marched background, and visually verified every blessed golden PNG.
- Phase 4: added game-agnostic `belt` / `belt\tassign` / `belt\tselect` / `belt\tpick` verbs to `svet_runtime::inspect::Host` + `Session` and `InspectApp::tile_rgba`, added `apps/editor/src/ui/belt.rs` replacing `Chrome::draw_placement_bar` with the persistent 9-slot `egui` thumbnail belt + contextual Amber strip above it, wired `Project` drag-and-drop and quick-`MMB` (`< 180 ms`, `< 4 px`) eyedropper pick, and verified `the_editors_source_names_no_entry` + `ci-cheap.mjs` `22/22`.
- Phase 5 (human, 2026-12-26): owner verified both apps in Linux windows — Run 6 (`flythrough`): overall design praised, flagged misaligned right-pane text in the `Tab` settings drawer and cramped border-to-text padding on buttons/cards in the `B` asset palette (both fixed in Phase 6); Run 7 (`svet-editor`): "all seems to be good!" (emissive entity surface lighting parked in `docs/backlog/entities.md`).
- Phase 6: polished `Tab` settings drawer alignment (`<= 56` cols, mandatory 2-space gutter `cols 38..40`, right-aligned controls/pills/reasons flush to col `54`, symmetric `[ ON ]`/`[ OFF ]`/`[ Run ]`/` [X] `, inner border breathing padding), upgraded Asset Palette tabs/search/inspector buttons to 3-row padded boxes and cards to `3x3` `17x8` padded cards with `CARD_GAP_Y = 1`, updated belt pill (`BORDER_LEFT | BORDER_RIGHT`) & card digits (`r = 1`), verified 1080p stills (`live/stills/p6-{drawer,palette}-entities-1080p.png`) and unblessed lavapipe `gpu_hud_golden` (`5/5`, `0` differing bytes), `gpu_hud` (`11/11`), `gpu_editor` (`5/5`), and recorded 2-pair RTX 3080 Laptop ABBA (`gpu:hud 0.0512 ms`, `egui GPU 0.042 ms`, `frame CPU +0.061..+0.239 ms`) in `docs/nfr.md` and `docs/nfr/02-frame-budget.md`.

### Close triggers

- **Public API changed:** `svet_app::Input::{cursor_pos, set_cursor_pos}`, `svet_render::hud::{HudColor, HudPaint, DragSprite, MAX_TILES}`, `svet_runtime::inspect::Host` `belt` verbs, `svet_editor::inspect_app::InspectApp` tile query
- **Budget readings:** RTX 3080 Laptop 2-pair ABBA (`0c6a9385`, `ruins lake` Floor `1920x1080`, exclusive perf lock, loaded: indicative) — `flythrough` `gpu:hud` **`0.0512 ms`** (`< 0.10 ms` met, `0` steady-frame allocs), `svet-editor` `egui GPU` **`0.042 ms`** p50 (`p99 0.052–0.053 ms`, `< +0.3 ms` met), `frame CPU` `+0.061..+0.239 ms` (within `+0.3–1.0 ms`), `0` duplicate icon uploads; §3 `+512 KiB` HUD atlas VRAM (`1,024 KiB` total for `MAX_TILES = 64`)
- **Tip check:** `scripts/lane.sh tip` exit 0 at `0c6a9385` (`7/7` sole `gate` tests on lavapipe + `22/22` `ci-cheap.mjs`)
- **Outstanding `human` phases:** none (Phase 5 done 2026-12-26)

## Followups
