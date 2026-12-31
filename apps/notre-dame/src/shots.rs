//! Named camera viewpoints for `--source notre-dame` in `5 cm` integer voxel coordinates
//! (`Plan 0177 Phases 1 and 3`).
//!
//! `+x` points East along the liturgical nave axis (`x = 0` at the West Front threshold),
//! `+y` points North toward the Grand Bras and Right Bank, `-y` points South toward the
//! Petit Bras and Left Bank, and `z = 0` is the first air layer above the nave floor
//! (`PARVIS_Z = -6` on the Parvis, `SEINE_WATER_Z = -110` on the Seine).

/// Named shots available on `--source notre-dame`.
pub const SHOT_NAMES: [&str; 17] = [
    "parvis",
    "colonnade",
    "quai",
    "east-apse",
    "skyline",
    "nave",
    "crossing",
    "tribune",
    "towers",
    "forest",
    "fleche",
    "north-rose",
    "south-rose",
    "organ",
    "chimeras",
    "chimera-roof",
    "choir",
];

/// A named camera viewpoint in `5 cm` integer voxels: eye position and look-at target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    pub name: &'static str,
    pub eye: [i32; 3],
    pub target: [i32; 3],
}

/// Resolves a named camera viewpoint from [`SHOT_NAMES`].
pub fn shot(name: &str) -> Option<Shot> {
    let name = SHOT_NAMES.into_iter().find(|&n| n == name)?;
    Some(match name {
        // Western Parvis looking east-northeast: frames Parvis cobblestones, the triple
        // splayed portals, Gallery of Kings, 12.9 m West Rose, Grande Galerie, 46 m Chimera
        // Gallery and unequal 69 m twin West Towers.
        "parvis" => Shot {
            name,
            eye: [-1180, -420, 124],
            target: [80, 16, 560],
        },
        // Telephoto West Front elevation (Reference Photo 01): frames the twin pointed
        // double-lancet Grande Galerie tower colonnades, continuous pierced quatrefoil
        // balustrade, 9.6 m West Rose + spandrel roundels, and 4-order belfry louvers.
        "colonnade" => Shot {
            name,
            eye: [-580, 0, 780],
            target: [24, 8, 860],
        },
        // Left Bank Quai de Montebello overlook looking north-east across the Petit Bras,
        // Pont au Double and south quay wall toward the two-tier 15 m flying buttresses.
        "quai" => Shot {
            name,
            eye: [-680, -1820, 56],
            target: [860, -80, 460],
        },
        // Upstream Pont de la Tournelle / Ile Saint-Louis overlook looking west-northwest
        // (Reference Photo 02): frames Landowski's 15 m Sainte-Genevieve pylon foreground right,
        // the sunken Memorial iron-barred prow slit center, Square Jean-XXIII boxwood parterres,
        // Fontaine de la Vierge spire, autumn horse-chestnuts, Sacristy roofs and East Apse.
        "east-apse" => Shot {
            name,
            eye: [5300, 180, 148],
            target: [2280, 20, 310],
        },
        // High south-west aerial panorama across Ile de la Cite, both Seine arms, four
        // bridges, Parvis, Square Jean-XXIII and the complete Gothic cathedral shell.
        "skyline" => Shot {
            name,
            eye: [-2600, -2300, 1560],
            target: [1050, 80, 380],
        },
        // Central 12 m Nave looking east across the open chair-free black-and-white marble
        // checkerboard floor toward the stepped Crossing Sanctuary + Touret altar, framing
        // side-arcade chandeliers, Lacordaire pulpit, 3-shaft colonnettes, tribune garde-corps
        // and 33 m sexpartite vaults with gilded bosses (Reference Photo 08).
        "nave" => Shot {
            name,
            eye: [360, 0, 44],
            target: [1420, 6, 260],
        },
        // South Transept arm looking north across the stepped Crossing Sanctuary platform,
        // Touret bronze altar, Vierge du Pilier & St. Denis up into the 33 m Crossing
        // medallion boss and the 13.1 m North Transept Rose Window.
        "crossing" => Shot {
            name,
            eye: [1416, -260, 52],
            target: [1416, 480, 380],
        },
        // Walkable North vaulted Tribune Gallery overlooking the central Nave arcades,
        // opposite South Tribune, high clerestory lancets and sexpartite rib vaults.
        "tribune" => Shot {
            name,
            eye: [480, 194, 276],
            target: [1220, 20, 420],
        },
        // Elevated north-west close-up at 51 m framing the 69 m Bell-Chamber Towers,
        // recessed slate sound-louvers, Grande Galerie colonnade and 46 m Chimera Gallery.
        "towers" => Shot {
            name,
            eye: [-620, 240, 1020],
            target: [140, -40, 1060],
        },
        // Inside "La Foret" standing on the walkable oak inspection catwalk above the 33 m
        // vaults, looking east down primary/secondary oak trusses, king-posts and wind braces.
        "forest" => Shot {
            name,
            eye: [420, 22, 718],
            target: [1280, 0, 742],
        },
        // Elevated south-west three-quarter view at 63 m framing the 55 deg metallic lead
        // roof, ornate ridge cresting, two open-work octagonal lantern tiers and 96 m fleche.
        "fleche" => Shot {
            name,
            eye: [720, -680, 1260],
            target: [1416, 0, 1340],
        },
        // Inside the North Transept looking north-upward at the sunless 12.9 m cobalt North
        // Rose Window, glazed triforium and cobalt-tinted north-transept stone reveals.
        "north-rose" => Shot {
            name,
            eye: [1416, 180, 320],
            target: [1416, 518, 480],
        },
        // Inside the South Transept looking south-upward at the sunlit 12.9 m ruby and
        // sapphire South Rose Window and Rayonnant limestone bar tracery.
        "south-rose" => Shot {
            name,
            eye: [1416, -180, 320],
            target: [1416, -518, 480],
        },
        // Central Nave looking west-upward toward the dark-oak portal tambour, vaulted
        // Organ Tribune Loft, 5-tower Cavaille-Coll Grand Organ and 9.6 m West Rose Window.
        "organ" => Shot {
            name,
            eye: [480, 0, 120],
            target: [80, 0, 310],
        },
        // Walkable 46 m Galerie des Chimeres sky-bridge framing the perched Stryx and
        // projecting gargoyles along the western balustrade overlooking the Parvis.
        "chimeras" => Shot {
            name,
            eye: [52, 110, 962],
            target: [-6, -24, 962],
        },
        // North Tower inner gallery angle (Reference Photo 04): looks east past the winged
        // chimera and Le Stryge on their stepped foliate pedestals toward the Nave West Gable
        // quatrefoil oculus, standing ridge-apex statue, lead roof battens and 96 m fleche.
        "chimera-roof" => Shot {
            name,
            eye: [58, 120, 974],
            target: [340, 14, 892],
        },
        // West Choir axis looking east down the open marble Choir floor, carved oak Stalles
        // du Choeur, polychrome 14th-century Choir Screen, side-arcade chandeliers, kneeling
        // Louis XIII & Louis XIV, High Altar, marble Pieta and gilded sanctuary cross.
        "choir" => Shot {
            name,
            eye: [1640, 12, 56],
            target: [2160, 34, 68],
        },
        _ => return None,
    })
}
