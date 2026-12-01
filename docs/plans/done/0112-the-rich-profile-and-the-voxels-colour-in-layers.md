# 0112: The rich profile and the voxels' colour in layers: a fifth profile with its own budget, then speckle, drift and a grain

> **Status:** done (closed 2026-12-01, v0.87.0; the re-close review after the fix pass found it clean: the colour composite compiles on FXC, the drift's mean is asserted, the gate is green). Approved 2026-12-01 by the owner, after the Fable second pass
> **Created:** 2026-11-28
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), the target look's first plan
> **Related ADRs:** [ADR-0090](../../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
> (proposed with this plan: floor and rich forms, the rich profile's budget),
> [ADR-0055](../../adrs/0055-render-settings-are-one-struct-with-an-apply-class-per-field-and-profiles-are-named-values.md)
> (the profiles this adds to, the picks table the rich form is a column of),
> [ADR-0063](../../adrs/0063-surface-detail-is-a-procedural-shell-marched-at-the-hit-described-per-material-on-the-render-side.md)
> (the principle this follows: a look described per material on the render side, bound to a
> material id on the frame, nothing in the world; and the fade by the voxel's size on screen),
> [ADR-0043](../../adrs/0043-emissive-light-from-a-world-space-per-face-table-and-a-lamp-bounce-probe-channel.md) (the voxel key
> `floor(p - 0.5 n)` the hash reads)
> **Source:** the owner, 2026-11-28 (the target look, `docs/references/local/wbk-voxel-2026/`;
> "make everything that we can do now ... and then maybe increase performance budget"); the
> backlog entries this plan takes: "Surface colour as the voxels' texture, in three layers",
> "Per-voxel albedo variation by a seeded hash" and "Ambient occlusion driving a per-material
> colour ramp" (as an arm of layer 2).
> **Starts:** on main, now; the first plan of the look track. It needs nothing from Plan 0081
> (parked by the owner on 2026-11-29, its branch unmerged): the colour rows are a render-side
> table of this plan's own, bound by material id as `Frame::set_material_styles` binds the
> shadow word, and the grain's fade band is this plan's own setting. Plan 0035's brief 5a
> follows this plan's close.
> **Exploration (lane rules 2b):** Phases 2 to 4 are exploration; the owner's window in Phase 5
> is their gate. Each lands its CPU and probe tests of data, determinism and API; every image
> judgement is a reading in `docs/plans/logs/0112.md` until Phase 6.

## TL;DR

ADR-0090 splits every look feature into a floor form and a rich form. This plan builds the
fifth render profile that applies the rich forms, `Profile::Rich` (name provisional), with its
own 16.6 ms budget on the RTX 3080 Laptop in `docs/nfr.md` section 2, as a fifth column of
`RenderSettings::PROFILE_PICKS`; `RICH_FIELDS` names the rows whose Rich value differs from
Floor's, and a test holds that the profile differs from Floor in exactly those. Then it builds
the first feature in both forms, the voxels' colour, cheapest first: a fixed per-voxel speckle
of four shades (layer 1) and a world-space drift of hue and brightness over tens of metres with
an optional AO-driven colour ramp (layer 2) as the floor form, and a sub-voxel procedural grain
faded by the voxel's size on screen (layer 3) as the rich form. All three are stateless: no
history, no random stream, a static pattern under FSR 2. The first thing seen is
`profile: rich` in the HUD's mode row, reading the same frame as Floor until a rich form exists.

## Context & problem

- The target look's stone reads as texture: tonal variation per voxel and over a wall, moss
  and stain colour in the crevices. Ours puts one `albedo` per row on every voxel
  (`composite.wgsl` reads `materials[rec.material * 4u].xyz`), so a ruin wall is flat.
- Image textures are refused (the backlog's "Surface colour" entry: they outline every cube,
  go sub-pixel past a few metres and sparkle under FSR 2).
- ADR-0055's profiles spend a faster card only on internal resolution; nothing above the
  floor buys look. The RTX 3080 Laptop reads Floor frames of 2.9 to 4.3 ms in the vein, the
  hall and the castle and 6.7 to 6.8 ms on the hills and in the forest (`docs/nfr.md` section
  2, loaded, indicative): more than half the frame unspent.
- Touches `docs/nfr.md` section 2 (a new profile's lines; the composite's cost inside the
  Floor "upscale, tone map, post" line, which is already over: the reading is a delta) and
  section 3 (the colour table's bytes).

## Decision

`svet-render` gains `Profile::Rich`, applied by `RenderSettings::profile` like the others,
whose values are Floor's except in the rows of `PROFILE_PICKS` whose fifth column differs;
`RenderSettings::RICH_FIELDS` lists those rows (empty at Phase 1), and
`the_profiles_hold_the_owners_picks` already proves no other field moves. The colour comes
from a render-side table of `MaterialColour` rows, one per material id, set by the consumer
(`Frame::set_material_colours`) and read by the composite at the hit from the voxel key and
the world position only: layer 1, `albedo * (1 + a * s)` with `s` one of `{-1, -1/3, 1/3, 1}`
from two bits of `hash_u32` over the key and the row's seed, `a` the row's speckle amplitude;
layer 2, a smoothstep-blended value noise over world position at a cell of 16 to 64 m (a
setting) shifting hue and brightness by the row's amounts, and an arm where corner AO at the
hit (the face's 8 neighbours in the face plane, one voxel out) picks a colour along the row's
three-colour ramp; layer 3, a 2D value noise in the face plane at `c` cells a voxel (4 to 8),
its amplitude scaled by `smoothstep` over the voxel's projected size with this plan's band.
Layers 1 and 2 are the floor form; layer 3 is the rich form. A row with every amplitude 0 (the
default for every material) leaves the frame byte for byte as it is. We rejected image
textures (above), colour on the material row (the owner, 2026-11-20: amplitudes are render
settings), a colour baked into the world per voxel (it would cost storage and change the world
per profile, against ADR-0090 rule 1), and waiting for Plan 0081's style table (parked; its
rows and these are both bound by material id, and the plan that resumes it may fold the colour
fields into its rows then).

## Implementation phases

### Phase 1: The rich profile, its budget lines and the mode row (walking skeleton)
- **Owner skill:** dev
- **What:** `Profile::Rich` in `Profile::ALL` after High, with its `named_enum!` name `rich`;
  `PROFILE_PICKS` gains a fifth column equal to Floor's in every row; `RICH_FIELDS` is empty;
  the fly-through's `--profile rich`, its `F4` cycle and the HUD mode row; the tester's
  `Profile` and its quality row offer it; `docs/nfr.md` section 2 gains the Rich lines (Data
  shapes) as proposals.
- **Files touched:** `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/tests.rs`,
  `apps/flythrough/src/cli/settings.rs` (`PROFILE_NAMES`, the mode row and its tests),
  `apps/flythrough/src/run/menu_tests.rs`, `apps/tester/src/run.rs` (its `Profile` and `ALL`),
  `apps/tester/tests/run.rs`, `docs/flythrough.md`, `docs/nfr.md`, `docs/plans/logs/0112.md`.
- **Done when:**
  1. `the_rich_profile_differs_from_floor_only_in_its_listed_fields` (`settings/tests.rs`, CPU,
     under 1 s): `floor.changed_fields(&RenderSettings::profile(Profile::Rich))` equals
     `RICH_FIELDS` as a set, and every name in `RICH_FIELDS` is a `PROFILE_PICKS` row whose
     fifth column differs from its first; with the list empty, the two settings are equal.
     `the_profiles_hold_the_owners_picks` holds with five profiles.
  2. The mode row reads `profile: rich` after `F4` steps past `high` (the existing mode-row test
     in `cli/settings.rs` gains the step), and `--profile rich` parses; the tester's spec line
     for a Rich run carries `--profile rich` (`apps/tester/tests/run.rs`).
  3. A reading, RTX 3080 Laptop, `--profile rich` against `--profile floor`, headless 1920 x
     1080, 600 frames, on the hills, the forest (`--trees forest`) and the castle, three runs
     each, quiet, logged with the power state: the Rich frame's GPU time is within the Floor
     runs' range (the profile has no field of its own yet).

### Phase 2: Layer 1, the per-voxel speckle (exploration)
- **Owner skill:** dev
- **What:** the `MaterialColour` table (`crates/svet-render/src/colour.rs`: the row, its 64-byte
  packing, `Frame::set_material_colours`, a storage buffer of `highest set id + 1` rows bound
  to the composite, in `SETTERS`); the speckle in the composite's albedo read; the settings
  `colour.speckle: bool` (Live); the fly-through's `--colour-speckle on|off`, its presets (an
  amplitude on the showcase's palette rows and the hills' grass and rock, applied only when the
  flag is on), and a menu row `colour` that names the layers on (`colour: speckle`, `colour:
  off`).
- **Files touched:** new `crates/svet-render/src/colour.rs`, `crates/svet-render/src/lib.rs`,
  `crates/svet-render/src/frame/mod.rs`, `frame/state.rs`, `frame/pipelines.rs` (the binding),
  `crates/svet-render/src/shaders/composite.wgsl`, `crates/svet-render/src/settings.rs`,
  `settings/tests.rs`, new `crates/svet-render/tests/gpu_colour.rs`, the fly-through's
  `toggles.rs`, `cli/flags.rs`, `scene.rs` (the presets), `apps/flythrough/tests/toggles.rs`,
  `docs/flythrough.md`.
- **Done when:**
  1. `the_speckle_is_a_function_of_the_voxel_alone` (`gpu_colour`, about 3 s on lavapipe): a
     probe dispatch of the speckle function returns one value for hit points on all six faces
     of one voxel and for frame indices 0 and 7; over the 4096 voxels of a 16^3 block of one
     material at `a = 0.2`, each of the four shades occurs between 20 % and 30 % of the time
     (1024 expected each; the bound is 3.7 standard deviations of a fair draw, so a hash that
     passes is spread, not a proof of randomness).
  2. `a_zero_row_leaves_the_composite_unchanged` (`gpu_colour`, about 3 s): at one pose over a
     160 x 90 one-material box, the composite's read-back with `set_material_colours` never
     called equals byte for byte the read-back with a row of every amplitude 0 set for that
     material, and differs from the read-back at `a = 0.2` in more than 1 % of pixels.
  3. `the_table_round_trips` (CPU, `colour.rs` unit test, under 1 s): a row packs and unpacks
     to itself, and `set_material_colours` on ids 3 and 200 sizes the buffer to 201 rows.
  4. `the_colour_row_names_its_layers` (`apps/flythrough/tests/toggles.rs`, CPU, under 1 s):
     the mode row reads `colour: off` by default and `colour: speckle` with the flag on.
  5. Readings (`docs/plans/logs/0112.md`): the `composite` pass's GPU time with the speckle on
     and off, both adapters, the hills and the showcase hall at `a = 0.1` and `0.3`; stills of
     both (`--still-at`) for the window.

### Phase 3: Layer 2, the drift and the AO ramp arm (exploration)
- **Owner skill:** dev
- **What:** the world-space drift (`colour.drift: bool`, `colour.drift_cell_m: f32` in 16 to
  64, the hue turn and brightness fraction per row); the AO ramp as an arm (`colour.ao_ramp:
  bool`, default off), its corner AO from the face's 8 in-plane neighbours one voxel out, read
  from the mirror at the hit, and the row's dark, mid and bright colours with two thresholds;
  `--colour-drift on|off`, `--colour-ramp on|off`, the `colour` row reads the layers on.
- **Files touched:** `composite.wgsl`, `colour.rs`, `settings.rs`, `settings/tests.rs`,
  `gpu_colour.rs`, the fly-through's `toggles.rs`, `cli/flags.rs`, `scene.rs`,
  `docs/flythrough.md`.
- **Done when:**
  1. `the_drift_is_continuous_across_voxels` (`gpu_colour`, about 2 s): along a 64-voxel row the
     drift's brightness factor changes between neighbours by at most
     `amount * 1.5 * 0.1 / cell` (smoothstep's largest slope is 1.5 over a cell of `cell`
     metres, and voxels are 0.1 m apart; at `amount = 0.1` and `cell = 16` m that is
     `9.4e-4`), and the factor's mean over the row is within `amount / 10` of 1.
     *Amended 2026-12-01 (orchestrator, architect's kind):* the mean clause was wrong as
     written: a 6.4 m row sits inside one 16 m cell, so its mean is the local noise value,
     not 1. The mean is taken over a sample spanning at least two cells (the 4096-voxel
     sample the test already prints, 1.00048) and asserted within `amount / 10` of 1 in
     Phase 6 with the picked cell; the row asserts only the neighbour step.
  2. `the_ao_ramp_reads_the_open_face_as_its_bright_colour` (`gpu_colour`, about 2 s): a probe at
     the centre of a face with all 8 neighbours air returns the row's bright colour exactly
     (`smoothstep(t_high, 1, 1) = 1`), and one with all 8 solid returns the dark colour exactly.
  3. Readings: the `composite` pass's time with the drift on and with the ramp on, each alone
     against off, both adapters (the ramp's 8 mirror reads are the likely cost); stills of the
     cave source and the showcase hall with the ramp.

### Phase 4: Layer 3, the grain, the rich form (exploration)
- **Owner skill:** dev
- **What:** the face-plane grain (`colour.grain: bool`, the row's grain amplitude, `c` cells a
  voxel) faded by projected size over `colour.grain_px: [f32; 2]` in pixels per voxel, whose
  low end is `2 * c` so a grain cell is never drawn under 2 output pixels (at `c = 4`,
  `[8, 16]`); `RICH_FIELDS` gains `colour.grain`, `true` under Rich only;
  `--colour-grain on|off`.
- **Files touched:** `composite.wgsl`, `colour.rs`, `settings.rs`, `settings/tests.rs`,
  `gpu_colour.rs`, `apps/flythrough/tests/gpu_fsr2.rs` (a `mod reading` test on its still-vein
  rig), the fly-through's `toggles.rs`, `cli/flags.rs`, `docs/flythrough.md`.
- **Done when:**
  1. `the_grain_fades_to_nothing_below_the_band` (`gpu_colour`, about 2 s): a probe at a
     projected size of `grain_px[0] - 1` pixels a voxel returns a grain factor of exactly 1,
     and one at `grain_px[1] + 1` returns the full amplitude's range.
  2. Phase 1's test holds with `colour.grain` listed: Rich differs from Floor in that field
     alone.
  3. Readings: the grain's `composite` cost at Rich on the RTX, the showcase hall and the
     hills; a stillness reading on `gpu_fsr2.rs`'s still-vein rig (the dark cave at scale 1.5,
     320 x 180: FSR 2's mean step and share of values over 4/255, the rig's two figures) with
     the vein's row given a grain amplitude of 0.2, on against off, in `mod reading`.

### Phase 5: The owner's window
- **Owner skill:** human
- **What:** the owner flies the hills, the cave source and the showcase hall at Floor and at
  Rich (Plan 0114's canyon too if its first phases have merged; nothing waits for it) and picks:
  the amplitudes per material, the drift cell, the AO ramp on or off at Floor, the grain at
  Rich or dropped.
- **Done when:** the picks are written in the readings log, each with the profile it applies to.

### Phase 6: The picks as tests, and the cost per profile
- **Owner skill:** dev
- **What:** the picks as the presets' defaults and the profile values; goldens
  `colour_floor_hall.png` and `colour_rich_hall.png` (the showcase hall, lavapipe, following
  `profile_hall_golden`); the cost per profile table in `docs/nfr/02-frame-budget.md` and the
  Rich lines' first readings in `docs/nfr.md` section 2.
- **Files touched:** `settings.rs`, `scene.rs` (the presets), new
  `apps/flythrough/tests/gpu_colour_golden.rs` and its goldens under `tests/golden/`,
  `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/flythrough.md`.
- **Done when:**
  1. `colour_floor_hall_golden` and `colour_rich_hall_golden` (`gpu_colour_golden`, born
     `#[ignore = "soak"]` like `profile_hall_golden`, whose frame count puts it over 10 s): each
     image differs from its blessed golden in at most 0.1 % of pixels by more than 2/255, and
     the Rich image differs from the Floor image in more than 0.1 % of pixels (the grain is
     visible) if the grain was picked; if it was dropped, one golden and no Rich test.
  2. The table names each layer's form and its reading per profile on both adapters (the RADV
     RENOIR at Portable 1280 x 720, the RTX at Floor and Rich 1920 x 1080), and the Rich
     lines carry the Phase 1 and Phase 4 readings with the power state.

### Amended 2026-12-01 (owner, the Phase 5 verdict): the picks, and a short look before the goldens

Phase 5 ran on 2026-12-01 (`live/session5.log`). The owner: speckle 0.2 "rock is fine, grass is
too much"; at 0.1 "it all went fine, with drift 32 and grain"; the drift cells 16, 32 and 64
"havent found much difference", and "it would be nice to see even more gradual change in color
on bigger chunks ... compare us to real scenery". The reading: per voxel a 10 cm patch of grass
averages many blades (a few per cent between neighbours) and stones differ more; the visible
variation in a real field is patches metres to tens of metres across at 10 to 20 % in tone,
which is the drift's job, and the drift as built is too weak to show its cell.

**The picks:**
- **Speckle per material:** grass and soil 0.05; rock, ore, shell and the hall's rows 0.1.
- **Drift:** on at Floor and Rich, amplitude about doubled (about +-15 % brightness, a slight
  hue turn toward dry yellow), cell 48 m; a second, smaller drift octave at about 6 m is tried
  and kept only if the look confirms it.
- **AO ramp:** off at Floor, on at Rich (`RICH_FIELDS` gains it).
- **Grain:** kept at Rich, 4 cells, band 8-16 px.

**Phase 6 runs in two steps.** Step 1 (dev): the picks as preset and profile values, a live
`drift amount` menu row (shown on the look row), then a runner for a short look. Step 1b
(human, about 5 minutes): the owner flies the hills and the hall at Floor and Rich with the new
values and confirms or names a change. Step 2 (dev): the goldens, the cost table and the
lines, against the confirmed values. Phase 1's quiet re-read and the quiet timing of
`a_zero_row_leaves_the_composite_unchanged` are still owed; Step 2 takes them if the box is
quiet, and says so if not.

### Amended 2026-12-01 (owner, Step 1b): Floor confirmed, the grain dropped

Step 1b ran on 2026-12-01 (`live/session6.log`). The owner: run 1 (hills, Floor) "all good on
run 1, keep it"; "first one was good, we don't really need grain". The Floor values stand as
Step 1 set them (speckle 0.05 grass/soil, 0.1 rock and the rest; drift 0.5 at 48 m; the 6 m
octave stays an off-by-default setting). **The grain is dropped from Rich:** `colour.grain`
leaves `RICH_FIELDS` and the Rich-differs test, its default is off everywhere, and the setting,
its flags and its menu row stay as an off setting (cheap modes stay settings). Rich now
differs from Floor by the AO ramp alone. Step 2's goldens: `colour_floor_hall` and
`colour_rich_hall` both stay, the Rich one differing from Floor by the ramp; Phase 6's
done-when 1 reads "the ramp is visible" where it read "the grain is visible".

## Data shapes

The Rich lines in `docs/nfr.md` section 2 (proposals until Phase 1 and the look plans read
them; the owner's question 2 of the 2026-11-28 batch):

| Rich, RTX 3080 Laptop, 1080p output, FSR 2 at 1.5 | ms |
|---|---|
| The Floor profile's work, as read on this card | 8.0 |
| Rich forms (each look plan names its share in its cost per profile table) | 6.0 |
| Headroom (entities, game work) | 2.6 |
| Total | 16.6 |

```rust
// illustrative: one row per material id, 16 words (64 bytes) packed for the composite
pub struct MaterialColour {
    pub seed: u32,
    pub speckle: f32,            // layer 1 amplitude, 0..=0.3
    pub drift: [f32; 2],         // layer 2: hue (turns), brightness (fraction)
    pub ramp: [[f32; 3]; 3],     // the AO arm's dark, mid, bright (unused when ramp_t is zero)
    pub ramp_t: [f32; 2],        // the arm's t_mid, t_high; [0, 0] means no ramp
    pub grain: f32,              // layer 3 amplitude, the rich form
}
```

The table is a storage buffer of `highest set id + 1` rows, re-created when it grows: 16 KiB
for 256 materials. The 65536-id ceiling of the style word would be 4 MiB and is not reserved.

## Budgets

| profile | form | projection (a guess) | how the close measures it |
|---|---|---|---|
| Portable | layer 1 only | under 0.05 ms RADV RENOIR | Phase 6, RENOIR, Portable 1280 x 720 |
| Floor | layers 1 and 2 (the ramp if picked) | 0.05 to 0.3 ms RTX, inside the composite's delta against the "upscale, tone map, post" line | Phases 2 and 3 readings, both adapters |
| Rich | layers 1 to 3 | +0.1 to 0.4 ms RTX for the grain, against the "Rich forms" line | Phase 4, RTX |

VRAM (`docs/nfr.md` section 3): the colour table's bytes, 64 B a material row set; no world,
streaming or CPU cost. The Rich profile's lines are proposals until Phase 1 and the look plans
after it read them.

## Risks & open questions

- **The speckle reads as Lego at a near distance** (each voxel a flat tile). The shades stay
  within `a <= 0.3`, and the window judges; the drift is the larger-scale fallback.
- **The grain sparkles under FSR 2** if the band is wrong; the still-vein reading in Phase 4
  gates it, and ADR-0090 rule 2 keeps it out of every default if it fails.
- **The AO ramp's 8 mirror reads in the composite** may cost on the RENOIR; it is an arm,
  default off, and read before the window.
- **Two render-side tables bound by material id** once Plan 0081's successor lands its style
  rows. That plan decides whether its rows absorb the colour fields; nothing here blocks it.

## What this plan does NOT do

- No image textures, no atlas, no per-face UVs.
- No colour written into the world (ADR-0090 rule 1); overgrowth colour by shape is Plan 0113's.
- No surface detail elements (Plan 0081, parked 2026-11-29) and no wind.
- No hue-keeping tone map (the backlog's "Overlapping coloured lights go white").

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Readings, attempts and resume
> notes go to `docs/plans/logs/0112.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the rich profile, its budget lines and the mode row | dev | done; readings in [`logs/0112.md`](../logs/0112.md); quiet re-read owed | d6307cf0 |
| 2: layer 1, the speckle | dev | done (exploration); readings in [`logs/0112.md`](../logs/0112.md) | 90c9352d |
| 3: layer 2, the drift and the AO ramp arm | dev | done (exploration); readings in [`logs/0112.md`](../logs/0112.md); done-when 1's row-mean clause unmet as stated | 18e76044 |
| 4: layer 3, the grain | dev | done (exploration); readings in [`logs/0112.md`](../logs/0112.md); the still-vein reading drew no grain; a fix pass before Phase 5 (Notes) | d67b2a54; fix 2044283f |
| 5: the owner's window | human | done 2026-12-01 (`live/session5.log`); the picks in the 2026-12-01 amendment | d303e125 |
| 6: the picks as tests | dev | done: Step 1 (the picks as defaults) 7d034a84; Step 1b (the owner's look) 7b13f212; Step 2 (the grain off at Rich, the goldens, the cost table); readings in [`logs/0112.md`](../logs/0112.md); Phase 1's quiet re-read and the quiet timing owed (Notes) | 7d034a84; committed with this row |

### Notes

- Phase 1: the F4 step to `rich` is asserted in `run/menu_tests.rs`
  (`a_shortcut_still_acts_and_shows`), where the tree's F4 cycle test lives; `cli/settings.rs`
  gains the `--profile rich` parse and its `profile: rich` row. The tester's menu cycles
  `Profile::ALL` (`apps/tester/src/menu.rs`), so its quality row offers Rich with no edit there.
- Phase 1 done-when 3 not met as stated: every run read a 1-minute load of 15.96 to 37.29
  (loaded, not quiet), and the castle's Rich runs read 6.696 and 6.932 ms against Floor's range
  of 4.637 to 6.612 ms (the hills and the forest each have Rich runs below Floor's range). The
  readings are in `logs/0112.md`, Phase 1. A quiet re-read is owed (the orchestrator,
  2026-12-01): the same three scenes x 3 rounds with nothing else building, when the machine
  is quiet.
- Phase 2: the colour rows live in the frame's emission-scale buffer after its style words
  (group 0 binding 11, grown and re-created when the table outgrows it), not in a storage
  buffer bound to the composite: the composite's stage already binds 13 storage buffers,
  `STORAGE_BUFFERS_NEEDED`, and a fourteenth would raise the adapter floor. The words of a row
  are `f32` (the seed an integer under 2^24, as the style words are).
- Phase 2: `set_material_colours` is listed in `RenderSettings::NOT_SETTINGS` (a per-material
  input, as `set_material_styles` is), not in `SETTERS`; `set_colour` is the `colour.` group's
  setter in `SETTERS`.
- Phase 2: the menu row is `voxel colour` (the lights' `colour` toggle holds the name); its
  words are `colour: off` and `colour: speckle`, and the HUD's look row names them only while a
  layer is on, so the default HUD grid and its goldens are unchanged. `--colour-speckle` takes
  `off`, `on` (0.2) or an amplitude 0 to 0.3, for the readings at 0.1 and 0.3.
- Phase 2 files outside its list: `crates/svet-render/src/frame/{apply,compose,encode,
  settings,upscale}.rs` and `shaders/{common,colour}.wgsl` (the flag bit, the
  prelude's `COLOUR_WORDS`, the module joined before the composite in both its variants),
  `apps/flythrough/src/{cli/mod.rs,cli/parse.rs,cli/settings.rs,cli/colour.rs,hud/modes.rs,
  run/frame.rs,run/profile.rs,run/hud_live_tests.rs}` (the flag's arg and its own module, as
  `cli/flags.rs` was at its 1200-line cap; the row; the frame's rows and layer; the settings
  test's flag hold).
- Phase 2: `a_zero_row_leaves_the_composite_unchanged` read 35.5 s and 58.0 s on lavapipe at
  1-minute loads of about 25 and 34, over the 10 s soak line; the plan's about 3 s is not
  met loaded. A quiet timing is owed with Phase 1's re-read; over 10 s quiet it is marked
  `soak`.
- Phase 3: `the_drift_is_continuous_across_voxels` asserts the neighbour bound alone; the
  row's mean (done-when 1's second clause) is printed as a reading and not asserted. Along the
  64-voxel row at a 16 m cell it read 1.0378 against the bar's 1 +- 0.01: a 6.4 m row lies
  inside one cell, so its mean is the local noise's value (the factor spans `amount` about 1,
  `1 + amount * n`, `n` in [-0.5, 0.5)). The same test prints the mean over 4096 voxels two
  cells apart, 1.00048. The clause is a question for the architect.
- Phase 3: the drift and the ramp are read at the voxel (the drift's noises at the voxel's
  centre, so a voxel is one colour); the ramp's openness blends the face's four corners
  bilinearly over the hit's in-face position (each corner from its two edge neighbours and its
  diagonal, both edges solid closed), so all 8 air reads 1 and all 8 solid 0 anywhere on the
  face. The ramp's colour replaces the albedo; the speckle and the drift multiply it after.
- Phase 3: the drift's cell reaches the shader as `Params::colour_cell` in voxels (the
  `_pad4` word), at `COLOUR_METRES_PER_VOXEL` = 0.1, a constant in `colour.rs` and not a
  setting. `ColourLayers` loses `Eq` (it holds the cell) and gains `any()`; the fly-through
  tests `any()` where it compared with the default.
- Phase 3: the composite (and its downsample and FSR 2 variants, and the colour probe's
  source) joins `mirror.wgsl` and `walk.wgsl` for the ramp's `solid_at`; group 0 already binds
  the pools, so the storage-buffer count is unchanged.
- Phase 3: `--colour-drift-cell M` (16 to 64, default 32) is a flag the plan does not name;
  `colour.drift_cell_m` is listed `UNNAMED` in `run/hud_live_tests.rs` (the look row names the
  cell only while the drift is on). The menu's `voxel colour` row steps a cycle: off, speckle,
  drift, ramp, speckle + drift, all three. The presets cover the cave source too (`cave::ROCK`,
  `ORE`, `SHELL`), and the ramp's colours come from the scene's albedos (`Args::colour_rows`
  reads the material file).
- Phase 3 files outside its list: `crates/svet-render/src/{lib.rs,layout_tests.rs,
  frame/{compose,encode,pipelines,settings,upscale}.rs,shaders/common.wgsl}` (the flags, the
  cell word, the joins), `apps/flythrough/src/{cli/colour.rs,cli/mod.rs,cli/parse.rs,
  cli/settings.rs,hud/modes.rs,run/frame.rs,run/hud_live_tests.rs}`, and
  `apps/flythrough/tests/gpu_settings_rows.rs`: its sole test `every_settings_row_changes_
  the_image_or_is_listed_inert` failed on the four `colour.` rows (`colour.speckle` among
  them, from Phase 2), inert with no colour row set; they are listed `Why::Absent`.
- Phase 3: the merge of main (`merge: main into plan-0112`) was gated together with this
  phase's tree, not alone: the merge's own quick run was stopped once this phase's edits had
  reached its build.

- Phase 4: the grain's cells a voxel `c` is a setting, `colour.grain_cells` (4 to 8, default
  4), and `ColourLayers::grain_band` raises the band's low end to `2 * c` and its high end to
  the low end; `--colour-grain-px LO,HI` and `--colour-grain-cells C` are flags the plan does
  not name. The noise is a value noise over the face plane's world position (continuous
  across voxels in one plane, a lattice per plane and axis), `1 + g * w * n` with `n` in
  [-1, 1). The band, the cells and a padding word reach the shader as `Params::grain`, four
  words before `lamp` (no free word was left). The voxel's size on screen is the far
  normal's arithmetic (`rect.z / ((tan_left + tan_right) * t)`) times output over internal
  width. The preset rows carry `PRESET_GRAIN` 0.15 (`scene.rs`); `--profile rich` seeds
  `--colour-grain on`, and the menu's `voxel colour` cycle keeps the grain as it is.
- Phase 4 files outside its list: `crates/svet-render/src/{lib.rs,layout_tests.rs,frame/
  {compose,encode,settings}.rs,shaders/common.wgsl}` (the flag bit, the `Params` words, the
  exports), `apps/flythrough/src/{cli/colour.rs,cli/mod.rs,cli/parse.rs,cli/settings.rs,
  hud/modes.rs,run/hud_live_tests.rs,scene.rs}` (the flags in `cli/colour.rs` as Phase 2's
  were, the profile's seed, the row's words, the preset), `apps/flythrough/tests/
  gpu_settings_rows.rs` (the three `colour.grain` rows listed `Why::Absent`) and
  `apps/flythrough/tests/support/rigs.rs` (`still_vein_flicker_with`, the rig with a setup
  hook and its last frame).
- Phase 4 done-when 3's stillness reading drew no grain: on the still-vein rig (320 x 180
  output) the grain at its default band moved 0 pixels with the ore's row or every cave row at
  0.2 (a voxel reaches 8 output pixels only within about 16 voxels of the eye there), so its
  two figures equal the grain-off ones. A stillness reading of the grain on a near surface is
  not taken.
- Phase 4 fix pass (the owner's "1 fix pass first", before the window; the rehearsal's
  findings in `logs/0112.md`, Phase 5): the menu's `voxel grain` row turns `colour.grain` on
  and off live; `Run::cycle_profile` applies `colour.grain`, so `F4` into Rich turns it on and
  out turns it off, and the profile row no longer lists it under `restart for:`; the look row
  names the speckle's amplitude and the grain's cells and band (`colour: speckle 0.2 + drift
  32 m + ramp + grain 4@8-16px`), and the menu's `voxel colour` row names the grain bare so it
  holds within an entry's room; a `speckle amount` row steps the amplitude 0.1, 0.2, 0.3 on the
  scene's colour rows and turns the speckle on. Tests `the_profile_cycle_applies_the_grain`
  (`run/hud_live_tests.rs`) and `the_look_row_names_the_speckle_amount_and_the_grain_band`
  (`apps/flythrough/tests/toggles.rs`). Files outside Phase 4's list: `hud/colour.rs` (the
  colour words, moved out of `hud/modes.rs`), `toggles/macros.rs` (the table's entry macros,
  moved so `toggles.rs` stays under its 1200-line cap), `cli/mod.rs`, `run/profile.rs`,
  `run/hud_live_tests.rs`, `apps/flythrough/tests/toggles.rs`.
- Phase 6 Step 1: files outside Phase 6's list: `apps/flythrough/src/cli/{colour,mod,parse,
  settings}.rs` (the drift's amount and octave flags, `--colour-speckle on` as the picks, the
  profile's colour layers seeded together, `--profile`'s help naming `rich`),
  `apps/flythrough/src/hud/{colour,modes}.rs`, `apps/flythrough/src/run/{frame,profile,
  hud_live_tests}.rs`, `apps/flythrough/src/toggles.rs` (the `drift amount` and `drift
  octave` menu rows, the look row), `apps/flythrough/tests/{toggles,gpu_settings_rows,
  menu}.rs` (`f1_opens_the_keys_page` walks the selection down to the `F7 lamp on` row, which
  the two new rows put past the first screen), `crates/svet-render/src/{colour,lib}.rs`,
  `crates/svet-render/src/frame/{compose,settings}.rs`, `crates/svet-render/src/settings/
  tests.rs` and `crates/svet-render/src/shaders/colour.wgsl` (the octave, the one-sided hue
  turn, the ramp in `PROFILE_PICKS`).
- Phase 6 Step 2: the grain leaves `PROFILE_PICKS` too; `the_profile_cycle_applies_the_grain`
  is now `..._the_colour_layers`. Files outside the list: `crates/svet-render/src/{colour.rs,
  settings/tests.rs}`, `apps/flythrough/src/{cli/colour.rs,cli/mod.rs,run/profile.rs,
  run/hud_live_tests.rs}`, `apps/flythrough/tests/{toggles.rs,gpu_golden.rs,support/mod.rs}`
  and new `tests/support/showcase.rs` (the hall's render moved out of `gpu_golden.rs` with a
  colour rows argument). `colour_floor_hall_golden` also asserts a difference from no colour.
- Phase 6: Portable's `composite` delta on the RENOIR reads +0.075 to +0.195 ms against the
  Budgets guess of under 0.05 (Portable draws the speckle and the drift). Phase 1's quiet
  re-read and the zero-row test's quiet timing are owed: the box never went quiet.
- Fix pass (close review, `67f7a59f`): finding 1, `face_solid_bits` and `face_of` store no
  runtime vector component (FXC); finding 2, the drift's mean asserted at `DRIFT_CELL_M`;
  finding 3, `a_zero_row_leaves_the_composite_unchanged` marked sole. Readings in
  `logs/0112.md`, "Fix pass (close review)".

### Close triggers

Closed 2026-12-01, v0.87.0, by the re-close review after the fix pass (`67f7a59f`) and the merge of main (`ccbd70b3`): ADR-0090 accepted with an Outcome; what is owed is the backlog's "Plan 0112's leftovers".

## Followups
