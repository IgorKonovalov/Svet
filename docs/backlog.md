# Backlog

Ideas, parked questions and owed follow-ups that no plan, ADR or roadmap milestone carries yet.
This is the owner's parking lot: anything said in a session that is "later" lands here, dated,
so it is visible in the tree instead of in an agent's memory.

Rules:

- **One entry per idea**, dated when it was parked, with the context it came from, what it would
  take, and the condition for picking it up. Keep an entry under about ten lines; the long form
  goes in the plan or ADR that eventually takes it. Readings belong in `docs/nfr/` or a plan's
  log, not here.
- **An entry leaves when a plan or ADR takes it.** It becomes one line under "Taken by open
  plans and ADRs" while that plan is open; the line goes when the plan closes, or when the owner
  drops the idea. The roadmap still owns the milestones; an idea that becomes a milestone item
  moves there.
- **This file is the live list. An idea with no near use moves to
  [`backlog-archive.md`](backlog-archive.md)**, under a dated section with one line of why; so
  does the long form of an entry trimmed here. Nothing is picked up from the archive without
  moving it back first.
- **Anyone edits this file**, by hand, in the session the idea comes up. The architect reads it at
  every plan interview and close review and asks which entries are ripe. A new entry goes under
  the section of its kind; "Next up" holds only entries whose pick-up condition is met.

The sections: Next up, Taken by open plans and ADRs, Look and light, Performance and the frame,
World, streaming and structures, Entities, Tooling, tests and process, Close-review leftovers by
plan, Later apps. Reviews of this file: `docs/reviews/*-backlog-review.md` (the latest,
2026-12-03, drafted Plans 0127 to 0130 and made the archive).

## Next up

### Headless, Wasm, audio and sim safety and bug fixes (owner, 2026-12-17)

Unit B of [the deep code audit](reviews/2026-12-17-deep-audit.md) (sections 2.2 to 2.5, no knob,
no GPU lock): `Streamer::apply` calls `note_edits(&placed)` and `load_lod` peeks pending stamps so
stamped structures stop vanishing in the far field and `LodOnly`; `solid_gradient` and
`check_region` enforce `CellCoord` bounds; Wasm `host::apply` pre-charges fuel by op volume/drop
cells, `Server::tick` caps per-tick input bytes, WASI `Ready` leak is closed, and `.vox`
`VoxScene::load` builds `Prefab`s sparsely with `i64` bounds; `svet-audio` fixes `Hrtf::nearest`
`NaN`/`usize::MAX` callback panic, FDN `flush(NaN)`, and the `[f32; 256]` turning LUT;
`CharacterController` clamps `wish` and rises to `clear_z`, `SurfaceMover` fixes side-wall
hijack/crease ping-pong, `svet-app` fixes focus/swapchain/key-up, and `editor`/`setup.rs` drop
stale files, `"1e-3"` misparses and `process::exit(1)`. **Pick up:** immediately once in-progress
Plans 0116, 0144 and 0145 close (Wave 1, beside Unit A).

### A second round of lean reviews, after the open lanes land (owner, 2026-12-05)

"It feels that there is a lot more to cut. We need to keep engine and development lean." When
the plans in progress on 2026-12-05 have merged (0132, 0134, 0123 Part A, 0116 Phase 3b, 0035's
brief 5 set, 0033's Phases 11 to 14, the soak and exposure chores), fresh reviewers that wrote
none of the code read three things again, each against the first round
([engine](reviews/2026-12-04-overcomplication-engine.md),
[process](reviews/2026-12-04-overcomplication-process.md),
[docs](reviews/2026-12-04-verbosity-docs.md)): the code to cut (mechanisms, knobs, flags, arms
and tests nobody reads), the build's time and files (profiles, debug info, test binaries,
examples, the `target/` size per lane), and the documentation's length (plans, logs, ADRs, the
skills). Each writes numbered owner questions with a recommended answer and the net lines.

### A read-only chunk handle: the last write path past the world's writer (Plan 0132 close, 2026-12-05)

ADR-0106 (accepted at Plan 0132's close, its Outcome) moved every edit entry point onto
`WorldWriter`, and one path past it remains: `ChunkStore::get` hands any `&World` holder an
`Arc<RwLock<Chunk>>`, and `.write()` with the public `Chunk::set_brick` changes voxels that no
reader's change cursor ever reports (the dirty bit that used to catch it is gone).
`gpu_mirror_schedule`'s `a_brick_written_outside_the_feed_fails_naming_it` writes through it on
purpose. `set_brick` stays public, since a `WorldSource` fills a fresh chunk with it. **What it
takes:** `get` returning a read guard or a read-only handle (the mirror, the bake thread and the
queries read through it; a wide signature change), the test's planted write behind
`test-support`. **Pick up:** with the next plan that changes the world's readers; Plan 0129
(closed 2026-12-05) composed the writer and the readers without it.

### The bake queue's listing spawns a short-lived thread per batch (2026-12-01)

Plan 0091 Phase 13's Tracy capture held 761 threads named `bake list <n>`: the live queue's
scoped listing starts and joins one thread per batch. A pool, or one standing lister, keeps the
parallel listing without the spawns. Readings in `docs/plans/logs/0091.md`, Phase 13. **Ripe:**
Plan 0117 closed without it; a small `svet-render` change with a before and after on the cave.

### Overlapping coloured lights go white: a hue-keeping tone map (2026-11-15)

Two lights at 600 overlap as white with cyan only at the edge: auto exposure sits at its +4 EV
ceiling and the per-channel clip loses the hue; the Crystal Islands frames clip the same way
([`reviews/2026-11-20-crystal-islands-look.md`](reviews/2026-11-20-crystal-islands-look.md),
trait 2). **What it takes:** a tone map that desaturates toward white past a luminance shoulder
(hue kept), or dimmer lights; it moves goldens and is the owner's eye. **Ripe:** Plan 0112 and
the bloom have closed; Plan 0126's beacons will show it in the cave.

### The atmosphere and the palette do most of the work (Archreon, 2026-12-01)

Most of Archreon's beauty is not voxel detail: aerial haze and backlight at golden hour, the sun
drawn 4x its angular size, haze a quarter as thick as physical, a bold autumn palette with three
shades per crown, five flower colours, water absorbing red first, one look file per scene. **What
it takes:** an owner window on the hills with the sky, haze and grade knobs we have, plus
per-crown shade variation in the tree generator; a look file per scene is close to our render
profiles (ADR-0055). **Ripe:** "the next look plan after 0112" (closed); a window, then a plan.

### Rounded leaf clumps: a smooth shading normal on foliage rows (2026-12-02)

From the micro voxel landscapes review (trait 8): crowns shade like balls, the steps visible only
on the outline. Ours is the face normal, blended to the 27-count gradient only where a voxel is
small on screen (ADR-0042; the whole frame read about +1.5 ms on the RTX and looked plastic up
close). **What it takes:** the gradient as the shading normal on rows a per-material style word
marks (render side), not on rock; cost a share of that 1.5 ms (a guess). **Ripe:** Plan 0122's
trees are on main; a window trial.

### Colour from a picture, one colour per voxel by world position (Archreon, 2026-12-01)

A material row names a small tileable image and the voxel's colour is its pixel at the voxel's
world position (by face axis), so neighbouring cubes join without a seam: bark, stone and soil
read as material. Not the image-on-faces the owner refused on 2026-11-27 (no sub-voxel picture,
nothing to sparkle). A fourth colour layer after Plan 0112's three; Archreon's props share one
palette of at most 112 colours, k-means in Oklab. **Ripe:** Plan 0112 closed; a Rich-form trial
on the castle's stone and the trees' bark.

### Giant mushrooms: a fungal region kind (owner, 2026-12-02)

After Plan 0122's window: "it would be nice to see giant mushrooms" (tall stalks, broad caps, a
landmark at a distance). Content over Plan 0122's grower, no new mechanism: a `Revolved`
envelope with a thin stalk and a wide low cap, a gill-coloured underside row, optional emissive
spots (bloom picks them up at night), shrubs to giants of 20 to 40 m, a sixth region kind through
`PlantSurface::mix` (ADR-0101) on a spore-dusted soil, rare. **Ripe:** Plan 0122 closed; a short
content plan; the giants' far copies follow the loading reading of 2026-12-02.

### Models over 16 parts, and one model attached to another's part (GitHub issue #1, 2026-12-09)

An outside evaluator's rigs (characters, vehicles) run past `MAX_PARTS` 16 with independent
parts, and asked for models combined in a hierarchy with consistent transforms, picking and
animation. The 16 is ADR-0050's choice: a leaf of the entity tree lists its parts and a ray
that enters the entity's box tests each in turn (`entity.wgsl`), so the cost a pixel grows with
the parts. The firmer limits are the pool's 512 instances (the hit record's slot bits), 64
entities, a 64-voxel part edge; the parent index is a byte. Two pieces: cull a part by its own
box inside a leaf (then raise the cap), and a socket (an entity posed from another's part).
Replied that lighting, the far field and long-distance stability come first; waiting on their
numbers (parts a rig, depth, rigs on screen).
Their numbers (2026-12-11): about 24 parts a rig now, 32 later (vehicles), shallow hierarchies,
sockets for reusable clothing, equipment and vehicle components; rigs on screen unknown. Replied
with the leaning, not a decision: a socketed model is its own entity (one of the 64 slots, its
parts in the 512 instances, not in the parent's 16) whose root is posed from the parent's part
each tick; the cap of 32 needs per-part culling first, sockets do not.

### The far field's end fades into the haze (owner, window 0033k, 2026-12-09)

From altitude the far field's limit (about 1 km, Plan 0033) reads as a hard edge with the dark
sky under the horizon past it. The owner: fade to haze, in a later plan. Candidates: the aerial
perspective's density raised toward the far limit, or a fourth level reaching further.
Still: `owner-stills/plan-0033/0033k-high-view.png` in the live archive.

### The far land after a jump: an order narrowed to the frame (owner, Plan 0139 answer 11, 2026-12-13)

After a 2 km jump the coarsest level fills the frame loop's whole cone, with its 10 degree turn
margin (about 14 600 chunks where the frame holds 7 900), in 2.9 s on a quiet RTX against
Plan 0139's 3 s bar, and 3.3 to 4.9 s loaded. The workers serve the classes strictly in order
(`Queue::take`, svet-world `stream/workers.rs`); the mirror is not on the path. Candidates: the
frame's own cone first after a jump, the margin after it (a public order in `svet-world`); or a
cheaper coarse path. Readings: `docs/plans/logs/0139.md`, Phase 6.

### The full tier's queue in view order (owner, Plan 0139 answer 12, 2026-12-13)

After a jump every level in view lands in 26 s quiet and 35 to 41 s loaded against Plan 0139's
25 s; two thirds of it is the full tier's 15 900 chunks, served without regard to the view
(main's own cost, 19 to 29 s after the same jump). A view order for the full tier's queue, as
Plan 0139 gave the coarse levels', is a plan after Plan 0141. Readings: `docs/plans/logs/0139.md`,
Phase 6.

### Mid-distance far cells read as cubes on the plateau after the fill (owner, window 0139a, 2026-12-13)

After the 2 km jump and the fast flight, the plateau's middle distance shows single far cells
as cubes: "a bit of cubes is seen far away ... acceptable if not an easy fix". Still:
`owner-stills/plan-0139/0139a-far-cubes.png` in the live archive, taken about 140 s after the
jump, in or after the flight. Read from the code, not measured: level `k` takes over at
`(r - 2) x 64 x 2^(k-1)` voxels (`svet-world` `stream/clip.rs`, `r_full` 16 at Floor, `r_clip`
22), so 20 cm cells from about 90 m, 40 cm from 256 m and 80 cm from 512 m. At the window's
1.1 mrad a pixel (70 degrees over 1098 rows) a 20 cm cell past 90 m is under 2 pixels and
cannot read as a cube; the cubes are 40 cm or 80 cm cells. Where level 1 has not landed behind
the flight, level 3's 80 cm cells stand in from the full tier's edge (ADR-0116), the likelier
reading; once every level is whole, level 2's 40 cm cells past 256 m. **What it takes:** first
a still at the same pose with every level whole and the far levels coloured, to tell the two
apart; then, for the stand-in, Plan 0141's order work, for level 2, a smoother far surface
(the far normal's filter, or a finer level 2), each the owner's to pick by eye.

### Plan 0137's merge costs gpu:hit +0.2 ms from 300 m up (RTX, Floor), unattributed (orchestrator, Plan 0141 Phase 3, 2026-12-14)

From 300 m over the ruins' pose (z 3842.0), `gpu:hit` settled reads 0.906 to 0.920 ms after
the merge of main (Plan 0137) into plan-0141, against 0.699 to 0.718 before it: three pairs,
and no other GPU scope moves more than 0.04 ms. Plan 0141's Phase 5 alone reads level. At the
owner's pose the move is about +0.14 ms, read in a frame that also ran the light queue.
Plan 0142 removed the surface cells and made the far copies porous at every level; at its tip
`hit` reads 1.03 of main at the forest's vista (RTX, Floor) and 1.00 at the ruins' run1.
**What it takes:** a pair of main against Plan 0142's merge at this pose, then the hit pass's
added work named by `profile-top`. Pick it up before the next budget
pass on `hit`. Readings: `docs/plans/logs/0141.md`, Phase 3, the split from 300 m up.

### The hit pass keeps its far walk arm at night (Plan 0141's close review, 2026-12-14)

The frame takes the hit pass's `FAR_WALK` pipeline while `SunTerms::any_never_computed()`
holds, whatever the key light, as Plan 0141's amendment wrote it. With the key under the
horizon the sun term's queue computes no tile, so after a placement scrolls a slot the walk
arm stays on until sunrise, though the walk answers 1 at once there. Its price is the arm's
registers: 0.06 to 0.08 ms of `gpu:hit` on the RTX at the owner's pose (Plan 0141 Phase 2's
first pair, `docs/plans/logs/0141.md`). **The fix:** take the walk arm only while the key is
up and a slot is never computed, with `the_walk_flag_holds_while_a_slot_is_never_computed`
reading the key's half. **When:** the next plan that touches the sun term or the hit pass.

### The distant land as a cubemap from a grid-snapped origin (owner, 2026-12-13)

From "Texel Splatting" (D. Ebert, arXiv 2603.14587, MIT code at github.com/dylanebert/texel-splatting):
capture the scene into a cubemap from an origin snapped to a world grid, shade per texel, redraw only
when the camera crosses a cell, Bayer-dither crossfade old to new cell. Texels tie to directions, so
turning cannot shimmer. For us only past the far field's levels (kilometres out), where in-cell
parallax and disocclusion are small: a shimmer-free backdrop and a cheap stand-in while the far field
fills. Not the pixel-art look, not near the camera, no moving entities (the paper's own limits). It is
a second far path beside ADR-0112's column store. Pick up only if Plans 0137 and 0139's windows leave
visible far shimmer or a slow fill.

### An endless crystal cave: many coloured lights as a demo and a stress reading (owner, 2026-12-13)

From MKL's "Crystal Cave Flythrough" (a voxel engine's stress test: a cave lit by many glowing
crystals in many hues). Our pieces exist apart: `--source cave` streams without end but grows
only the orange ore veins (`--ore-kinds`); the showcase's crystal clusters take seven glowing rows
(crystal, amethyst, ember, jade, citrine, rose, sapphire) but sit in a bounded 72 m hall. Every
emissive voxel is a light through the baked store and the near-emitter table, so no light cap
stands in the way. **What it takes:** scatter the showcase's clusters in all seven hues through
the streamed cave at a density the eye reads as "many lights", plus a camera path down it; read
the bake queue's drain and the frame under that emitter count against `docs/nfr.md`. A scene,
not a knob. **Ripe:** after the batch's pause; a candidate video subject.

### Prefabs shared across placements, not copied

`svet_world::StampedSource` keeps a rotated copy for every placement (a forest of 3 850 trees
would hold 3 850 copies, 1 to 2 GB estimated, not measured), and `World::stamp` copies a prefab
past residency into a fresh `Arc` and materialises its rotation once more (Plan 0083's close).
**What it takes:** placements reference a shared prefab and an orientation (an `Arc` and a
rotation); `stamp` over the `Arc`. **Ripe:** its condition (before Plan 0116's scatter) has
passed; read first whether the scatter already shares (`ForestSource` does).

### Depth of field and motion blur, as a photo and trailer mode (owner, 2026-11-29)

From iolite's video. ADR-0076 and "stable image first" rule out blur in play, so these are render
settings off in every profile, on for a photo mode and camera-path renders (trailers, the
README's images): depth of field from the depth target (focus and aperture as settings), motion
blur from the motion vectors FSR 2 reads. **Ripe:** bloom is done; not in the first showcase
plan (owner, 2026-12-16): pick up after it, or when the owner asks for a trailer.

## Taken by open plans and ADRs

- **The grown woods' light on load** and **the ruins' far shading while loading** (owner,
  windows 0142b and 0142a, 2026-12-14):
  [Plan 0145](plans/0145-stable-light-while-the-world-loads.md) with ADR-0118 and ADR-0119
  (drafts, 2026-12-15), from
  [the light-on-load spike](reviews/2026-12-15-light-on-load-spike.md). Stills:
  `owner-stills/plan-0142/0142a-img22.png` and `0142b-img23.png` to `img28.png`, and the
  spike's in `owner-stills/spike-light-on-load/`, in the live archive.
- **Tall grass, wind and variety; Finer than 10 cm where it shows; Plan 0115's rich forms
  `Leaf` and `Hang`; the wind of "Methods worth copying"; grass per region**:
  [Plan 0127](plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md)
  (approved, 2026-12-03).
- **The target look (overgrown ruins in canyons)** and **vegetation in the far field**: ADR-0090,
  Plans 0115 and 0116 (approved; 0112, 0113 and 0114 closed).
- **Shimmering dark streaks on distant sunlit walls** (owner, Plan 0134's window, 2026-12-05):
  the shading normal alternating between faces at pixel scale, sampled anew under FSR 2's
  jitter, not the far key horizon. Plan 0033's brief 11b, which adds the pose (ruins, seed 1,
  `--eye 1525.3,-567.2,-88.6,190,-8`, High, scale 1), the window's level-0 hits and a moving
  camera; the readings are [`logs/0134.md`](plans/logs/0134.md), "Phase 3 window verdict and
  reading".
- **A dark soft-edged patch on cave_mouth's lit wall** (orchestrator, 2026-12-07): the soak golden
  `cave_mouth.png` re-blessed in chore-soak-fails (fec9b52f) shows the wall Plan 0134 now lights
  with a dark rectangle on it, probably the column map's coarse horizon shadow; still in
  `~/Work/svet-live-archive/chore-soak-fails/stills/`. Owner, 2026-12-07: judged with 0134's
  pending wall verdict, in the next window on outdoor light.
- **Weather thickens the haze**: Plan 0036's Decision, the weather haze (amended 2026-12-02).
- **Plan 0034's reflected sun** and **ripple rings and wakes**: Plan 0034's Phases 3 and 4 (amended 2026-12-02).
- **The view distance shown in metres**: Plan 0073's field table (its Phase 1; the menu of its
  Phase 3 was withdrawn 2026-12-11), drawn by the editor's inspector.
- **Chunk-scale world dynamics**:
  [ADR-0094](adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)
  (proposed); its plan after M10, the owner's word.
- **Collapse as bodies**, with **felling and loose pieces** (the owner's answers of 2026-12-02 are
  a dated note in the ADR):
  [ADR-0098](adrs/0098-collapse-is-rigid-bodies-in-fixed-point-detached-by-the-flood-fractured-by-seed-and-settled-back-into-voxels.md)
  (proposed); its plan after M10, beside ADR-0094's.

## Look and light

### Level-1 sun term clamps tall trunk heights to 30 voxels (`STORE_AREA_MAX`) (Plan 0145 Phase 7, 2026-12-17)

In Plan 0145's live window on grown woods (`~/Work/svet-live-archive/owner-stills/plan-0145/0145-trunk-dist-1-far.jpg`
to `0145-trunk-dist-3-near.jpg`), a giant redwood trunk stays sunlit at level 1 and switches
top-to-bottom to shaded across the level-0/level-1 dissolve seam at `switch_t[0] = 864`. `store_pack`
(`sun_term.wgsl:91, 162`) packs a cell's wall height into 4 bits (`STORE_AREA_MAX = 15` cells, at
most 30 voxels at level 1), and `store_frac` (`sun_term.wgsl:281`) clamps `z` into `[t.top - h + r,
t.top - r]`, so a 300-voxel trunk reads its top 30 sunlit voxels (plus the `k = 0` up-class mix),
whereas level 0 reads unclamped `p.z` under its crown (`store_line_frac`, `sun_term.wgsl:289-295`).
**What it takes:** stop clamping below `t.top - h` (reading shaded below the wall's base) or widen
the wall-height encoding. **Pick up:** when touching ADR-0112 far-to-near sun matching or grown
giant trees.

### Far-field cliffs past `r_full` read 1.0 sky visibility (no local AO or canyon horizon) (Plan 0145 Phase 7, 2026-12-17)

In Plan 0145's live window on ruins (`~/Work/svet-live-archive/owner-stills/plan-0145/0145-ruins-1-far-seam.jpg`,
`0145-ruins-2-near-contrast.jpg`), far cliffs show a sharp contrast seam against baked near cliffs
(matching Plan 0142 Phase 5's far sky error reading below: `0.081` against `0.0055` near). Past
`switch_t[0] = 864`, `reads_store(rec)` (`hitrec.wgsl:258-261`) is false; `sky_ray`
(`light.wgsl:169-196`) only marches the near mirror window (`walk.wgsl:794-803` misses immediately
outside `r_full`), and `above_column` (`walk.wgsl:67-82`) clamps `p.xy` to the near window's edge,
returning `1.0` sky visibility (zero alcove AO, zero opposite-canyon-wall blocking) for every far
cliff above that edge. **What it takes:** walking clip levels in `sky_ray` or baking coarse sky
visibility per clip column or cell. **Pick up:** with the next far-field lighting plan.

### An absent column shows its neighbours' faces through the hole before it lands (Plan 0145 Phase 1, 2026-12-16)

In Plan 0145's landing rig (`apps/flythrough/tests/gpu_load_light.rs`), before a chunk column
inside level 1's start lands, its pixels hit level-0 faces outside the column's box: their
direct light reads 0.45 of the landed value. A claim about the hit pass and the stand-ins'
cover, not the sun term, so not in Plan 0145 (taken on the architect's recommendation,
orchestrator, 2026-12-16). Readings: `docs/plans/logs/0145.md`, run 4. **Pick up:** if a window
through a load shows a dark hole where a column is still absent. **Evidence (Plan 0145 Phase 7,
2026-12-17):** triggered during fast ruins flight
(`~/Work/svet-live-archive/owner-stills/plan-0145/0145-ruins-3-far-cliffs.jpg`,
`0145-ruins-4-moving-holes.jpg`; `sync` deferred 375 to 751 near chunks): absent level-0 chunks
inside `switch_t[0]` are skipped as air (`walk.wgsl:511-512`) while `far_raster.wgsl:177-186`
discards `k == 1` inside `switch_t[0]`, exposing flat 64-voxel internal rock cross-sections
(including below `rock_floor` grey `stone`) and floating canyon rims over sky holes until those near
chunks land; pairs with view-ordered `Tier::Full` streaming and letting level 1 stand in for absent
level-0 chunks.

### The far's shimmer under the jitter has no mechanism's owner (architect, Plan 0136 Phase 3, 2026-12-12)

With the lighting at full resolution the far (past level 1's start) changes 1.96 % of its pixels a
frame at rest in the ruins against the near's 0.61, and its out-of-range share is 3.0 times the
near's at rest and 2.1 on a pan (Plan 0136's log, "Phase 3" and "Phase 3 re-read"). The key is a
mean at rest; the albedo and the shading normal at the jittered hit have none ahead of FSR 2, and
in motion the key is the store's value at the jittered hit. Plans 0136 and 0137 both leave
ADR-0112's read as it is. **What it takes:** Plan 0137's Phase 1 table for the far, by term.
**Pick up:** when that table names the term. In Plan 0136's window (2026-12-12) the owner saw no
shimmer and no dots at High, so nothing but the reading asks for it.
**The table, Plan 0142 Phase 5 (2026-12-15):** at Plan 0142's tip, equal to main's, the ratio
reads 3.46 at rest and 1.93 on run1's pan (the near 0.013 and 0.144 %, as in Plan 0136; the
far at rest 0.045 against 0.039 then). At rest against the 64-frame reference the far's excess
is the **sky** term (0.081 against 0.0148 for near under 2 px and 0.0055 for near 2 to 8 px),
then **albedo** (0.033 against 0.019: sub-pixel far coverage under the jitter); its key and
normals sit under the near's (Plan 0142's log, "Done-when 8"). The owner took Plan 0142's
answer: the ratio is a reading, the bar "each class at most main's". A mechanism starts from
the far hit's sky pair.

### A fallback's mean can take a store pixel's light (architect, 2026-12-07)

Plan 0033 brief 11h's code reading: the temporal pass sums the reprojected taps' accumulated
parts with no test of what kind of pixel wrote them, and a fallback holds its mean from
`FALLBACK_CAP` frames. Brief 11h removes the mean at far records, where the owner saw the wash.
Left: a field surface, a translucent hit or an entity whose history comes from a store face
beside it (the moments' w tells the kind). No reading attributes a defect to it. **What it
takes:** the accumulated target read at such a border after a pan. **Pick up:** if a held tint
shows beside an entity. Plan 0133 (closed 2026-12-13) removed the field surface and kept the
history at the far rest alone, so the border left is an entity's.

### A narrow far-normal band stalls the bake queue (architect, 2026-12-06)

Plan 0033 brief 11g's A-1 runs: `--far-normal 0,0.01` put every in-view chunk in the queue's near
band (`bake/queue/tiers.rs` takes its bands from the far normal's), and no job opened after the
pre-roll for 320 frames (`waiting reach 16`, 965 chunks in view waiting;
`docs/plans/logs/0033.md`, "A-1 re-read"). Not read: whether the knob off (`0,0`, the library's
default look) does the same past the light reach, and whether the queue's bands should hang on a
look knob at all. Pick up with the next plan that touches the queue's tiers, or at once if a
consumer runs the face look outdoors.

### Other worlds' skies: the Moon, Mars, Titan, inside Saturn's clouds (owner, 2026-12-06)

"What if I want another planet with a different atmosphere, the clouds of Saturn or the Moon?"
`svet_render::sky::Atmosphere` already takes a planet's radius, shell, Rayleigh, Mie (per
channel, absorbing), ozone, albedo and the sun's size and illuminance: an airless Moon, Mars'
dust or Titan's orange haze are parameter sets from measured values. Missing: a preset file per
world (the `.rig` grammar), stars and the sky bodies by day under a thin sky (Plan 0037), a
second sun, rings and their shadow, several cloud decks and no ground (a gas giant; the owner
sees it with huge storms, constant lightning lighting the clouds from inside, and tornadoes as
vortex volumes in the cloud march). **When:**
after the clouds' plans and the night sky's; the presets first, as data, nature-first and cheap (LUT-only).

### The haze too heavy and too near; humidity as its driver (owner, 2026-12-06)

After Plan 0033's window: "our haze is too heavy, and it should start a bit later"; "maybe we
should simulate humidity". The pick (`HAZE_PEAK` 1000 times physical Mie at a low sun, Plan 0035
brief 5a-w) is about 4.4 extinction a km, a Koschmieder visibility near 0.9 km: fog by the WMO's
line, 35 % of contrast gone at 100 m. It was chosen when the view ended near 32 m. **What it
would take:** first a stills sheet of the peak at 1000, 300, 100 and 30 on the low-sun hills and
the canyon for the owner's eye (a flag, a small chore); then humidity as the haze's driver
(relative humidity over the day, the aerosol's growth with it, a boundary-layer top the haze
stays under, dawn pooling in valleys), placed in the weather's haze state or the clouds' first
plan (Plan 0035 closed on its haze half, 2026-12-15). **When:** the humidity model at the
draft of the clouds' first plan or of the weather's redraft, whichever comes first. **Done
2026-12-06:** the sheet (`--aerial N` takes the peak); the owner picked x300 ("stunning"), now
`HAZE_PEAK`, a visibility near 3 km. Humidity as the driver stays open.

### A provisional sky glows in a closed hall (owner, 2026-12-04)

Plan 0124's window, run 9: the castle nave in the closed cave hall under `--sky on` glowed
pale blue for up to 90 s. With the column wait off, a chunk bakes before the hall's roof is
mirrored and its sky rays read open (`docs/plans/logs/0124.md`, "Runs 9 and 10 read headless"
and "The amendment after the window"). Plan 0124 Phase 6b drops the catch-ups that change
nothing and bakes the rest first in view; the glow then lasts until the roof's tops arrive
(about 8 s, loaded). **What it takes:** a spike that reads which of three removes it at what
cost: tops seeded by the source for columns the mirror has not seen (ADR-0070's Alternative
G as a seed), a re-bake as each top arrives, the footprint's columns streamed upward first.
**Pick up** if the owner still sees the glow after Plan 0124 closes.

### A parent's sky mean mixes covered and open faces (Plan 0124 Phase 7, 2026-12-05)

A parent record (and a chunk's summary) is one mean by direction, so a roof's upper face and
the floor under it are one population: a covered face with no record read 0.50 to 1.0 against
a record of 0 (`gpu_no_record`'s boxes; `docs/plans/logs/0124.md`, "The amendment after Phase
7's stop"). Plan 0124 caps a covered face's value (`COVER_CAP`), which bounds the leak and
leaves a dim room until its bake. **What it takes:** two means per direction, covered and
open by the column top at the bake, read by the face's own cover: a record-format change with
an ADR. **Pick up** if the owner sees the dim room, or picks (C) at Plan 0124's question 2.

### A second of settling after a turn: FSR 2's history (owner, 2026-11-26)

After the 60-degree turn of clip `S` (Plan 0104's close): 22.05 levels mean change at outline
pixels with FSR 2 at 1.5 against 0.007 with no upscaler, every geometric edge alike; the
exposure's settle is a smaller part. **A plan reads first:** render scale 1 and 2, jitter phases
8 and 32, FSR 2's history reset at the turn against kept; then the owner's eye on a clip pair.
**Pick up:** when he names it again, or with the crowns' plan if it takes the upscaler's inputs.

### The exposure at a pit's mouth, and how dug interiors should look (owner, 2026-11-20, 2026-11-27)

Looking down a pit he had dug (forest, 15:00): "exposure is too bright on beginning of tunnel",
the upper walls light blue-grey around a black bottom (screenshot
`live/owner-notes/2026-11-27-pit-mouth-exposure.png`, main checkout). Earlier (window 94a) a
small hole read lit: the record is right for its 8-voxel brick, but the bowl's own faces see
less (0.718 against 0.473). His call: a dug interior should read darker than the true aperture.
Candidates: metering on a mostly dark frame, the walls' bounce folded into the floor's record, an
occlusion term at concave faces. **Pick up:** a look plan that reads the two scenes first.
**2026-12-04:** the eye now compensates half (ADR-0033's amendment; "Auto exposure moves too
hard" closed there; the limits left the tree with Plan 0133, closed 2026-12-13); the owner
re-reads the pit mouth under it before any look plan.

### A black band between the forest canopy and the sky, seen from 20 m up (2026-11-26)

Plan 0093's hero candidate 9 (20 m above the forest at sunset, lamp off; command in
`docs/plans/logs/0093.md`): a black band across the width between canopy top and sky. Unread:
the residency's edge, the far normal's band, the fog's lower bound, the sky's horizon term.
**What it takes:** the still, the same pose at noon and with `--far-normal` off, a strip across
the band. **Pick up:** with Plan 0033's render half. **2026-12-05:** the owner saw a black band
below the horizon over the ruins' carved canyon too (Plan 0123's second canyon window, its
readings log); read both scenes in the same strip. Plan 0033 Phase 12 saves its stills and
Phase 13's window looks at it with the far field off and under each arm. **2026-12-06:** the
window gave it no verdict (the overlook: "no significant difference" between the settings);
still open, with Plan 0033's Phase 9.

### Dotted rows and moire on near slopes under a low sun (owner's window, 2026-12-06)

Plan 0033's Phase 13 window, run 6: the outdoor forest pose at `--sun 10,270`, sparse trees, the
far field's raster, lighting at full resolution, fly at x -41.7 y -5513.1 z 725.8. The near
slopes in the lower right show dotted rows and a moire
(`live/verdicts/forest-lowsun-lighting-full-noshimmer.png` in the plan's worktree; the session's
notes in `docs/plans/logs/0033.md`, "Phase 13"). Logged, not judged, and no plan reads it: it is
near-field (level 0), so neither Plan 0033's brief 11e (the far band) nor Plan 0134 (the far key
horizon on stepped walls) covers it. Unread: the key light's source on a grazing slope, the
near far normal's band, the speckle. **What it takes:** the pose headless at half and full
lighting, a term split of the slope (the strip tool). **Pick up:** when the owner names it in a
window again, or with Plan 0033's Phase 9.

### Rings of dark dots on grass slopes (window 0133, 2026-12-12)

Seen in both of the owner's stills of window 0133
(`~/Work/svet-live-archive/owner-stills/plan-0133/owner-11-no-spider-shadow.png` and
`owner-12-tree-shadow-on-spider.png`): arcs and rings of dark dots and short streaks on the lit
grass slopes, following the terrain's contour steps and the edges of the trees' shadows. On main:
the base's headless still at the lane's pose is byte-identical to Plan 0133's
(`docs/plans/logs/0133.md`, "The spiders' sun shadow"), at `--time 15:00`, so not only under a
low sun. Likely the same fault as "Dotted rows and moire on near slopes under a low sun" above
(near field, level 0), not attributed: the column horizon read at a contour step's riser, the
far normal's band, a cover source. **What it takes:** that entry's reading (the pose headless,
a term split of the slope with the strip tool), at this pose too. **Pick up:** with that entry;
the two close together.

### A mip by majority can drop a roof one or two voxels thick

Raised 2026-11-22, untested: at LOD 1 the mip's majority rule may remove a 1 to 2 voxel roof (the
tunnel at x 266 to 290) and let the sun into an enclosed place at a distance. Any far geometry
read from a coarser mip (far hits, visibility) wants "any solid" coverage, not the majority.
**What it takes:** a CPU test of the mip of a one-voxel slab over air, and a reading of the far
shadow under it. **Pick up:** with Plan 0033's render half, which reads coarser mips for far hits.
### Mip exposure at a chunk face: a surface on the face between two chunks downsamples to the material below (Plan 0113 Phase 4, 2026-12-01)

The `Half` downsample reads exposure inside its own chunk, so a voxel whose air neighbour sits
in the next chunk is not exposed; a cell whose exposed children all lie on that face falls back
to the all-children majority (ties to the lower id). On terrain, a thin surface material (moss,
snow, sand over stone) vanishes from the mips on every chunk-face layer, a band every 6.4 m of
height at distance. Plan 0113's decorated slab at `z = 64` read 0 moss cells against 4096 on
the coarse grid. Fix in the mips (read the neighbour chunk's face, or the coarse grid's
exposure); measure the on-screen band first.

### The fired lights' grain: the list lights' visibility on a running mean

Parked 2026-11-18 (Plan 0086 Phase 22, "when I shoot light, walls becoming grainy"; Phase 16 read
it as the list lights', not the sky's: five lights fired, the lit patch's p99 change 25 to 28
levels in flight and 5 to 6 at rest, the same with the sky off). In flight the list changes every
frame and `LIGHTING_LIGHTS_CHANGED` takes the direct part's sample as it is. **What it takes:** the
list lights' shadow visibility on a running mean of its own, reprojected and reset where the light
moves; a running mean is a screen history, which ADR-0082 took out of the default pass, so the
mechanism is chosen again under that ADR after the grain is read under today's defaults. **Pick
up** when a consumer fires lights at walls in the dark, or the owner calls the grain.

### A `Uniform` emitter brick gives no light samples

Noted 2026-11-13: `note_lights` scans `Full` bricks only, so a brick made entirely of one emissive
material contributes no light samples, even on its faces toward air. Not seen on screen. A look
check: a solid emissive block of 8 or more voxels a side in the cave beside a hollow one.

### Darker scenes, and light intensity varied by seed (2026-11-15)

The owner: "we should make lights darker, or random in darkness as well". The cave's ore is
Plan 0126's; left here is a seeded per-light intensity spread in the other test scenes (the
scale over the table is ADR-0045, the per-light intensity ADR-0044). **Pick up:** after Plan
0126's window, and after the Windows brightness entry (Tooling) is explained.

### Light shafts inside structures and through haze (owner, 2026-11-20)

Inside the castle's keep: "it would be nice in the future rays of light inside such
structures"; outdoors, the micro voxel landscapes video shows faint shafts between trunks (its
trait 4). A low-resolution in-scattering march along the view ray that samples the key light's
shadow, stable while it converges. No plan carries it (Plan 0035 lists shafts out of scope).
**Pick up:** as an arm of the clouds' first plan (Plan 0035 closed on its haze half,
2026-12-15), or with the castle's root light fixes.
2026-12-06, the same gap outdoors: with the sun behind a canyon wall the haze's sun glow shows
over the wall as if the rock were not there, because the haze's in-scattering takes no shadow
(the owner's still: plan-0033 `live/verdicts/sun-glow-through-mountain.png`). The shadowed
march above fixes both; nature-first and costed per profile.
2026-12-08, seen again at the castle's approach at 08:00: the sun's glow shows through the
fortress's towers and curtain wall (`~/Work/svet-live-archive/owner-stills/plan-0120/
0120-haze-glow-through-wall.png`), and inside the church: the nave fills with a sunlit glow
under a closed roof (`0120-haze-glow-inside-church.png`). Second owner report, so it is owed a
plan, not a pick-up.

### Smoke and valley fog: a game-writable local media volume (wanted, owner 2026-12-02)

"We will definitely need smoke and valley fog." An engine mechanism to design: a coarse density
grid near the camera (and/or per region) that a consumer writes (smoke, steam, a fog bank), plus
a valley-fog source by height above ground and terrain hollows, sampled at the M8 slot of Plan
0035's `media` section and its shadow and sky reductions. The sky stays ADR-0030's. **What it
takes:** an ADR beside ADR-0030 (volume against shell; froxels, a world-space grid or a clipmap;
who writes it; cosmetic or replayed; the light through it; nothing in the bake). **Order:** after
the clouds' plans (Plan 0035's brief 5b, moved out at its close) and the weather's haze term. Long form (the owner
questions for the ADR, the risks) in the archive.

### Mirrors, lenses and a turning lighthouse (owner, 2026-12-03)

After Plan 0126's beacon window: "later we can do a real lighthouse, and for that we need a light
that has direction ... will we be able to make mirrors, lenses etc?" What exists: the frame's
light list (ADR-0044) already takes spot lights (`dir` and a cone), so a consumer can turn a
beam every frame today; what is missing is the beam seen in the air, which is "Light shafts"
above or the media volume below. Mirrors and lenses: the marcher has no reflected or refracted
ray for solid rows today (glass is transmission only, ADR-0047); Plan 0034 (water) brings a
reflected ray and refraction for liquids, and a mirror or lens row would generalise them to a
material property (a specular share and an index of refraction per row), each a second march
for the pixels that show one. **What it takes:** an ADR after Plan 0034 lands (one bounce or
more, the cost per pixel against `docs/nfr.md`, how the bake and the light store see them,
caustics out of scope). **Pick up:** after Plan 0034's reflection phases.

### Root light fixes after the castle's window: a plan's outline (owner, 2026-12-08)

Plan 0120's window: "architecture is great, the only problems are lighting", then "i don't
think we should address castle by settings, we should fix root problem instead". The castle
merges as built; the four findings are engine work (stills in
`~/Work/svet-live-archive/owner-stills/plan-0120/`, the words in `docs/plans/logs/0120.md`,
Phase 7). The recommended order, stable image first: (1) a spike at the owner's poses and
hours that splits the dawn blotches and the window smear into their sources and reads the
castle's glass as ADR-0047 rows; (2) the haze's in-scatter shadowed ("Light shafts" above,
twice reported, its mechanism known); (3) the glass (next entry, an ADR); (4) the blotches'
fix the spike names. One plan or two (2 can ride the clouds' first plan) is the draft's call.
**Pick up:** first on the look track, with the light-on-load spike of "Next up" (owner,
2026-12-15; was: right after Plan 0033 closes).

### Glass lit by the sky behind it, not self-lit (owner, 2026-12-08)

"At sunset the castle is very bright", from the windows and not from light inside; "the glass
doesn't look like glass, more like a coloured panel" (`0120-dusk-glass-glow-outside.png`,
`0120-dusk-glass-lit-vault.png`, `0120-glass-flat-panel-outside.png`). The castle's glass is
opaque emitting rows, constant against an exposure that moves about 100 times over the day.
Wanted, from nature: a pane as bright as the daylight it passes, dark from outside, with a
little of the sky on it, and its colour on the floor. ADR-0047's translucent rows already
filter what is behind them and pass the light rays whole, so the spike first reads the castle
with such rows. **What it takes:** an ADR beside ADR-0047: a per-channel transmittance on key,
sky and bake rays through translucent rows (the absorb walk carries a scalar one), the sky in
the pane's reflected share, perhaps diffusion. Rejected: an emission scaled by the sky's
level (it lights the room from no direction and still glows from outside). The plan re-blesses
Plan 0120's sun goldens and the README's castle. Takes Plan 0120's "coloured light" followup.

### Blotchy indirect light in a dim interior and on walls at dawn (owner, 2026-12-08)

"Strange light inside in the early morning": cloud-like blotches on the church's apse vault at
dawn (`0120-dawn-apse-blotchy-light.png`), and the same mottling on the sunless outside walls
(`0120-glass-flat-panel-outside.png`). The source is unread; guesses: the brick records' few
sky samples shown at a high exposure, or the half-resolution light's denoise. In the same
still the open apse tracery reads pure white beside the coloured glass: the sky at an interior
exposure, a matter for the exposure entries, not a glazing pick. **What it takes:** the
outline's spike (composite, direct, indirect and temporal read apart at the pose, still and
moving), then the fix it names.

### Smeared stripes over the church's side windows (owner, 2026-12-08)

In `0120-dawn-apse-blotchy-light.png` the nave's side windows carry diagonal smeared stripes
of the glass's colours along their reveals. Unread; guesses: the emitting glass's light on the
jambs stretched by the denoise or the upscaler's history at a grazing angle. It may leave when
the glass stops emitting. **What it takes:** read in the outline's spike with the glass both
ways; a fix only if it stays.

### Per-source indirect light (2026-10-22, reaffirmed 2026-11-04)

The owner wants bounce light only from some sources ("fire on a stick or fire in a dungeon"; the
headlamp and simple lights direct only). ADR-0043 shrank the probes to a lamp-bounce channel;
Plan 0058 built the per-light `BOUNCE` flag. Left: the per-emissive-material flag and the
channel's redesign. A cave mouth gets no bounced sun until this is taken. **Pick up:** when the
first consumer's torches need bounce, or the owner asks.

### More than sixteen lights: a world-space light grid (2026-11-10)

ADR-0044 shades sixteen list lights, each pixel looping over all; 64 glowing creatures meet the
cap first. A grid of cells around the camera (a guess: 16-voxel cells, 64 a side) holding a bit
mask of the lights in reach; world space, because the bounce channel and the change mask need it
off-pixel. The cheaper first step: the engine picks the sixteen that matter most, with
hysteresis. Cost per light in reach: 0.17 ms RTX, 1.54 ms RENOIR (Plan 0058). **Pick up:** when
a scene wants more than sixteen; an ADR amending ADR-0044.

### Flowing water on screen: a flow field, flow-aligned waves, a river's slope (2026-12-02)

From the micro voxel rivers review (water 2 and 3): ripples stretched along the flow, a surface
tilted downhill, boats drifting. **What it takes:** a flow vector per liquid surface column,
supplied by the source and carried by the mirror; the wave normal stretched along it and tilted
by the gradient; risers shaded as surface; the same vector read by floating bodies. **Owner,
2026-12-02:** a followup plan after Plan 0034's Phase 9 window; the river's generation stays the
consumer's ("Rivers and lakes by drainage", World).

### Moving water drawn through a cosmetic GPU height field over the liquid voxels (2026-12-02)

From the GPU water review: a render-side skin (a virtual-pipe height field in a window around
the camera, stepped by the game's ticks, relaxing toward the mirror's liquid voxels and clamped
within one voxel of them) that drives the normal, a slab silhouette at Rich, foam and the flow
vector; it never writes a voxel. Rejected: GPU simulation as the truth, a rasterised mesh.
**Owner, 2026-12-02:** stays here; its ADR is drafted alongside ADR-0094's plan after M10. Long
form (the frames pass, the scenes for its readings) in the archive.

### A trunk under its own crown gets no sun once settled (owner, 2026-12-15)

At rest, with every record landed, a grown giant's trunk reads (25,23,23) near and (46,47,47)
as a level-1 record: no sun at all, because the key's far visibility is the column horizon
(`key far column`, `key cover off`, the defaults) and a column under a crown top is shadowed
whole, however porous the crown
([the light-on-load spike](reviews/2026-12-15-light-on-load-spike.md), owner question 1).
The owner: not part of Plan 0145, which is the load only; its own look question. Candidates,
unread: a cover source under a canopy (ADR-0084's setting, off), a porosity per column cell
in the sun term, the baked key ray where a record holds one. **Pick up:** a look plan on the
woods' light at rest, with a still under the crown at noon and at a low sun first. Stills:
`owner-stills/spike-light-on-load/sizes-trunk-f00001-00080-00160-01499.png` in the live
archive.

### A lit strip in a shadow and a dark band on the ruins' lake, at rest (owner, 2026-12-15)

Over the ruins' first lake (`--source ruins --seed 1 --eye 1448,1000,-400,90,-33`) a lit strip
inside a shadow and a dark band on the water run along the sun's azimuth, the shape of the
owner's still `owner-stills/plan-0142/0142a-img22.png`. Not the load's: a run with every level
whole before frame 0 (`--settle-far`) shows both, 0.7 % mean difference from the settled
frame of a loading run (`owner-stills/spike-light-on-load/ruins-lakepose-settledfar-f00119.png`
and `ruins-lakepose-f01499.png`;
[the spike](reviews/2026-12-15-light-on-load-spike.md), cause 4 iii). A fault of the sun term
at rest, outside Plan 0145. **What it takes:** a reading of which tile, layer and class the
strip's and the band's pixels read (`lit_read`, `store_own_visibility`), at that pose,
settled. **Pick up:** its own small plan in the look queue, or the water plan if the band
turns out to be the lake's.

### Frame 0 of a headless run is white (2026-12-15)

Every headless run's first frame reads a mean of 251 of 255: the exposure starts at 1.0
(`crates/svet-render/src/exposure.rs`). Not checked in a window
([the light-on-load spike](reviews/2026-12-15-light-on-load-spike.md), section 1).
**What it takes:** one look at a window's first frame; if it shows, the exposure starts from
the scene's first metered value.

### The sun walk's levers not taken, and the light pass's cost with entities (Plan 0140, 2026-12-13)

Plan 0140's Phase 2 read the entity-only sun walk over its guess; its Phase 4 takes the
first-hit exit only (the lane's two days). Left, with the readings in `docs/plans/logs/0140.md`:
- **The horizon skip:** no walk where `key_horizon_at` already reads 0. Saves in shade, nothing
  on open ground; at the half tier the light pass and the temporal pass can disagree along a
  shadow's edge, so it needs a reading of the pixels that change.
- **A length cap on the walk:** unread whether the cost follows the ray's length past the root
  box; it cuts long shadows at a low sun, the owner's to judge.
- **The first-hit exit for the other `.found`-only callers** (the list lights' shadow rays,
  `sky_shadowed`): it changes which pixels `entity_fresh` marks.
- **The default light pass with entities drawn:** 0.08 ms with none, 1.3 to 1.4 ms at 4
  spiders, 2.6 to 2.9 ms with the part cap full, straight down from 14 m, RTX, Floor, before
  any walk. Not attributed. **What it takes:** a `profile-top.mjs --against` diff of the two
  dumps and the entity hit's own rays counted.

**Pick up:** the next entities plan that reads the light pass, or a RENOIR reading at Portable
that names the walk.

### A fresh hole's light lands a frame late in scene B (owner, 2026-12-15)

`flicker::a_fresh_hole_holds_its_value_until_its_light_lands` (soak) at the spawn pose: scene A
passes with the accepted ring (RING_AT 1.15 at D+0, 0.90 at D+1). Scene B's dig 5 lands at D+3
against the D+2 bound, and the ring reads white on 21.67 % of its pixels for 2 frames (black-32
2.93 %, white-16 0.28 %). This is a real flash. The owner kept the bar: the test stays red, and
the landing mechanism gets its own small plan (what dig 5 waits on in B; the soak chore's logs
hold the readings). **Pick up:** that plan, next in the look queue after Plan 0131 merges, since
0131 moves the landing fade into the light pass.

## Performance and the frame

### Lossless GPU shader, post and far-raster cuts, plus shader `NaN` guards (owner, 2026-12-17)

Unit D of [the deep code audit](reviews/2026-12-17-deep-audit.md) (sections 1.1, 1.2.1, 1.2.2 and
2.1, zero image change, no knob): `far_raster` sign-major face order (`3 * dir + axis`), Early-Z
(`no discard`) interior-ring pipeline sorted front-to-back and cached bind group/views;
`temporal.wgsl` sky `!rec.found` early-out, lazy `store_key_visibility` and `column_estimate`,
`Params` `StoreHead`, shared 2x2 store taps and lazy `near`/3x3 loads; `composite.wgsl`
view-precomputed `open_cam`, `FLAG_ANY_MARKS` and `rgba16float` HDR target; `mirror.wgsl`
multiply-high shard index once per brick; `fsr2` deletes dead `spd_tail`, hoists `lanczos2` `wx`
(-50M `sin()`/frame) and `rcas` exposure, and adds the 5 exposure/FSR 2 `NaN` guards; `atrous`
single `moments_pass_in` load + `var<workgroup>` tiling and `bloom_threshold` 20x20
`var<workgroup>` tiling + sampled `bloom_down`/`up`/`add`; `Store` 4 GiB cap, `[0,0]` resize clamp
and `GpuWorld` ID on `Frame`. **Pick up:** Wave 2, right after in-progress Plans 0116/0144/0145
and amended Plan 0143, before Plan 0146 and later feature plans.

### Mirror sync, light-range allocator and frame CPU stutter (owner, 2026-12-17)

Unit E of [the deep code audit](reviews/2026-12-17-deep-audit.md) (sections 1.2.3 and 1.3, no
knob): move `Residency` `Arc::make_mut` outside `world.store.write_lock()` and feed `(loaded,
evicted)` deltas to the bake thread; replace `PoolAlloc`'s O(N) `a.free` scans with per-page
free-slot bitsets (`[u64; 32]`) for O(1) `spare_in_page`/`release_page` and contiguous page
locality; give `sync_far` its own `SyncStats` stage, store 1-bit/cell clip masks for `far_sun`
instead of full bricks, drop `m.quads.clone()`, keep a persistent sorted `dirty_columns` queue,
stack-allocate `tile_mips`, and expose O(1) `GpuWorld::far_pending()`; move `lights.rs` to
quarter-step binned Best-Fit + 1D-contiguous victim eviction + cached `ChunkLights` slices;
coalesce post-submit `device.poll`, untimed `ComputePass`es and no-op `write_far_sun`/HUD writes.
**Pick up:** after Unit D on the Perf track.

### Portable on the baseline iGPU misses its 33.3 ms line while the view loads (RENOIR, 2026-12-16)

Plan 0131's post-merge RENOIR cell (main `5988e562`, outdoor, Portable 1280 x 720 from 640 x
360, `--sun 10,180`, quiet machine): wall p50 36.84 ms while in view waits (line 33.3; the
column read 24.0 forest and 28.4 hills at `cde2e966`, 2026-11-26), 32.99 ms over the whole
path, 2,052 of 4,283 frames over 33.3 ms. The GPU frame p50 is 27.7 ms; `gpu:temporal` 7.1 ms,
`gpu:far raster` 7.6 ms and `gpu:hit` 3.6 ms carry it. No base cell was read, so the landing
fade's share of `temporal` here is unknown (its RTX cost is 0.15 ms at rest). Readings:
`docs/plans/logs/0131.md`, "RENOIR, post-merge". **What it takes:** one RENOIR bisect cell per
merge since `cde2e966` that moved `temporal` or the far raster (Plans 0136, 0137, 0142, 0131),
in a night batch, then the perf plans (0143, 0144) read their RENOIR cells against this.
**Pick up:** the next night batch; Plan 0144's close names its RENOIR effect on the far raster.

### Release `overflow-checks` in the headless crates: one reading of its cost (owner, 2026-12-15)

[the weekly review of 2026-12-15](reviews/2026-12-15-weekly.md), finding 8, question 6 (b): the release profile sets no
`overflow-checks`, so an unchecked integer edge panics a dev build and wraps a release one.
The checked arithmetic at the wire, file and guest edge is `chore-decoders`' (question 6
(a)). **What it takes:** `overflow-checks = true` for `svet-world`, `svet-sim` and `svet-net`
in the release profile, read as ABBA pairs on the edit benches and on one fly-through run's
streaming and frame scopes; the owner picks from the ratio. **Pick up:** at the next timed
batch under the exclusive lock (it needs the GPU turn); until then no figure is claimed.

### The landing fade's code in the tap costs `gpu:temporal` 0.15 ms at rest (Plan 0131's close, 2026-12-15)

With the fade in the light pass (ADR-0108) `gpu:light` + `gpu:temporal` read +0.150 ms at a
still camera after settle and +0.225 ms at the outdoor run's end against main `51dc2fff` (RTX
3080 Laptop, Floor, 2560x1440, a loaded machine; `docs/plans/logs/0131.md`, the fix pass).
The head read is gated by the table word's `TABLE_FADING`; what is left is the fade's code in
the tap behind the flag (compiled out it read +0.085). The owner accepted it ("Accept +0.15
ms, ship"). **What it takes:** a second `temporal` pipeline (and `hit`'s glass read) with no
fade code, chosen a frame while no table word is flagged, or the branch hoisted over the whole
read; an interleaved still pair judges it. **Pick up:** with the next perf plan on the
`temporal` pass (the Denoise line of `docs/nfr.md` section 2 is missed outdoors).

### The hit pass with no far field reads over its 3.0 ms line outdoors on the RTX (2026-12-05)

Plan 0033's brief 0 read the hit pass with the far field off at 3.65 to 4.46 ms on the RTX 3080
Laptop at Floor 1920 x 1080 (vista, outside and forest, `5524ba0e`; `docs/plans/logs/0033.md`),
against section 2's "met" at 2.33 and 1.21 ms (`f8cbcb2d`, other poses). Not the far field's
cost: the near march holds it. It would take a re-read at the old poses and a profiler diff to
say whether the pass grew or the poses differ. Pick up at Plan 0129's close or Plan 0033's
brief 8b, whichever reads the hit pass first.
With the far field (Plan 0033's close, 2026-12-11): the horizon view's hit pass reads 1.16 to
1.37 times its control on the RTX, 3.22 to 3.34 ms (`e32d9012`, loaded). The far raster is 1.2
ms of it on the RTX and 6.1 ms on the RENOIR whatever the sun: vertex work on sub-pixel quads.
**The lever:** fewer quads past level 1, by merged coplanar faces or a later plan's
coarser stand-in.

### The far raster is half the RENOIR's march in the ruins at Portable (Plan 0139 Phase 1, 2026-12-13)

Main's far field, ruins at Portable (internal 853 x 480, two clip levels), the pose of Plan
0139's run 5: the GPU's march reads 29.15 ms a frame filled, `far raster` 14.11 ms of it and
`hit` 5.48 (`6a9242bf`; `docs/plans/logs/0139.md`, run 5), against the 6.1 ms the entry above
gives for the forest. The frame holds 29 to 32 ms against a 16.7 ms pace. Plan 0139 holds the
raster as a ratio to main and cuts none of it. **What it takes:** the entry above's lever
(fewer quads past level 1) read on this pose first: quads drawn a level, and the raster's time
against the count. Plan 0142's porous copies raise `far raster` 2.13 to 2.28 times at the forest's vista (both
adapters) and leave run1's level (its log, Phase 5). Plan 0144's facing direction runs
(`WHOLE_UNDER` 4096) and four indexed vertices a quad over a shared `u32` index buffer bring RTX
3080 Laptop (ROG GA503QS, Ryzen 9 5900HS, `c0d67757`, loaded: indicative) `gpu:far raster` at
1920 x 1080 to 1.958 ms at Floor forest (`gpu:hit` 0.797, GPU sum 6.71; 3 834 389, 805 154 and
856 262 quads drawn at levels 1 to 3; High forest 2.007, `hit` 2.282, GPU sum 13.56), 1.175 ms at
Floor hills (`hit` 1.447, GPU sum 6.77; 1 578 057, 820 355 and 865 202 quads) and 1.054 ms at
Floor ruins (`hit` 1.662, GPU sum 7.31; 1 149 871, 1 080 789 and 1 230 918 quads); the four
RENOIR Portable and Floor forest and ruins cells are queued in the night batch
(`docs/plans/logs/0144.md`, Phase 3). **Pick up:** with the plan that takes "A
range past 1 km", or the next budget pass on the far raster.

### The far field's column tiles are its sync's largest cost while filling (Plan 0139 Phase 6, 2026-12-13)

With the uniform chunks written free and no mesh on the render thread, `mirror sync: far columns` is the
largest self cost under `mirror sync: far field` while the far field fills in flight: 0.40 to 0.44 of it
(82 to 180 ms of 205 to 407 ms over 240 frames, RTX at Floor, the ruins), its p90 a sync 0.15 to 4.4 ms. A
fill writes 1.88 times the column tiles main's wrote (56 913 against 30 279), and 0.85 of the levels' sun-term
writes find the texel unchanged (`docs/plans/logs/0139.md`, Phases 4 and 6). **The fix:** one tile write a
column for a sync's arrivals, and no write where the column's content did not move. **When:** the next far-field
plan (Plan 0141's sun-cell phase, closed 2026-12-14, left these writes as they were).

### The start's wait for the far ground on a slow source (Plan 0139, owner answer 10, 2026-12-13)

A streamed start waits for the coarsest level's clip chunks in view (the stage `streaming the far ground`). On
the ruins that is 2.3 to 2.9 s for 11 079 chunks on the RTX at Floor: the coarse path's generation, then the
uploads (2.6 s over 78 syncs even with every chunk generated, each sync stopped by its bytes). The ruins'
first frame reads about 2.0 times main's and 2.7 times the far field off; the owner's line is 2.5 of main's
there, 1.5 elsewhere. **What brings 1.5 back:** one column read shared down a clip column in the ruins'
coarse path, and the stage's uploads in fewer, larger syncs. **When:** a far-field plan after 0141, on the
owner's word.

### The ruins' far levels fill for minutes (owner, 2026-12-15)

At the ruins' start pose each far level holds about a third of its 44 473 clip chunks 66 s
after the first frame (RTX 3080 Laptop, High, loaded, main `adf93499`;
[the light-on-load spike](reviews/2026-12-15-light-on-load-spike.md), section 1), where the
woods' ball is whole at 36 to 50 s. Plan 0145 makes what shows meanwhile stable and leaves the
throughput. The owner: the fill's length is Plan 0141's follow-up. Levers already here: "The
full tier's queue in view order", "The far land after a jump", "The start's wait for the far
ground on a slow source", "Settled start never settles on `--source ruins`". **Pick up:** the
far-field plan after Plan 0141, with "Each far level's fill time after the first frame" as its
first reading.

### Each far level's fill time after the first frame (Plan 0033's close, 2026-12-11)

Plan 0033's close review asked for the seconds from the first frame until each level's ball is mirrored. The
log has the total only: 46 s on the RTX, 95 s on the RENOIR. Until level 3 is mirrored, the first frames show
sky past the near. **What it takes:** a per-level line beside `far field: filled N ms after the first frame`.
**When:** the first reading batch of the next far-field plan.

### Smaller far rigs under the 10 s line (Plan 0033's close, 2026-12-11)

Plan 0033's close marked 21 far tests soak (10 to 71 s alone on lavapipe). No smaller gated variant was
written, so these claims run only on the weekly soak: the ten `sun::` bars, the canyon's far field, the windows
following the focus, the bake with the far field on and off, a clip hit's store read and a still camera's far
hits. The rigs' floor sits near the line (Phase 1's plane and box with no level reads 6.7 s). **What it takes:** a
smaller scene per claim (one level, a narrower window, a lower resolution) under 10 s. **When:** the next plan
that touches `gpu_far_field`, or a chore if a soak run fails on one of them.

### A LOD chunk is a full generation, mipped: the LOD shell from the coarse path (2026-12-02)

From [the loading review](reviews/2026-12-02-loading-and-black-trunks.md), Finding 3. Each LOD
chunk, in the ball from 16 to 24 chunks (about 40 750 of them against 17 157 full), is generated
at full detail and then mipped (`svet-world` `stream/workers.rs` `load_lod`). Under `biomes`, a
level-1 coarse chunk read 9 to 31 ms (Plan 0122's log, Phase 6) for 8 full chunks' volume,
against 5.2 to 6.3 ms a full chunk. That is a guessed 1.6x to 5x on the shell's generation.
**What it takes:** `load_lod` reads the source's `coarse_chunk` at level 1 where the source
supports it, and a test that the mips equal or bound the full chunk's within the far copies'
rule. **Pick up** with Plan 0033's render half, which owns the clip stream and the shell's future.
### The live queue's slice in a flight, read again on the stable no-record image (2026-12-02)

From [the loading review](reviews/2026-12-02-loading-and-black-trunks.md), Finding 1. In run 2
of Plan 0122's window (loaded), flying over giants, the queue baked 19 to 39 chunks a second at
21.7 to 56.2 ms a second of bake, against a 1.5 ms slice a frame at about 66 fps. 350 to 492
chunks in view were waiting, and 1968 of 3323 steps sent nothing. **What it takes:** the same
flight read again once a face with no record shows a stable answer (Plan 0124, whose Phase 5 reads it first),
then a slice or order change only if the eye still finds the drain slow. Plan 0124 Phase 5 read
it (its log, "The flight": every in-view chunk waits on reach, 64 of 64, in both arms, about 250
chunks baked a second). **Pick up** if the owner's eye still finds the drain slow in a flight.

### A long pre-roll fills the workers' image cap, and a race in the start (2026-12-02)

After the 2026-12-02 reboot the cave's pre-roll took about 50 s of steps instead of 12, the
workers' mirror images (64 MiB cap) filled with chunks the sync did not take, and the sync packed
inline at about 2 ms each (Plan 0117's log). The switched outdoor pre-roll also has a fast and a
slow mode: the slow one re-scores the streamer's flood (17 077 chunks) every step with no time
budget (Plan 0122's log, "Close review fix pass"). **What it takes:** which chunks hold the cap,
then an eviction rule for held images with a test that a capped pool still feeds the nearest
chunks. **Pick up:** the race with the start-up plan (Plan 0124's owner answer 3 of 2026-12-04;
the split run below); the cap with the next streaming plan. Long form in the archive.
Plan 0124 Phase 5's split run (2026-12-04; profiler build, RTX, G2 cold start with the footprint,
loaded; lost the race at try 1, 17 077 resident at the first step; 217 steps, 84 chunks baked,
first frame at 101 s): over the 178 loading frames the main thread's time is the mirror sync's
`write bricks`, 15.6 s self, its `pack slot` 13.3 s at 45 146 calls a frame (p50 55.6 ms a frame,
0.96 in Plan 0122's slow dump); `open jobs` 0.2 s and `score candidates` 0.06 s (Plan 0122's
5.5 s and 3.2 s). Rows in Plan 0124's readings log, Phase 5.
Also unread: Plan 0124 Phase 1's bare-hills spike took 18 s to the first frame against 5.5 s at
the grove; the owner (2026-12-04) folds it into the start-up plan, whose architect reads it first.

### The bake thread's feed on the RTX: the step against the frame (2026-11-26)

From Plan 0099's close: the RTX at Floor feeds 0.58 to 0.61 of the drain slice a frame against
0.85, and the forest's view is final at 17.9 to 19.0 s against 10 (`docs/nfr.md` section 2).
Levers, unbuilt: a submit planned for each frame a step spans; the snapshot's sets kept between
steps; the open jobs' walks made once a step; the queue ordered by what the march touched (a
bit per chunk hit, read back a frame late; voxelbee, devlog 5). **Pick up:** as the next
bake-thread plan, starting with a reading. Long form in the archive.

### Work off the render thread: what the review of 2026-11-26 parked

From [the review](reviews/2026-11-26-work-off-the-render-thread.md):
- **The acoustics probes on a worker** (0.74 to 1.03 ms a call at 32 sources due): when a
  consumer keeps dozens of moving sources due.
- **The tick, the logic and the movers on a tick thread** (movers +0.40 to +3.07 ms of frame
  CPU): they move together, and the loop is the consumer's; when the first consumer runs
  creatures on its server tick.
- **A scene switch joins the world's build on the render thread** (the window does not answer
  meanwhile): with a start-up plan.

### Start-up: the cold first start, the light pre-roll and the loading stutter (2026-11-16 to 2026-11-27)

- **The cold first start:** at 4 threads the RTX's first frame is 37.3 s (the two `light`
  pipelines are 37 s of 49); left: the census acted on (what a default start needs before its
  first frame), the default-off arms built behind it, why `light` costs the NVIDIA compiler
  19 s. A pipeline cache does not help a first start.
- **A pipeline cache the consumer keeps** (Plan 0103, retired unbuilt 2026-12-15, with
  ADR-0087): the driver's disk cache already warms a second start. **Pick up:** a consumer
  asks for it, or a second start is measured cold (as on 2026-11-16, NVIDIA's cache over its
  size limit).
- **Over the 3 s line** (`docs/nfr.md` section 7): the cave under `near` 4.5 s, the tunnel in
  the window 3.9 s, the hall on the RENOIR 3.5 s.
- **The loading frames stutter** near 24 fps on the cave and castle (a step of 70 to 140 ms
  against the 25 ms slice); the first near step stalls 130 to 210 ms on a cold driver cache.

**Pick up:** before the next tester archive, or when the owner asks for a faster start.

### Small residencies: a headless run at `--residency 3,4` hangs, and the pre-roll never settles at `2,3` or `4,6`

Two sightings, one inferred cause (the pre-roll's wait at a window too small to hold the chunks
it waits for): a headless fly-through with `--residency 3,4` hangs after the live queue starts and
before frame 1, on the plain cave and the outdoor alike (`docs/plans/logs/0032.md`, Phase 3;
`6,8` and `8,12` run); with `--residency 2,3` or `4,6` and `--near 0` the pre-roll runs to its
120 s cap, the camera's chunk never settled (`docs/plans/logs/0075.md`). Not bisected. **What it
takes:** a headless repro at main with the pre-roll's wait condition logged per chunk, then a fix
in that condition. **Pick up** before a consumer runs small residencies, or a test rig needs one.
### A CPU-drawn first frame before the device

Parked 2026-11-16 by the owner. The window shows a loading frame 0.3 to 0.4 s after process start
(RTX), drawn by the GPU right after the device; before it are the instance (78 to 244 ms; about
1.6 s twice on a first launch after a pause, a guess at the dGPU waking), the device and the
surface. On Wayland nothing shows until a buffer is attached, so a frame before the device needs a
CPU-filled buffer (`softbuffer`, or wl_shm and GDI by hand): a dependency and its ADR, about 100
lines in `svet-app`, read on both platforms. **Pick up** if a tester reports a blank window at
start, after a reading of how often the slow instance happens (the `start-up:` lines).

### A beam prepass, or a distance value per brick (near field)

The primary walk skips by occupancy only; there is no coarse depth prepass and no distance
field. A 1/8-resolution beam pass over the chunk, group and brick levels would start each ray
near its hit; a 3-bit Chebyshev distance per brick, mirror-side only, would lengthen the fixed
16-voxel group skip. Both pay in halls and outdoors. The raster question went to Plan 0033's
brief 0 and ADR-0095 (2026-12-01); the near field's beam stays here. **Pick up:** read the steps
view's histogram first, on the RENOIR in the forest and the hall (its hit pass read 25 to 34 ms
at Plan 0096's window).

### The shader toolchain spike: another compiler, pipeline constants, narrower targets (2026-10-31)

(1) naga's SPIR-V against `spirv-opt -O` on the hit shader (VGPRs, ms, both adapters), then
subgroups on the walk. (2) Flags fixed for a pipeline's life (`FLAG_SKIPS`, `FLAG_MASKS`,
`coarse_span`, the composite's view-mode chains, `LIGHTING_GRADIENT`) as `override` constants
(Plan 0044's `COUNT_STEPS` is the pattern). (3) `hit_pos` in `rgba32float` read by every screen
pass, FSR 2's colour input at full float, the translucent layer written on every pixel. Each
about 0.1 ms on the RTX, more on the Radeon. **Pick up:** when no lane holds the GPU, beside
Plan 0110; `flythrough --watch-shaders` (Plan 0092) is its edit loop.

### Shipped settings split from debug levers, one `Lighting` default (owner, 2026-12-04)

[Engine review](reviews/2026-12-04-overcomplication-engine.md) finding 6, question 9 (a): the
settings struct mixes what a consumer ships with levers only a reading uses, and `Lighting`
has two sets of defaults. **What it takes:** a `debug` group the profiles do not vary and the
consumer guide does not list, and one default. **Pick up:** after the removal plan (the
review's questions 1, 2, 4 and 7) closes, as its last phase or Plan 0071's follow-on, so the
split is made over the rows that are left. **2026-12-13:** the removal plan, 0133, is closed;
this is ripe. The arms no default uses no longer wait for it: the next entry dates them.

### Unpicked arms, each with the date it leaves by (owner, 2026-12-15)

[the weekly review of 2026-12-15](reviews/2026-12-15-weekly.md), finding 2, question 2 (a): "expires at the next close in its area" removed nothing in
four closes, so each arm has a date. **An arm below leaves at the first close in its area
after its date**, in a chore on the closing lane, unless a window used it since; the close
review names the window or removes the arm. This entry is the one list (the leftovers of
Plans 0133, 0136 and 0140 point here); an arm leaves the list with its code.

- **Now, no date:** `EntityLight::Own`. The chore of 2026-12-16 kept it: the lighting row's
  words `entity light world` are in `gpu_hud_golden`'s `mode_banner.png`, so the arm leaves
  with that golden blessed again; no other golden moves with it (lavapipe, that day). The
  removal as a patch, with the re-blessed banner: `~/Work/svet-live-archive/chore-arms/entity-light/`.
- **With Plan 0145's Phase 6, not a date:** `NoRecordHold::Seeded` (its "What this removes").
- **After 2026-12-22, the sky and key light** (`frame/settings/sky_light.rs`):
  `Penumbra::Approach`, `KeyFar::Baked` (the bake's key rays go with it; ADR-0082's
  mid-range question), `KeyFarMix::Blend`, `SkyNormal::Face`, `KeyCover::Ray`.
- **After 2026-12-22, the light pass and its filter** (`frame/settings.rs`):
  `FarSunStep::Disc`, `ShadowWalk::Full`, `StoreRead::Normal`, `LightWeights::Face`,
  `YoungFilter::Edges`, `HistoryKill::Gradient` (with the gradient pass, `gradient.wgsl`,
  the strata target and `--history`).
- **After 2026-12-22, the rows off their defaults** the two leftovers lists carried
  (`lighting.*`): `light_history_far` off, `sky_rays`, `sky_history`, `key_history`,
  `candidates`, `sky_bounce`, `column_wait`. For a number or a switch what leaves is the row:
  the default becomes a constant. (`landing_fade` and `key_cap` left with the flag-removal
  chore, 2026-12-15, beside `probe_rays` and `probe_slices`.)
- **Does not expire:** `EntitySunShadow::Off`, the owner's switch for a slow adapter (Plan
  0140's answer 4 (a)).

### Budget lines over with no owner

What is left of the 2026-11-10 static review: **streaming CPU p50, 1.0 ms** (3.4 to 4.2 ms on
record; Plan 0117 reads the sync in motion); **the frame ledger** (`docs/nfr/02-frame-budget.md`,
"Frame ledger (2026-10-31)") whose scenario tables still read `own`, the table light and the
probes with no row for the list lights or the bake's slice: the rewrite is owed at the next close
that re-reads the split; **time to first frame, 3 s** (section 7): the entry "Start-up"
above. Plan 0091's budget scopes make each line executable, so a line with no owner at least has
a counter.

### Plan 0117's followups: the sync's throughput and the refocus on the workers (2026-12-02)

The streamed mirror's 6 ms sync budget (ADR-0089) pins the stages before it, so a cut inside the
budget uploads more chunks a sync and the frame is no faster. Left: Phase 2 (a)'s run groups as
a throughput item (source under the lane's `live/p2-reverted/`); the stream refocus applied on
the workers (`poll` writes `ResidencyPlan`'s `in_flight` and `wanted_since`: a threading change
in `svet-world`, an ADR and a plan; scopes inside `svet-world` would reverse ADR-0077, an owner
question). **Pick up:** the throughput item with "The streamed mirror uploads a fraction" below
(Plan 0135 cut the generation, not the sync); the refocus on the workers when a reading shows the
queue waiting on `poll` (Plan 0135's workers read CPU-bound, so its arm W was never built).

### Settled start never settles on `--source ruins` (2026-12-08)

`--headless --settled-start --source ruins --shot lake` (seed 1, 1920x1080, release, RTX 3080
Laptop) exits without drawing: `not settled after 50000 steps (50000 to residency, 0 of the
queue)`, about 65 s, 17 077 full chunks and the LOD count still growing between two runs
(27 638, then 36 942). **2026-12-12:** the settle's cap now counts progress, not steps; at High
with `--settle-far` it reached 17 077 full and 40 700 LOD chunks after 59 673 residency steps
(172 s at load 42 to 52, RTX) and settled, so the step cap was the wall here; the stills' run
to run variance is not read again. The light queue was empty; residency is what never ends. Found by the
README's ruins stills, which use `--pre-roll-stepped` and fixed frames instead. Their renders
vary run to run at a fixed frame count (largest pairs 0.04 to 0.11 against 0.001 to 0.005 for
the hills' stills), so `ruins-canyon` is `unjudged` in `docs/images/shots.json`. **Pick up:**
with the far field (Plan 0033) or the next ruins plan: read what the residency plan keeps
wanting (the LOD shell over the 2 km basin and the plateau beyond).

### Fast flight outruns generation at 30 m/s (owner's windows, 2026-12-05 and 2026-12-06)

Plan 0135 (ADR-0111) doubled the generations a second and the owner's window passed at about
12 m/s (keys, Shift) and smooth at 30 m/s (`--glide 300`), but at 30 m/s **the land still falls
behind**: at 41 s `queued` 23 458 with as many in flight, the LOD shell 18 032 of its 40 700, the
land in view 16.8 s after the first world frame (still
`~/Work/svet-live-archive/owner-stills/plan-0135/run2-glide300-void-ahead.png`, the run's
`--flight-trace` in the archived `plan-0135/session0135.log`; the headless pairs drained by 60 s,
`docs/plans/logs/0135.md`, Phase 4). The owner closed 0135 as a partial win. **Owner, 2026-12-06:
test it together with the far field** (Plan 0033), which draws the distance the LOD shell now
has to fill. **Pick up:** after 0033 merges, the owner's 30 m/s window over the hills with the far
field on; if the land still falls behind, an architect reading of that run's trace (what the
queue waits on, the order of near and far, the mirror's upload) before any fix. One of the
video's gates. **Owner, 2026-12-07 (weekly review question 7):** before that window, one architect
reading of the two existing traces (headless `queued` 151 at 60 s against the window's 23 458 at 41 s),
with no GPU time.
**2026-12-08 (Plan 0114's window, run 8):** the ruins demo with its overgrowth on
(`--source ruins`, `ruins::vegetated`) outruns at ordinary flying speed too: owner, "difficult to
say, flying outruns". Its generation is the slow case: overgrown 18.5x plain per chunk (Plan 0114
Phase 4), and 13.1x to 18.8x to idle at the default residency (`docs/plans/logs/0114.md`, "The
owed residency"). The reading above should include a ruins run.

### The streamed mirror uploads a fraction of what a fast flight lands (2026-12-04)

Plan 0132 Phase 7, base and tip alike, loaded readings (`docs/plans/logs/0132.md`, "Phase 7: the
architect's reading"): at `--glide 120` and `300` over the outdoor hills a sync uploads 4 chunks
at the median on the RTX (default profile) and 12 on the RENOIR (Portable) while thousands
become resident a second, so the mirror's pending set runs toward the resident count, every
glide's frames sit over section 2's lines (16.6 and 33.3 ms), and a 50-chunk jump lands in view
after 66 s (RTX) and 36 s (RENOIR) against 10 and 30 s. Plan 0132 only keeps the feed out of
the way. **What it takes:** the upload's cost per chunk (`alloc` near 1.5 ms a chunk on the
default profile), fewer chunks made resident before they can be seen, or both; a quiet reading
first. **Read again (Plan 0135 Phase 4, 2026-12-06, RTX box, `--glide 300`, hot):** with the
shell now loading, `pending` max 3 117 to 13 258 against 313 to 517 before, `mirror sync` 3.96
to 7.28 ms a frame and frames over 33.3 ms 1.5 to 1.8x (`docs/plans/logs/0135.md`, Phase 4).
**Pick up:** with the 30 m/s entry above, after Plan 0033's far field changes what the shell
uploads.

## World, streaming and structures

### World generation and audio SIMD throughput (owner, 2026-12-17)

Unit F of [the deep code audit](reviews/2026-12-17-deep-audit.md) (section 1.4, bit-identical
voxels, no knob): add `canyon.band` early-outs to `Ruins` `Bounded::chunk`, `Bounded::halo` and
`RuinsSource::halo`, pool `Halo` and `Site` in `thread_local!`, Z-cull `drape::lay` in
`PlantedSource::plant_into`, and add `SITE_OFFSETS` to `Moss`/`Stain`; delegate `StampedSource`
`coarse_chunk`, `coarse_halo`, `halo` and `column` to `self.base` when disjoint from placement
AABBs; pre-schedule `--woods sizes` clusters as parallel jobs and make `levels_tiled` single-pass
over non-cubic bounds; pass `&[MaterialId; 512]` in `ChunkMips::pack` (dropping 73 `Box` allocs a
chunk) and drop `castle_source`'s in-memory `.vox` round-trip; tile `svet-audio` `convolve` 8
frames wide across L/R and slice-split `render_tap`. **Pick up:** Wave 2 (after in-progress Plans
0116, 0144 and 0145 close), in parallel with GPU perf Units 0143/D/E, before later world plans.

### `WorldRuntime` coordinator in `svet-runtime` and `svet-inspect` decoupling (owner, 2026-12-17)

Unit G of [the deep code audit](reviews/2026-12-17-deep-audit.md) (section 3, widening
[the weekly review of 2026-12-15](reviews/2026-12-15-weekly.md)'s finding 5): `apps/flythrough`
holds `58,732` lines of Rust while `svet-runtime` holds `654`, and `apps/editor` links
`flythrough` directly so it cannot inspect `voxel-roguelite`. **What it takes:** promote a
`WorldRuntime` coordinator into `svet-runtime` (streaming+mirror step, atomic 4-way edit
invalidation across `CoarseGrid`, `Streamer::note_edits`, `Frame::invalidate` and `mirror.sync`,
plus `far.rs` policy, `settle.rs` and stable names for the three `debug` reads); extract the
`inspect/` line protocol and `profiler/` dump so `svet-editor` attaches to any consumer; replace
`.replace()` WGSL string surgery with `override`s/modules and split `gpu_world/far.rs`. **Pick
up:** after Unit E settles on the Perf track.

### One forest: the grown trees picked at a window, classic removed (owner, 2026-12-04)

[Engine review](reviews/2026-12-04-overcomplication-engine.md) finding 8, question 8 (a): two
tree forms and three woods modes are live and none was picked. **What it takes:** an owner
window on the grown forest (`sizes` against `biomes`), the pick made the default, then the
classic form and the unpicked modes removed with their flags and tests. **Pick up:** first
on the world lane, as one new plan with Plan 0116's Phase 8, once 0116 closes (its roots fix
merges with branch `plan-0116`).

### A stamped castle's far field: the hills past the castle (owner, 2026-12-15)

`castle-skyline` (docs/images/shots.json) shows flat haze past the near slopes: a source wrapped
by a stamped castle (and `--vox`) answers `ClipFill::Unsupported` (`Args::coarse_path` in
`apps/flythrough/src/cli/parse.rs`), so `--far-field on` reserves its pool and never fills. **What
it takes:** a coarse path through the stamp wrapper (the castle's prefab cells over the hills'
own), a plan in the far-field area; then `castle-skyline` takes `--far-field on`, a still past the
fill, and a judged tolerance, and the tester's menu takes the `castle-sun` scene back (out of
`Scene::TESTER` since 2026-12-15; its path and air test stay). **Pick up:** second on the world lane, after one forest (the
Sequence of 2026-12-15).

### The mountains: 1.5 km of relief, a new plan (owner, 2026-12-15)

Plan 0123 closed at Part A; its Part B (Phases 7 to 9 in
[the closed plan](plans/done/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md),
kept as notes) is a new two-day plan: a mountain source on `GradientNoise` and `Curve`,
written against three clip levels and the shipped haze and mist, at most three arms a
question, one owner window. **Unread:** whether the far raster's column tiles and the key
horizon hold 1.5 km of relief; the column bound's wasted chunks (ADR-0102's Outcome).
**Its close decides** `apps/terrain/src/erosion.rs` and `bound.rs`, which no scene calls: they
leave there if unused. Also from 0123's followups: snow by altitude as a decoration rule;
`check-determinism.mjs` over `apps/ruins` and `apps/terrain`. **Pick up:** at its turn on the
world lane (`plans/README.md`, the Sequence).

### A range past 1 km: levels and radii by pixel footprint, more octaves (owner, 2026-12-08)

The owner's reference is another voxel engine drawing 32 km with no visible shimmer. Plan 0033's
footprint study (`docs/plans/logs/0033.md`, "Footprint study (2026-12-08)", its section 3 (b) and
"The reference engine") reads its range as octaves, not radius: with each level's radius sized
to the pixel's footprint (about 17 clip chunks at a 1080-line frame against today's 22) every
octave costs the same, so 1.5 km is four levels, 6 km six, 49 km nine. All arithmetic, nothing
measured. **What it takes:** a new ADR over ADR-0028's radius clause; the level count past
three (`CLIP_LEVELS`, the hit flags' level bits, the column tiles, deeper mips); the radius
following the profile's internal frame; VRAM and generation against `docs/nfr.md` sections 3
and 5. Takes in the entry below. **From Plan 0033's shortened path (owner, 2026-12-09), nothing
read:** the cost of a longer reach (larger radii and a fourth level for every profile, on the
raster's pool: VRAM and the far raster's time per step against the control; the 374.5 MiB the
march held on the canyon is what it may spend) and Rich's fourth level to about 2 km as a
candidate setting, the owner's pick in a window. **Pick up:** a plan of its own after Plan 0033
closes; its first phase reads that cost, from Phase 7's pick of the switch.
**Takes Plan 0123's Phase 8b** (owner, 2026-12-15, at that plan's close at Part A): the
mountains seen whole, the owner's window on 1.5 km of relief at the longer range, with the
relief picked in `15,000..=20,000` voxels there. It needs the mountains' plan closed first.

### The far field's cut readings: the strip re-read, the exit line, the forest tables (owner, 2026-12-09)

Plan 0033's shortened path cut three reading items no pick waited on; each as written is in
`docs/plans/logs/0033.md` ("Moved from the plan, 2026-12-09 (the shortened path)" and
"2026-12-05"). The strip re-read: the ring's hard edge against a per-chunk fade, and MSAA 4x on
the far prepass against none. The per-level exit line: ground pixels, their mean luminance and
the fallback pixels per hit level, with a fallback mark in the hit flags. The forest under a low
sun: five configurations per adapter and the far-tree shadow ratio per level; the owner judges
the far forest by eye. **What it takes:** each is a rig and one batch under the lock. **Pick
up:** only if the owner's Phase 9 window names the ring's edge, late far chunks or the far
forest's cost as a defect.

### A horizon past 2 km: clip levels beyond the fourth (2026-12-02)

From the micro voxel landscapes review (trait 2): 3 km mountains seen whole. Plan 0033 draws
three levels to about 1 km; the fourth, once a Rich candidate, is the entry above's. **What it
takes:** a fifth level (3.2 m cells, about 4.5 km), deeper mips, the VRAM per level against
`docs/nfr.md` section 3. **Wanted by** the mountains' plan (the entry "The mountains" above; Plan
0123's "Amended 2026-12-02 (owner)" lists the needs and projects the VRAM). **Pick up:** a plan of its own,
drafted at Plan 0033's brief 0 verdict, landing after 0033 closes.

### Biomes beyond the planting (owner, 2026-12-02)

Plan 0122 gave `svet_world::regions` (ADR-0101) and region kinds that set the trees and the
ground's top row. Left: terrain shape per region (with the node graph below); climate fields
biasing a site's kind; Plan 0114's ruin sites on `Regions`; a consumer-side cache of grown items
if giants push the first frame past 3 s; a size weight per region kind (some kinds larger, as
Minecraft's snow biomes run larger than its deserts). Grass per region is Plan 0127's. **Pick
up:** by the owner's word.

### The carved canyon's rock reads less red than the reference (owner, 2026-12-05)

At Plan 0123's second canyon window the owner took the carved canyon ("so much better, still
need work") and found its rock beds less red than their reference photos
(`docs/references/local/canyon/`). The bed rows are `apps/ruins/assets/materials.txt`'s
`rock-*` rows, drawn per seed by the basin's bed table. **What it takes:** the reference beside a
still of the `overlook` and `canyon` shots at noon, then the rows' colours tuned at a window.
Plan 0114's window (2026-12-08) took the colours as they are ("colors are fine"). **Pick up:**
any look pass over the ruins.

### Rivers and lakes by drainage at generation (2026-12-02)

From [the micro voxel rivers review](reviews/2026-12-02-micro-voxel-rivers-look.md) (water 1).
MishMash's description: rivers, lakes and waterfalls come from "a terrain physics simulation",
so rivers always flow downhill and erode a bed. A river is global, while our chunks generate
alone and in any order. **What it takes:** a coarse drainage map built in integers over a
coarse height grid, once per world or per large tile with fixed borders, read by chunks as they
read noise. It lives in the consumer's source ("terrain stays the game's source"), with at most
a `svet-world` helper. It feeds the flow field (Look and light). **Pick up:** with the terrain
noise entries or Plan 0114's lake. **Owner-decided, 2026-12-02:** generation lives in the
consumer's source; the engine adds only the flow field on liquids and perhaps a coarse drainage
helper in `svet-world`. No engine hydrology module.
### A node graph for terrain rules, consumer side (owner, 2026-11-29)

Terrain rules authored as nodes (noise, shaping, splines, biome fields) and evaluated in code: gap
6 of `docs/references/procedural-terrain-and-vegetation.md` (parameter fields owned by the
consumer, not biomes in the engine) and ADR-0072's authoring goal (text, then a compiler, then
WASM). **What it takes:** a text graph format that compiles to a deterministic integer source, so
the engine stays rule-free. The coarse volume preview (a source's density as a volume) belongs
with it; Plan 0114 Phase 1 ships the slice previews. **Pick up:** after the demo (Plan 0114) needs
more than one biome.
### A two-stage world source: shape, then decorate by slope

From another voxel engine (2026-11-19): shape (solid or air, with colour), take the gradient,
then decorate with the surface normal in hand (cliff rock on steep faces, grass on flat ground),
tuned in a hot-reloaded playground. **What it takes:** a `WorldSource` helper in `svet-world`, on
the CPU, and a reloadable parameters file in the fly-through. The part to copy first: the
noise-to-value remap through a polyline (a table of `(in, out)` points, integer-friendly) and a
small visualizer that draws the curve while it is edited; terrace, plateau and cliff come from
that one remap. **Pick up:** with Plan 0114's canyon or Plan 0113's rules by shape, which are the
same idea. **Partly taken 2026-12-02 by [Plan 0123](plans/done/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md)** (approved): the remap as `svet_world::Curve`,
its plot in the relief example, and decoration by slope in the mountain source. Left here: the
`WorldSource` helper and the hot-reloaded parameters file.
### A foundation under a snapped structure

Parked 2026-11-19 (Plan 0083's window 83c: the castle's ghost floated over the hills). The snap
takes one column (the lowest), so on a slope one side is sunk or floats. A foundation that fills
the footprint's columns from the base down to the terrain is a stamp that writes into air only,
which Plan 0084's write policy (ADR-0067) gives. **Pick up** when 0084 lands: `foundation on|off`
beside `clear box`, the fill in the structure's most-used row, as a third stamp of the click.
### Versioned saves and logs, migrated on load

Our spill and log files refuse any other version (`persist.rs`, `wire.rs`). **What it takes:** pure
migration functions in `svet-world`, one per version step, each tested on fixed vectors. Size S to
M. **Pick up before** the first consumer ships a save or a recorded log that must survive an
engine upgrade.

## Entities

### Entities in a tester scene (owner, 2026-12-15)

Entities in a tester scene: the woods' spiders were judged creepy and misplaced (owner,
2026-12-15); bring entities back placed on the ground in view, or one far away.

### The spiders' movement is sporadic, not smooth (owner, window 0133, 2026-12-12)

The owner, in Plan 0133's Phase 5 window (`--source outdoor --time 15:00 --entities 4
--entities-walk on`, the RTX): "the spiders' movement is very sporadic, not smooth at all".
Plan 0133 touched no entity code (its log, "The spiders' sun shadow": the diff over the
fly-through's entities, `svet-entity`, the renderer's entities and `entity.wgsl` is empty), so
it is on main. Unread, none attributed: the mover's tick against the frame (a fixed step drawn
without `DisplayPose::between`, or the blend fed the wrong pair of ticks), the surface mover's
dwell and turn on a slope's voxel steps, the clip's step against the body's speed, a frame
time that jumps (the window ran at about 50 fps). Not compared in motion against an earlier
build. **What it takes:** a headless reading of one spider's drawn position per frame on the
hills (step sizes, repeats, reversals) beside its tick positions, then the cut it names.
Named again in Plan 0140's window (2026-12-13), with the owner's direction: "we need to ease and
smooth the surface that it crawls": the cut is in the surface mover's path over voxel steps (an
eased, smoothed support surface), not only in the drawn pose's blend.
**Pick up:** after the batch of Plans 0136, 0137, 0139 and 0140 (the owner's pause), as its own plan.

### The spider's mover tick costs twice the guess (attributed, 2026-12-17)

Read 2026-11-18 (`docs/nfr.md` section 8): 64 spiders cost 2.84 ms a tick on the showcase (+3.07 ms
frame CPU vs +1.5 guessed). Attributed by [the deep code audit](reviews/2026-12-17-deep-audit.md)
(section 1.4.4): `SurfaceMover::tick` lacks `CharacterController`'s `Boxes` scratch cache (running
192 to 448 heap `Vec<SolidBox>` collections + `store.get()` lock cycles a tick) and re-runs
`solid_gradient` (`2,197` voxels) even when stationary or in the same voxel; `Walkers::step`
(`placed.rs:586-595`) runs 128 14-part pose evaluations before `Some(_) => continue` drops them;
and `DisplayPose` inverts two `PartXform` matrices to re-extract `Quat`s already in `PartFrame.q`.
**Pick up:** taken by Unit B (`Boxes` cache, stationary/voxel gradient cache, early `continue` in
`Walkers::step`, direct `PartFrame` blend).
### Pathfinding over the coarse grid and the walkable map

Parked 2026-11-18 (Plan 0079: a seeded wander, no pathfinding). The engine has the movers,
`probe_ahead`, the coarse grid and the per-brick walkable map (0.8 m cells); a creature that goes
somewhere needs a path over them. **What it takes:** a search over the walkable cells (for a
crawler, over faces: the gradient and the contact normals say which are climbable), integer costs
so the server's path is the same on every platform, a string-pull to waypoints the mover's heading
can follow, invalidation when an edit changes a cell (M3's region notifications), a budget per
tick. A plan and an ADR (the graph: cells, faces or both). **Pick up when** the first consumer
asks for a creature that hunts or flees.

### Hundreds or thousands of entities

Parked 2026-11-16 (owner): "minecraft can have thousands of entities." Today `MAX_ENTITIES` 64, `MAX_ENTITY_PARTS` 512; the
cost is the trace (64 walkers +3.4 to 4.4 ms on the RTX, +32 to 34 on the Radeon). The owner's
direction: trace only the near ones, merge the crowded ones (distance tiers, clusters
re-voxelised together, shadow rays on the near tier only; the server's query stays exact). On
the CPU side a per-chunk entity list and an LRU of models in the pool. **Thousands** means
rasterised entities, which reverses ADR-0050: an ADR and a spike. **Pick up:** when a consumer
needs more than 64 on screen.

### The built-in walker and its scripted circle go, now the tester archive ships the library

Parked 2026-11-18 (Plan 0079's Decision 5); re-read 2026-12-15. `apps/flythrough/src/entities/walker.rs`
and `Walkers::walk_pose` (its `f32` circle) exist only for a run with no entities library. The
tester archive is no longer one: `scripts/package-tester.sh` packs `assets/entities/` (the
release workflow greps `flythrough --library` for the spider). **Still owed:** the removal itself. `library::builtin`,
the circle and the `with_walker` rows go, and the tests that stand on the built-in walker move
to the library's `walker` rig: `grep -rn "with_walker\|walker::\|Pick::Builtin\|Source::Builtin\|walk_pose" apps crates`
names the sites, too many files for a release chore. **Pick up:** its own chore, any time; what
is left to decide is what a run with no library folder does (refuse `--entities`, or place
nothing and say so).

## Tooling, tests and process

### Gate and test-build speed: Lavapipe `PipelineCache`, lazy passes, `heavy-cpu`, `tests/support` `.rlib`, `mold` and `test-changed` target filtering (owner, 2026-12-17)

Unit A of [the deep code audit](reviews/2026-12-17-deep-audit.md) (section 4, no knob) plus cuts
1–4 and `scripts/lane.sh` / `close-plan.mjs` of [the tests and processes review](reviews/2026-12-17-tests-and-processes.md)
(owner answers 1a–3a, 2026-12-17):
- Nextest & pipelines: move `heavy-cpu` serialization from `profile.quick` to `[profile.default]`
  in `.config/nextest.toml`; flip default-off passes (`P_GRADIENT`, `P_GATHER`, `P_PROBE_TRACE`,
  `P_PROBE_BLEND`) to `lazy: true` and lazy-init `FarField`/`FarSun`/`SkyState` pipelines; enable
  `wgpu::PipelineCache` on `DeviceType::Cpu` keyed by `info.driver_info`; fix the 5 permanent RTX
  test failures (per-device `PipelineCache` keying in `test_support.rs` and `!hardware_named()`
  guards on the 3 lavapipe-pinned hash/size tests in `gpu_far_field` and `gpu_frame`).
- Build & link speed: extract `apps/flythrough/tests/support/` (`11,585` LOC compiled 44 times)
  into a `[dev-dependencies]` `.rlib`; enable `/usr/bin/mold` on Linux (`.cargo/config.toml`) and
  `sccache` (`15G`–`20G` cap, `CARGO_INCREMENTAL=1` kept for workspace crates); remove
  `apps/editor` from `Cargo.toml` `default-members` (keep in `members`, close and CI); pass
  explicit Cargo target flags in `scripts/test-changed.mjs` (`--lib --bins --test <cpu>` for
  `quick`, `--test <gpu>` for `--binaries`, no example builds), drop `flythrough/wasm` from
  per-phase `--clippy` unless touched, move `soleCommand` to tip/close only, and make `--binaries`
  strict (no 54-binary regex explosion); add `scripts/lane.sh` and `scripts/close-plan.mjs`.
- Gate-script fixes: per-binary `ENV_CAP` in `check-test-tiers.mjs`, lexer/base checks in
  `check-budgets.mjs`, crate coverage in `check-determinism.mjs`/`check-surface.mjs`.
**Pick up:** immediately once in-progress Plans 0116, 0144 and 0145 close (Wave 1, beside Unit B,
before Wave 2's render lanes).

### Consolidate 115 CPU integration test binaries and split `docs/backlog.md` index (owner, 2026-12-17)

Follow-up chores from [the tests and processes review](reviews/2026-12-17-tests-and-processes.md)
(cuts 9 and 10, owner answers 1a and 5a, 2026-12-17): (a) consolidate the 115 separate CPU
integration test binaries under `crates/*/tests/` and `apps/*/tests/` into ~15 multi-module
binaries (one `tests/cpu.rs` per crate, eliminating ~100 links per cold build and CI gate);
(b) split `docs/backlog.md` (`27,391` words) into a short `<= 3,000`-word active index plus
per-area detail files so architect interviews and closes stop loading ~40k tokens. **Pick up:**
CPU-only chore immediately after Unit A merges.

### The quick tier never builds the logic component (orchestrator, 2026-12-16)

`c6311e8b` (the decoders chore) dropped `export_logic!` from `apps/flythrough/logic/src/lib.rs`;
the component still compiled, with no `init` export, and only CI's `binary(component)` step
saw it, red on both systems (run 49670742624); fixed by `chore-win-guest`. **What it takes:**
`unused_crate_dependencies` on the `component` build, or the quick tier runs
`binary(component)` after `scripts/build-guests.sh` when `apps/flythrough/logic` changes.
**Pick up:** the next chore in the tooling area.

### A census of the reading tests, then a removal chore (owner, 2026-12-15)

[the weekly review of 2026-12-15](reviews/2026-12-15-weekly.md), finding 3, question 4 (a): the `#[ignore = "reading"]` tests run in no tier and most
print rather than assert; `gpu_outdoor/dig_depth.rs` is known wrong and still there.
**What it takes:** a census from `check-test-tiers.mjs`'s list: each reading test with the
last log that cites a run of it (`docs/plans/logs/`, `docs/nfr/`); then one chore removes
those no log of an open plan cites, and the seven unit tests behind `far-read` go with
their rigs (Plan 0144's close). **Pick up:** once `chore-soak-green` is on main and one
weekly soak is green. From now a close keeps a reading test only if the plan's log cites a
run of it (the architect skill's review step).

### Rehearsals and load strips start as a window does: `--pre-roll near`, the second run (owner, 2026-12-15)

A default headless run hides every fault of a load: `--headless` defaults to `--pre-roll full`
and a window to `near`, and a binary's first run spends about 30 s building pipelines while
the streamer fills the world, so its frame 60 is within 0.5 % of settled
([the light-on-load spike](reviews/2026-12-15-light-on-load-spike.md), section 1). The owner:
`--pre-roll full` stays the headless default (the goldens start as they did); a window's
rehearsal and any load strip pass `--pre-roll near` and are the binary's second, warm run.
**What it takes (a dev chore, no knob):** `scripts/rehearse-window.mjs` runs the binary once
to warm the pipelines, then passes `--pre-roll near` on the run it shoots; the orchestrate
skill's window brief and `docs/development.md` say so in a line. Plan 0145's own strips name
the flags in its phases and do not wait on this.

### Found at Plan 0131's close, none of it the plan's (close review, 2026-12-15)

Each was read on main `51dc2fff` and on the plan's tip the same night, with the same result;
logs `live/close-*.log` in the plan-0131 lane.

- **Six asserting tests fail on the RTX and pass on lavapipe** (`SVET_TEST_ADAPTER=rtx`; they
  reach the RTX since the runner's `--adapter`): `gpu_entities::the_probes_and_the_bake_see_no_entity`
  and `gpu_frame::world_rig_is_deterministic` (a `wgpu-core` panic, "Cannot get non-existent
  resource PipelineCacheId"), `gpu_frame::frame_bytes_hold_the_store_and_no_emissive_history`
  (the frame's bytes), `gpu_far_field`'s `clip::a_held_back_neighbor_shows_no_side`,
  `clip::an_unmirrored_level_reads_as_haze` and `filter::the_composite_takes_its_own_texels_light`.
  **Pick up:** before a phase's RTX run is trusted as a gate for those binaries.
- **Seven soak goldens red on main** (lavapipe): `bloom_floor_hall.png` 24.18 % of pixels over
  2/255 (1.06 % at the weekly soak of 2026-12-13), `bloom_rich_hall.png` 24.06 %,
  `bloom_vein.png` 8.26 %, `far_field.png` 91.61 %, `far_field_default.png` 3.27 %,
  `ore_beacon.png` 12.81 %, and `golden::the_hills_far_field_hits_every_level` (hits by level
  `[17899, 8962, 5454, 2819]` against `[17899, 8960, 6128, 3560]`). The last five were green
  on 2026-12-13. The bloom three were re-blessed by chore-soak-green, the last four by
  chore-soak-triage (2026-12-16; the entry below).
- **Two gate goldens differ from their committed files by bytes, within tolerance**:
  `castle_gate.png` and `cutaway_level.png`, rewritten the same at main `adf93499` and at the
  plan's tip (Plan 0131's log, Phase 6). A re-bless with the soak chore.

### Soak tests red on main (Plan 0142's close review, 2026-12-15)

The close's area soak failed on main and the lane alike. chore-soak-green (2026-12-15) read
each test, with the weekly soak's failures of 2026-12-13, on its base and attributed it: the
class table of [its log](plans/logs/chore-soak-green.md) names every test, the commit that
moved it and the fix (goldens re-blessed, rigs and references restated, bars as written but
the one below). Left:

- **`flicker::a_fresh_hole_holds_its_value_until_its_light_lands` is red; ruled 2026-12-15.**
  The miss is the ring's black at the spawn (A dig 1, 1.07 % at D+0 against 0.05 %); the white
  reads 0.00 %. The architect's ruling ([the chore's log](plans/logs/chore-soak-green.md),
  "The fresh hole: the architect's ruling"): the pose rules' D+3 to D+5 band is withdrawn (the
  reference landing is another run's figure and read D+1 before Plan 0133 merged), the miss
  dates from between the soaks of 2026-12-06 and 2026-12-13, and it does not wait for Plan
  0131, whose fade leaves the edit's held record alone. No bar was loosened. **What it
  takes:** a dev chore on the log's brief: the pose at rank 1 with F1 and F3 asserted, the
  bars read once there, and the spawn's ring attributed to a commit. **Pick up:** now; it
  fails every soak until then. Plan 0131's tip check of this test is owed once it is green.
  **The owner, 2026-12-15: the ring is accepted** (the held estimate against the landed
  record, about 1 % of the ring darker for one to two frames at the dig; no plan owns it, the
  attribution dropped), and the test stays at the spawn: rank 1 of the pose rules whitens A
  (1.27 % over 8 levels against 0.10 %) and was withdrawn the same day. A's ring bars are
  re-blessed (dig 1, 1.07 / 0.85 %) and **A passes; the test is red at B**, which no soak
  since the re-planting had reached: `B dig 5: ring 1 lands D+3 (reference D+1)`, with the
  black before the landing at 2.93 % and the ring's white at 21.67 % behind it (the log's
  "The fresh hole back at the spawn"). **Pick up:** the owner's or the architect's word on
  B's dig 5; none of it is the accepted ring.
- **`gpu_sun`'s `a_dig_at_depth_holds_no_light_over_its_landing` passes at two bytes, not
  one** (the owner, 2026-12-15): the hold's CPU estimate writes 3 where the landed record
  reads 1 since Plan 0033's one sky ray. **Accepted by the owner (2026-12-15):** the
  estimate's disagreement with the landed record stays, with no plan owning it; the bar is two
  bytes and is not owed to Plan 0131, which leaves `bake/held.rs` untouched.
- **No full soak has run on the fixed tree** (the lane's 6G cap killed the one attempt). The
  orchestrator runs it; `docs/nfr/07-startup-and-build.md` takes its line.

### The weekly soak of 2026-12-16 triaged (chore-soak-triage, 2026-12-16)

The soak on `9bf69819` had 10 red and 3 timed out. Each was read alone on lavapipe and placed
by commit in a scratch tree; the far goldens, `ore_beacon.png` and the path runs are fixed
(the branch's commits say which commit moved each). The rest, done on the owner's answers
of 2026-12-16 (the fresh hole stays red, above):

- **`a_far_face_at_rest_keeps_the_open_filters_picture` and `_small` are retired** (the
  owner, 2026-12-16): red since Plan 0136's merge `924f2ce3`, they tested `far_rest`, which
  left with ADR-0113 (frame 40's far high-pass 2.06 / 2.23 times frame 3's against 1.2).
- **Two outdoor soak runs outlasted their kill once the far field was in the window**
  (Plan 0139's load stage `ffa9b21a` draws it from frame 0; lavapipe's `far raster` is 0.8 to
  1.4 s a frame at 320 x 180). The owner's answers, 2026-12-16: the source switch runs with
  `--far-field off` (it tests the near world): 116.6 s, its switched child 70.8 s of the
  400 s guard at a load of 23. The radius run takes 400 frames and asserts at least 300
  after full residency, which lands in the load: 830.0 s at a load of 34.
- **The two long dst series outlasted the soak's 1800 s kill alone**, which `8c1519f5` set
  from the lavapipe tests only (the batch 2205 s, the net 3577 s, one thread each, as at the
  soaks of 12-06 and 12-13). The owner's answer, 2026-12-16: split into shards, every seed
  kept, the seeds in the test's name. The net runs four shards of 50
  (`net_seeds_154_to_203_of_512_ticks_pass` 956.4 s alone at a load of 24), the batch four of
  250 (`seeds_758_to_1007_of_1024_steps_pass` 409.9 s at a load of 7.5).

### The README's images: what is left after the re-shoot of 2026-12-03

Plan 0131's close (2026-12-15, `shoot-images.mjs --check` at its tip `beeec1dc`): `hall` is
over its tolerance (cell share 0.004912 against 0.003), the other judged entries within; not
read on main, and the hall's bloom goldens are red on main (above), so the plan is not shown
to be its cause. Re-shoot `hall` with the next release's images.

Plan 0093 closed on the owner's word; chore-lamp-readme re-shot every entry at v0.92.0. Left:
the `flythrough` entries take `--pre-roll-stepped` and every `unjudged` entry is read again (one
`dig` render ran past the script's 300 s timeout: read why first); `walkers` needs a judged
tolerance (an architect's ruling); the noise sets (`--noise N`) with the next re-shoot; the
owner's glance at the page on GitHub; the Tracy still (`manual`); the `hud` still after Plan
0107's row. **A new hero** (owner, 2026-12-03): composed from a current render with its pose in
`shots.json`, after the ore beacons or tall grass give a better scene (the banner shows the
dropped Plan 0081 grass). **`castle` over its tolerance after Plan 0128** (the close's `--check`
at v0.95.0, 2026-12-04: cell share 0.003142 against 0.003, load1 6.72 at the hold; the sky
anchor's floor moved to 1/16, or noise at the margin; Plan 0124's close read 0.003230 on
2026-12-05, every other judged entry within): taken by Plan 0035's brief 5g, which re-shoots
every row `--check` names when it adds the dawn stills (owner, 2026-12-05: a sunrise and a
misty forest). **The hills at a low sun under the far field** (owner, 2026-12-06, Plan 0033's
Phase 13 window: "wow this is amazing"): a new entry in `shots.json` after Plan 0033 merges,
from run 6 (`--source outdoor --seed 1 --eye 0,-5568,906,90,0 --sun 10,270`, the far field on)
or run 5's eye (`0,640,859,90,0`) at a low sun facing it; the still he saw is
`live/verdicts/hills-lowsun-raster-amazing.png` in the plan's worktree. **Over at Plan 0134's close** (`--check`, 2026-12-06, on main 4efd63bb plus
0134, load1 5.76 at the hold): `skylight` 0.81 against 0.007, moved by Plan 0134 (the dug
shaft's stepped wall now lit, as the per-pixel key ray lit it; the committed still shows the old
black wall); `canopy` 0.022, `mist-forest` 0.013, `sunrise` 0.0043 and `hud` 0.030 not
attributed (the canopy still's trees sit shifted, not a light change). **Pick up:** the rest
with the next re-shoot, before a release tag. Long form in the archive.

**Stale after Plan 0138** (close review, 2026-12-12; `--check` not run, the GPU lock held
for the owner): `hud`, whose `--hud` run now draws Plan 0118's glance row and `F2` pages.

**Stale after Plan 0136** (close review, 2026-12-13; `--check` not run, on the orchestrator's
word): every entry rendered at the defaults. Floor went to FSR 2 at 2 with the lighting at the
render resolution, and every default golden moved with it. The re-shoot goes with the next
release.

**Maybe stale after Plan 0139** (close review, 2026-12-13; `--check` not run, Plan 0137's
batch held the GPU): the `outdoor` and `ruins` entries draw the far field, which now fills
in view first and draws no side beside an absent clip chunk; a still taken before its
levels are whole may move. Read them with the same re-shoot.

**Stale after Plan 0142** (close review, 2026-12-15; `--check` on the lane's tip with main
merged, RTX, one exclusive hold of 522 s, load1 7.0 at the hold): 0 of 16 judged entries within
tolerance (`walkers` and `ruins-canyon` unjudged), every one over by Plan 0136's move and Plan
0142's on top of it: porous far crowns where the far field shows, and FSR 2's 8 jitter phases at
every scale. The re-shoot goes with the next release; `live/close-shots-check.log` in the lane.

**Re-shot after the land loads** (chore-readme-shots, 2026-12-15, main a9efef3c, RTX; the owner's
word of 2026-12-14, "wait enough for land to load"): the outdoor and ruins rows take their still
past the far field's fill and the light queue's first empty, by frame count (their notes give the
frames read). A `--settled-start` outdoor run fills the far field inside the settle; its light
queue empties about a thousand frames after frame 0. A ruins run (`--pre-roll-stepped`, no
settle) fills about 3000 frames in; its old still at 1199 was before the fill. The castle rows
draw no far field (a castle run turns it off). The new files wait for the owner's look before
their commit. `--check` on the new files: every judged row within but `hall` (0.003053 against
0.003, a row not moved). Left: the noise sets (the tolerances are the old ones), `walkers`'
tolerance and `ruins-canyon`'s re-judging.

**The hall row's spread across sessions is unexplained** (chore-soak-green, 2026-12-15): the
same still read 0.003053, 0.0043 and 0.0054 against the committed file in three sessions (the
last on the binary before Plan 0142), while renders inside one session agree far closer
([the readings](plans/logs/chore-soak-green.md), "The hall row"). The tolerance was widened to
0.009 to hold it. **What it takes:** what differs between sessions read (the pre-roll's step
and chunk counts differ inside a session without moving the image, so not those).
**Pick up:** at the next re-shoot of the hall row.

**Re-shot after Plan 0033 merged** (orchestrator, 2026-12-11, main 2f3c9eec; the owner took all 16 moved
stills): the far field ends the black band past the streamed extent, and `mist-forest`'s far slopes lose
their stair steps. Seen in the side-by-side sheets: `sunrise` and `canopy` show a blocky patch pattern on
the near ground, `sunrise`'s nearest crown has a stepped edge, and there is less sun glare than before.
Plan 0137's item 7c read the patches (2026-12-12): each is one voxel face, dark where it is turned
from the low sun, with no edge on a store's 20 cm grid, so it is not a store read and goes to the
lighting root-fix draft with that reading (owner, 2026-12-11; "Root light fixes after the castle's
window").
The castle's picks (Plan 0120's sheet, 2026-12-08; the owner then postponed the pictures to
here): tile 4, the cypress approach at noon (`--source outdoor --castle-shot approach --time
12:00 --lamp off --frames 301`, frame 300; the eye world (-416, 980, 556), yaw 0, pitch 14);
tile 7, the skyline at dusk (`--source outdoor --castle-shot skyline --time 18:30 --lamp off
--frames 301`, frame 300; (-570, 390, 698), yaw 45, pitch 12); tile 9, the cave castle's
crossing (`--castle-shot crossing --lamp off --frames 64`, frame 63; (482, 32, 72), yaw 0,
pitch 75), each `--headless --settled-start --render 1920x1080` at seed 1. Plan 0120's lane
committed these three as `castle`, `castle-skyline` and `castle-candles` in
`docs/images/shots.json` and the README (`9fed787c`), the orchestrator's call to keep or drop. At
the re-shoot `castle-candles`' tolerance becomes 0: its six renders were byte-identical, and
Plan 0093's G13 says a set whose every pair reads 0 keeps 0 (Plan 0120's close; 0.001 today).

### Plan 0090 owes a stamp scene and a reading of the key mean's fade-in (2026-11-18)

From Plan 0083's window 83b ("castle flickers badly" inside a castle placed a moment before)
and Plan 0086's flicker amendment. Owed: an architect amendment to
[Plan 0090](plans/0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md):
(1) a prefab stamped on the hills at noon, the eye inside, counting the pixels that break rules
1 to 5 over its settle; (2) the key mean's fade-in at an edit-cast shadow against the owner's
`F`, which since Plans 0133 and 0140 (the near light history and `KeyFar::Ray` gone) no world
face shows: the key mean is kept at an entity hit alone, so (2) is void unless a mean returns. The scene's flags
exist since Plan 0120: `--source outdoor --castle` stamps the fortress on the hills at start-up
(its Phase 1 followup names a pose). **Pick up:** before Plan 0090's lane (after 0092).

### Builds write less: one gpu test binary, smaller debug info (owner, 2026-12-01)

Two close reviews and three lanes left the desktop disk-bound (IO full-stall 73 %): each
`tests/gpu_*.rs` links the whole engine, about 40 links per gate per worktree. (a) Fold the gpu
tests into one or two binaries: an order of magnitude fewer writes and a smaller `target/`, but
`check-test-tiers`, `test-changed.mjs --binaries`, the gpu map and every plan's binary names move
to test-name filters. (b) `debug = "line-tables-only"` for test builds: one line, but
`-Csplit-debuginfo=unpacked` (2026-12-01) already keeps debug info out of the links, so read
`target/` size and link time before and after. Pick up: (b) as a quick reading when lanes are
idle; (a) only if `target/` stays a problem after the prune and the bfq + IOWeight fix.

### Reading rigs out of the default testbed: a flag census, then a removal chore (owner, 2026-12-04)

[Process review](reviews/2026-12-04-overcomplication-process.md) finding 5, question 6 (a):
closed plans left their reading rigs as fly-through flags and example arms. **What it takes:**
a census now (each flag and `SVET_*` variable of `flythrough --help` and the examples: the
plan that added it, who reads it today, keep, move behind a feature or into an example, or
delete), written as a table in a review file; then one chore that applies it. From today a
close moves or deletes its own rigs (architect close ceremony). **Pick up:** the census any
time (it reads, writes no code); the removal chore after Plan 0129 closes, which moves the
same files.

### Timing inside a phase as interleaved pairs or counts: a trial (owner, 2026-12-04)

[Process review](reviews/2026-12-04-overcomplication-process.md) finding 4, question 5 (a): a
timed phase reads its change as interleaved A/B pairs of one binary, or as a count (jobs,
rays, bytes), and absolute milliseconds are read once, at the tip, under the quiet gate.
**Pick up:** the next performance plan is written this way; its close review says whether
the pairs decided what the quiet batches used to, and the owner then adopts or drops it.

### A word cap on `nfr.md`, in a gate (owner, 2026-12-04)

[Verbosity review](reviews/2026-12-04-verbosity-docs.md) finding 4, question 4 (a): `nfr.md`
was cut on 2026-12-01 and grew 21 % in three days, by the close ceremonies; the rule alone did
not hold it. **What it takes:** a dev chore: a word cap on `docs/nfr.md` in a doc gate (a
proposal: 4,500 words, under today's size, so the chore's first step moves the newest close
narrations to their `docs/nfr/0N-<area>.md`), beside the plans index's 2,000-word cap in
`check-index-rows.mjs`. **Pick up:** now, with the other gate chores of 2026-12-04.

### `flythrough.md` points at `--help` and loses its flag copy (owner, 2026-12-01 and 2026-12-04)

Approved in the docs audit of 2026-12-01 and never entered anywhere; the page has grown from
13,210 to 16,229 words since ([verbosity review](reviews/2026-12-04-verbosity-docs.md)
finding 4). **What it takes:** a docs chore with a `dev` half: the long form of each flag
into the module docs `--help` prints, the page kept to keys, modes and worked commands.
**Pick up:** after Plan 0129 closes, which moves the files the flags live in.

### The codebase review's larger chores (2026-12-02)

From `docs/reviews/2026-12-02-codebase-health.md` section 2, what Plan 0130 leaves: the CLI
split by topic (`cli/mod.rs` and `cli/flags.rs` are one table cut at the 1 200-line cap);
`svet-script-wasm` dev-depending on the app crate `flythrough-logic` and `svet-tester` on the
whole `flythrough` lib; `frame/settings.rs` to `params.rs` if Plan 0125 did not rename it.
**Pick up:** the next plan that edits the CLI, or a chore lane when idle.

### llvmpipe on CI is built from the Mesa 26.2.6 tarball

Mesa 26.0.x's own SIGSEGV (2026-11-08); CI's Linux arm and the weekly soak build lavapipe from the
release tarball by sha256 in `.github/actions/lavapipe` (owner: no package source that cannot be
pinned). **Left:** the build comes out once the runner image ships Mesa 26.2 or later. The bisect
is in this file's history at `193cae15`.

### Renders on the RTX that differ run to run, and a headless pre-roll paced by the machine (2026-11-26)

The clip example (no queue, no clock) departs from frame 12 in about a hundred pixels run to run;
a settled start differs under load in one patch (the settle ends on chunks and jobs, not on the
light store, and the coarse pass ends on its 5 s wall box). The pre-roll's box and cap count wall
time, so a headless run's light depends on the adapter's pace; whether `--headless` takes
`--pre-roll-stepped` by default (it moves every golden after a boxed pre-roll, once) is the
parked question. **The reading:** departures over twenty runs, then one pass off at a time.
**Pick up:** when a golden or loop's check turns flaky. Long form in the archive.

### Windows draws the whole image two to three times darker than Linux

Noted 2026-11-15 (the owner's Windows run, v0.54.0, RTX on Vulkan, the window on the iGPU's
display): every scene about 2 to 3x darker. The code side is done (chore-surface-format: the
format and colour space logged and in `run.json`, 8-bit UNORM preferred, the exact sRGB decode;
the Windows run used `Bgra8Unorm` and a straight copy, so no code path explains it). **Left:** a
Windows and a Linux screenshot of the same pose compared by pixel values; equal bytes point at the
display or OS (HDR's SDR brightness, Vari-Bright). At the owner's next Windows check.
### The menu with a gamepad, in a window

Owed since Plan 0080's close (no pad at hand): one windowed run with a pad, Start through the
tree, South into the dig radius's edit mode, the D-pad stepping and repeating, East back, Select
for the stats. The headless tests cover the mapping. At the next window session with a pad.
### The F9 steps view drops the window to about 14 fps

Seen 2026-11-21 (`docs/plans/logs/0098.md`, scene A; RTX): the `steps` view drops the window to
about 14 fps and the compositor flags it unresponsive. Unread: the view's own pass, or a cheaper
path it disables. Pick up with the debug views (M7) or Plan 0138's editor.
### The forest dig at depth is checked by name on the RTX alone (2026-11-27)

From Plan 0105: the forest's bars at depth (`gpu_outdoor`'s `dig_depth::reading`) could not become
a soak test, since on lavapipe the rig's start alone took 25.5 minutes on a debug build. Lavapipe
holds the synthetic shaft and the fresh hole from above; no CI run sees the forest's sky at depth
or a dig into a shaft's wall from inside. **What it takes:** a forest rig that drains on lavapipe
inside the soak tier's time (unread: the drain's frame count there, whether a hole 7 m down holds
enough pixels at a quarter size); not an edited forest. **Until then** a plan that touches the held
estimate, the dig's hold or the temporal pass's dig path names those two readings on the RTX.
### `svet-dst`'s storm shrink fails under load (Plan 0129 close, 2026-12-05)

`storm::a_feed_that_skips_the_eviction_is_caught_and_shrunk_to_a_file` (Plan 0132) failed two
of three workspace quick runs at a 1-minute load of 16 to 19 during Plan 0129's tip check: the
shrunk file's replay read `pull` where the first run read `shadow`. It passed 3 of 3 alone, and
neither `svet-dst` nor `svet-world` differs from main there (`docs/plans/logs/0129.md`, Phase 5).
A deterministic shrink should not follow the load; something in the storm's run reads timing or
thread order. **What it takes:** the failing seed's two runs side by side, the check each step
reads, and the source of the order. **Pick up:** before the next plan in `svet-dst`.

### `the_underground_eye_streamed` passes without its leak, and its queue bakes one chunk in 240 frames (2026-11-26)

From Plan 0106's close (`docs/plans/logs/0106.md`, Phase 6b). The soak test bounds the direct
part's provisional leak at frames 60 and 240; on today's tree `direct` reads 0.0000 at every
frame, so the bounds hold with nothing to bound. Read, not explained: the whole stream is in place
at frame 1, and from frame 30 to 240 the queue's line stands at `baked 1 unbaked 925, depth 924,
waiting reach 16, hit chunks with no block 35`. **What it takes:** the queue's per-step line on
this rig for 240 frames (why 924 chunks stay unbaked; Plan 0109's blocked mark is a candidate);
then the causal form of the claim (the stream held behind a gate the test releases, as
`gpu_shutdown`'s `Gated` source). Not a simpler scene, no bound moved. **Pick up** before the next
plan that touches the column wait or the young visibility pair. Plan 0124 Phase 6b touches the
catch-up and adds a gated rig to `gpu_queue_reach` (the leak asserted before the release); this
soak test's own causal form is still owed.
### A second `Frame` on one rig does not drain its bake queue, and the dig rig's queue never drains

Two sightings, read in this order. **The dig rig** (Plan 0098's close): with the window's queue
flags the rig holds 102 to 107 chunks in view waiting after 30 000 frames on the RTX, because its
frames are submitted with no wait on the device, so its job loop reads back one submit in about
190 frames; "drained" and "waiting" are the same state on the RENOIR's runs. **What it takes:**
the rig's stepper polls the device a frame as the fly-through's loop does, then Plan 0098's landing
table read again on a truly drained queue. **A second `Frame`** (Plan 0094's Phases 1 and 2): on
the hills, the castle and the forest the queue did not drain in 30 000 stepped frames on a second
frame where a fresh process drained in 1200 to 3300; Plan 0094 runs every arm in its own process.
Read before any gate test shares a rig between two frames.
### A dug chunk's settled light differs from a one-shot bake

Read 2026-11-10 (Plan 0060 Phase 3, `a_dig_is_never_withdrawn`): after the dig settles, chunk
[2, 0, 0] differs from a one-shot bake of the edited world; the other chunks match. Not the
withdrawal and not the order (the same under both). A guess: a neighbour whose light reads the dug
chunk is not re-baked after the dig, or is re-baked before the dig's own job lands. **What it
takes:** a headless test that digs, settles and compares every chunk with a one-shot bake, then a
fix in the live queue's dirty-neighbour rule. Added at the owner's call (2026-11-11).
### Mouse pointing and text events for the apps' menu

Parked 2026-11-16 (Plan 0080's question 4). `svet_app::Input` reports no cursor position and no
text events, so the menu is keys, wheel and clicks, and its palette types from `KeyCode` (wrong
letters on a non-QWERTY layout). **What it takes:** `Input::cursor` from `CursorMoved`, the cursor
unlocked and shown while the menu is open (the Wayland grab quirks), a hit test per row,
`KeyEvent::text` as bytes for the filter. **Pick up** with "The in-window menu's future beside the
inspector" (Later apps), or when a non-QWERTY layout types wrong. A reference for the pointer-driven
form: The Far Lands' inventory panel (click into a slot, drag onto a slot, a search box;
[`reviews/2026-12-02-far-lands-render-distance-and-menus-look.md`](reviews/2026-12-02-far-lands-render-distance-and-menus-look.md), menus 1 and 2).
### A documentation site

Parked 2026-11-11 (owner: "will address this later"). A public site (Starlight, rustdoc beside
it, mermaid built in CI, a Pages workflow); Starlight's npm tree falls outside `cargo deny`, mdBook
is the lighter alternative, so an ADR. A cheap first step needs no site: four numbered guides in
`docs/` (get started, build, a first consumer, the threads), each under a page. **Pick up** when
the owner asks.
### A consumer's settings file in the render example

Parked 2026-11-12 (owner, at the settings-menu interview). The fly-through and the tester keep
render settings in a TOML file through an app-side field table
([Plan 0073](plans/0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md),
ADR-0058); the engine stays file-free (ADR-0055). An example showing a consumer doing the same
belongs in [Plan 0071](plans/done/0071-the-consumers-path-a-render-example-a-renderer-tested-alone-names-and-errors.md)'s
render example or beside it. Pick up after Plan 0073 closes, if 0071 has not taken it.
### Per-job performance tracking: reserve, retire and scopes per streaming and bake job

From another voxel engine (2026-11-19): a job's scopes drawn over its reserve-to-retire span. Our
streaming workers and bake jobs are timed as stages and per-second lines, never as one job from
its queueing to its retirement, so a job that waits long and runs short reads the same as one that
runs long. **What it takes:** a job id and a reserve and retire frame index on each job, recorded
into the profiler's frames as a span on the job's worker lane; a tally of jobs retired late per
second on the HUD. Size S on top of Plan 0091, which leaves it here. **Pick up** after Plan 0091,
when a streaming or settle entry asks why a chunk arrived late.
### World-space debug lines: lines, boxes and a highlighted voxel over the frame

From another voxel engine (2026-11-19). We have a cutaway view, the HUD's text grid and the entity
mark (ADR-0074); no way to draw a chunk's box, a sweep's path, a light's reach or a job's chunk in
the world. **What it takes:** a line list the app fills each frame (world-space segments with a
colour), drawn by one pass after the composite and depth-tested against the hit buffer's distance;
`svet-render` owns the pass, the app owns the list. Size M. M7's debug views (material ids, coarse
grids, flags) need it as their canvas; Plan 0091 leaves it here. **Pick up** with the first M7
debug view, after Plan 0138.
### A typed command line in the window, on the inspector's words (2026-12-02)

From [`reviews/2026-12-02-far-lands-render-distance-and-menus-look.md`](reviews/2026-12-02-far-lands-render-distance-and-menus-look.md) (menu 4): a slash-command console
with a completion list of commands and their arguments (`/time set <sunrise|day|noon|...>`), a
history of answers, and unknown commands in red. Our palette finds and flips an entry but takes
no argument. **What it takes:** the palette accepts a typed line in Plan 0118's protocol words
(`set time 21:00`, `flip lamp`), completion from the key table, the answer as the notice row;
one grammar for the owner, the agents and the inspector; apps only. Needs text events ("Mouse
pointing and text events", above). **Owner-decided
2026-12-02 (a):** the palette accepts typed protocol lines with completion from the key table;
not dropped in favour of the inspector alone. **2026-12-11:** Plan 0138 Phase 3 builds the
console in the editor; the bare fly-through's palette waits on the owner's answer at Plan
0138's window (whether the `Tab` menu stays). **2026-12-12:** it stays, with the `F2` pages
(window 0138a). **Pick up:** now; Plan 0138 closed 2026-12-12.
### The editor: iterate after Plan 0138 (owner, 2026-12-12)

At window 0138a: "Editor is great, this is the way to go. We will iterate on it, but overall
good." Every region was kept and the arms picked (every group with a search, the glance over
the view, a click or `Tab` into the view); the `F11` look, the trackpad and the console drew
no comment of their own, so nothing names what the next round changes yet. **What it takes:**
a short interview on what he reaches for first in the editor, then a plan per round, each
ending in a window. **Pick up:** now;
[Plan 0138](plans/done/0138-one-editor-window-around-the-fly-through.md) closed 2026-12-12.

## Close-review leftovers, by plan

Small items a close review found, none blocking, each a reading or a fix when its area is next
open. An item leaves when it is done or a plan takes it; the chore and test items of 2026-12-03
went to Plans 0128 and 0130.

### Plan 0142's leftovers (close review, 2026-12-15)

From [Plan 0142](plans/done/0142-band-reads-surface-cells-the-window-removals.md) (readings in
`docs/plans/logs/0142.md`).

- **The far copies' placement against their full detail is no longer claimed.** Done-when 9
  rewrote `far_field_source.rs`'s `far_copies_hold` to compare the coarse path with the same
  plants' copies rebuilt from each prefab: both go through `PlantedSource`'s placement, so a
  wrong turn or anchor of a copy would pass. The old claim (each plant cell of the world's
  downsample has one of the coarse path within a cell) still holds under the half rule.
  **What it takes:** a third path in the test, every item rebuilt under `FAR_RULE`, read
  against the downsample within a cell as before. **Pick up:** the next change to
  `svet-world`'s plant far copies or the fly-through's trees.
- **Done-when 8's "each class at most main's" was read against main at rest only.** On run1's
  pan the tip's out-of-range shares (near 0.144 to 0.145 %, band 0.494 to 0.504, far 0.278
  to 0.279) sit inside the Phase 3 binary's `nostore` controls (0.144, 0.477 to 0.569, 0.279
  to 0.281), the per-voxel band as shipped, but that binary is not main. **What it takes:**
  main's run1 pan, three runs, beside the tip's. **Pick up:** with the far-shimmer entry's
  next reading.

### Plan 0136's leftovers (close review, 2026-12-13)

From [Plan 0136](plans/done/0136-full-resolution-lighting-and-the-filter-cut.md) (readings in
`docs/plans/logs/0136.md`).

- **Floor's denoise line is missed outdoors on the RTX**: 3.31 to 3.43 ms against 2.0 in the
  forest, the hills and the ruins at rest, 3.0 to 3.2 ms of it the temporal pass over
  960 x 540; the cave under the lamp reads 2.02 (the a-trous 1.80). Disclosed, not tuned
  (the plan's Phase 5, done-when 4). The lighting line beside it has room: 0.2 to 1.8 ms of
  4.0. **What it takes:** the owner's word on one of two: the two lines are re-cut (lighting
  and denoise hold 6.0 ms between them and the pair reads 3.6 to 5.2), or a perf pass on `temporal.wgsl`
  (a `profile-top.mjs` reading of what its 3 ms is at a stored pixel, which needs no
  reprojection of a traced mean). **Pick up:** with Plan 0110 (the math hot paths), or sooner
  if the Floor frame's wall line reads over 16.6 ms at ratio 2.
- **The frame's wall line is unread at ratio 2.** "The frame, wall p50, while in view waits"
  (`docs/nfr.md` section 2) was last read at ratio 1.5 with the half tier. The tip's batch
  read the GPU scopes; 13 of its 16 cells ran under the stale 3.30 GHz CPU cap, labelled, and
  their wall figures are indicative (the owner's rule of 2026-12-13: a capped CPU never
  blocks work). **What it takes:** one quiet, uncapped run of the line's own command per
  scene. **Pick up:** at the next tip batch of a render plan; it holds nothing.
- **`dig_depth`'s reading miscounts the held pixels.** `gpu_outdoor/dig_depth.rs` counts a
  `dig_held` pixel as a moments' w in `[2, 3)`; a pixel that passes around the filter now
  carries `KIND_PASSES` (4) more, so a held pixel with no ray reads 6 and the printed "dig_held
  pixels" line undercounts (by the code; not run). A reading (`#[ignore = "reading"]`), no
  gate test. **What it takes:** the kind taken modulo 4 there, and one run of the reading.
  **Pick up:** before Plan 0131's Phase 2 reads a landing with it.
- **Words the removal left stale in source comments** (none asserted): the fly-through's module
  doc and `upscaler_picks_the_kind_and_scale`'s doc name a default scale of 1.5
  (`cli/mod.rs`, `cli/tests.rs`), as do `examples/settle.rs`, `tests/support/showcase.rs` and
  `tests/support/settle/mod.rs`; `gpu_far_field.rs` `lit_pixels` still takes a `light` grid
  and names `composite.wgsl`'s `downsample`; `LightWeights`' doc says "under both" of one
  filter; `tests/support/media.rs` and `gpu_sun.rs` name a lighting tier; `hud/notice.rs`'s
  `value_of` example is `lighting half`. `svet_render::debug::light_hit_positions` is now
  `hit_positions` under a second name. **What it takes:** a chore, comments and one accessor.
- **`light_history_far`'s question is open.** Its doc line asks whether the far rest needs
  the history with no spatial filter on its stored light; Plan 0133 left the question for
  this plan's filter and this plan read nothing for it (`far_rest`, the one reader in the
  filter, left). **What it takes:** a rig that renders the row on and off at a far face at
  rest (the stair rig `far_rest_reading` was retired with its tests on 2026-12-16; it is in
  the history at `ecf76491`), read for what the eye would see of the difference, at the
  render resolution. **Pick up:** with Plan 0137's Phase 1, which reads the far by term on this tip.
- **The arms Plan 0133 listed** are dated in "Unpicked arms, each with the date it leaves
  by" (Performance and the frame). This plan adds no arm.
- **Performance differs from Floor in its output hint alone** since Floor took ratio 2
  (`settings/tests.rs` `the_default_is_the_floor_and_the_profiles_differ_in_their_rows`).
  Since Plan 0136 it draws Floor's image exactly (0.0000 % of pixels differ on lavapipe;
  `gpu_golden`'s `performance_profile_golden` asserts that, chore-soak-green). The owner keeps
  the profile (2026-12-15); whether it stays a row is the settings split's.
  **Pick up:** the settings split.
- **`emission_lands` and `fresh_lands` keep four taps** (`hitrec.wgsl`: the pixel and its
  three neighbours toward + x and + y, what the full tier read, so FSR 2's reactive marks are
  the window's). With one grid the own texel may be enough. **What it takes:** the reactive
  mask's tests (`gpu_fsr2`) with one tap. **Pick up:** when FSR 2's marks are next open.
- **The soak tier is unread at the render resolution** beyond the 37 soak tests Phases 2 and
  5 ran by name: every test that built a default `Frame` ran the half tier before. The weekly
  soak is the net; a red test there is this plan's.
- **The owner's window, not reproduced headless:** black holes in the far land at High at
  R1's pose (both arms draw the same black before the far field holds a level), and a far
  wall lit as a hard bright rectangle through the canyon's shadow (where no layer of the sun
  term holds a computed cell the read returns lit). Both are the unfilled far's:
  [Plan 0139](plans/done/0139-far-field-fills-fast-with-a-stable-stand-in.md) read them; the
  stills are under `~/Work/svet-live-archive/owner-stills/plan-0136/`.
- **The plan's four `filter` tests read 24 to 38 s in the close's gate** (`gpu_far_field`
  `filter::the_composite_takes_its_own_texels_light` 37.7 s, `a_stored_pixel_is_no_tap` 31.3,
  `stored_light_passes_around_the_filter` 30.7, `the_lamps_light_is_still_filtered` 24.2), under
  the 3.30 GHz cap at load 6.7, so indicative (`docs/nfr/07-startup-and-build.md`). **What it
  takes:** the four alone, quiet and uncapped; one still over 10 s is shortened, or takes the
  soak mark if another gate test holds its mechanism. **Pick up:** the next gate-time chore.
- **Lane rule 6:** one shared hold of the whole gpu tier ran 2152 s after the merge of main
  (the path map took every gpu binary where two were named). Not projected; a note for the
  orchestrator's rules, not a code item.

### Plan 0140's leftovers (close review, 2026-12-13)

From [Plan 0140](plans/done/0140-entities-cast-sun-shadows-under-the-default-key.md) (readings
in `docs/plans/logs/0140.md`); the walk's levers not taken are under "The sun walk's levers
not taken" above.

- **An entity's sun shadow is absent for one frame after a history reset** (the first frame,
  a resize, `Frame::reset_history`). A near cube face casts the key ray there
  (`shade.wgsl`'s `key_from_store` is false), the light pass runs no entities' walk, and the
  temporal pass shows the reset mean's seed, the far estimate (`pair.wgsl`'s `key_mean`), not
  the ray's sample. Read from the code, not from a run. **What it takes:** the walk's share on
  the cast branch too (or the share multiplied into the seed), and a test that reads the
  first frame after a reset. Pick up with the next entities plan in the light pass.
- **No bar reads** the disc penumbra's width from a cast ray (shown at an entity hit alone)
  or a tree shadow's travel with the sun
  (the tests read the ray's geometry under `KeyFar::Ray` and left with it; the world's sun
  shadow is the column horizon's, read by `gpu_sun`'s `key.rs`). `lighting.key_far` is listed
  inert in the settings walk (the live queue): its one gate test of the image is
  `a_records_landing_at_the_far_is_one_fade`. The `key_cap` row left with the flag-removal
  chore (2026-12-15), so no test of it is owed.
- **This plan's arms** (`penumbra`'s `approach` and `key_history` off its default; `key_cap`
  left with the flag-removal chore) are dated in "Unpicked arms, each with the date it leaves by".
- **The budget batch was read loaded under the 3.30 GHz CPU cap** (`docs/nfr.md` section 2,
  indicative): re-read `off` and `hard` quiet and uncapped with the next light-pass batch.
- **`shoot-images.mjs --check` was not run at the close** (the GPU turn was another lane's).
  The shots that draw an entity are `walkers` and `spider-walk`, in the showcase; a key light
  there would put a shadow under the spider that the committed clips lack. Read them at the
  next check.
- **The low sun was not judged** at window 0140a; the stills at 17:15 are in the lane's
  `live/p2-stills/`.
- **Nit:** `scripts/rehearse-window.test.mjs` still uses `--key-far ray` in its fixture
  strings (any flag would do).

### Plan 0133's leftovers (close review, 2026-12-13)

From [Plan 0133](plans/done/0133-the-removals-the-light-history-the-field-look-the-unread-gpu-work-and-the-bake-slice-as-three-numbers.md)
(readings in `docs/plans/logs/0133.md`).

- **The field look's readers are still in the tree** (the log's Phase 2, "Left for later"):
  `MaterialFlags::CRISP` with the `.rig` grammar's `crisp` and `--crisp`, the cracks view
  (`ViewMode::Cracks`, `CrackShares`), `--thin-rig`, `--seam-rig`, `--band-census`,
  `svet-runtime`'s `startup::Stage::Field`, `SyncStats::pack_us` with `Stage::Pack`, and
  `debug::MarchTimer`. Nothing reads them since the field left. **What it takes:** a chore;
  `CRISP` is public API of `svet-world` and `svet-assets`, so the changelog names it. The
  flags' cap in `scripts/budgets.json` falls with it.
- **This plan's arms** are dated in "Unpicked arms, each with the date it leaves by"
  (Performance and the frame). `lighting.history`'s `gradient` changes 706 and 941 pixels at
  the far rest under a turning lamp and none in a still frame.
- **No gate test reads the far rest's history.** The near-history tests left with the arm;
  what they asserted (`Frame::reset_history`, the edit box's kill, the reprojection, an
  exposure step killing nothing) still runs at the far rest, read only by the soak test
  `a_still_camera_keeps_its_history` (`a_far_staircase_keeps_its_history` left with
  `KeyFar::Ray`, Plan 0140). No committed
  test tells `gradient` from `edits` there: the soak test
  `the_lamp_light_that_left_the_cone_drops_in_each_history_mode` passes with both modes on
  the same frames. **What it takes:** one rig under 10 s at the far rest (a reset, an edit, a
  lamp turn), or the row's removal. Pick up with Plan 0131's Phase 2 (Plan 0136 closed without it).
- **`gpu_sun`'s shared `frame` helper lost `light_history: true`** and its call sites pass;
  they were not read one by one for whether each still reads the key ray's mean or passes on
  the far estimate alone (`the_penumbra_holds_still_on_the_long_history` among them). **Done
  2026-12-13:** Plan 0140's Phase 4 read them, a row a test (`docs/plans/logs/0140.md`, Step 3).
- **`a_dig_changes_nothing_outside_its_reach`** (`gpu_outdoor/flicker.rs`, soak) was not run
  after Phase 6; the next weekly soak reads it.
- **The hills' frames until no chunk in view waits are two-valued** on the base and the tip
  alike (353 against 1254 and 1381 on the base; `docs/nfr/02-frame-budget.md`): a rest of 26
  to 48 chunks in view waits until the queue is near empty, or does not. Unexplained; the
  timing batch ran under the 3.30 GHz cap. Pick up with the live queue's next plan, and
  re-read the pairs uncapped then.
- **Nit:** `apps/flythrough/examples/hero.rs`' module doc still says only `--look field`
  mirrors the field's band slots; both are gone.

### Plan 0138's leftovers (close review, 2026-12-12)

- **The editor's frame against the bare fly-through's is not read at a usable load**
  (`docs/nfr.md` section 2): three interleaved pairs, loaded, the third under the 3.30 GHz CPU
  cap; GPU 1.15, 1.15 and 1.00. egui's CPU scopes read +0.45 ms with the panels shown. The GPU
  p50 sums the run's own pass timers, so egui's GPU pass is in no reading, and ADR-0115's guess
  of under 0.3 ms of GPU is unmeasured. **What it takes:** a GPU timer (or a profiler scope and
  a Tracy capture) on the egui pass, then a quiet, uncapped re-read, as Plan 0138's readings log
  (Phase 6) ran the pairs. Pick up at the editor's next round.
- **`gpu_bloom_golden::bloom_floor_hall_golden` (soak) fails on main**: 1.0556 % of pixels past
  2/255 on lavapipe (llvmpipe, Mesa 26.2.5) at main 16125cb8 and on the lane alike (Plan 0138's
  readings log, Phase 6); Plan 0138's diff touches nothing it renders. Read it at the next soak
  pass: a re-bless if the hall's light moved by a plan, a fix if not.
  **Done 2026-12-15:** moved by Plan 0033's merge, then Plans 0136 and 0142; re-blessed
  (chore-soak-green, `cc771821`).
- **Nit:** `apps/editor/tests/gpu_editor.rs`' doc comment still guesses about 40 s; it read
  25.1 s on lavapipe under a shared hold.

### Plan 0120's leftovers (close review, 2026-12-09)

- **The integer-only gates miss two castle files**: `flythrough::castle`'s
  `the_castle_generator_holds_no_floating_point` lists `apps/castle/src/*.rs` by hand without
  `dressing.rs`, and `scripts/check-determinism.mjs`' generation list lacks `dressing.rs` and
  `hall.rs`. Neither names a float today. Fix: read the directory in both, a chore.
- **The hills lose their coarse path and direct halo under `--castle` and `--vox`**: the outermost
  `StampedSource<ClearedSource<_>>` answers `chunk` only (Plan 0120's Phase 1 followup).
  Pick up with the LOD shell from the coarse path ("A LOD chunk is a full generation" above) or
  Plan 0033's far copy of a stamped source, whichever comes first.
- **`castle_vector` builds every tile and the 1100 chunks of the cave's box**, not only its own
  tiles as Plan 0120's done-when 2 wrote; it holds the 10 s bar (7.7 to 8.2 s alone at the
  close, loaded). Trim it only if it crosses the bar again.
- **Nits**: `apps/castle/tests/palette.rs`' `the_stages_partition_the_castle` comment still names
  the keep and its west tower (gone since Phase 3); `apps/flythrough/src/cli/mod.rs`' usage line
  lists the castle shots without `approach` and `skyline`.

### Plan 0115's leftovers (close review, 2026-12-08)

From [Plan 0115](plans/done/0115-vegetation-forms-clumps-vines-and-flowers-as-voxels-with-a-rich-detail-form.md)
(readings in `docs/plans/logs/0115.md`).
- **The vined chunk misses `docs/nfr.md` section 5's 2x line**: 4.4x the plain chunk at the
  mouth and 6.5x on the surface after the sites (Phase 4b, loaded), the hills' halo the most of
  it. `--vines` stays off; its flip is "The vines' default flip" under Plan 0124's leftovers.
- **The floor form's frame cost on the RTX at Floor is unread:** every delta against the bare
  hills lies inside the bare arm's spread under load 15 to 40, so the plan's "under 0.3 ms" is
  neither met nor missed; the RENOIR reads +0.1 ms for the vines at Portable, repeated. **Pick
  up:** a quiet RTX pair of `bare` against `woodsvines` (`live/cost/batch.sh` on the lane's
  tree) when a quiet window is scheduled, or with Plan 0127's cost readings.
- **`vegetation_floor.png` defends the vines more than the clumps:** from the `inside` spawn
  the clumps lie 130 to 190 voxels out, not readable at 320 x 180. A pose with a clump near the
  eye when the golden is next re-blessed.
- **The unpicked `--woods sizes` and `biomes` (Plan 0122) reached the next close in their
  area:** the backlog's "`--woods sizes` and `biomes` readings owed before either becomes a
  default" (Plan 0122's leftovers) names their question. **Kept (owner, 2026-12-08):** `sizes`
  carries the trees' variety and `biomes` the regions a later world needs; both stay settings
  until that reading makes one a default. This plan's own arm for the next close: `--vines`
  (off; its question is the wall-time bar above).

### Plan 0129's leftovers (close review, 2026-12-05)

From [Plan 0129](plans/done/0129-an-engine-runtime-layer-out-of-the-testbed-the-streaming-radius-the-queue-step-the-start-up-stages-and-the-entity-pool.md)
(readings in `docs/plans/logs/0129.md`).
- **The quiet RTX start-up pair is owed.** The plan's before and after of the first frame ran
  loaded (three lanes): one binary spread 7.3 to 26.8 s, so section 7's line is unread for the
  move. **Pick up:** the next quiet window; the base binary is main `d2fae043`, the tip the merge.
- **`entity_pool::MirrorPool::queue` is read by nothing** (`crates/svet-runtime/src/entity_pool.rs`,
  carried over from the fly-through's type): `EntityMirror` writes through its own queue. Drop
  the field and its pin at the crate's next surface change.

### Plan 0124's leftovers (close review, 2026-12-05)

From [Plan 0124](plans/done/0124-unbaked-faces-and-the-near-wait-a-graded-sky-answer-and-the-light-reach-streamed-first.md)
(readings and the close review in `docs/plans/logs/0124.md`).
- **Phase 6b's mechanism unread outdoors.** At G2 and FF the columns never turned final in 1 800
  frames, so no catch-up ran and none was cleared in either binary; the stills showed no harm.
  Plan 0124's question 3 (open, the code runs on (A)). **Pick up:** a pose that reaches final columns
  (after Plan 0132 or Plan 0033), or (B) at the owner's word.
- **LOD-only chunks pay the whole decoration pass** (routed to Plan 0124 on 2026-12-03, never
  placed): a `WorldSource` hook for an LOD-only load, default `chunk`, that `Vined` answers from
  its inner source; an ADR (rejected: decorated mips; cost: vines appear at promotion). Readings
  in `docs/plans/logs/0121.md`. **Pick up:** with the vines' default below, or the next
  streaming plan.
- **The vines' default flip** (`--vines`, off since 2026-12-03; Plan 0115): flip it back only
  against a wall-time bar on the switched pre-roll (`pre-roll: ... ms of steps`), read with the
  reach streamed first (now the default) and the hook above. **Pick up:** after Plan 0115's
  Phase 4b (the anchor search from sites, amended 2026-12-08), with the hook.
- **The budget raises the plan's growth needs** (check-budgets fails on 7 counts at the close;
  the counts are in the readings log, "Close-review fix pass"). The owner's call at the merge;
  `no_record_sky` and `no_record_hold` (2 flags, 2 rows, 2 fields) stayed at Plan 0133's
  close (2026-12-13): its walk read `no_record_hold` live under the defaults, and the caps were
  lowered there to the counts.

### Plan 0130's leftovers (close review, 2026-12-04)

From [Plan 0130](plans/done/0130-the-loose-ends-after-plan-0125-examples-scripts-comments-small-fixes-and-the-tests-they-owe.md)
(readings in `docs/plans/logs/0130.md`).
- **The two test-support `SyncNow` traits still take the device and queue**
  (`crates/svet-render/tests/support`, `apps/flythrough/tests/support`; 178 calls; the
  fly-through's trait ignores them). ADR-0105's `HOLDERS` gate reads the public surface, not test
  support, so nothing fails. **Pick up:** after Plan 0132 closes (it edits the same test files),
  as one mechanical pass onto `svet_render::test_support::sync_now(gpu, world)`.
- **A README edit selects nearly the whole workspace in `test-changed.mjs`:** `crossReads` finds
  the README read by svet-world's crate doc, svet-app's and svet-render's example tests, and a
  read selects the reader and its dependents. Correct, but no current read can change a
  dependent's behaviour (a test file or a doc attribute). **Pick up:** when a docs pass's
  quick tier is felt: a read from `tests/`, `examples/` or a `#[doc]` attribute selects the
  reader alone (`package(...)`, not `rdeps(...)`), with a self-test.
- **`check-determinism.mjs`'s `hash` rule misses a field whose name the crate also declares
  with another type** (`coarse.rs`'s `cells`, collected and sorted anyway). The other
  `RandomState` maps in `svet-world` stay: the rule reads each of their iterations as
  order-free. **Pick up:** the next time the script grows a rule, resolve fields by their
  struct.
- **The prefab-collision refusal has no test** (`app.rs` and `run/keys.rs`, the placement's
  `register_prefab` calls): forcing one needs two prefabs with one 64-bit id. **Pick
  up:** a test that registers one id twice, when the placement path is next open.
- **The bloom drop's 27.6 MB at 1080p is arithmetic** over `Bloom::bytes`' sizes, held to 0
  while off by `gpu_bloom::the_chain_off_holds_no_texture`; the Budgets line's `--census`
  reading was not taken (`--census` prints the brick census). **Pick up:** if a VRAM census
  of the frame's textures is ever added.
- **`gpu_look`'s contour reading lost its byte-exact check of `look_contour.png`;**
  `contour_golden` holds the same render at the goldens' tolerance (0.1 % of pixels over
  2/255). A nit: restore an exact check only if a contour regression slips under it.
- **`Run::cycle_profile`'s doc lists the LOD radius among the fields that wait for a restart;**
  `lod.r_full` is a `Live` field the cycle does not set, carried by `build.residency`, which
  the row names. A nit for the next edit of `run/profile.rs`.
- **`bake`'s and `strip`'s readings from before v0.96.0 read the library's lighting** (store
  read `face`, weights `normal`); from v0.96.0 they start from `default_lighting()`. Compare
  across the change only with the flags set explicitly.

### Plan 0128's leftovers (close review, 2026-12-04)

From [Plan 0128](plans/done/0128-the-gate-tiers-slowest-tests-read-quiet-cut-by-shared-fixtures-or-soak-marked-and-no-gpu-test-passes-by-skipping.md)
(readings in `docs/plans/logs/0128.md`; the close gate's undisturbed reading, 958.6 s, in
`docs/nfr/07-startup-and-build.md`).
- **Tests at the 10 s line alone.** `gpu_golden::primary_golden_shows_the_carve` 9.76 s and
  `gpu_bake::a_piece_reads_what_the_whole_world_reads` 9.54 s quiet; `gpu_fsr2`'s
  `locks_form_on_the_stripe_edges` 9.9, `gpu_walk`'s `a_ray_past_the_full_brick_...` 9.9 and
  `gpu_sun`'s `the_open_floor_reads_pi_...` 9.8 loaded (11.4 to 11.7 s in the close gate). One
  more test or a slower Mesa puts them over. **Pick up:** read the last three alone and quiet,
  and cut by a shared frame or a smaller rig the first time any of them grows.
- **The CPU tests over the line that Phase 3 left:** `determinism::castle_vector` and
  `biomes_vector` (23.8 and 23.6 s in the close gate), `castle::the_castle_loads_through_the_scene`
  22.0, `path::the_castle_path_flies_in_air` 18.2, `structure_tests`'
  `the_ghost_is_a_coarse_copy_in_its_frame` 16.7 and `the_built_castle_has_an_icon` 14.7,
  `planted::a_giant_survives_the_far_levels` 13.2, `the_forests_direct_halo_is_the_default`
  12.6, `tiled_far_copies_are_the_cube_ones` 10.8. They stay in the gate (the SOAK rule's
  Windows arm), 3.6 to 4.2 s alone where read. **Pick up:** the disk fixture of
  `apps/flythrough/tests/support/fixtures.rs` for the castle's build, if the quick tier times
  them out under load again.
- **`gpu_shutdown`'s 34.6 s on the RTX is unexplained.** Before Phase 4 its spawned children
  took the machine's default adapter: 1.4 s alone, 34.6 s in Phase 2's gate. On lavapipe
  (`--adapter llvmpipe`, Phase 4) the quitting test reads 5.96 s alone and 8.0 s in the close
  gate, so the gate no longer pays it, but why an RTX child slowed 25 times beside the lavapipe
  group is not read. **Pick up:** if a test or the tester launcher spawns a child on the RTX
  beside other GPU work again (a context contention on the NVIDIA driver is the guess).
- **The three `sole:` marks were not re-read quiet** after the mark
  (`fsr_follows_the_eyes_moving_exposure`, `a_benchmark_warms_up_from_the_first_world_frame`,
  `a_source_switch_shows_the_loading_frames_before_the_new_world`; Phase 2's 12.4 to 12.8 s).
  **Pick up:** with the next quiet gpu-tier reading.
- **`gpu_sun`'s `reading::reads_a_thin_far_walls_leak` compares nothing** under the default
  far source (`KeyFar::Column` casts no key ray to lift), as Phase 5 found for the staircase.
  **Done 2026-12-13:** removed with `KeyFar::Ray` (Plan 0140, Phase 4).
- **Three soak tests fail before and after the floor's change alike** (Phase 5, under
  b53fc86f): `flicker::a_fresh_hole_holds_its_value_until_its_light_lands` (1.68 % against
  0.10 %), `the_forest_after_a_turn` (the sunlit floor settles in 60 frames, the headlamp's in
  33), `gpu_wobble::the_far_moves_no_worse_than_the_before` (hold +30: 98.77 % against 97.58 %
  + 1). Triaged in [the soak failures triage](reviews/2026-12-04-soak-failures-triage.md)
  (2026-12-04): all three passed CI's weekly soak at `11e4ee5a` and share the forest of seed 1,
  re-planted in the window (Plans 0116 and 0122). `chore-soak-forest` attributed all three to
  `6e4cfba7` and restated the turn and the wobble; the fresh hole is still red. **Pick up:**
  "The fresh hole's pose rules" in [the chore's log](plans/logs/chore-soak-forest.md) (owner,
  2026-12-05: the architect sets the pose's rules; no looser bar).
  **Read 2026-12-15** (chore-soak-green): the rules pick no pose on today's tree, and the
  turn test passes at `TURN_EYE`; "Soak tests red on main" above carries what is left.
  - **The forest's spawn now whitens a fresh hole on lavapipe** (A's white over 8 levels
    1.68 % against 0.07 % before the re-planting, the size `DigEstimate::Surface` read). The
    test moves to a pose that frames the old conditions, so the spawn's own look is undefended
    and nobody has looked at it in a window. **Pick up:** once the rules' step 1 names the
    input that carries the white, an owner look at the spawn's dig at `--sun 10,180`.
  - **`the_forest_after_a_turn`'s pose (`TURN_EYE`) has criteria in the log but no assertion**:
    a re-planting would fail it as a bar miss again. **Pick up:** the fresh hole's
    `above_frame` pattern, when that test is next open.
- **The weekly soak of 2026-12-06 at 4efd63bb: 7 of 148 failed** (orchestrator, 2026-12-08; log
  `~/Work/svet-soak-logs/2026-12-06.log`). Taken already: the two `gpu_wobble` tests (the rest bars
  re-read, a6681417; the far against the before, above), `a_fresh_hole_holds_its_value_until_its_light_lands`
  (above, `chore-soak-forest`), `thirty_schedules_of_256_steps_mirror_as_fresh_uploads` (the LOD-mips
  fix f4af924b, unconfirmed by a soak). Not attributed: `gpu_outdoor`'s
  `a_source_switch_leaves_nothing_behind` and its `_in_60_frames` form, and
  `ceiling::the_tunnel_exposes_for_its_walls_by_day` (exposure strength 344ea5d2 suspected, not read).
  **Pick up:** the next weekly soak on a main past 317bd691; any of the three still red goes to a chore.
- **The lavapipe threads' question stays open** (three against two; the owner's): the gate's
  wall is the lavapipe group's serial sum over its two threads.

### Plan 0126's leftovers (close review, 2026-12-03)

From [Plan 0126](plans/done/0126-the-caves-ore-at-several-brightnesses-a-few-veins-as-beacons.md)
(readings in `docs/plans/logs/0126.md`, Phase 2's quiet retake of reading 6).
- **RENOIR reads `three` slower than `one`**: on the cave's bench path at Floor, wall p50 +1.2
  to 1.9 ms and cpu p50 +1 to 2 ms in two quiet pairs, light samples written +9 to 10 % and the
  mirror sync's light placement +170 to 300 us, while no scope in the dumps' last 240 frames
  moves more than 0.13 ms; the RTX reads +0.07 ms. The kinds relabel ore only, so the same
  emitters were expected. No line breaks (RENOIR at Floor has no gate). **Pick up:** a
  `profile-top.mjs --against` diff over the whole path, not the last 240 frames, and why the
  samples written differ (the placement's order, or the run's own timing).
- **The kinds' order on screen has thin margins**: `ore_beacon_golden_orders_the_kinds` (soak)
  reads beacon/ore 1.157 and ore/dim 1.057 in display luma over 28, 15 and 47 pixels, and the
  order failed (0.977) when the store was baked within 1 chunk. Tone mapping and bloom compress
  the 12 : 1 : 0.25 radiance. **Pick up:** assert the order on the pre-tone-map radiance or on
  more pixels, the next time a cave golden moves.

### Plan 0125's leftovers (close review, 2026-12-03)

From [Plan 0125](plans/done/0125-the-api-surface-a-consumer-root-per-crate-the-scale-from-the-mirror.md)
(readings in `docs/plans/logs/0125.md`).
- **The compile time before and after** the plan (its Budgets' reading, a reading only) was
  not taken: read `cargo build --workspace` at `03e6e53d` and at the merge when convenient.

### Plan 0122's leftovers (close review, 2026-12-02; re-close 2026-12-03)

From [Plan 0122](plans/done/0122-tree-models-with-real-variety-size-classes-to-giants-and-a-first-region-map.md)
(readings in `docs/plans/logs/0122.md`). Its slow CPU tests are Plan 0128's.
- **`--woods sizes` and `biomes` readings owed before either becomes a default:** the far-field
  memory and the near census, the slow pan's hit pass, the RADV iGPU, the start-up (the grown
  items' build 3.4 to 4.6 s on 4 threads, loaded, against the 3 s line).
- **The vines on the switched outdoor start** (125 loading frames against 5) and **the vined
  hills' residency** (Plan 0121's leftovers): with the vines' wall-time bar in Plan 0124's leftovers.
- **The `profiler` build's bimodal outdoor start:** a Tracy capture with worker scopes when the
  loading screen is next open.

### Plan 0114's leftovers (close review, 2026-12-08)

- **The ruins' frame per profile is unread:** Floor on the RTX, the RENOIR at Portable and Rich
  on the RTX, at the `lake` shot (`docs/nfr.md` section 2); the orchestrator's tip batch.
- **The leaf-shadow styles under `--source ruins`:** the fly-through applies `outdoor_styles`
  (the hills' leaf row ids, 8 to 25) to the ruins' table, where those ids are other rows. Inert
  at the default `--leaf-shadow voxel`; `brick` or `absorb` styles the wrong rows. Fix: style
  by the scene's own foliage rows, or none, outside the hills.
- **The overgrowth's reach under a fast camera:** the Phase 7 conditional (a shorter stain and
  tufts if the fill is slow) stays open on the owner's "difficult to say"; its reading is the
  fast-flight entry's ruins run.

### Plan 0121's leftovers (close review, 2026-12-03)

- **The hills' rock-band early-out** reads rock where `OutdoorSource::material` can read a
  cavern in the band's lowest seven layers; fix with the next re-pin of `outdoor_vector`.

### Plan 0119's leftovers (close review, 2026-12-02)

- **The cost readings were all loaded:** owed quiet, release, three rounds: the chain at 3 and
  5 levels on the RTX at 1080p, and on the RENOIR at 720p (Portable stays at 0 levels).
- **The cave at the README `dig` pose does not settle on lavapipe** (443 s, "not settled after
  50000 steps"): read why before a streamed-cave golden is asked for.
- **The pull bound lives in the apps;** moving it into `AutoExposure::eye()` is an ADR-0081
  amendment.

### Plan 0071's leftovers (close review, 2026-12-03)

`gpu_one_frame`'s hash is pinned on this machine's lavapipe (Mesa 26.2.5); CI runs 26.2.6. If
the first CI run after Plan 0125's merge reads another hash, re-pin it from CI or compare by the
goldens' tolerance. The other items are Plans 0125, 0128 and 0130's.

### Plan 0112's leftovers (close review, 2026-12-01)

From [Plan 0112](plans/done/0112-the-rich-profile-and-the-voxels-colour-in-layers.md). Every
reading was taken loaded (1-minute load 1.8 to 39; the figures are in
`docs/nfr/02-frame-budget.md`, "The Rich profile and the voxels' colour per profile"). Owed in a
quiet slot, RTX, release, headless: Phase 1's re-read of the Rich profile against Floor (the
hills, the forest and the castle gate, three rounds; the castle's loaded Rich runs read over
Floor's range), and a quiet timing of `a_zero_row_leaves_the_composite_unchanged` (marked
`sole`, 13 to 95 s loaded; it leaves the sole mark if it reads under the 10 s line). Portable's
`composite` delta on the RENOIR (+0.075 to +0.195 ms against a guess of under 0.05) is accepted
as a reading. The grain stays an off setting in every profile (ADR-0090's Outcome).
### Plan 0091's leftovers (close review, 2026-12-01)

Its Phase 13 readings were all taken loaded (1-minute load 6.8 to 31.4; the figures are in
`docs/nfr/02-frame-budget.md`, "The frame profiler's overhead"). Owed in a quiet slot, RTX,
release, headless, three rounds: the `profiler` build's frame CPU p50 against the feature-off
build on the level and the `--glide 300` cave (the cave's 4522 scopes a frame are fifteen times
the line's premise); the `profiler` and `profiler-tracy` builds' added compile time; and the cave
dump's write time (7.5 s for 240 frames against 7.5 ms on the level: profile `Dump::write`'s
fold, engine view and aggregate before an agent or the window's `profiler dump` entry leans on
it). Plan 0117 cut the queue step to 0.76 to 1.01 ms a frame in the cave glide; the 1.0 ms line
stands (`docs/nfr.md` section 2).

### Plan 0117's leftovers (close review, 2026-12-02)

From [Plan 0117](plans/done/0117-the-streamed-caves-main-thread-measured-then-cut-the-belts-copies-alloc-light-place-update-and-the-queues-forget.md)
(readings in `docs/plans/logs/0117.md`). **Waiting for the 12 s pre-roll to come back** (a boot
or a fix; every run since 2026-12-02 reads 50 s): Phase 4b's pairs (under Plan 0096's), Phase
8a's `--sync-ms 5` against 6 (the owner's budget question), the cave's frame against 16.6 and
33.3 ms, the census spike (21.25 ms; a render-thread `wait` over 0 reopens it). Also: the
outdoor's main-thread mean, one boot, both binaries quiet; in view landed in the forest (Phase
7a's cut should show there).

### Plan 0111's leftovers (close review, 2026-11-28)

- **Phase 6g** (the render thread never waits on the workers' queue lock) **and 6h's cut half**
  were not run: pick up on a loaded tester run whose `slow frame:` lines are `update`-led or
  copy-led with 20 or more writes.
- **`alloc` p99 over its 3.0 ms line** reads the sync budget while it binds (Plan 0117's
  ruling); open: a reading where the budget does not bind. The hitch line is read at 720p only.

### Plan 0109's leftovers (close review, 2026-11-27)

- **A dropped mark un-passes a chunk** (`QueueRead::passed`); unseen; with the next plan that
  moves the coarse pass's end.
- **Two branches of the rule have no CPU test** (`quiet_until`'s reset, `BlockedMarks::untracked`).
- **`RUN_BOUND` (440 s)** is sized on gate children alone; resize at the next change to
  `gpu_shutdown`.
- `bake/held.rs` and `shaders/temporal.wgsl` stand at 1197 of 1200 lines: the next change splits.

### Plan 0108's leftovers (close review, 2026-11-27)

- `--source cave` under `near` in a window is unseen (one launch at the owner's next sitting).
- No gate test starts the fly-through under `near` (one headless start beside `gpu_loading`'s).
- The in-view wait after the first frame was read once an arm, loaded: three starts quiet.

### Plan 0107's leftovers (close review, 2026-11-27)

- No test asserts the first selection's sizes against the upload's (`GpuWorld::select`).
- `mirror pack` shows on a bounded scene with no streamer: hide it or say so.
- The held images reach the 64 MiB cap in the cave bench (1.9 to 3.3 % refused); the cap was
  never re-read (with "A long pre-roll fills the workers' image cap").

### Plan 0105's leftovers (close review, 2026-11-27)

- **The edit's wait against its line, quiet:** Plan 0099 Phase 6d's `--dig-at` pairs on the RTX
  at load under 2, into `docs/nfr/04-edits.md`; before the next tester archive.
- **The shader's read of the dig's mark has no gate test** (soak tests only).
- A whole dig's look (a darker ring for two frames, 1.37 % of the hole black before the
  landing): if the owner names a dark blink.

### Plan 0101's and 0099's leftovers: the record by rule, the bake thread (2026-11-26)

- **A ruled record's border under a moving camera** is unread; the `faceless` set has the
  border's dependence too.
- **The in-view landing follows the pre-roll's length** by about 20 s: a rig that pins the
  pre-roll to a step count before the next plan moves the drain rows.
- **A lockstep opening that only rules sets `quiet_until`**: a test with only buried chunks.
- **Gate-sized forms** of `gpu_bake_rule`'s rigs and of the two soak tests that prove the bake
  thread end to end; no test covers `CycleLine::line`, `FrameMessage::coalesce` or
  `--bake-slots`.
- **The bake thread's inbox** is bounded by its pace, not the residency; not read.

### Plan 0100's leftovers (close review, 2026-11-25)

- **A gate test for the bake's key ray at its cap.** The claim (a closed cave's floor bakes key 0
  on 64 of 64 faces, 255 with no roof) is `gpu_bake_rule`'s soak test
  `a_key_ray_that_ends_in_air_under_a_roof_is_not_lit` (18.6 to 19.7 s on lavapipe); the gate's
  sibling passes with or without the clause. Owed: the same claim on a rig small enough for the
  gate (one settle, a cave a few chunks wide, air taller than a light radius of 1), under 10 s.

### Plan 0098's, 0097's and 0094's leftovers (2026-11-20 to 2026-11-24)

- Sequence B's "settled after" claim is thin; no gate test renders a held record (a rig under
  10 s). The other items here left with Plan 0133 (2026-12-13): `dig_hold` and its `rays` arm,
  the exposure's floor term and lift, and `a_rare_hit_is_clamped`.

### Plan 0096's leftovers (close review, 2026-11-23)

- **The glide's `light place` where a buffer evicts** (2.16 / 6.19 ms p50 / p99): Phase 4b's
  victim scan ships unread; three pairs in a run that evicts, against Plan 0117's bars, or
  revert the scan.
- **The listing census reads no bands:** give it the view's `Bands`, with a CPU test.
- **Portable's 720p is stretched** to the window's shape (about 3 % wide): the hint's pixel count
  at the window's aspect, and the fixed output as a readable row of the profile.

### Plan 0083's leftovers (close review, 2026-11-19)

**Pending placements (`svet-world`):** the poll thread blits every placement an inserted chunk
lists under the store's write lock (`stream/mod.rs`, `commit_residency`), up to a 64^3 blit a
placement while every reader waits: blit into the held chunk first, then apply what arrived
since under the lock. A placement outside a finite `World::extent` lives for the session: drop
it at stamp time and report the bytes. **Pick up:** the next plan on stamping or the streamer's
poll. The testbed and asset items were done by Plan 0130 (v0.96.0).

### Plan 0044's and 0106's leftovers (2026-11-16, 2026-11-26)

- `a_frame_after_the_second_builds_no_bind_group` cycles lighting variations only; widen it from
  the settings surface's list.
- Four goldens differ by a few pixels from the dev box's lavapipe (within tolerance): re-bless on
  CI if one drifts.
- Two soak sites `check-test-clocks.mjs` cannot see; the `--spawn-hash` wait has never waited;
  two `svet-world` lock tests stand on 10 000 yields (a hook inside `World::apply`);
  `gpu_frame_waits`' 300-frame test is soak-marked, so the frame's read-backs run in no gate.

### Plan 0102's leftovers (the close, 2026-11-25)

- **A still shadow edge moves under FSR 2's jitter:** on the level's spawn the frame with no
  upscaler reads 0.000/255 at rest; FSR 2 reads 1.419 whole-image and 4.512/255 at the lamp-shadow
  boundary at scale 1.5 (its input at the boundary moves 35.7 and 24.0/255).
  `gpu_fsr2::fsr2_at_scale_1_5_holds_its_shadow_wobble_on_a_still_camera` (soak) bars the figures
  plus 10 % as a regression bar on the picture the owner accepted; by ADR-0076 nothing but a
  `FLICKERS` material varies at rest, so this is a fault with no fix designed. Not an owner
  question until a fix has a cost; "The sun's term at small faces" (Look) reads the same mechanism.
- **The settle rig's seed stride** (`SEED_STRIDE`, `tests/support/settle/runs.rs`, `1 << 20`) was
  a multiple of the removed upscaler's 16 phases; FSR 2 at 1.5 has 18. Read whether any settle run
  compares across seeds; if one does, a stride that is a multiple of the rig's phase count.
### Plan 0089's followups (close review, 2026-11-30)

From [Plan 0089](plans/done/0089-deterministic-simulation-testing-seeded-scenarios-a-simulated-channel-a-mirror-oracle-and-gates.md)
(ADR-0073). The byte-level channel seam is owed to M9's transport plan as a second `Channel`
beside `SimNet` (ADR-0073, Alternative A); the baked-light store under the mirror schedule, as a
reading first (the bake re-bakes dependents under a budget, so equality with a fresh bake is not
the contract); the generator's inputs through the logic component (it would pull `wasmtime` into
`svet-dst`'s build); a loom or shuttle pass over the store's write lock and the eviction race; the
surface mover as a second walker in the net scenario; the soak batches' first weekly reading
(estimated 15 to 25 min CPU and about 10 min lavapipe).

### Plan 0113's followups (close review, 2026-12-01)

The coarse arm of `order_check` landed with Plan 0114's Phase 4. Left: **the direct-halo
reading**, the 2x generation projection at `H = 8`: `RuinsSource` has a direct `halo` since
Plan 0114 but reads only at its rules' margin of 23; `docs/nfr.md` section 5.

## Later apps

### ADR-0007 does not name Plan 0089's two wire messages

Owed from the 2026-12-01 review (m5): Plan 0089 added `Message::Boundary` and `Message::Start`;
ADR-0007 (accepted) does not list them. **What it takes:** a short new ADR, or a dated Outcome if
they falsify something it recorded; architect work. **Pick up:** the next architect pass on
`svet-net`.

### The in-window menu's future beside the inspector (owner, 2026-12-01)

Plan 0118 keeps ADR-0061's menu whole and adds the inspector. "If we add a separate app on top of
engine - menu should be there." After 0118's window, a plan decides which pages stay in the game
window and which live only in the inspector (a superseding ADR for part of ADR-0061). **Owner,
2026-12-02 (a):** the menu stays ADR-0009's grid; the polished look (a proportional font, framed
panels, a pointer; The Far Lands' panels) goes into the inspector and the editor app.
**2026-12-11:** Plan 0118 is abandoned for Plan 0138's one editor window; the bare fly-through
keeps the menu through that plan and the owner answers at its Phase 5 window whether it goes
(a removal is a small plan of its own with a superseding ADR for part of ADR-0061). **Pick
up:** after Plan 0138's window.

### Designer authoring: level and logic text, a separate compiler, an editor over the text

Parked 2026-11-17 (owner: "letting non programmer build levels and game logic", "a layered
architecture and keep the text", "a future idea after everything that we have will be polished").
ADR-0072 (proposed) records the frame: five layers, text the truth at each, a compiler in `tools/`
that emits a logic component and baked level data, an optional editor over the same text, the
human and the agent workflow first class; six owner questions, question 6 answered (every new text
format is a layer-4 file: line-based, hand-parsed, diffable; new fly-through scenes stay Rust until
the stack exists). **Waits on** destruction, physics and water (the dynamics entry, M8, M10's
liquids). Pick up with a spike plan as the ADR's "What a first plan would be" describes.

### A proper editor interface, like Unity's or Godot's, with the placing interface (owner, 2026-11-18, 2026-11-29)

"This is really needed" (after iolite's editor). Its own app under `apps/`, ADR-0072's layer 5: a
view over the layer-4 text files, never a format of its own. Panels (a scene tree, an inspector
generated from the type, an asset browser, a palette, a console of edit results), a viewport
with gizmos, snapping and a preview of what an operation clears, voxel tools (brushes, symmetry,
selection, copy as prefab, scatter and erode), undo by the op log, play mode. The placing
interface from a survey of best practices (Unity, Godot, Unreal, Minecraft, Teardown, Valheim,
Satisfactory, MagicaVoxel). **Open:** the toolkit, and whether it moves ahead of ADR-0072's
spike. **2026-12-11:** the toolkit is egui (ADR-0115) and Plan 0138's editor is the first step. Long form in the archive.

### Building by hand: a belt of materials, a ghost preview, brushes, undo (Archreon, 2026-12-01)

The owner liked the video's interface: a belt of material slots, dig and place with the picked
material, a ghost preview of the brush, brushes (sphere, cube, cylinder, slab; line, wall,
floor, smooth, flatten), undo per player. A fly-through feature (no gameplay in `crates/`):
place as a fill op, the brush preview drawn by `svet-render`, undo from the op log (ADR-0007).
The edit algebra it would grow into is archived. **Pick up:** a testbed plan when the owner asks;
it is the editor's first tool.

### The project site: a page first, the WebGPU demo after (owner, 2026-10-16, 2026-12-03)

The web demo is its own app under `apps/`; the native paths never change or lose performance
for it (2026-10-16). Its four conditions read as met on 2026-12-03. Proposed order: a static
project page (the README's images, the showcase videos, docs, the tester downloads), then the
WebGPU demo as its own plan starting with an interview (the bake thread under wasm, streaming and
files in a browser). **Pick-up condition:** the owner has a domain and hosting set up. It runs as
a lane beside the queue.

### Showcase videos like the ones that inspired us (owner, 2026-12-02)

"After that we can start create videos like the ones we get an inspiration from." Camera paths
per shot (`--path` files), headless renders at a fixed step encoded by `scripts/record-clip.sh`
(the same seed and path give the same video), `record-screen.sh` only for hand-driven shots;
2 to 4 minute devlogs, one subject each. **When:** after Plan 0115's look, the trees, bloom and
the README's re-shoot land (the first three have); depth of field and motion blur (Next up) are
polish, not a prerequisite. 2026-12-06, the owner after Plan 0033's window: "ready for video
soon". The gates left: 0033 brief 11e-2 (arm A, the owner's pick, as the default) and brief 11f (no seam
between the full and coarse radius), brief 4a (the far field follows the
camera, no voids past 100 m), fast flight at 30 m/s with no pop-in (0135 closed partial; read again with the far field), the README's re-shoot.
First subject: the canyon and the low-sun hills to the horizon.

