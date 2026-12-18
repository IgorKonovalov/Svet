# Backlog: Next up

Entries from [`../backlog.md`](../backlog.md) whose pick-up condition is met. Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Headless, Wasm, audio and sim safety and bug fixes (owner, 2026-12-17)

Unit B of [the deep code audit](../reviews/2026-12-17-deep-audit.md) (sections 2.2 to 2.5, no knob,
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

## A second round of lean reviews, after the open lanes land (owner, 2026-12-05)

"It feels that there is a lot more to cut. We need to keep engine and development lean." When
the plans in progress on 2026-12-05 have merged (0132, 0134, 0123 Part A, 0116 Phase 3b, 0035's
brief 5 set, 0033's Phases 11 to 14, the soak and exposure chores), fresh reviewers that wrote
none of the code read three things again, each against the first round
([engine](../reviews/2026-12-04-overcomplication-engine.md),
[process](../reviews/2026-12-04-overcomplication-process.md),
[docs](../reviews/2026-12-04-verbosity-docs.md)): the code to cut (mechanisms, knobs, flags, arms
and tests nobody reads), the build's time and files (profiles, debug info, test binaries,
examples, the `target/` size per lane), and the documentation's length (plans, logs, ADRs, the
skills). Each writes numbered owner questions with a recommended answer and the net lines.

## A read-only chunk handle: the last write path past the world's writer (Plan 0132 close, 2026-12-05)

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

## The bake queue's listing spawns a short-lived thread per batch (2026-12-01)

Plan 0091 Phase 13's Tracy capture held 761 threads named `bake list <n>`: the live queue's
scoped listing starts and joins one thread per batch. A pool, or one standing lister, keeps the
parallel listing without the spawns. Readings in `docs/plans/logs/0091.md`, Phase 13. **Ripe:**
Plan 0117 closed without it; a small `svet-render` change with a before and after on the cave.

## Overlapping coloured lights go white: a hue-keeping tone map (2026-11-15)

Two lights at 600 overlap as white with cyan only at the edge: auto exposure sits at its +4 EV
ceiling and the per-channel clip loses the hue; the Crystal Islands frames clip the same way
([`reviews/2026-11-20-crystal-islands-look.md`](../reviews/2026-11-20-crystal-islands-look.md),
trait 2). **What it takes:** a tone map that desaturates toward white past a luminance shoulder
(hue kept), or dimmer lights; it moves goldens and is the owner's eye. **Ripe:** Plan 0112 and
the bloom have closed; Plan 0126's beacons will show it in the cave.

## The atmosphere and the palette do most of the work (Archreon, 2026-12-01)

Most of Archreon's beauty is not voxel detail: aerial haze and backlight at golden hour, the sun
drawn 4x its angular size, haze a quarter as thick as physical, a bold autumn palette with three
shades per crown, five flower colours, water absorbing red first, one look file per scene. **What
it takes:** an owner window on the hills with the sky, haze and grade knobs we have, plus
per-crown shade variation in the tree generator; a look file per scene is close to our render
profiles (ADR-0055). **Ripe:** "the next look plan after 0112" (closed); a window, then a plan.

## Rounded leaf clumps: a smooth shading normal on foliage rows (2026-12-02)

From the micro voxel landscapes review (trait 8): crowns shade like balls, the steps visible only
on the outline. Ours is the face normal, blended to the 27-count gradient only where a voxel is
small on screen (ADR-0042; the whole frame read about +1.5 ms on the RTX and looked plastic up
close). **What it takes:** the gradient as the shading normal on rows a per-material style word
marks (render side), not on rock; cost a share of that 1.5 ms (a guess). **Ripe:** Plan 0122's
trees are on main; a window trial.

## Colour from a picture, one colour per voxel by world position (Archreon, 2026-12-01)

A material row names a small tileable image and the voxel's colour is its pixel at the voxel's
world position (by face axis), so neighbouring cubes join without a seam: bark, stone and soil
read as material. Not the image-on-faces the owner refused on 2026-11-27 (no sub-voxel picture,
nothing to sparkle). A fourth colour layer after Plan 0112's three; Archreon's props share one
palette of at most 112 colours, k-means in Oklab. **Ripe:** Plan 0112 closed; a Rich-form trial
on the castle's stone and the trees' bark.

## Giant mushrooms: a fungal region kind (owner, 2026-12-02)

After Plan 0122's window: "it would be nice to see giant mushrooms" (tall stalks, broad caps, a
landmark at a distance). Content over Plan 0122's grower, no new mechanism: a `Revolved`
envelope with a thin stalk and a wide low cap, a gill-coloured underside row, optional emissive
spots (bloom picks them up at night), shrubs to giants of 20 to 40 m, a sixth region kind through
`PlantSurface::mix` (ADR-0101) on a spore-dusted soil, rare. **Ripe:** Plan 0122 closed; a short
content plan; the giants' far copies follow the loading reading of 2026-12-02.

## Models over 16 parts, and one model attached to another's part (GitHub issue #1, 2026-12-09)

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

## The far field's end fades into the haze (owner, window 0033k, 2026-12-09)

From altitude the far field's limit (about 1 km, Plan 0033) reads as a hard edge with the dark
sky under the horizon past it. The owner: fade to haze, in a later plan. Candidates: the aerial
perspective's density raised toward the far limit, or a fourth level reaching further.
Still: `owner-stills/plan-0033/0033k-high-view.png` in the live archive.

## The far land after a jump: an order narrowed to the frame (owner, Plan 0139 answer 11, 2026-12-13)

After a 2 km jump the coarsest level fills the frame loop's whole cone, with its 10 degree turn
margin (about 14 600 chunks where the frame holds 7 900), in 2.9 s on a quiet RTX against
Plan 0139's 3 s bar, and 3.3 to 4.9 s loaded. The workers serve the classes strictly in order
(`Queue::take`, svet-world `stream/workers.rs`); the mirror is not on the path. Candidates: the
frame's own cone first after a jump, the margin after it (a public order in `svet-world`); or a
cheaper coarse path. Readings: `docs/plans/logs/0139.md`, Phase 6.

## The full tier's queue in view order (owner, Plan 0139 answer 12, 2026-12-13)

After a jump every level in view lands in 26 s quiet and 35 to 41 s loaded against Plan 0139's
25 s; two thirds of it is the full tier's 15 900 chunks, served without regard to the view
(main's own cost, 19 to 29 s after the same jump). A view order for the full tier's queue, as
Plan 0139 gave the coarse levels', is a plan after Plan 0141. Readings: `docs/plans/logs/0139.md`,
Phase 6.

## Mid-distance far cells read as cubes on the plateau after the fill (owner, window 0139a, 2026-12-13)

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

## Plan 0137's merge costs gpu:hit +0.2 ms from 300 m up (RTX, Floor), unattributed (orchestrator, Plan 0141 Phase 3, 2026-12-14)

From 300 m over the ruins' pose (z 3842.0), `gpu:hit` settled reads 0.906 to 0.920 ms after
the merge of main (Plan 0137) into plan-0141, against 0.699 to 0.718 before it: three pairs,
and no other GPU scope moves more than 0.04 ms. Plan 0141's Phase 5 alone reads level. At the
owner's pose the move is about +0.14 ms, read in a frame that also ran the light queue.
Plan 0142 removed the surface cells and made the far copies porous at every level; at its tip
`hit` reads 1.03 of main at the forest's vista (RTX, Floor) and 1.00 at the ruins' run1.
**What it takes:** a pair of main against Plan 0142's merge at this pose, then the hit pass's
added work named by `profile-top`. Pick it up before the next budget
pass on `hit`. Readings: `docs/plans/logs/0141.md`, Phase 3, the split from 300 m up.

## The hit pass keeps its far walk arm at night (Plan 0141's close review, 2026-12-14)

The frame takes the hit pass's `FAR_WALK` pipeline while `SunTerms::any_never_computed()`
holds, whatever the key light, as Plan 0141's amendment wrote it. With the key under the
horizon the sun term's queue computes no tile, so after a placement scrolls a slot the walk
arm stays on until sunrise, though the walk answers 1 at once there. Its price is the arm's
registers: 0.06 to 0.08 ms of `gpu:hit` on the RTX at the owner's pose (Plan 0141 Phase 2's
first pair, `docs/plans/logs/0141.md`). **The fix:** take the walk arm only while the key is
up and a slot is never computed, with `the_walk_flag_holds_while_a_slot_is_never_computed`
reading the key's half. **When:** the next plan that touches the sun term or the hit pass.

## The distant land as a cubemap from a grid-snapped origin (owner, 2026-12-13)

From "Texel Splatting" (D. Ebert, arXiv 2603.14587, MIT code at github.com/dylanebert/texel-splatting):
capture the scene into a cubemap from an origin snapped to a world grid, shade per texel, redraw only
when the camera crosses a cell, Bayer-dither crossfade old to new cell. Texels tie to directions, so
turning cannot shimmer. For us only past the far field's levels (kilometres out), where in-cell
parallax and disocclusion are small: a shimmer-free backdrop and a cheap stand-in while the far field
fills. Not the pixel-art look, not near the camera, no moving entities (the paper's own limits). It is
a second far path beside ADR-0112's column store. Pick up only if Plans 0137 and 0139's windows leave
visible far shimmer or a slow fill.

## An endless crystal cave: many coloured lights as a demo and a stress reading (owner, 2026-12-13)

From MKL's "Crystal Cave Flythrough" (a voxel engine's stress test: a cave lit by many glowing
crystals in many hues). Our pieces exist apart: `--source cave` streams without end but grows
only the orange ore veins (`--ore-kinds`); the showcase's crystal clusters take seven glowing rows
(crystal, amethyst, ember, jade, citrine, rose, sapphire) but sit in a bounded 72 m hall. Every
emissive voxel is a light through the baked store and the near-emitter table, so no light cap
stands in the way. **What it takes:** scatter the showcase's clusters in all seven hues through
the streamed cave at a density the eye reads as "many lights", plus a camera path down it; read
the bake queue's drain and the frame under that emitter count against `docs/nfr.md`. A scene,
not a knob. **Ripe:** after the batch's pause; a candidate video subject.

## Prefabs shared across placements, not copied

`svet_world::StampedSource` keeps a rotated copy for every placement (a forest of 3 850 trees
would hold 3 850 copies, 1 to 2 GB estimated, not measured), and `World::stamp` copies a prefab
past residency into a fresh `Arc` and materialises its rotation once more (Plan 0083's close).
**What it takes:** placements reference a shared prefab and an orientation (an `Arc` and a
rotation); `stamp` over the `Arc`. **Ripe:** its condition (before Plan 0116's scatter) has
passed; read first whether the scatter already shares (`ForestSource` does).

## Depth of field and motion blur, as a photo and trailer mode (owner, 2026-11-29)

From iolite's video. ADR-0076 and "stable image first" rule out blur in play, so these are render
settings off in every profile, on for a photo mode and camera-path renders (trailers, the
README's images): depth of field from the depth target (focus and aperture as settings), motion
blur from the motion vectors FSR 2 reads. **Ripe:** bloom is done; not in the first showcase
plan (owner, 2026-12-16): pick up after it, or when the owner asks for a trailer.
