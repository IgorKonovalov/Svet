# Prefiltering across the engine: normals, LOD mips, foliage, shadows, antialiasing

Where the principle the far field adopted on 2026-12-09 (Plan 0033 brief 7e, ADR-0112: prefilter
what you store, then sample it at the pixel's footprint) fits elsewhere in the engine. Collected
2026-12-09 after the owner asked "can we use the same idea for prefiltered store on other areas of
app? like antialiasing?". The far field's own sources are in the plan's branch as
`far-field-prefiltered-lighting.md`. Saved copies are in `local/` (gitignored; `local/index.txt`).
Items marked **(unverified)** were not opened.

## Where it fits, ranked

1. **A prefiltered normal for the middle band (about 15 m to the far seam).** Shading takes the
   hard face normal at the jittered hit (`walk.wgsl` `face_normal`, `surface_normal`, called from
   `hit.wgsl`), blended to the 27-count gradient only by `far_normal_weight`. A per-brick mean normal
   per facet class with its length kept (Toksvig), read at the footprint, would serve the backlog's
   shimmering streaks on distant sunlit walls and the rounded leaf clumps, and make the far-field
   store its coarsest level. Fit: high.
2. **Coverage mips beside the majority mips, render side only.** `svet-world`'s mips reduce by
   majority (`mips.rs`, `MipRule`), which drops a one-voxel roof and the coloured top layer at a
   chunk face. A render-side byte of solid coverage per mip cell, with mean albedo and mean normal,
   shades far hits; occlusion keeps the conservative any-solid bit. Fit: high.
3. **Stable partial coverage for distant crowns.** A leaf-coverage fraction per mip cell, a hit
   when it passes a threshold hashed from world cell coordinates (hashed alpha, anchored in the
   world, so jitter does not re-decide it), shaded with the cell's mean normal. For the backlog's
   sparkling crowns and wobbling trees. Fit: high, after item 2.
4. **The near sun's visibility as a fraction.** The near sun is one binary shadow ray per pixel
   and a running mean (`sky_light.wgsl` `key_visibility`); the bake already draws key rays per face
   (ADR-0079). The baked fraction as a base, the ray sharpening contact edges only. Fit: medium.
5. **Indirect light.** The probes already prefilter (octahedral irradiance with distance moments,
   `probe_gather.wgsl`, DDGI). Blotchy indirect more likely comes from the brick records' few sky
   samples: a confidence per record and a neighbour blend. Fit: medium.
6. **Antialiasing itself.** Prefiltered inputs leave FSR 2 less to fix, so its history can be
   shorter after a turn (the backlog's second of settling). Aggregate G-buffer AA is the full form
   and too costly here. Fit: medium for the history knob.
7. **Filterable shadow maps (VSM, MSM)** need a rasterised shadow map the engine does not have.
   **Specular AA** (widening roughness by normal variance) waits until glass and liquids reflect the
   sky. Fit: low for now.

## What not to prefilter

- Anything `svet-world` or gameplay reads (collision, support, acoustics, edit results): averages
  live in `svet-render`'s mirror only; the world stays exact and integer.
- Occlusion into enclosed space: a coverage average lets the sun through a thin roof.
- Voxels over about 2 px: the crisp voxel is the look.
- Lit values (anything holding the sun's cosine or a moving light): store the linear parts
  (normal, coverage, visible fraction), as ADR-0112 does.
- Unit normals and yes/no visibility as stored values: they do not average.

## Papers (saved in `local/`)

- Toksvig, "Mipmapping Normal Maps", NVIDIA tech brief, 2004 (`toksvig-2005-mipmapping-normal-maps.pdf`).
  <https://developer.download.nvidia.com/whitepapers/2006/Mipmapping_Normal_Maps.pdf>
- Olano, Baker, "LEAN Mapping", I3D 2010 (`olano-baker-2010-lean-mapping.pdf`).
  <https://www.csee.umbc.edu/~olano/papers/lean/lean.pdf>
- Kaplanyan et al., "Filtering Distributions of Normals for Shading Antialiasing", HPG 2016
  (`kaplanyan-2016-ndf-filtering.pdf`). <https://research.nvidia.com/sites/default/files/publications/NDFFiltering.pdf>
- Tokuyoshi, Kaplanyan, "Improved Geometric Specular Antialiasing", I3D 2019
  (`tokuyoshi-kaplanyan-2019-improved-geometric-specular-aa.pdf`).
  <https://www.jp.square-enix.com/tech/library/pdf/ImprovedGeometricSpecularAA.pdf>
- Hill, "Specular Showdown", 2011 (`hill-2011-specular-showdown.html`).
  <https://blog.selfshadow.com/2011/07/22/specular-showdown/>
- Baker, Hill, "Rock-Solid Shading", SIGGRAPH 2012 course (`baker-hill-2012-rock-solid-shading.pdf`).
  <https://advances.realtimerendering.com/s2012/Ubisoft/Rock-Solid%20Shading.pdf>
- Oxide Games, "Object Space Lighting", 2016, and "Generalized Decoupled and Object Space Shading
  System", 2022 (`oxide-2016-object-space-lighting.pdf`, `oxide-2022-decoupled-object-space-shading.pdf`).
- Prus, Eisenacher, Stamminger, "Level-of-Detail for Production-Scale Path Tracing", VMV 2015
  (`prus-eisenacher-stamminger-2015-lod-production-path-tracing.pdf`): an SVO with averaged BRDF
  parameters and a normal distribution per voxel.
- Hoffman, Mitchell, "Real-Time Photorealistic Terrain Lighting" (`hoffman-mitchell-terrain-horizon-angles.pdf`):
  horizon angles per texel along the sun's arc, a linear ramp across the sun disc.
  <https://www.farpeek.com/hoffmitch.pdf>
- Wyman, McGuire, "Hashed Alpha Testing", I3D 2017 (`wyman-mcguire-2017-hashed-alpha-testing.pdf`).
- Crassin, McGuire, Fatahalian, Lefohn, "Aggregate G-Buffer Anti-Aliasing", TVCG 2016
  (`crassin-2016-aggregate-gbuffer-aa.pdf`).
- Peters, Klein, "Moment Shadow Mapping", I3D 2015 (`peters-klein-2015-moment-shadow-mapping.pdf`).
- Bentley, "Zen of Streaming: Building and Loading Ghost of Tsushima", GDC 2021
  (`suckerpunch-2021-ghost-streaming-gdc.pdf`).
- Far Cry 5 terrain, notes on the GDC 2018 talk (`wolfand11-farcry5-terrain-notes.html`).
- Already in `local/` before: Laine and Karras (ESVO), Crassin 2011 (voxel cone tracing), DDGI,
  SVGF, Kämpe (SVDAG), the Teardown frame teardown.
- **(unverified, not saved)**: Heitz and Neyret, HPG 2012, and Loubet and Neyret 2017 (HAL served a
  challenge page); Fritsch et al. HPG 2025 Fourier horizon maps (TLS failure); the VSM paper (host
  down); Snyder et al. 2008 heightfield visibility (404).

## Videos (titles and channels checked through YouTube's oEmbed, 2026-12-09)

For the far field first:

- "Large Scale Animated Foliage in The Witcher 4", Unreal Engine, 2025, 37 min: Nanite voxel LODs
  for far trees. <https://www.youtube.com/watch?v=EdNkm0ezP0o>
- Gabe Rundlett, voxel shorts: per-voxel normals, LOD depth pre-pass, FSR 2.2 on a voxel marcher.
  <https://www.youtube.com/watch?v=tYplNMt9Nrg>, <https://www.youtube.com/watch?v=4VaPJE_0r6A>,
  <https://www.youtube.com/watch?v=Wl9mfoAiIaI>, <https://www.youtube.com/watch?v=Ad8RKwHVtfM>
- Akmanic, "The Magic of Per-Voxel Normals". <https://www.youtube.com/watch?v=jXhbI8Zx2WY>
- Douglas Dwyer, voxel devlogs #9 (LODs), #17 (per-voxel normals), #7.
  <https://www.youtube.com/watch?v=YQ83XfZQHHA>, <https://www.youtube.com/watch?v=aY4Zet_C9Zs>,
  <https://www.youtube.com/watch?v=IFUj53VwYvU>
- "GPU-Based Run-Time Procedural Placement in Horizon Zero Dawn", GDC 2017, about 47 min.
  <https://www.youtube.com/watch?v=ToCozpl1sYY>
- Cata, "How Open World Games Optimize Terrain Rendering" (Far Cry 5).
  <https://www.youtube.com/watch?v=KoAERjoWl0g>; "Adaptive Virtual Texture Rendering in Far Cry 4",
  GDC. <https://www.youtube.com/watch?v=SVPMhGteeuE>

Other areas:

- Crassin, "Interactive Indirect Illumination Using Voxel Cone Tracing", 2011: prefiltered voxel
  mips. <https://www.youtube.com/watch?v=fAsg_xNzhcQ>; explainer <https://www.youtube.com/watch?v=dQSzmngTbtw>
- Peters, "Moment Shadow Mapping", I3D 2015. <https://www.youtube.com/watch?v=ThyWHCrYniA>
- John Lin, voxel engine reveals. <https://www.youtube.com/watch?v=8ptH79R53c0>,
  <https://www.youtube.com/watch?v=2iP4qR8supk>
- indiedevs talk shop #3 with Dennis Gustafsson (Teardown). <https://www.youtube.com/watch?v=YjoCOpiL2I8>
- frozein, voxel devlogs 3 and 5 (hierarchical voxel irradiance caching).
  <https://www.youtube.com/watch?v=tDTB9UVEhJ4>, <https://www.youtube.com/watch?v=nc9-v_5cYF4>
- On GDC Vault, free, playback not checked: Baker, "Object Space Rendering in DX12" (2016)
  <https://www.gdcvault.com/play/1023511/>; Far Cry 5 terrain (2018)
  <https://gdcvault.com/play/1025480/>; Peters, "Antialiased Shadows with MSM" (2016)
  <https://www.gdcvault.com/play/1023808/>.
