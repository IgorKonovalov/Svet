# Eye adaptation compensates in part: external sources

For the owner's question of 2026-12-04 (the backlog's "Auto exposure moves too hard"): how
much of a scene's level change should the automatic exposure cancel? Collected 2026-12-04.
`k` is the exposure strength: the share of a metered change, in EV, that the exposure cancels
(1 is full, ADR-0033's rule today). Numbers are the sources' own unless marked **(derived
here)**; **(not opened)** means the record was confirmed, the text was not read.

## Vision science

- **"Brightness Function: Effects of Adaptation"**, J. C. Stevens and S. S. Stevens, JOSA 53,
  1963. <https://opg.optica.org/josa/abstract.cfm?uri=josa-53-3-375>. Brightness is a power
  function of luminance, exponent 0.33 for the dark-adapted eye rising to 0.44 adapted to
  1 lambert; adaptation lowers brightness mostly through the function's intercept. Its
  "equilibrium function" (brightness of a field the eye is adapted to) still rises with
  luminance; that curve's slope **could not be verified** (abstract only).
- **CIECAM02**, Moroney et al., 2002. <https://en.wikipedia.org/wiki/CIECAM02>. The standard
  appearance model: brightness `Q` of an adapted scene keeps a dependence on the adapting
  luminance through `F_L`. **(Derived here** by evaluating the model's equations for the
  adapted white, average surround: `Q` grows as about `L_A^0.21` from 1 to 10 000 cd/m^2, and
  steeper, about `L_A^0.48`, below 0.1 cd/m^2. Set against Stevens' 0.33 to 0.44 for a patch
  on a screen, the screen should move 0.21/0.44 to 0.21/0.33 = 0.5 to 0.6 EV per scene EV: a
  `k` of 0.4 to 0.5. An inference from two sources, not a published figure.)
- **"Light and Dark Adaptation"**, Kalloniatis and Luu, Webvision.
  <https://www.ncbi.nlm.nih.gov/books/NBK11525/>. Dark adaptation: cones settle in 5 to 10
  minutes, rods reach absolute threshold at about 40; light adaptation is seconds. That is
  the asymmetry in speed ADR-0033 already models.

## Photography and film

- **Day for night**, <https://en.wikipedia.org/wiki/Day_for_night>, and the CML thread
  "Shooting Day-For-Night", <https://cinematography.net/edited-pages/Shooting_Day-For-Night.htm>.
  Night is shot about 2 stops under a normal reading (1.5 to 3 by stock and taste). Film's
  rule is a fixed offset of a few stops, not a proportion: a night some 15 EV under daylight
  is shown 2 to 3 EV down. The meter aims at mid-grey (our `key` 0.18); the cinematographer
  overrides it.

## Game engines and real-time papers

- **"Perceptual Effects in Real-time Tone Mapping"**, Krawczyk, Myszkowski, Seidel, SCCG 2005.
  <https://resources.mpi-inf.mpg.de/hdr/peffects/krawczyk05sccg.pdf>. The key follows the
  adapting luminance: `key = 1.03 - 2 / (2 + log10(Y + 1))`, fitted through 0.05 (low key),
  0.18 and 0.8. The PDF refused our fetch; the formula is confirmed by two citing sources.
  **(Derived here**, `Y` in cd/m^2, `k` per decade: 0.81 from 0.01 to 0.1, 0.50 from 0.1 to 1,
  0.64 from 1 to 10, 0.85 from 10 to 100, 0.93 and 0.96 above; 0.70 over 0.01 to 100.)
- **"Automatic exposure"**, Krzysztof Narkowicz, 2016.
  <https://knarkowicz.wordpress.com/2016/01/09/automatic-exposure/>. "As a rule, we want to
  have a darker image in low light conditions and a brighter image in high light conditions",
  so the viewer "has a clue as to how bright the lighting is". Uses Krawczyk's curve in EV,
  finds it "a bit too extreme for games, as high key results in a really bright image", and
  proposes an artist curve in a 1D texture.
- **Unreal Engine, "Auto Exposure"**,
  <https://dev.epicgames.com/documentation/unreal-engine/auto-exposure-in-unreal-engine>.
  An Exposure Compensation Curve asset: X the average scene EV100, Y the compensation added.
  No default curve; full compensation unless the artist draws one.
- **Unity HDRP, "Exposure" override**,
  <https://docs.unity3d.com/Packages/com.unity.render-pipelines.high-definition@14.0/manual/Override-Exposure.html>.
  Curve Mapping mode: scene exposure on x, "the exposure you want" on y. No default slope.
- **bevy_mod_auto_exposure**, Kurble. <https://github.com/Kurble/bevy_mod_auto_exposure/>.
  Compensation curves "to make dark scenes look actually dark"; the example is (-16, -4) to
  (0, 0): 4 EV given back over 16, `k` 0.75 on the dark side, 1 above.
- **"Real-Time Samurai Cinema"**, Jasmin Patry, SIGGRAPH 2021.
  <https://advances.realtimerendering.com/s2021/jpatry_advances2021/index.html>. Meters
  illuminance, not luminance, to break the albedo feedback loop; nothing on partial
  compensation. Frostbite's course notes (Lagarde and de Rousiers, 2014) cover metering and
  EV100, no compensation curve in the pages read **(not opened in full)**. Naughty Dog and
  Bungie: nothing found.

## What this says for our k

- **Full compensation is nobody's intended look.** Engines ship it as the mechanism and hand
  artists a curve to undo it. The owner's belief matches the vision sources.
- **The range is 0.5 to 0.85.** Appearance models put it near 0.4 to 0.5, Krawczyk's fit at
  0.5 to 0.65 in dim scenes and 0.85 and up in daylight, the Bevy example at 0.75.
- **Light and dark differ in extent.** Krawczyk's curve and the Bevy example give back more in
  the dark than in the bright, and Narkowicz warns the bright side over-brightens: the
  owner's "darker", but only "a bit brighter".
- **Recommendation.** If one number: 0.75 as the default, with 0.5 as the window's other arm.
  Better, two strengths about the pivot: 0.5 to 0.65 below it, 0.85 to 0.9 above. The window
  decides; these are starting arms.
- **Krawczyk's formula does not transfer as is**: it needs cd/m^2, and the engine defines no
  photometric unit. A slope about our pivot keeps its shape.
- **Film's fixed offset is what the clamps already give** (`max`, the sky anchor, the lift);
  `k` is the proportional part under them.
- **The amendment's shape** (the architect's to write): ADR-0033's decision gains the target
  rule `p + k (t - p)` with the pivot's definition, the picked `k` or pair with the window's
  date, this file as the reason, and the artist curve (a metered-to-target lookup, as Unreal
  and Unity have) as the rejected or deferred alternative.
