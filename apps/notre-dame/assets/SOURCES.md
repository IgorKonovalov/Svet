# Notre-Dame de Paris Asset Provenance (`apps/notre-dame/assets/`)

Every asset committed under `apps/notre-dame/assets/` is a clean-room `MIT OR Apache-2.0` /
`CC0-1.0` reconstruction derived exclusively from pre-1929 public-domain architectural surveys,
historical stained-glass chromolithographs, and documented 13th-century medieval iconographic
programs (`ADR-0132`, `Plan 0179`). Zero third-party copyrighted photographs, `CC-BY-NC`
heritage scans, or unverified web scrapes are used.

## Stained-Glass Colour Plates (`assets/glass/*.rle`)

All four compact PackBits-RLE (`NDG1`) colour maps (`west_rose.rle`, `north_rose.rle`,
`south_rose.rle`, `lancet.rle`, `< 128 KiB` combined) map each `5 cm` glazed voxel to one of
`192` `MaterialFlags::TRANSLUCENT` pot-metal stained-glass rows (`nd-glass-000`..`nd-glass-191`)
or oxidized lead cames (`nd-lead-came`), positioned behind the parametric Lutetian limestone bar
tracery (`src/tracery.rs`).

| Asset | Grid (`5 cm`) | Historical Iconography & Chromatic Program | Public-Domain Reference Provenance |
|---|---|---|---|
| `glass/west_rose.rle` | `258 x 258` (`12.9 m`) | West Rose (*c. 1225*): Virgin & Child oculus, 12 inner prophet/virtue medallions, 24 outer zodiac & labours of the months petals in ruby, sapphire, gold, emerald and amethyst. | Viollet-le-Duc & Lassus, *Monographie de Notre-Dame de Paris* (Paris: A. Morel, 1853–1856), Public Domain (pre-1929, authors died 1879 / 1857); Viollet-le-Duc, *Dictionnaire raisonné de l'architecture française*, Tome VIII (*Rose*, 1866), BnF Gallica PD-old. |
| `glass/north_rose.rle` | `258 x 258` (`12.9 m`) | North Transept Rose (Jean de Chelles, *c. 1250*): iconic Chartres/Notre-Dame deep cobalt-blue and royal sapphire dominance with Old Testament medallions around the Virgin & Child, casting cool cobalt diffuse sky bleed onto north-transept limestone reveals (`ADR-0131`). | Ferdinand de Lasteyrie, *Histoire de la peinture sur verre d'après ses monuments en France* (Paris: Firmin Didot, 1853–1857), Public Domain (pre-1929, author died 1879); Viollet-le-Duc, *Dictionnaire raisonné*, Tome IX (*Vitrail*, 1868), BnF Gallica PD-old. |
| `glass/south_rose.rle` | `258 x 258` (`12.9 m`) | South Transept Rose (Jean de Chelles & Pierre de Montreuil, *c. 1260*; restored 1861 by Alfred Gérente under Viollet-le-Duc): radiant concentric Rayonnant rings of alternating flashed ruby-crimson petals and royal sapphire medallions with golden-amber halos, projecting high-contrast multi-hue RGB patches under noon south sun. | Viollet-le-Duc & Lassus, *Monographie de Notre-Dame de Paris* (1853–1856), Public Domain; de Lasteyrie, *Histoire de la peinture sur verre* (1853–1857), Public Domain; Alfred Gérente 1861 restoration cartoons documented in pre-1929 *Monuments Historiques* records (PD-old). |
| `glass/lancet.rle` | `64 x 160` | Nave, Choir & Transept clerestory and triforium lancets: medieval diamond-quarry *grisaille* leaded borders framing stacked ruby, sapphire, emerald and golden-amber biblical roundels. | Viollet-le-Duc, *Dictionnaire raisonné*, Tome IX (*Vitrail* / *Grisaille*, 1868), Public Domain (pre-1929, BnF Gallica). |

## Bespoke `.vox` Sculptures and Furnishings (`assets/prefabs/*.vox`)

All `13` compact MagicaVoxel `.vox` assets (`< 2.2 MiB` combined, `< 5 MiB` budget) are
clean-room voxel reconstructions authored from pre-1929 public-domain measured elevations and
historical iconography (Viollet-le-Duc & Lassus, *Monographie de Notre-Dame de Paris*,
1853–1856; Adolphe-Victor Geoffroy-Dechaume's 1859 *flèche* apostles and chimera sculptures;
Aristide Cavaillé-Coll's 1868 Grand Organ case; Nicolas Coustou's 1723 high altar *Pietà*):

- `portal_tympanum_central.vox`, `portal_tympanum_side.vox` — West Portal Gothic tympana (`3` placements)
- `king_statue_a.vox`, `king_statue_b.vox` — `28` *Galerie des Rois* statues (`2` shared `Arc<Prefab>`s)
- `apostle_statue.vox`, `evangelist_symbol.vox` — `16` verdigris-copper *flèche* apostles and evangelists (`2` shared `Arc<Prefab>`s)
- `chimera_stryx.vox`, `chimera_gargoyle.vox` — `12` *Galerie des Chimères* statues (`2` shared `Arc<Prefab>`s)
- `cavaille_coll_organ.vox` — Cavaillé-Coll Grand Organ & loft (`1` placement)
- `choir_stall.vox` — `10` carved oak *Stalles du Chœur* modules (`1` shared `Arc<Prefab>`)
- `high_altar_pieta.vox` — High Altar, candlesticks & marble *Pietà* (`1` placement)
- `chandelier.vox`, `votive_stand.vox` — `12` candlelit Nave/Choir chandeliers & `6` sanctuary votive candle racks (`2` shared `Arc<Prefab>`s)

## License

All derived binary `.rle` colour maps and `.vox` assets committed in `apps/notre-dame/assets/`
are original clean-room voxel works released under the repository's dual `MIT OR Apache-2.0`
license (and dedicated `CC0-1.0` where applicable).
