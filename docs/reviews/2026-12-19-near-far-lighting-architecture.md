# Near/Far Lighting, Sun Shadows, Sky Visibility and Profile Switching: Architecture Review

- **Date:** 2026-12-19
- **Role:** Lead Architect (`architect`), fresh-session first-principles review (no production code edited)
- **Tree inspected:** `main` (`7e609f0c`), worktree `plan-0153` (Phases 1-3, `7a90dd25`), worktree `plan-0154` (Phases 1-2, `04c42220`), approved [Plan 0155](../plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md)
- **Owner stills inspected:** `~/Work/svet-live-archive/owner-stills/plan-0153/0153-p4-{1..6}-*.jpg`; `live/castle-check/{before,after}-nave.png`
- **Related ADRs & budgets:** [ADR-0055](../adrs/0055-render-settings-are-one-struct-with-an-apply-class-per-field-and-profiles-are-named-values.md), [ADR-0070](../adrs/0070-sky-light-is-baked-visibility-coloured-at-read-with-a-long-history-ray-where-stale.md), [ADR-0079](../adrs/0079-the-key-lights-visibility-is-read-with-no-screen-history-the-record-or-the-column-maps-horizon-at-the-far-a-deterministic-penumbra-near.md), [ADR-0083](../adrs/0083-the-live-bake-queue-runs-on-a-bake-thread-the-render-thread-applies-its-write-lists-and-issues-its-submits.md), [ADR-0084](../adrs/0084-the-key-lights-visibility-on-a-world-face-is-fixed-per-face-the-columns-horizon-where-lit-a-cover-source-where-shadowed.md), [ADR-0095](../adrs/0095-the-far-fields-clip-levels-are-rasterised-as-meshes-into-a-depth-prepass-that-bounds-the-compute-march.md), [ADR-0112](../adrs/0112-the-key-lights-horizon-is-stored-per-column-cell-and-refreshed-on-a-sun-step-or-a-tops-write.md), [ADR-0113](../adrs/0113-lighting-runs-at-the-render-resolution-fsr-2-is-the-one-upscaler-and-prefiltered-light-passes-around-the-spatial-filter.md), [ADR-0118](../adrs/0118-a-covered-face-with-no-record-traces-its-sky-the-held-value-stays-in-the-open.md), [ADR-0119](../adrs/0119-the-coarsest-levels-casters-toward-the-key-light-fill-before-finer-levels-in-view.md), [docs/nfr.md](../nfr.md)

## Executive Verdict

The three defects the owner spotted in [Plan 0153](../plans/done/0153-canyon-shadows-far-sky-and-profile-parity.md)'s Phase 4 window — giant tree trunks locked in shadow in the near field while sunlit in the far field, fluted canyon cliffs turning into dark vertical stripes across `switch_t[0]`, and `F4` live profile switching freezing a chunk-aligned sunlit square on a shadowed cliff — are **not three isolated shader bugs**. Together with the open castle defects (`castle_sun_nave_golden` sky-ray fireflies and [Plan 0155](../plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md)'s roofed sunlight/haze leaks), they are symptoms of **representation fragmentation**:

1. **Svet already streams and mirrors a 4-level 3D hierarchical brick world (`level 0..3`) on the GPU and binds it to the `light` pass (`frame/pipelines.rs:505-539`), yet flattens that 3D world into 2D max-height textures (`column_map` + `level_columns`, `~42 MiB`) and caches 2D shadow lines in `sun_term` (`near_store` + `level_store` + `level_store_mips`, `~136 MiB`, `~3,915 LOC`).** Every default profile runs `KeyFar::Column` with `KeyCover::Off`, so **zero 3D sun shadow rays are cast on world cube faces at any distance**. Dropping the Z axis turns every overhanging tree crown, arch, bridge and church roof into a solid curtain down to minus infinity, while `switch_t[0]` splits direct sunlight across two incompatible approximations (`store_own_visibility` near vs `lit_layer` far) and sky visibility across four.
2. **Recommended architectural path (Option B):** Retire 2D heightfield sun shadows (`KeyFar::Column`, `near_store`, `SunTerms` shadow invalidation) in favour of **one deterministic 3D hierarchical sun shadow walk** in `light` (`shade.wgsl`) that traverses the already-resident 3D brick/coarse-8^3 hierarchy near and continues seamlessly through the already-bound 3D clip-level hierarchy (`level 1..3`) far, paired with **decoupled, sun-invariant prefiltered normals** for far geometry anti-aliasing. Validate RTX 3080 Floor/High and RADV RENOIR Portable GPU cost plus far-ridge `--pan 4` shimmer in a 1-day spike before drafting the replacement ADR and plan.
3. **Immediate fate of in-flight plans:**
   - **Plan 0153:** Land it after a tight Phase 3.5 fix (Defect A's `F4`/`set_far` lifecycle bug + Defect C's `far_sky_horizon` self-occlusion on vertical cliffs) so its proven `3.6-30x` `F4` shimmer reduction and `-1.15 ms` `gpu:light` win ship now. Do not hold Plan 0153 for a lighting rearchitecture or add another heightfield band-aid to `sun_term`.
   - **Plan 0154:** Proceed unchanged; terrain/ruins strata relief is orthogonal and benefits directly once Option B lands.
   - **Plan 0155:** Phase 2 ([ADR-0121](../adrs/0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md) stained-glass coloured sunlight onto a roofed nave floor) and Phase 3 (window light shafts under roofs) **cannot work cleanly under 2D `KeyFar::Column`**. Sequence Option B's 1-day spike and near 3D sun ray ahead of Plan 0155 Phases 2-3 (while Phase 1's diagnostic spike runs in parallel) so castle glass and shafts inherit real 3D sun rays and `walk.wgsl`'s existing `STYLE_ABSORB` transmittance natively.

---

## 1. Exact First-Principles Diagnosis

Unless noted, shader and Rust line references below are against worktree `plan-0153` (`7a90dd25`), which carries Phases 1-3 over `main` (`7e609f0c`).

### Pipeline overview: why near and far disagree today

Every built-in profile (`Floor`, `Portable`, `Performance`, `High`, `Rich` in `crates/svet-render/src/settings.rs:325-415` and `crates/svet-render/src/frame/settings.rs:897-903`) sets `Lighting::key_far = KeyFar::Column` (`LIGHTING_KEY_COLUMN`), `key_far_mix = KeyFarMix::Step`, `key_cover = KeyCover::Off` and `light_history_far = true`. Under those flags:

- `key_approach_at(rec)` (`hitrec.wgsl:288-291`) returns `false` on every near world cube face.
- `key_from_store(rec, view)` (`shade.wgsl:123-134`) sees `no_history = (params.history & 2u) != 0u` and returns `true` for **every near cube face at every distance**, even 1 m from the camera.
- Consequently `shade.wgsl:315-330` sets `KEY_FROM_STORE` and casts **zero 3D sun shadow rays** on world faces (only optional entity sun rays under ADR-0117).
- Near and far direct sunlight then diverge into two different 2D-heightfield pipelines, joined only by a camera-distance dissolve (`far_turns`, `far_field.wgsl:63-72`) and linear blend (`term_handoff`, `temporal.wgsl:821-832`) across `[switch_t[0] - 128, switch_t[0])`:

```mermaid
flowchart TD
    W["3D Mirror: Near Bricks (L0) + Clip Levels (L1..3)"]
    W -->|"flatten max Z"| CM["2D column_map + level_columns (~42 MiB)"]
    CM -->|"far_sun.wgsl + SunTerms queue"| ST["near_store + level_store (~136 MiB)"]
    W -->|"store_geometry normals"| ST
    ST -->|"Near L0: store_own_visibility -> store_line_frac"| N["Near direct sun (2D curtain, Z lost)"]
    ST -->|"Far L1..3: lit_read -> lit_layer (5-class mix)"| F["Far direct sun (MAX-dilated + up-class bleed)"]
    N -->|"hard seam at switch_t[0]"| T["temporal.wgsl -> composite.wgsl"]
    F -->|"hard seam at switch_t[0]"| T
    W -.->|"Option B: direct 3D hierarchical DDA (L0 -> L1..3)"| U["Unified 3D direct sun (zero 2D shadow cache)"]
    U -.-> T
```

### 1.1 Defect B: Giant tree trunks dark in the near field, sunlit in the far field

**Observed stills:** `~/Work/svet-live-archive/owner-stills/plan-0153/0153-p4-4-trunk-far.jpg` (tall central redwood trunk bright orange-brown beyond `switch_t[0]`), `0153-p4-5-trunk-boundary.jpg` (razor-sharp horizontal split across the middle of that trunk), `0153-p4-6-trunk-near.jpg` (entire trunk dark shaded in the near field). Grown woods pose: `--source outdoor --trees forest --tree-form grown --woods sizes --spawn vista --time 15:00`. Also directly explains the 2026-12-15 backlog item `a-trunk-under-its-own-crown-gets-no-sun-once-settled` ([look-and-light.md](../backlog/look-and-light.md)).

**Sun geometry (`15:00`, equinox, latitude `45 deg`):** From `apps/flythrough/src/daylight.rs:14-80` and `crates/svet-render/src/sky.rs:283-294`, hour angle `+45 deg` gives `sky.key_dir = [-0.7071, -0.5000, +0.5000]`: elevation **`30.0 deg`** (`tan e = 0.5774`), azimuth `234.7 deg` (WSW). A giant conifer or baobab crown extends up to `~25-29` voxels radially around the trunk (`apps/flythrough/src/trees.rs:65-73`) and sits `100-250` voxels above the bare lower bole. A true 3D sun ray leaving the sunward face of the bare trunk climbs only `25 * 0.5774 = 14.4` voxels by the time it clears the horizontal canopy drip line — passing **cleanly underneath the overhanging crown into direct sunlight**.

**Why the near field is dark (physically wrong):**
1. `shade.wgsl:123-134, 315-330` casts no 3D sun ray. `temporal.wgsl:761-775` calls `key_cover_far` (`pair.wgsl:49-54`) -> `key_horizon_at` (`key_horizon.wgsl:512-514`) -> `store_own_visibility(p, nf, 0)` (`sun_term.wgsl:446-463`).
2. `store_own_visibility` (`sun_term.wgsl:447`) steps half a voxel *into* the trunk (`x = floor((p - 0.5 * nf).xy)`) and reads `near_store` (layer 0, 2x2 voxel cells).
3. In `column_map`, every `(x, y)` under the overhanging crown stores only the single highest opaque voxel — the **crown top** `own`, 100-250 voxels above the bare trunk.
4. `far_sun.wgsl:235-253` launches its 2D horizon walk from `q = (cell_center, own + 2.5)` (at the crown top) along `key.xy`. Adjacent crown cells along `key.xy` have height `h ~ own`, so `horizon_note` (`key_horizon.wgsl:62-64`) records `term_z = max(term_z, h - t * 0.5774)` only a few voxels below `own`. That writes a tiny `s.depth` (typically `3-12` voxels below the crown top) into `near_store`.
5. When `store_line_frac(t, p.z)` (`sun_term.wgsl:292-298`) tests the bare trunk hit `p.z` (100+ voxels below `line = top - (depth + 0.5)`), it returns **`0.0` over the entire height of the trunk**. Every pixel of the trunk is treated as buried inside a solid vertical pillar of rock reaching from the ground to the crown top.

**Why the far field was sunlit (physically closer, *by mathematical accident*):**
1. Past `switch_t[0] = 864` voxels, hits come from `far_field.wgsl:90-117`, which evaluates `lit_read` -> `lit_layer` (`sun_term.wgsl:319-399`) on `level_store` (layer 1, `4x4` voxel map cells, `face = 2.0` voxels).
2. At `dist >= 864` on `Floor` (`960x540`), `fp = light_px_voxels(864)` (`sun_term.wgsl:54-61`, `READ_FOOTPRINT_PX = 2.0`) exceeds `face = 2.0`, driving the own-class weight `s = clamp(log2(face / fp), 0.0, 1.0)` (`sun_term.wgsl:388`) to **`0.0`**.
3. With `s == 0.0`, `lit_layer` outputs **`lit_v`**: the view-weighted mean of all five facet classes (`sun_term.wgsl:350-371`). Because the vista camera looks slightly downward (`dot(up, v) > 0`), the **`k = 0` up-class** (`a = 4.0`, representing the sunlit crown top!) enters `lit_v` — and `store_frac(t, 0u, p.z, fp)` (`sun_term.wgsl:278`) **unconditionally returns `s.frac` (`~1.0` on a tall emergent redwood crown), completely ignoring `s.depth` and `p.z`**.
4. In addition, wherever a tapered crown edge drops by fewer than `15` level-1 cells (`30` voxels) to its neighbour (`s.area[k - 1u] < STORE_AREA_MAX`, `sun_term.wgsl:284`), `store_frac` still clamps `zc = max(z_hi, t.top - h + r)` upward into the sunlit upper crown even after Plan 0153 Phase 2's saturation fix.
5. **Why `0153-p4-5-trunk-boundary.jpg` cuts the trunk horizontally:** From the elevated vista camera, Euclidean distance `t = switch_t[0] = 864` voxels (`far_field.wgsl:54`) is a sphere intersecting the vertical trunk along a horizontal plane. Above that plane (`t < 864`), near voxels read `store_line_frac == 0.0` (dark); below it (`t >= 864`), far level-1 faces read `lit_v > 0` (bright orange-brown).

### 1.2 Defect C: Fluted canyon cliff dark vertical shadows in the far field vanish in the near field

**Observed stills:** `~/Work/svet-live-archive/owner-stills/plan-0153/0153-p4-1-far-cliff-shadows.jpg` (middle-right vertical orange cliff above the lake shows strong dark vertical crevice stripes in the far field) vs `0153-p4-2-near-cliff-shadows.jpg` (slightly closer, the same cliff crosses into the near field and turns bright flat orange). Ruins pose at `09:00`.

**Which side is physically right?** **The near field (`0153-p4-2`) is physically right; the far field (`0153-p4-1`) is over-darkened.**
At `09:00` (`hour_angle = -45 deg`, `sky.rs:283-294`), `sky.key_dir = [+0.7071, -0.5000, +0.5000]` (elevation `30.0 deg`, azimuth `125.3 deg` ESE/SE — visibly shining from above the left canyon rim in `0153-p4-3`). The right-hand lower orange cliff faces toward that sun across the open canyon; while thin side faces of shallow flutes graze the light, the broad vertical wall segments are directly sunlit, not cut by wide black vertical bars.

**Three compounding mechanisms create the false dark bars in `0153-p4-1`:**
1. **`4x4` MAX-dilated `level_columns` + unrefined `d = 4.0` `key_levels_tan` + unclamped `store_frac`:** Each level-1 `level_columns` texel (`gpu_world/columns.rs:466-489`) stores the **maximum** height across a `4x4` voxel cell, bloating protruding cliff flutes outward. `far_sun.wgsl:244` runs `key_levels_tan` (`key_horizon.wgsl:376-394`), which unlike `column_horizon_tan` performs **no single-interval refinement** and takes its first sample at `d = COLUMN_KEY_D0 = 4.0` voxels (one adjacent level-1 map cell). On a slightly recessed cliff cell, that dilated neighbour flute triggers `horizon_note` right at `t ~ 2` voxels, producing a tiny `s.depth`. Before Plan 0153 Phase 2, `store_frac` clamped `zc` back up to `t.top - 30` voxels (hiding this bug on tall cliffs while breaking genuine canyon rim shadows); once Phase 2 removed that lower clamp for `s.area >= STORE_AREA_MAX` (`sun_term.wgsl:284`), every single clipped flute edge projects a full-height vertical black bar down the entire cliff face.
2. **Grazing 5-class mixing in `lit_layer` (`sun_term.wgsl:350-398`):** At `dist >= switch_t[0]`, `s = 0` mixes shaded side-flute wall classes (`dot(m, l) ~ 0`) with sun-facing wall classes across a `2x2` bilinear neighbourhood of `4x4` (`level 1`) or `8x8` (`level 2`) cells, smearing dark flute sides across adjacent sunlit pillars.
3. **Plan 0153 Phase 2's `far_sky_horizon` self-occlusion on vertical flutes (`pair.wgsl:437-488`):** `far_sky_horizon` lifts its sample origin `q` along the `lit_layer`-blended normal `n` (not pure face normal `nf`) by `map_cell + 0.5 * cell_vox` (`pair.wgsl:446-450`), then tests `own_h = far_col_height(k0, floor(q.xy), 0u)` against `q.z` (`pair.wgsl:451-452`). Inside a recessed vertical flute, a neighbouring buttress's `4x4` MAX-dilated texel frequently satisfies `own_h > q.z`, collapsing `cover` down to `COVER_CAP = 0.15` (an `85%` sky-light cut!). Simultaneously, the inner horizon ring samples `mip 3` (`32x32` voxel MAX box at `d0 = 6 * map_cell = 24` voxels, `pair.wgsl:453, 479`), whose footprint overlaps the cliff's own upper rim and over-occludes sky azimuths facing the canyon.

### 1.3 Defect A: `F4` live profile switch freezes a chunk-aligned sunlit square on a dark cliff

**Observed still:** `~/Work/svet-live-archive/owner-stills/plan-0153/0153-p4-3-profile-switch-chunk.jpg` (`profile: high`, immediately after cycling `F4`). On the deeply shadowed left canyon wall, a single razor-sharp rectangular 64-voxel chunk column glows at full direct sunlight.

**Exact 5-link failure chain:**
1. **`F4` promises `Rebuild` residency stays untouched (`ADR-0055`),** and `Run::cycle_profile` (`apps/flythrough/src/run/profile.rs:35-83`) mutates `self.args.profile` (`Floor -> Portable -> Performance -> High`) while leaving the streamer's residency untouched and listing `build.residency` as pending restart.
2. **The live far loop ignores the streamer and reads `self.args.profile` instead:** `Run::live_switch` and `Run::far_live_step` (`apps/flythrough/src/run/far.rs:92-128`, lines `94` and `111`) pass `far_levels(self.args.profile)` (`3 -> 2 -> 3`, `crates/svet-runtime/src/far.rs:31-37`) rather than the live streamer's `clip.levels`, invoking `FarStep::step` -> `GpuWorld::set_far(levels, switch)` (`crates/svet-runtime/src/far.rs:177`) mid-flight whenever `F4` crosses `Portable`.
3. **`GpuWorld::set_far` (`crates/svet-render/src/gpu_world/far/sync.rs:11-70`) wipes GPU textures without resetting `SunTerms`:** When `levels` changes (`3 -> 2`, then `2 -> 3`), lines `23-32` drop `FarState` and allocate brand-new **zero-initialised** `self.level_columns` (`R32Sint` zero = height `z = +1.0`, not `COLUMN_NONE`) and **zero-initialised** `self.level_store` (`found == false`), while **never resetting `self.sun` (`SunTerms`)**.
4. **Stale CPU hashes mask the zeroed GPU textures:** On the next sync, `scroll()` (`gpu_world/far/sync.rs:227`) calls `SunTerms::place(k, min)` (`gpu_world/sun_term.rs:235-243`). Because the camera has not moved, `min == old` and `l.forget(i)` is called **zero times** — every slot in layers `1..=3` keeps its pre-`F4` non-zero `stamps[i]` and settled `versions[i]`. `Frame::sync_far_sun_reads` (`crates/svet-render/src/frame/far_sun.rs:331-342`) detects the `(levels, switch_t[3])` change and calls `SunTerms::invalidate()` (`sun_term.rs:359-367`), which only sets the `stale` flag while keeping `stamps[i] != 0` and `versions[i]` intact. Thus `any_never_computed()` can read `false`, allowing `FAR_WALK` to stay `false` (`frame/encode.rs:350`) even while `level_store` texels are zero (`lit_read` falls back to unshadowed `max(dot(nf, l), 0.0)` at `sun_term.wgsl:341`!).
5. **Permanent layer-0 freeze:** Worse, `far_sun` schedules `FAR_SUN_TILES = 128` tiles per frame nearest the camera first — which are **layer-0 near tiles** — **while `level_columns` is still empty/rebuilding** (missing the far left canyon rim that casts the shadow onto that cliff). Those near 64x64 chunk tiles compute `vis = 1.0` (100% sunlit) against the empty far levels and stamp themselves clean (`stale = false`). Seconds later, as clip chunks finish re-uploading and `flush_column` (`gpu_world/far/flush.rs:147-153`) reports them to `SunTerms::written_marked`, **`sun_term.rs:285` checks `if l.versions[i] == v { return false; }`** — matching the pre-`F4` settled version hash and **skipping `written_tops`**. The down-sun shadow strip across layer 0 is **never staled**, leaving that 64-voxel chunk column permanently sunlit on the dark cliff until the sun moves or the window scrolls past it.

### 1.4 Related open interior and sky symptoms (`castle_sun_nave_golden`, Plan 0155)

- **`castle_sun_nave_golden` fireflies (`live/castle-check/{before,after}-nave.png`):** After Plan 0145 Phase 8 ([ADR-0118](../adrs/0118-a-covered-face-with-no-record-traces-its-sky-the-held-value-stays-in-the-open.md)) removed `far_normal_weight >= 1.0` from `sky_ray_drawn`, unbaked covered interior walls trace 1 cosine sky ray/pixel (`shade.wgsl:347-349`), seeded at `SEED_COLUMN = 2` (`temporal.wgsl:674`). In `pair.wgsl:136-147` (`pair_step`), `b` updates unclamped, `FIREFLY_K` is bypassed while `n0 <= SKY_SHORT` (`8`), and `!in_band` collapses sample count `n` to `SKY_FALL_MIN = 2` on rare clerestory hits, producing bright cyan single-pixel spikes under high indoor auto-exposure.
- **Plan 0155 stained-glass sun patches and window light shafts:** [Plan 0155](../plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md) Phase 2 ([ADR-0121](../adrs/0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md)) requires noon sunlight passing through a `TRANSLUCENT` stained-glass window to project coloured patches onto the church floor behind it, and Phase 3 requires shadowed aerial haze to form volumetric light shafts through windows under a closed church roof while stopping glow through walls (`composite.wgsl:363-375`'s `open_weight` over 2D `column_map`). **Under today's `KeyFar::Column`, neither works naturally on a roofed interior:** `near_store` reads the church roof's height and zeros direct sun on the entire nave floor below, leaving `walk.wgsl:827-837`'s Beer-Lambert `STYLE_ABSORB` transmittance completely dead on default world cube faces; and a 2D heightfield cannot distinguish shadowed stone under a roof from a sunlit diagonal beam passing beneath that roof through a side window.

---

## 2. The Bigger Architectural Pattern: Why `switch_t[0]` Keeps Playing Whack-a-Mole

Five consecutive look-and-light plans have patched symptoms around the same `switch_t[0]` seam without retiring the underlying representation split:

| Plan | Closed / state | Seam symptom attacked | Mechanism added | Remaining seam left behind |
|---|---|---|---|---|
| [0136](../plans/done/0136-full-resolution-lighting-and-the-filter-cut.md) | 2026-12-13 | Half-res lighting halo/bleed ([ADR-0113](../adrs/0113-lighting-runs-at-the-render-resolution-fsr-2-is-the-one-upscaler-and-prefiltered-light-passes-around-the-spatial-filter.md)) | Full-res lighting + `sun_term` bypass of spatial filter | Locked in `KeyFar::Column` everywhere to afford full-res |
| [0141](../plans/done/0141-far-field-after-jumps-pool-and-sun-cells.md) | 2026-12-15 | Far sun convergence stalls after jumps | `SunTerms` priority queue & absent marks | Multi-frame stateful CPU/GPU invalidation (`sun_term.rs`) |
| [0143](../plans/done/0143-the-smoothed-sky-normal-computed-once.md) | 2026-12-16 | `temporal` cost of recomputing normals | `countOneBits` `gradient27_normal`, `WALK_WGSL` cut from `temporal` | Near shading normal still differs from far `lit_layer` 5-class mean |
| [0145](../plans/done/0145-stable-light-while-the-world-loads.md) | 2026-12-18 | Dark trunks on load, 20 s shadow creep, black cliffs ([ADR-0118](../adrs/0118-a-covered-face-with-no-record-traces-its-sky-the-held-value-stays-in-the-open.md), [ADR-0119](../adrs/0119-the-coarsest-levels-casters-toward-the-key-light-fill-before-finer-levels-in-view.md)) | Unbaked covered sky rays, sun-first coarsest streaming, stand-in footprint clamp | Exposed `castle_sun_nave_golden` fireflies; settled trunks still black under crowns |
| [0153](../plans/done/0153-canyon-shadows-far-sky-and-profile-parity.md) | Phase 4 paused | Far cliff shadow cutoff, far open-sky leak, `F4` shimmer | `STORE_AREA_MAX` unclamped `store_frac`, `far_sky_horizon`, `F4` scale parity | Amplified far fluted-cliff dark bars; exposed near/far trunk split & `F4` `set_far` chunk freeze |

### Four broken structural invariants

1. **Invariant 1 (Broken) — Direct sunlight is a 3D occlusion query, not a 2D heightfield.** The GPU already holds full 3D voxel occupancy and 8^3 brick bitmasks for level 0 and clip levels `1..3` (`far_sun.wgsl:79-131` already reads `chunk_table[far.table_base ..]` and `pool_shards`). Flattening that 3D world into 2D `column_map` / `level_columns` discards Z everywhere, guaranteeing wrong direct sunlight on every giant tree trunk under a crown, every overhang/bridge/arch, and every roofed interior with windows.
2. **Invariant 2 (Broken) — One physical quantity across `switch_t[0]`.** Near hits evaluate `store_line_frac(near_store) * max(dot(rec.n, l), 0)` (`sun_term.wgsl:446-463`); far hits evaluate a 4-tap bilinear, 5-class view-weighted product `lit_layer(level_store)` over MAX-dilated `4x4..16x16` cells (`sun_term.wgsl:319-399`). Blending two incompatible models over `[switch_t[0] - 128, switch_t[0])` (`term_handoff`) guarantees visible inversions whenever geometry has vertical relief or canopy overhangs.
3. **Invariant 3 (Broken) — Sky visibility has four disconnected owners.** A surface's sky visibility comes from (a) baked `LightStore` brick records (`store_read.wgsl`), (b) `store_sky_fallback` chunk summaries / `column_estimate` (`pair.wgsl`), (c) unbaked stochastic cosine sky rays filtered by `pair_step` (`shade.wgsl`, `pair.wgsl`), or (d) Plan 0153's coarse `far_sky_horizon` over MAX-pooled `level_columns` (`pair.wgsl:437-488`). Because they do not share a common fallback or clamping contract, seams appear at bake borders, indoor roofs and `switch_t[0]`.
4. **Invariant 4 (Broken) — Shadow statefulness vs streaming and profile lifecycles.** Maintaining the 2D `sun_term` cache currently costs **`3,915` lines of Rust and WGSL** (`sun_term.wgsl` 463, `far_sun.wgsl` 312, `key_horizon.wgsl` 524, `gpu_world/sun_term.rs` 894, `gpu_world/columns.rs` 1,130, `frame/far_sun.rs` 592) and **`~178 MiB` VRAM** at default `Floor`/`High` residency (`r_full = 16`, `window = 37`, `clip_window = 23`, `edge = 47`: `column_map` `~7.5 MiB` + `level_columns` `~34.5 MiB` + `near_store` `~21.4 MiB` + `level_store` `~103.6 MiB` + `level_store_mips` `~10.8 MiB`). Because shadow state lives in a multi-frame incremental GPU cache tracked by CPU version hashes (`SunTerms`), any mismatch with streaming or profile switches (`F4` -> `set_far`) produces permanent spatial corruption.

---

## 3. Architectural Options

Every GPU time and LOC figure below distinguishes **measured repo readings** (with source cited) from **estimates** (explicitly labelled). Budgets are from [docs/nfr.md](../nfr.md): §2 RTX 3080 Laptop `Floor` (`960x540` internal -> `1920x1080`) **Lighting `<= 4.0 ms`**, **Denoise `<= 2.0 ms`**; `RADV RENOIR` `Portable` (`640x360` internal -> `1280x720`) **total frame `<= 33.3 ms`**; §3 VRAM budget.

Baseline measured readings before any option:
- **RTX 3080 Floor** (`plan-0153` Phase 3, `docs/plans/logs/0153.md`): `gpu:light = 0.24-0.42 ms` (**`3.58+ ms` headroom** under `4.0 ms`), `gpu:temporal = 1.88-2.32 ms`, total GPU `9.69-12.24 ms`.
- **RADV RENOIR Portable** (`docs/nfr/02-frame-budget.md:1922`, ruins): `gpu:hit = 5.14 ms`, `gpu:far raster = 6.96 ms`, `gpu:light = 1.73 ms`, `gpu:temporal = 9.69 ms`, total GPU `29.19 ms` (**`4.11 ms` headroom** under `33.3 ms`).

### Option A: Disciplined Patch-and-Boundary Cleanup (Keep `sun_term`)

Keep `sun_term` (`near_store` + `level_store` + `far_sun.wgsl`), fix `F4`/`set_far`, turn `KeyCover::Ray` on across the whole near window (`t < switch_t[0]`, removing `far_normal_weight < 0.5` in `sky_light.wgsl:123`), stop `lit_layer` from blending the `k = 0` up-class onto wall hits, and fix `far_sky_horizon`'s `own_h` cliff self-occlusion.

- **Budget impact:**
  - RTX 3080 Floor `gpu:light`: `ADR-0084` measured `+0.55-0.78 ms` for `KeyCover::Ray` inside `far_normal_weight < 0.5`; extended to `switch_t[0]`, **estimate `~1.1-1.6 ms` total** (passes `<= 4.0 ms`).
  - RADV RENOIR Portable `gpu:light`: `ADR-0084` measured `+1.47-1.99 ms`; **estimate `~3.2-3.7 ms`** (Portable total **estimate `~30.7-31.2 ms <= 33.3 ms`**).
  - VRAM: **`0 MiB` freed** (keeps full `~178 MiB`).
- **What it deletes:** Retires `KeyCover::Off` if `Ray` becomes the sole arm (`-1` enum arm, `~20 LOC`). Keeps all `~3,915 LOC` of `sun_term`/`far_sun`/`key_horizon`/`columns`.
- **Why it fails structurally:** Fixing `lit_layer` so it stops accidentally bleeding the sunlit crown top (`k = 0`) onto far tree trunks will **invert Defect B across `switch_t[0]`**: near trunks become sunlit (via `KeyCover::Ray`), while far trunks beyond `switch_t[0]` go dark because `level_store` is still a 2D heightfield! Far fluted cliffs remain subject to `4x4` MAX-dilated 2D `level_columns`, and Plan 0155's stained-glass shafts still have to hack around `KeyFar::Column`.

### Option B (Recommended): Unified 3D Hierarchical Sun Shadow Walk + Decoupled Prefiltered Normals

Retire 2D heightfield direct-sun shadows completely. Replace `KeyFar::Column`, `near_store`, `far_sun`'s horizon walk and `SunTerms`'s shadow-strip invalidation with **one deterministic 3D sun shadow ray per sunlit pixel** (`dot(n, l) > 0`) in `light` (`shade.wgsl`):

1. **Unified 3D walk (`level 0 -> 1 -> 2 -> 3`):**
   - **Near hit (`level 0`):** Trace 1 deterministic center-of-disc ray toward `sky.key_dir` (no jitter -> zero temporal noise, zero history smearing) through `walk.wgsl`'s existing 3D brick hierarchy, using 1-voxel steps near the origin (`t < 32-64` voxels for crisp contact shadows and `STYLE_ABSORB` glass/foliage transmittance) and escalating to 8^3 coarse bricks (`LIGHTING_COARSE_SHADOW`) beyond that. When the ray exits the near window, **hand off directly into the already-bound 3D clip-level hierarchy (`chunk_table[far.table_base ..]`, `level 1 -> 2 -> 3`)**, stepping level cells/8^3 bricks and skipping `EMPTY_BIT`/`CLIP_UNIFORM_BIT` clip chunks in a single step.
   - **Far hit (`level k >= 1`):** Start the exact same 3D clip-level DDA at level `k` (`o = p + nf * cell_k`), escalating to `k + 1` on window exit. Because near and far traverse the same 3D brick hierarchy in the same direction, **overhanging crowns, fluted cliffs, arches and church windows obey one physical truth on both sides of `switch_t[0]`**, and direct sun shadows are **100% accurate on frame 1** after any load, dig, teleport or time-of-day step.
2. **Decouple sun-invariant prefiltered normals from shadows:**
   - The real value of `ADR-0112` on distant cliffs is **sub-pixel normal anti-aliasing**, not 2D heightfield shadows. Surface normals do not depend on sun angle. Separate geometry normals into a compact, sun-invariant cache on clip levels `1..3` computed **once per clip chunk upload** (zero per-sun-step recompute, zero `SunTerms` shadow-strip invalidation, zero `near_store`, **~50% smaller texel format** `Rg32Uint`/`Rgba16Uint` vs `Rgba32Uint` -> **estimate `~40-55 MiB` vs `~136 MiB`**; or `0 MiB` if normal AA moves into clip-mesh vertices in a later step).
3. **Keep `column_map` + `level_columns` (`~42 MiB`) strictly for sky horizon and aerial open-weight:**
   - Never consult 2D heightfields for direct sun shadows. Fix `far_sky_horizon`'s `own_h` self-hit (`pair.wgsl:446-455`) and `pair_step`'s dark-interior fireflies (`Plan 0155` Phase 4) as clean, orthogonal sky-side improvements.
4. **Enforce `ADR-0055` on `F4` and clean lifecycle in `GpuWorld::set_far`:**
   - `apps/flythrough/src/run/far.rs` reads live `clip.levels` instead of `far_levels(self.args.profile)`; `set_far` resets any level-dependent caches when `levels` legitimately changes.

- **Budget impact (honest estimates — must be measured in a 1-day spike!):**
  - **RTX 3080 Floor (`960x540`):** `ADR-0079:379` measured `3.0-3.4 ms` total `gpu:light` on RTX *with* expensive `approach_on` neighbour probes at every step; `ADR-0084:70` measured `+0.55-0.78 ms` for unjittered rays on shadowed near pixels without early coarse escalation. With no `approach_on`, early-out on `dot(n, l) <= 0` (`~40-50%` of pixels cast zero rays), and coarse-8^3 brick skipping after `32-64` voxels + 3D clip-level skips: **estimate `1.2-2.2 ms` total `gpu:light`** (well under **`<= 4.0 ms`**), while **`gpu:temporal` drops by an estimated `0.3-0.6 ms`** (removing `key_cover_far`, `store_own_visibility`, `term_handoff`, `lit_read` in `temporal`, `key_far_fade`, `key_mean`) and the per-frame `far_sun` shadow pass disappears completely.
  - **RADV RENOIR Portable (`640x360`, 2 clip levels) — PRIMARY BUDGET RISK:** `ADR-0079:378` measured `8.0-12.0 ms` for unaccelerated disc rays at `853x480` on RENOIR (`34.0 ms` with `approach_on`). At `640x360` (`0.56x` pixels) with early coarse-8^3 escalation (`t >= 8-16` voxels) and backfacing early-out, **estimate `+2.0-4.5 ms` in `gpu:light`**, partially offset by **estimated `-1.0 to -2.0 ms`** saved across `gpu:temporal` and `far_sun` -> Portable total **estimate `~30.0-33.5 ms`**, right near the **`33.3 ms`** ceiling!
  - **Concrete Portable fallback lever (if the spike exceeds `33.3 ms` on RENOIR):** Run the 3D sun shadow ray at **half resolution for direct-sun visibility only** with a depth/normal bilateral upsample strictly on `Portable` (unlike pre-ADR-0113 half-res lighting, albedo, normals, sky and emissives stay full-res, avoiding colour/normal bleed while preserving 100% 3D overhang/trunk parity across all profiles).
  - **Far-ridge shadow shimmer risk (must measure in spike!):** At `level 2-3` (`> 2 km`), a single center ray could alias along thin distant ridges during camera pan. Because `far_raster` produces flat clip-level quad planes, jittered primary rays sample the same plane and FSR 2's 8 jitter phases integrate edges; clamping level-2/3 shadow stepping to clip-level cell/brick scale band-limits distant shadows. Validate with `--pan 4` on `ruins` and `woods` before deleting `level_store`.
  - **VRAM:** Frees `near_store` (`~21 MiB`), `store_kept`, and at least half of `level_store` + `level_store_mips` -> **estimate `~80-136 MiB` VRAM saved**.
- **What Option B deletes (code is a cost):**
  - `near_store` texture and `far_sun` shadow-queue dispatch (`frame/far_sun.rs` 592 LOC -> shrunk to minimal static normal prefilter or deleted).
  - `gpu_world/sun_term.rs` (`894 LOC`) shadow-strip invalidation, `stamps`, `versions`, `pending`, `mark_write`.
  - `key_horizon.wgsl` (`524 LOC`) direct-sun horizon walk paths (`key_near_tan`, `key_levels_tan`, `horizon_note`, `key_walk_visibility`).
  - `temporal.wgsl` (`~200 LOC` removed): `term_handoff`, `key_far_fade`, `key_mean`, `key_cover_far`, `key_slot_encode`, `KEY_SRC_*` fade state machine.
  - `shade.wgsl` + `sky_light.wgsl` (`~120 LOC` removed): `key_from_store`, `key_cover_near`, `key_approach_at`, `approach_on`.
  - **5 `Lighting` fields** (`key_far`, `key_far_mix`, `key_cover`, `key_penumbra`, `light_history_far`) and their CLI flags / settings rows (lowering `scripts/budgets.json` caps at close!).
  - **Net deletion estimate: `~1,800-2,500 LOC`** and **`~80-136 MiB` VRAM**.

### Option C: Deep Unified 3D Cascaded Visibility Volume (Sun + Sky + Haze)

Replace both `sun_term` (direct sun) and the 4-way sky visibility split (`LightStore` brick records + `store_sky_fallback` + `pair_step` sky rays + `far_sky_horizon`) with a 4-cascade 3D voxel opacity/visibility clipmap (`128^3` or `256^3` x 4) updated incrementally on chunk arrival/edit, used for voxel-cone soft sun shadows, 3D sky occlusion and shadowed volumetric haze.

- **Pros:** Solves direct sun (with cheap soft cone penumbrae), near/far sky visibility (zero `castle_sun_nave_golden` fireflies, smooth overhangs/caves), and volumetric haze shafts from one structure.
- **Budget & risk reality:**
  - **VRAM:** Adds **estimate `~64-256 MiB`** of 3D textures (net increase even after deleting `sun_term`), plus incremental 3D brick-to-3D-texture upload work on every chunk sync/edit.
  - **First-consumer risk (`voxel-roguelite`):** Replacing `LightStore`'s face-directional baked records (`bake/`, `ADR-0046`, `ADR-0083`) with an isotropic 3D clipmap introduces classic thin-wall light leaks in 1-2 voxel cave walls and castle roofs — directly threatening the sound-horror delve's #1 look requirement.
  - **Schedule & complexity:** Multi-month scope (3-4 sequential plans); adds `~3,000+ LOC` before anything can be retired.
- **Verdict:** Over-scoped for direct sun right now and risky for indoor cave tightness. Option B captures the full direct-sun unification using 3D clip bricks **already resident on the GPU**, deletes `~2,000 LOC`, and leaves sky/haze cleanup small and bounded.

### Summary comparison

| Dimension | Option A: Patch `sun_term` + `KeyCover::Ray` | Option B (Recommended): 3D Hierarchical Sun Walk + Static Normal AA | Option C: Unified 3D Visibility Clipmap (Sun + Sky) |
|---|---|---|---|
| Fixes near giant trunks (Defect B) | Yes (`KeyCover::Ray`) | **Yes (exact 3D)** | Yes |
| Fixes near/far trunk parity across `switch_t[0]` | **No** (inverts at `switch_t[0]`) | **Yes (one 3D model)** | Yes |
| Fixes far fluted cliffs (Defect C) | Partial (2D `level_columns` remains) | **Yes (3D clip bricks + `far_sky_horizon` fix)** | Yes |
| Fixes `F4` chunk square & load shadow lag | Patch only (cache remains stateful) | **Structural (no sun shadow cache)** | Partial (3D clipmap still cached) |
| Unblocks Plan 0155 roofed stained glass & shafts | No (needs special-case hacks) | **Yes (native 3D + `STYLE_ABSORB`)** | Yes |
| RTX 3080 Floor `gpu:light` (budget `<= 4.0 ms`) | `~1.1-1.6 ms` (estimate) | **`~1.2-2.2 ms` (estimate; `temporal` drops `0.3-0.6 ms`)** | `~1.5-2.5 ms` (estimate) |
| RADV RENOIR Portable total (`<= 33.3 ms`) | `~30.7-31.2 ms` (estimate) | **`~30.0-33.5 ms` (estimate; needs spike + fallback lever)** | `~33-38 ms` (estimate, risk) |
| Net VRAM delta | `0 MiB` | **`-80 to -136 MiB` (estimate)** | `+64 to +120 MiB` (estimate) |
| Net LOC & knobs deleted | `~20 LOC`, `1` arm | **`~1,800-2,500 LOC`, `5` `Lighting` fields** | `+1,500-3,000 LOC` net initially |
| Cave/roof thin-wall light tightness | Preserved (`LightStore`) | **Preserved (`LightStore`)** | At risk (isotropic 3D volume leak) |

---

## 4. Recommendation & Fate of Plans 0153, 0154 and 0155

1. **Land Plan 0153 cleanly via a small Phase 3.5 fix (do NOT hold it for Option B):**
   - Plan 0153 Phases 1-3 already delivered high-value, verified wins: `3.6-30x` `F4` shimmer reduction, `-1.15 ms` `gpu:light` on `High`, smooth AO ramp across `switch_t[0]`, and `82/82` GPU tests passing.
   - Add a surgical **Phase 3.5** to Plan 0153:
     1. **Fix Defect A (`F4` chunk square):** Make `apps/flythrough/src/run/far.rs:94,111` read the live streamer's `clip.levels` (honouring `ADR-0055`'s `Rebuild` boundary so `F4` never tears down `FarState`), AND reset `self.sun` layers `1..=3` + invalidate layer `0` inside `GpuWorld::set_far` (`gpu_world/far/sync.rs:23-33`) with a unit/GPU regression test verifying no stale `versions` survive a `set_far` transition.
     2. **Mitigate Defect C's Phase 2 regression in `far_sky_horizon` (`pair.wgsl:446-485`):** Lift `q` along the clip face normal `nf` (not `lit_layer`-blended `n`) and replace the single-texel `own_h > q.z` cliff self-hit (`COVER_CAP = 0.15`) so sunlit vertical cliff flutes do not collapse sky light before Option B replaces 2D far sun shadows.
   - Re-check Phase 4 in the live window (explicitly accepting that Defect B — near giant tree trunks under crowns — is a pre-existing `KeyFar::Column` limitation tracked by Option B, not a Plan 0153 regression) and close Plan 0153.
2. **Plan 0154 (`grand-canyon-strata-relief-and-haze-depth`, Phases 1-2 complete):**
   - **No hold, no rework.** Phases 1-2 (`apps/terrain`, `apps/ruins`) are geometry/palette work independent of direct sun shadows. Note only that sharper cliff beds in Plan 0154 will visually reward Defect C's fix and Option B's 3D far sun shadows.
3. **Plan 0155 (`castle-daylight-glass-haze-shafts-and-interior-light`, approved):**
   - **Sequence Option B ahead of Plan 0155 Phases 2-3.** Plan 0155 Phase 1 (diagnostic spike for dawn blotches & `castle_sun_nave_golden` fireflies) and Phase 4 (`pair_step` sky-ray firefly fix) are sky-side and can proceed independently. Phases 2 (`ADR-0121` stained-glass sun patches inside a roofed nave) and 3 (volumetric window light shafts under a roof) need real 3D sun shadow rays — building them on top of Option B avoids writing throwaway `KeyFar::Column` workarounds and reuses `walk.wgsl`'s existing `STYLE_ABSORB` path directly.
4. **Launch a 1-day Option B Spike -> `ADR-0122` -> `Plan 0156`:**
   - Before deleting `sun_term`, run a tight read-only/throwaway spike measuring:
     1. Exact `gpu:light` + `gpu:temporal` + total GPU ms on **RTX 3080 Laptop (`Floor`, `High`)** and **RADV RENOIR (`Portable`)** across `ruins` and `woods-vista` for 3D hierarchical sun rays (`level 0 -> 1 -> 2 -> 3`, testing coarse-8^3 escalation distances `16 / 32 / 64` voxels).
     2. `--pan 4` far-ridge shadow shimmer on `ruins` and `woods` with sun-invariant prefiltered normals + 3D clip-level sun rays vs current `level_store`.
     3. Whether `Portable` clears `<= 33.3 ms` on RENOIR natively or needs the Portable-only half-res shadow-visibility + bilateral upsample lever.

---

## 5. Owner Questions

1. **Plan 0153 close path:** Should we add a surgical Phase 3.5 to [Plan 0153](../plans/done/0153-canyon-shadows-far-sky-and-profile-parity.md) fixing Defect A (`F4` live `clip.levels` + `GpuWorld::set_far` `SunTerms` reset) and Defect C's `far_sky_horizon` vertical-cliff self-occlusion, then land Plan 0153 now while Option B fixes near/far direct sun shadows cleanly in a successor plan?
   - **(Recommended)** Yes — land Plan 0153's shimmer and `-1.15 ms` wins after the targeted Phase 3.5 fix; track direct-sun unification separately.
   - Alternative: Hold Plan 0153 open and absorb the Option B lighting rearchitecture into it (delays shipping the `F4` shimmer fix and conflates two scopes).

2. **Architectural direction for direct sun shadows:** Should we run the 1-day measured spike for **Option B** (unified 3D hierarchical sun shadow walk over `level 0..3` + decoupled sun-invariant prefiltered normals, retiring `KeyFar::Column`, `near_store`, `SunTerms` shadow invalidation and 5 `Lighting` fields)?
   - **(Recommended)** Yes — run the 1-day RTX 3080 + RADV RENOIR spike and, if timings and `--pan 4` shimmer pass, draft `ADR-0122` + `Plan 0156`.
   - Alternative A: Take Option A (keep `sun_term`, extend `KeyCover::Ray` to `switch_t[0]`), accepting dark far trunks or up-class bleed at `switch_t[0]` and `~178 MiB` / `~3,915 LOC` of 2D shadow machinery.
   - Alternative C: Commit to Option C (3D cascaded visibility volume replacing both `sun_term` and `LightStore` sky), accepting multi-month scope and cave light-leak risk.

3. **Sequencing with [Plan 0155](../plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md) (castle glass & shafts):** How should we order Option B relative to Plan 0155?
   - **(Recommended)** Run Plan 0155 Phase 1 (attribution spike) in parallel with Option B's 1-day spike, then land Option B's near 3D sun walk before Plan 0155 Phases 2-3 so stained-glass sun patches and window shafts work natively under church roofs without throwaway `KeyFar::Column` hacks.
   - Alternative: Execute Plan 0155 Phases 2-3 immediately on `KeyFar::Column` using a temporary cover-ray override for translucent/roofed hits (creates rework once Option B retires `KeyFar::Column`).

4. **RADV RENOIR `Portable` fallback if 3D sun rays exceed `33.3 ms`:** If the 1-day spike shows full-res 3D hierarchical sun rays pushing RENOIR `Portable` (`29.19 ms` today) over `33.3 ms` even with early coarse-8^3 escalation, which fallback do you prefer?
   - **(Recommended)** A `Portable`-only half-res **sun-visibility-only** ray with depth/normal bilateral upsample (albedo, normals, sky and emissives stay full-res; 100% 3D overhang/trunk parity across all profiles).
   - Alternative: Keep `KeyFar::Column` exclusively on `Portable` (breaks sun-shadow parity between `Portable` and `Floor`/`High` and prevents deleting `sun_term`).

5. **Direct-sun shadow edge style under Option B:** Deterministic 1-ray center-of-disc 3D sun shadows eliminate temporal smearing and `approach_on`'s `+6.6 ms` RENOIR cost, leaving crisp voxel/cell edges smoothed by FSR 2's 8 jitter phases. Is that the right baseline, or do you require soft sun penumbrae in the same plan?
   - **(Recommended)** Ship deterministic 1-ray center-of-disc 3D sun shadows first (FSR 2 anti-aliased, zero noise/smear), and evaluate a cheap screen-space shadow soften for `High`/`Rich` only if live windows call for softer edges.
   - Alternative: Require soft distance-dependent sun penumbrae in `Plan 0156` from day one (increases shader complexity and RENOIR budget pressure).

## Owner answers (2026-12-19)

All five questions answered **recommended (`1a`–`5a`)**:
- **1a:** Add surgical Phase 3.5 to Plan 0153 (Defect A `F4` live `clip.levels` + `GpuWorld::set_far` `SunTerms` reset, Defect C `far_sky_horizon` vertical-cliff self-occlusion) and land Plan 0153 now; near-field giant trunk sunlight (Defect B) moves to Option B.
- **2a:** Run the 1-day measured RTX 3080 + RADV RENOIR spike for **Option B** (unified 3D hierarchical sun walk `level 0..3` + decoupled sun-invariant prefiltered normals), then draft `ADR-0122` + `Plan 0156`.
- **3a:** Run Plan 0155 Phase 1 (attribution spike) in parallel with Option B's 1-day spike, and land Option B's near 3D sun walk before Plan 0155 Phases 2–3.
- **4a:** If full-res 3D sun rays exceed `33.3 ms` on RADV RENOIR `Portable`, use a `Portable`-only half-res sun-visibility-only ray with depth/normal bilateral upsample.
- **5a:** Ship deterministic 1-ray center-of-disc 3D sun shadows first (FSR 2 anti-aliased); evaluate screen-space soften on `High`/`Rich` later only if windows ask.
