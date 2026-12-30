//! Bespoke in-repo `.vox` sculptures, *flèche* copper apostles, chimera gargoyles and
//! shared `(Arc<Prefab>, VoxelCoord, Rot)` placement builder (`ADR-0132`, `Plan 0179 Phase 2`).
//!
//! All `13` compact `.vox` models under `assets/prefabs/` (`< 5 MiB` committed, `< 16 MiB`
//! runtime `Prefab` RAM) are parsed once and reused across `89` world placements via
//! `svet_world::StampedSource`, sharing both `Arc<Prefab>` bricks and lazy `CLIP_LEVELS`
//! coarse mip caches.

use std::sync::{Arc, Mutex, OnceLock};

use crate::Rows;
use crate::facade::{CHIMERA_EAST_OVERLOOK_YS, CHIMERA_PEDESTAL_TOP_Z, CHIMERA_WEST_YS};
use crate::landmarks::{CHARLEMAGNE_PEDESTAL_CENTER, CHARLEMAGNE_PEDESTAL_TOP_Z};
use crate::plan::{CENTRAL_PORTAL_Y, NORTH_PORTAL_Y, SOUTH_PORTAL_Y, SOUTH_TOWER_Y_LO};
use svet_assets::{Slot, VoxFile, VoxMap, VoxModel};
use svet_world::{Prefab, Rot, VoxelCoord};

const PORTAL_TYMPANUM_CENTRAL_VOX: &[u8] =
    include_bytes!("../assets/prefabs/portal_tympanum_central.vox");
const PORTAL_TYMPANUM_SIDE_VOX: &[u8] =
    include_bytes!("../assets/prefabs/portal_tympanum_side.vox");
const KING_STATUE_A_VOX: &[u8] = include_bytes!("../assets/prefabs/king_statue_a.vox");
const KING_STATUE_B_VOX: &[u8] = include_bytes!("../assets/prefabs/king_statue_b.vox");
const APOSTLE_STATUE_VOX: &[u8] = include_bytes!("../assets/prefabs/apostle_statue.vox");
const EVANGELIST_SYMBOL_VOX: &[u8] = include_bytes!("../assets/prefabs/evangelist_symbol.vox");
const CHIMERA_STRYX_VOX: &[u8] = include_bytes!("../assets/prefabs/chimera_stryx.vox");
const CHIMERA_GARGOYLE_VOX: &[u8] = include_bytes!("../assets/prefabs/chimera_gargoyle.vox");
const CAVAILLE_COLL_ORGAN_VOX: &[u8] = include_bytes!("../assets/prefabs/cavaille_coll_organ.vox");
const CHOIR_STALL_VOX: &[u8] = include_bytes!("../assets/prefabs/choir_stall.vox");
const HIGH_ALTAR_PIETA_VOX: &[u8] = include_bytes!("../assets/prefabs/high_altar_pieta.vox");
const CHANDELIER_VOX: &[u8] = include_bytes!("../assets/prefabs/chandelier.vox");
const VOTIVE_STAND_VOX: &[u8] = include_bytes!("../assets/prefabs/votive_stand.vox");
const CHARLEMAGNE_STATUE_VOX: &[u8] = include_bytes!("../assets/prefabs/charlemagne_statue.vox");

/// All committed `.vox` sculpture and furnishing assets for size-budget verification.
pub const RAW_PREFAB_ASSETS: [(&str, &[u8]); 14] = [
    ("portal_tympanum_central.vox", PORTAL_TYMPANUM_CENTRAL_VOX),
    ("portal_tympanum_side.vox", PORTAL_TYMPANUM_SIDE_VOX),
    ("king_statue_a.vox", KING_STATUE_A_VOX),
    ("king_statue_b.vox", KING_STATUE_B_VOX),
    ("apostle_statue.vox", APOSTLE_STATUE_VOX),
    ("evangelist_symbol.vox", EVANGELIST_SYMBOL_VOX),
    ("chimera_stryx.vox", CHIMERA_STRYX_VOX),
    ("chimera_gargoyle.vox", CHIMERA_GARGOYLE_VOX),
    ("cavaille_coll_organ.vox", CAVAILLE_COLL_ORGAN_VOX),
    ("choir_stall.vox", CHOIR_STALL_VOX),
    ("high_altar_pieta.vox", HIGH_ALTAR_PIETA_VOX),
    ("chandelier.vox", CHANDELIER_VOX),
    ("votive_stand.vox", VOTIVE_STAND_VOX),
    ("charlemagne_statue.vox", CHARLEMAGNE_STATUE_VOX),
];

/// Exact 90-degree counterclockwise rotation around `+z` (`(x, y, z) -> (-y, x, z)`).
pub fn rot_90() -> Rot {
    Rot::from_rows([1, 0, 2], [true, false, false]).expect("det +1")
}

/// Exact 180-degree rotation around `+z` (`(x, y, z) -> (-x, -y, z)`).
pub fn rot_180() -> Rot {
    Rot::from_rows([0, 1, 2], [true, true, false]).expect("det +1")
}

/// Exact 270-degree counterclockwise rotation around `+z` (`(x, y, z) -> (y, -x, z)`).
pub fn rot_270() -> Rot {
    Rot::from_rows([1, 0, 2], [false, true, false]).expect("det +1")
}

/// Shared `Arc<Prefab>` library decoded from [`RAW_PREFAB_ASSETS`] for a resolved [`Rows`].
#[derive(Clone, Debug)]
pub struct PrefabLibrary {
    pub portal_tympanum_central: Arc<Prefab>,
    pub portal_tympanum_side: Arc<Prefab>,
    pub king_a: Arc<Prefab>,
    pub king_b: Arc<Prefab>,
    pub apostle: Arc<Prefab>,
    pub evangelist: Arc<Prefab>,
    pub chimera_stryx: Arc<Prefab>,
    pub chimera_gargoyle: Arc<Prefab>,
    pub organ: Arc<Prefab>,
    pub choir_stall: Arc<Prefab>,
    pub high_altar_pieta: Arc<Prefab>,
    pub chandelier: Arc<Prefab>,
    pub votive_stand: Arc<Prefab>,
    pub charlemagne: Arc<Prefab>,
}

impl PrefabLibrary {
    /// Returns all `14` unique [`Arc<Prefab>`] assets in this library.
    pub fn unique_prefabs(&self) -> [&Arc<Prefab>; 14] {
        [
            &self.portal_tympanum_central,
            &self.portal_tympanum_side,
            &self.king_a,
            &self.king_b,
            &self.apostle,
            &self.evangelist,
            &self.chimera_stryx,
            &self.chimera_gargoyle,
            &self.organ,
            &self.choir_stall,
            &self.high_altar_pieta,
            &self.chandelier,
            &self.votive_stand,
            &self.charlemagne,
        ]
    }

    /// Total heap memory (`Prefab::bytes`) held by all unique [`Arc<Prefab>`] models.
    pub fn total_ram_bytes(&self) -> usize {
        self.unique_prefabs().iter().map(|p| p.bytes()).sum()
    }
}

struct ParsedModels {
    portal_tympanum_central: VoxModel,
    portal_tympanum_side: VoxModel,
    king_a: VoxModel,
    king_b: VoxModel,
    apostle: VoxModel,
    evangelist: VoxModel,
    chimera_stryx: VoxModel,
    chimera_gargoyle: VoxModel,
    organ: VoxModel,
    choir_stall: VoxModel,
    high_altar_pieta: VoxModel,
    chandelier: VoxModel,
    votive_stand: VoxModel,
    charlemagne: VoxModel,
}

fn parse_first_model(name: &str, bytes: &[u8]) -> VoxModel {
    let file =
        VoxFile::parse(bytes).unwrap_or_else(|e| panic!("notre-dame prefab `{name}` parse: {e}"));
    file.models
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("notre-dame prefab `{name}` has no models"))
}

fn parsed_models() -> &'static ParsedModels {
    static MODELS: OnceLock<ParsedModels> = OnceLock::new();
    MODELS.get_or_init(|| ParsedModels {
        portal_tympanum_central: parse_first_model(
            "portal_tympanum_central.vox",
            PORTAL_TYMPANUM_CENTRAL_VOX,
        ),
        portal_tympanum_side: parse_first_model(
            "portal_tympanum_side.vox",
            PORTAL_TYMPANUM_SIDE_VOX,
        ),
        king_a: parse_first_model("king_statue_a.vox", KING_STATUE_A_VOX),
        king_b: parse_first_model("king_statue_b.vox", KING_STATUE_B_VOX),
        apostle: parse_first_model("apostle_statue.vox", APOSTLE_STATUE_VOX),
        evangelist: parse_first_model("evangelist_symbol.vox", EVANGELIST_SYMBOL_VOX),
        chimera_stryx: parse_first_model("chimera_stryx.vox", CHIMERA_STRYX_VOX),
        chimera_gargoyle: parse_first_model("chimera_gargoyle.vox", CHIMERA_GARGOYLE_VOX),
        organ: parse_first_model("cavaille_coll_organ.vox", CAVAILLE_COLL_ORGAN_VOX),
        choir_stall: parse_first_model("choir_stall.vox", CHOIR_STALL_VOX),
        high_altar_pieta: parse_first_model("high_altar_pieta.vox", HIGH_ALTAR_PIETA_VOX),
        chandelier: parse_first_model("chandelier.vox", CHANDELIER_VOX),
        votive_stand: parse_first_model("votive_stand.vox", VOTIVE_STAND_VOX),
        charlemagne: parse_first_model("charlemagne_statue.vox", CHARLEMAGNE_STATUE_VOX),
    })
}

/// Builds the canonical `.vox` palette map (`0 -> Slot::Skip`, `1..=15 -> rows.*`).
pub fn vox_map(rows: &Rows) -> VoxMap {
    let mut map = VoxMap::new();
    map.set(0, Slot::Skip)
        .set(1, Slot::Material(rows.ashlar))
        .set(2, Slot::Material(rows.trim))
        .set(3, Slot::Material(rows.plinth))
        .set(4, Slot::Material(rows.verdigris))
        .set(5, Slot::Material(rows.verdigris_dark))
        .set(6, Slot::Material(rows.gilt))
        .set(7, Slot::Material(rows.bronze))
        .set(8, Slot::Material(rows.organ_pipe))
        .set(9, Slot::Material(rows.choir_oak))
        .set(10, Slot::Material(rows.marble))
        .set(11, Slot::Material(rows.wax))
        .set(12, Slot::Material(rows.candle_flame))
        .set(13, Slot::Material(rows.velvet))
        .set(14, Slot::Material(rows.oak_timber))
        .set(15, Slot::Material(rows.lead_batten));
    map
}

fn build_library_uncached(rows: &Rows) -> Arc<PrefabLibrary> {
    let m = parsed_models();
    let map = vox_map(rows);
    let conv = |name: &str, model: &VoxModel| -> Arc<Prefab> {
        Arc::new(
            map.to_prefab(model)
                .unwrap_or_else(|e| panic!("notre-dame prefab `{name}` map: {e}")),
        )
    };
    Arc::new(PrefabLibrary {
        portal_tympanum_central: conv("portal_tympanum_central", &m.portal_tympanum_central),
        portal_tympanum_side: conv("portal_tympanum_side", &m.portal_tympanum_side),
        king_a: conv("king_statue_a", &m.king_a),
        king_b: conv("king_statue_b", &m.king_b),
        apostle: conv("apostle_statue", &m.apostle),
        evangelist: conv("evangelist_symbol", &m.evangelist),
        chimera_stryx: conv("chimera_stryx", &m.chimera_stryx),
        chimera_gargoyle: conv("chimera_gargoyle", &m.chimera_gargoyle),
        organ: conv("cavaille_coll_organ", &m.organ),
        choir_stall: conv("choir_stall", &m.choir_stall),
        high_altar_pieta: conv("high_altar_pieta", &m.high_altar_pieta),
        chandelier: conv("chandelier", &m.chandelier),
        votive_stand: conv("votive_stand", &m.votive_stand),
        charlemagne: conv("charlemagne_statue", &m.charlemagne),
    })
}

/// Returns the cached [`Arc<PrefabLibrary>`] mapped to `rows` (building once per distinct [`Rows`]).
pub fn prefab_library(rows: &Rows) -> Arc<PrefabLibrary> {
    type LibraryCache = Vec<(Rows, Arc<PrefabLibrary>)>;
    static CACHE: OnceLock<Mutex<LibraryCache>> = OnceLock::new();
    let mutex = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let mut guard = mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, lib)) = guard.iter().find(|(r, _)| r == rows) {
        return Arc::clone(lib);
    }
    let lib = build_library_uncached(rows);
    guard.push((*rows, Arc::clone(&lib)));
    lib
}

/// Categorized placement counts & handles for Notre-Dame's bespoke sculptures and furnishings.
#[derive(Clone, Debug)]
pub struct SculptureManifest {
    pub library: Arc<PrefabLibrary>,
    pub portal_tympana: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub gallery_of_kings: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub fleche_apostles: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub chimeras: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub organ: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub choir_stalls: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub high_altar: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub chandeliers: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub votives: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub charlemagne: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
}

impl SculptureManifest {
    /// Collects all bespoke sculpture and furnishing placements in deterministic stamp order.
    pub fn all_placements(&self) -> Vec<(Arc<Prefab>, VoxelCoord, Rot)> {
        let mut out = Vec::with_capacity(
            self.portal_tympana.len()
                + self.gallery_of_kings.len()
                + self.fleche_apostles.len()
                + self.chimeras.len()
                + self.organ.len()
                + self.choir_stalls.len()
                + self.high_altar.len()
                + self.chandeliers.len()
                + self.votives.len()
                + self.charlemagne.len(),
        );
        out.extend(self.portal_tympana.iter().cloned());
        out.extend(self.gallery_of_kings.iter().cloned());
        out.extend(self.fleche_apostles.iter().cloned());
        out.extend(self.chimeras.iter().cloned());
        out.extend(self.organ.iter().cloned());
        out.extend(self.choir_stalls.iter().cloned());
        out.extend(self.high_altar.iter().cloned());
        out.extend(self.chandeliers.iter().cloned());
        out.extend(self.votives.iter().cloned());
        out.extend(self.charlemagne.iter().cloned());
        out
    }
}

/// Builds the complete categorized [`SculptureManifest`] for Notre-Dame de Paris.
pub fn manifest(rows: &Rows) -> SculptureManifest {
    let lib = prefab_library(rows);

    // 1. Three sculpted West Portal tympana (`z >= 92`, leaving `z < 92` portal doors walkable).
    let portal_tympana = vec![
        (
            Arc::clone(&lib.portal_tympanum_central),
            VoxelCoord([18, CENTRAL_PORTAL_Y - 37, 92]),
            Rot::IDENTITY,
        ),
        (
            Arc::clone(&lib.portal_tympanum_side),
            VoxelCoord([18, SOUTH_PORTAL_Y - 29, 92]),
            Rot::IDENTITY,
        ),
        (
            Arc::clone(&lib.portal_tympanum_side),
            VoxelCoord([18, NORTH_PORTAL_Y - 29, 92]),
            Rot::IDENTITY,
        ),
    ];

    // 2. All `28` *Galerie des Rois* statues spanning `y in [-376, +408)` (`28`-voxel niche pitch).
    let gallery_of_kings = (0..28)
        .map(|i| {
            let prefab = if i % 2 == 0 {
                Arc::clone(&lib.king_a)
            } else {
                Arc::clone(&lib.king_b)
            };
            let y = SOUTH_TOWER_Y_LO + i * 28 + 6;
            (prefab, VoxelCoord([2, y, 244]), Rot::IDENTITY)
        })
        .collect();

    // 3. `16` verdigris-copper *fleche* apostles & evangelists along the 4 diagonal ridges.
    let fleche_apostles = crate::fleche::apostle_placements(&lib);

    // 4. `14` *Galerie des Chimeres* statues perched on stepped foliate stone pedestals
    // (`CHIMERA_PEDESTAL_TOP_Z = 954`, leaving the `x in [18, 82)` sky-bridge walkway open):
    // `12` along the western balustrade overlooking the Parvis plus *Le Stryge* (`y = 106`)
    // and its winged horned companion (`y = 125`) at the North Tower east gallery corner
    // looking east past the Nave West Gable toward Viollet-le-Duc's *fleche* (Photo `04`).
    let mut chimeras: Vec<(Arc<Prefab>, VoxelCoord, Rot)> = CHIMERA_WEST_YS
        .into_iter()
        .enumerate()
        .map(|(i, y)| {
            if i % 2 == 0 {
                (
                    Arc::clone(&lib.chimera_stryx),
                    VoxelCoord([-4, y - 8, CHIMERA_PEDESTAL_TOP_Z]),
                    Rot::IDENTITY,
                )
            } else {
                (
                    Arc::clone(&lib.chimera_gargoyle),
                    VoxelCoord([-8, y - 7, CHIMERA_PEDESTAL_TOP_Z]),
                    Rot::IDENTITY,
                )
            }
        })
        .collect();
    chimeras.push((
        Arc::clone(&lib.chimera_stryx),
        VoxelCoord([83, CHIMERA_EAST_OVERLOOK_YS[0] - 8, CHIMERA_PEDESTAL_TOP_Z]),
        rot_180(),
    ));
    chimeras.push((
        Arc::clone(&lib.chimera_gargoyle),
        VoxelCoord([82, CHIMERA_EAST_OVERLOOK_YS[1] - 7, CHIMERA_PEDESTAL_TOP_Z]),
        rot_180(),
    ));

    // 5. Liturgical furnishings (Cavaille-Coll organ, 10 choir stalls, high altar Pieta,
    // 12 candlelit chandeliers, 6 sanctuary votive stands) + 6. Rochet's 1878 bronze
    // Charlemagne equestrian monument on the South Parvis pedestal (`z = 58`).
    let (organ, choir_stalls, high_altar, chandeliers, votives) =
        crate::furnishings::furnishing_placements(&lib);
    let charlemagne_sz = lib.charlemagne.size();
    let charlemagne = vec![(
        Arc::clone(&lib.charlemagne),
        VoxelCoord([
            CHARLEMAGNE_PEDESTAL_CENTER[0] - (charlemagne_sz[0] as i32) / 2,
            CHARLEMAGNE_PEDESTAL_CENTER[1] - (charlemagne_sz[1] as i32) / 2,
            CHARLEMAGNE_PEDESTAL_TOP_Z,
        ]),
        Rot::IDENTITY,
    )];

    SculptureManifest {
        library: lib,
        portal_tympana,
        gallery_of_kings,
        fleche_apostles,
        chimeras,
        organ,
        choir_stalls,
        high_altar,
        chandeliers,
        votives,
        charlemagne,
    }
}
