# `treegen-native` botanical and rock grammar survey (2026-12-26)

Clean-room mechanism, integer-port and failure-mode notes distilled on 2026-12-26 from
**`SamG-Coder/treegen-native`** (`https://github.com/SamG-Coder/treegen-native`, MIT licence; native
C++23 counterpart to `ProcThreeTree`), filtered through Svet's streaming, `10 cm` bit-plane `Prefab`
and integer/fixed-point determinism rules ([`procedural-terrain-and-vegetation.md`](procedural-terrain-and-vegetation.md)).

No upstream C++ code is linked or copied. Triangle-tube meshing, UV alpha-cutout leaf cards and
`double` math (`exact::sin`) are rejected; the geometric grammars, per-organ seed isolation,
recipe-to-recipe `Habit` transforms, mip retention floor and material-porosity rules below feed
[ADR-0141](../adrs/0141-shared-flora-recipe-crate-habit-transforms-and-protocol-driven-specimens-inspector.md),
[Plan 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md),
[Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md) and
[Plan 0036](../plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md).

---

## 1. Conifer whorls, spire apex clothing and non-linear height scaling

Informs [Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md) and
[Plan 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md).

- **Opposite-jump whorl azimuths (`src/trees/branches.cpp` `branchStoreys`):** Stepping whorl
  limbs sequentially around the circle (`i * 2 * pi / count`) with vertical jitter winds up a
  narrow crown like a helical staircase. Jumping across opposite sides per index
  (`azimuth = phase + ((i % 2) * ((count + 1) / 2) + i / 2) * 2 * pi / count`) and pulling limb
  attachment `t` only `20..26 %` off the continuous height parameter toward the discrete storey
  breaks the helix while avoiding machine-lathed bare trunk rings on leaning leaders.
- **Coupled spire `tipScale` and apex clothing (`tipScale`, `growTip`, `clotheTip`):** Across the
  top `20..27 %` of a pointed crown, branch reach, lateral shoot length and pad radius all scale
  down together (`min(1, 0.16 + (top - z) / (share * height))`), while `9` short golden-angle
  (`i * 2.39996` rad, `~137.5 deg`) radial sprays clothe `t in [0.95, 1.0]` (with optional leader
  nod on cedars and hemlocks) so no bare wooden spike pokes above the crown. When outer forks on
  tall spruces stretch further apart than pad span, an extra bridging spray clothes the branch wood
  between forks.
- **Non-linear height response (`src/trees/trees.cpp` `heightResponse`):** Scaling a specimen to a
  fraction `ratio` of its baseline height scales lateral spread by `ratio^-0.49` (`ratio^-0.82` on
  palms, `ratio^-0.25` on shrubs) and keeps leaf/pad cluster sizes nearly constant down to small
  saplings; taller specimens add extra lateral shoots from a separate salted RNG stream
  (`seed + 104729 * (branch + 1) + 4441 * (fork + 1)`) so lower limb placements remain invariant.

---

## 2. Multi-leader broadleaf scaffolds, foliage plates, collars and dorsal roots

Informs [Plan 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md).

- **Multi-leader woodland scaffold (`src/trees/scaffold.cpp` `growWoodland`):** Broadleaves split
  at staggered heights `t in [split, split + 0.64 * (1 - split)]` into `2..=5` ascending secondary
  leaders (`angle = phase + k * 2 * pi / count + jitter`), with lowest leaders reaching furthest
  outward (`1.09 - 0.29 * rank`) and an optional side leader taking over the upper dome while the
  primary trunk thins. Lateral boughs alternate left/right off each leader (`sign = (order + slot) % 2`),
  opening natural sky windows between sub-crowns that a single isotropic ellipsoid colonisation
  cannot hold.
- **Level broadleaf foliage plates (`src/trees/branches.cpp`):** Layered broadleaves (beech,
  hornbeam, spreading oak tiers) clamp fork and shoot vertical steps near horizontal
  (`dz ~ 0.15..0.30 * extension`) so leaf clusters form wide horizontal plates separated by shaded
  air gaps rather than spherical cotton balls.
- **Branch-collar gates (`src/trees/junction.cpp`, `wood.cpp`):** Distinct junction collars are
  skipped when `r_child > 0.95 * r_parent` (codominant fork), `r_child < 0.06 * r_parent` (minor
  twig), or `sin(exit_angle) < 0.27` (`< 16 deg`), and apply a rapid base flare
  (`1 + 0.28 * exp(-15 * t)`) only on branch orders `1..=2`.
- **Buttress-aligned dorsal-ridged surface roots (`src/trees/roots.cpp`):** Major surface roots
  align to the trunk's basal buttress lobes (`rootCollar`), leave the bole along a hollow curve
  clamped below the leaning trunk wall (`rootWall`), carry a flat underside and raised dorsal crest,
  narrow vertically faster than horizontally (`sink = 1 - (d / L)^2`) as they dive into terrain,
  and spawn one mid-length lateral fork (`~23..47 %` length at `25..58 deg`) on major roots.

---

## 3. Pure recipe-to-recipe `Habit` transforms and wood anatomy

Informs [Plan 0194](../plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md) and
[Plan 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md).

- **Pre-grow `Habit` transforms (`src/trees/condition.cpp` `specimenOf`, `conditionShape`,
  `isBroken`, `topple`):** One species definition yields seven distinct ecological states without
  duplicating species code:
  1. `Natural`: baseline species ranges.
  2. `Sapling`: `0.63x` height, `0.38x` trunk radius, `0.68x` spread, `0.40x` root flare, `-2` fork
     orders, steeper upward lift.
  3. `Ancient`: `1.43x` trunk radius, `1.14x` spread, `1.36x` crook/bend, `1.35x` root flare,
     `0.78x` foliage density with wider crown gaps.
  4. `Windswept`: strong directional lean (`+0.23`), `0.68x` vertical lift, `1.30x` crown
     asymmetry, bare windward lower prongs on alpine/coastal exposure.
  5. `DeadSnag`: `0` foliage, reduced fork depth, `1.3x` twist/crook, silver-bleached bark row, and
     `isBroken` lopping `~50 %` of outer limbs to jagged open wood ends.
  6. `StormBroken`: windward lean (`+0.19`), heavier droop, `0.62x` foliage, and directional limb
     lopping (`cos(angle - storm_dir) > 0.22` or `u > 0.91`) exposing snapped heartwood/sapwood
     cross-sections.
  7. `Uprooted`: rotates the grown skeleton (`~75 deg` tilt), attaches a 17-spoke radial
     `growUprootedPlate` root-ball disc at the lifted base, and clamps lower branches above ground
     so fallen windthrow rests naturally on terrain.
- **Pith-offset rings vs monocot strands (`src/trees/cut_wood.cpp`):** Leaning stems shift their
  heartwood centre `10..15 %` off-axis while outer rings conform to the bark rim (`limbs` hold
  `0.86x` the trunk's heartwood radius share). Monocots (palms, tree ferns) skip concentric
  sapwood/heartwood rings entirely (`has_strands`), showing uniform pith wood peppered with dark
  vascular fibre bundles toward the outer rind.

---

## 4. Palms, reef corals, undergrowth, fungi and rock fields

Informs [Plan 0183](../plans/done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md) and
[Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md).

- **Palm bole bulb and dry frond skirt (`src/trees/wood.cpp`, `palms.cpp`):** Coconut boles layer a
  gentle taper (`0.87 - 0.22 * t`) with a strong basal root bulb (`+0.36 * (1 - t)^8`) and slight
  crown neck swell (`+0.18 * t^9`). Phyllotactic rank `u in [0, 1]` grades frond elevation from
  upright central spears down to wide arching outer ribs (`arch * (1 - 0.82 * u^2)`), V-banks
  leaflets (`sin(pi * h)^0.62` envelope), and hangs `u < skirt` as dry brown dead fronds beneath
  the live green crown.
- **Offset multi-plate table corals and golden-angle colonies (`src/nature/reef.cpp`):**
  `tableCoral` stacks `2..=3` eccentric overlapping plates flaring as `k^2.5` with multi-harmonic
  (`3, 7, 17`) scalloped rims and short golden-angle (`i * 2.39996`, `q = sqrt((i + 0.5) / N)`)
  surface branchlets leaning outward near the rim (`0.18 + 0.75 * q^5`). `staghorn`, `tubeSponge`,
  `barrelSponge` and cellular-grooved `brain` corals share the same collision-free golden-angle
  packing.
- **Four-tier `10 cm` undergrowth (`src/plants/fern.cpp`, `tussock.cpp`, `nature/cushions.cpp`):**
  Distinct voxel-scale silhouettes come from four archetypes: (1) multi-stem woody shrubs, (2)
  basal-rosette pinnate ferns with arched tapering fronds, (3) dense parabolic tussock mounds
  (`q = sqrt(i / N)`) sending up taller central culms and seed plumes, and (4) low hemispherical
  wind-clipped alpine/coastal cushions.
- **Woodland and landmark fungal forms (`src/nature/woodland_fungi.cpp`):** Beyond a `Revolved`
  gilled toadstool (`addDeceiver`: dimpled cap + distinct underside gill plate), compact integer
  profiles produce overlapping trunk/cliff shelf brackets, recursive bowed binary coral/antler
  clubs (`addAntler`), wavy-rimmed goblet/elf cups (`addCup` with `3` and `5` azimuth harmonics),
  recurved basal-lobed earthstars, and clumped spindle clubs.
- **Cube-projected `StoneField` boulders, strata and scree (`src/rocks/rocks.cpp`):** Warping a
  cube/sphere radial field by low-order angular harmonics, planar fracture cuts (`cut`), bedding
  ledges (`lip`) and dissolution pits (`pit`), then settling `min_z` to `0`, yields erratic
  boulders, horizontal-bedded outcrops and karst dripstone. Important failure mode noted in
  `addPattern`: **tilted scree rubble must damp bedding layers (`0.22x`)**, because full parallel
  strata on randomly rotated small blocks read visually as sawn wood grain rather than broken rock.

---

## 5. Coarsest-mip crown floor and material wetting/transmission bounds

Informs [Plan 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md),
[Plan 0036](../plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md) and
[`../backlog/look-and-light.md`](../backlog/look-and-light.md).

- **Coarsest-mip crown retention (`src/pictures.cpp` `picked` + `retainCrown`):** `picked` hashes
  one child cell per `2 x 2` quad so thin needles preserve spikes and gaps instead of blurring
  shut — the exact 2D analog of Svet's 3D `MipRule::Porous` (`crates/svet-world/src/mips.rs`).
  However, pure stochastic downsampling can randomly zero out a `1..=2`-voxel horizontal palm frond
  or flat needle pad by level 3 (`80 cm` cells). Adding a deterministic `retain_crown` floor in
  `FarCopy` (guaranteeing at least one surviving solid crown cell per non-empty octant/crown at
  levels `2..=3`) keeps distant motu palms and spire tips intact out to `1 km`.
- **Porosity-driven wet darkening (`pbr/src/finish.cpp`, Lekner & Dorf 1988):** Wetting darkens and
  saturates surfaces proportionally to pore volume (`sand 0.60`, `litter 0.55`, `loam 0.50`, `clay
  0.45`, `gravel 0.30`, `mud 0.15`), boosting chroma `1.2x` while scaling luma by `1 - 0.75 * hold`
  and pooling stronger in cavities (`1.25 - 0.5 * height`).
- **Measured albedo ceilings and backlit leaf scatter (`pbr/src/finish.cpp`):** Clamps linear
  albedo luminance to physical reflectance ranges while preserving hue (`leaf 0.02..0.25` from
  LOPEX spectra, `bark 0.03..0.50`, `stone 0.03..0.60`, `soil 0.03..0.70`), and derives backlit
  leaf transmission tint by boosting chroma `1.4x` and gain `1.25x` over reflected albedo.
