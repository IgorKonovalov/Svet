//! A giant's cost split by plant part: [`reading::giant_parts`]; the grove's level-1 coarse
//! generation with and without drapes: [`reading::grove_far_drapes`]; the roots' lay alone,
//! whole against culled: [`reading::roots_lay`].

mod reading {
    //! Run by hand under the perf lock:
    //! `cargo nextest run -p flythrough --test cpu --run-ignored only -E 'test(=planted::parts::reading::giant_parts)' --no-capture`.

    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;
    use std::time::Instant;

    use flythrough::outdoor::{GIANT_BROAD_LEAVES, GIANT_CONIFER_LEAVES, OutdoorSource};
    use flythrough::trees::biomes::{Kind, regions};
    use flythrough::trees::grown::{build_classes, growth_items, remap_small};
    use flythrough::trees::{ForestSource, ForestSurface, Planted, TreeDensity, Woods};
    use svet_render::internals::{face_classes, list_world_chunk};
    use svet_world::layout::{Brick, Chunk};
    use svet_world::plant::{Item, Plant, PlantedSource, Scattered};
    use svet_world::{ChunkCoord, MaterialId, Prefab, Rot, VoxelCoord, World, WorldSource};

    use crate::planted::Listed;

    /// The parts a giant is split into, in the order printed; the last is none, a control: the
    /// whole rebuilt by the same path as a part's source.
    const PARTS: [&str; 6] = [
        "leaves",
        "trunk and scaffold",
        "thin branches",
        "roots",
        "footing",
        "nothing (the whole rebuilt, a control)",
    ];

    /// Per voxel of `p` (x fastest), whether it is bark of a feature at least 3 voxels thick:
    /// inside some 3 x 3 x 3 cube of bark (the bark opened by that cube, eroded then dilated
    /// axis by axis). Bark outside every such cube is a thin branch.
    fn thick_bark(p: &Prefab, bark: MaterialId) -> Vec<bool> {
        let s = p.size().map(|v| v as usize);
        let n = s[0] * s[1] * s[2];
        let mut m = vec![false; n];
        let idx = |x: usize, y: usize, z: usize| x + s[0] * (y + s[1] * z);
        for z in 0..s[2] {
            for y in 0..s[1] {
                for x in 0..s[0] {
                    m[idx(x, y, z)] = p.get([x, y, z].map(|v| v as i32)) == Some(bark);
                }
            }
        }
        let strides = [1, s[0], s[0] * s[1]];
        // One pass along `axis`: each voxel the AND (erode) or OR (dilate) of itself and its two
        // neighbours on the axis, a neighbour outside the box reading false.
        let pass = |m: &[bool], axis: usize, erode: bool| -> Vec<bool> {
            (0..n)
                .map(|i| {
                    let c = i / strides[axis] % s[axis];
                    let lo = c > 0 && m[i - strides[axis]];
                    let hi = c + 1 < s[axis] && m[i + strides[axis]];
                    if erode {
                        m[i] && lo && hi
                    } else {
                        m[i] || lo || hi
                    }
                })
                .collect()
        };
        let mut e = m;
        for axis in 0..3 {
            e = pass(&e, axis, true);
        }
        for axis in 0..3 {
            e = pass(&e, axis, false);
        }
        e
    }

    /// `item` with part `part` (an index of [`PARTS`]) left out: its leaves (`leaves`), its
    /// thick bark, its thin bark (`thick`, [`thick_bark`]), its drape, its footing, or nothing
    /// (the prefab copied through the same build as a part's). The far
    /// copies are the whole's (no full chunk reads them).
    fn without(
        item: &Item,
        part: usize,
        bark: MaterialId,
        leaves: &[MaterialId; 3],
        thick: &[bool],
    ) -> Item {
        let s = item.prefab.size();
        let prefab = if part <= 2 || part == 5 {
            Arc::new(Prefab::from_fn(s, |l| {
                let m = item.prefab.get(l.map(|v| v as i32))?;
                let i =
                    l[0] as usize + s[0] as usize * (l[1] as usize + s[1] as usize * l[2] as usize);
                let drop = match part {
                    0 => leaves.contains(&m),
                    1 => m == bark && thick[i],
                    2 => m == bark && !thick[i],
                    _ => false,
                };
                (!drop).then_some(m)
            }))
        } else {
            Arc::clone(&item.prefab)
        };
        let mut out = Item::new(prefab, item.anchor, item.weight)
            .with_far_copies([1u8, 2, 3].map(|l| item.far_copy(l, Rot::IDENTITY)));
        if let (Some(d), false) = (&item.drape, part == 3) {
            out = out.with_drape(d.clone());
        }
        if let (Some(d), false) = (item.footing, part == 4) {
            out = out.with_footing(d);
        }
        if item.rest {
            out = out.resting();
        }
        out.remaps = item.remaps.clone();
        out
    }

    /// The biomes' planted source at seed 1 (as [`ForestSource::woods`] builds it under
    /// `--woods biomes` at forest density) with `giants` as the giant layer's items.
    fn biomes_with(
        hills: OutdoorSource,
        built: &flythrough::trees::grown::Built,
        giants: Vec<Item>,
    ) -> Planted {
        let base = hills.with_regions(regions(1));
        let mut b = built.clone();
        b.trees = remap_small(1, b.trees);
        b.giants = giants;
        let layers = Woods::Biomes.layers(b, growth_items(1));
        let surface = ForestSurface::woods(
            base,
            Woods::Biomes.densities(TreeDensity::Forest),
            Woods::Biomes,
        );
        let scattered = Scattered::new(1, layers, surface).expect("the biomes' layers");
        PlantedSource::new(base, scattered)
    }

    /// What one source reads over a block: the summed generation ms of its column chunks and
    /// of its 64 surface chunks (each the median of 3 passes, one thread), and the column's
    /// chunks as generated.
    struct Read {
        column_ms: f64,
        surface_ms: f64,
        chunks: HashMap<ChunkCoord, Chunk>,
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn read(source: &dyn WorldSource, column: &[ChunkCoord], surface: &[ChunkCoord]) -> Read {
        let pass = |coords: &[ChunkCoord], keep: &mut HashMap<ChunkCoord, Chunk>| -> f64 {
            let start = Instant::now();
            for &c in coords {
                let mut chunk = Chunk::default();
                source.chunk(c, &mut chunk);
                keep.insert(c, chunk);
            }
            start.elapsed().as_secs_f64() * 1e3
        };
        let mut chunks = HashMap::new();
        let mut scratch = HashMap::new();
        let mut col: Vec<f64> = (0..3).map(|_| pass(column, &mut chunks)).collect();
        let mut sur: Vec<f64> = (0..3).map(|_| pass(surface, &mut scratch)).collect();
        col.sort_by(f64::total_cmp);
        sur.sort_by(f64::total_cmp);
        Read {
            column_ms: col[1],
            surface_ms: sur[1],
            chunks,
        }
    }

    /// Per chunk of `column`, the slots of `chunks`' bricks that list a face to light
    /// ([`list_world_chunk`], the stream workers' and the bake's listing), with `ring` (the
    /// bare ground around the column) resident, so a border face lists as one beside ground
    /// does (a crown crossing the block's side reads ground there).
    fn surface_slots(
        chunks: &HashMap<ChunkCoord, Chunk>,
        ring: &HashMap<ChunkCoord, Chunk>,
        column: &[ChunkCoord],
        table: &svet_world::MaterialTable,
        classes: &[u8],
    ) -> HashSet<(ChunkCoord, u16)> {
        let world = World::new(table);
        for (c, chunk) in chunks.iter().chain(ring) {
            world.store().insert(*c, chunk.clone());
        }
        let mut out = HashSet::new();
        for &c in column {
            let faces = list_world_chunk(&world, c, classes).expect("resident");
            out.extend(faces.bricks.iter().map(|(slot, _)| (c, *slot)));
        }
        out
    }

    /// The bricks of `column` where `a` and `b` differ.
    fn differ(
        a: &HashMap<ChunkCoord, Chunk>,
        b: &HashMap<ChunkCoord, Chunk>,
        column: &[ChunkCoord],
    ) -> HashSet<(ChunkCoord, u16)> {
        let mut out = HashSet::new();
        for c in column {
            let (x, y) = (&a[c], &b[c]);
            for slot in 0..x.bricks().len() {
                if x.brick(slot) != y.brick(slot) {
                    out.insert((*c, slot as u16));
                }
            }
        }
        out
    }

    fn mixed(chunks: &HashMap<ChunkCoord, Chunk>, set: &HashSet<(ChunkCoord, u16)>) -> usize {
        set.iter()
            .filter(|(c, s)| matches!(chunks[c].brick(usize::from(*s)), Brick::Full(_)))
            .count()
    }

    fn mixed_all(chunks: &HashMap<ChunkCoord, Chunk>) -> usize {
        chunks
            .values()
            .flat_map(|c| c.bricks().iter())
            .filter(|b| matches!(b, Brick::Full(_)))
            .count()
    }

    /// Plan 0124 Phase 1: per plant part (leaves, trunk and scaffold, thin branches under 3
    /// voxels, roots, footing), for the giant broadleaf's and the giant conifer's variant 0
    /// each planted alone at the giant grove's core column (on the grove's ground), and for the
    /// biomes' 8 x 8 surface chunks at that core (every giant item's part left out):
    /// - the part's bricks: those where the whole and the whole with the part left out differ,
    ///   and of them the mixed ones and the ones listing a face (both read in the whole);
    /// - leaving it out: the mixed and face-listing bricks the whole loses, and the generation
    ///   ms saved over the column (8 x 8 chunks from under the surface chunk to 600 voxels over
    ///   the ground) and over the 64 surface chunks (each the median of 3 passes, one thread).
    ///
    /// The whole's row gives the same against the bare grove ground; the overlap is the parts'
    /// bricks summed minus the whole's.
    #[test]
    #[ignore = "reading"]
    fn giant_parts() {
        let hills = OutdoorSource::new(1);
        let core = crate::planted::reading::core_of(Kind::GiantGrove);
        let ground = hills.height(core[0], core[1]);
        let cz = (ground - 16).div_euclid(64);
        let [cx, cy] = core.map(|v| v.div_euclid(64));
        let block = |lo: i32, hi: i32| -> Vec<ChunkCoord> {
            let mut v = Vec::new();
            for z in lo..=hi {
                for y in cy - 4..cy + 4 {
                    for x in cx - 4..cx + 4 {
                        v.push(ChunkCoord([x, y, z]));
                    }
                }
            }
            v
        };
        let column = block(cz - 1, (ground + 600).div_euclid(64));
        let surface = block(cz, cz);
        let inner: HashSet<ChunkCoord> = column.iter().copied().collect();
        let zhi = (ground + 600).div_euclid(64);
        let ring_coords: Vec<ChunkCoord> = (cz - 2..=zhi + 1)
            .flat_map(|z| {
                (cy - 5..cy + 5)
                    .flat_map(move |y| (cx - 5..cx + 5).map(move |x| ChunkCoord([x, y, z])))
            })
            .filter(|c| !inner.contains(c))
            .collect();
        let table = flythrough::outdoor_materials();
        let classes = face_classes(&table);
        println!(
            "grove core {core:?}, ground {ground}; column {} chunks (z {} to {zhi}), surface 64 at z {cz}",
            column.len(),
            cz - 1
        );

        let built = build_classes(1, 8, true);
        let ground_src = hills.with_regions(regions(1));
        // Grows each giant item's bark mask once.
        let thick: Vec<Vec<bool>> = built
            .giants
            .iter()
            .enumerate()
            .map(|(i, it)| thick_bark(&it.prefab, giant_bark(i)))
            .collect();
        let leaves = |i: usize| {
            if i < 4 {
                GIANT_BROAD_LEAVES
            } else {
                GIANT_CONIFER_LEAVES
            }
        };

        let bare = read(&ground_src, &column, &surface);
        let ring: HashMap<ChunkCoord, Chunk> = ring_coords
            .iter()
            .map(|&c| {
                let mut chunk = Chunk::default();
                ground_src.chunk(c, &mut chunk);
                (c, chunk)
            })
            .collect();
        println!(
            "bare grove ground: {} mixed bricks, column {:.1} ms, surface {:.1} ms",
            mixed_all(&bare.chunks),
            bare.column_ms,
            bare.surface_ms
        );

        // The blocks: (name, the whole's source, per part the source with it left out).
        type Sources = (String, Box<dyn WorldSource>, Vec<Box<dyn WorldSource>>);
        let mut blocks: Vec<Sources> = Vec::new();
        for (name, i) in [("giant broadleaf v0", 0usize), ("giant conifer v0", 4)] {
            let item = &built.giants[i];
            let alone = |it: Item| -> Box<dyn WorldSource> {
                Box::new(PlantedSource::new(
                    ground_src,
                    Listed(
                        vec![it],
                        vec![Plant {
                            item: 0,
                            at: VoxelCoord([core[0], core[1], ground]),
                            rot: Rot::IDENTITY,
                            remap: 0,
                        }],
                    ),
                ))
            };
            let s = item.prefab.size();
            println!(
                "{name}: box {s:?}, drape {}, footing {:?}",
                item.drape.is_some(),
                item.footing
            );
            let parts = (0..PARTS.len())
                .map(|p| alone(without(item, p, giant_bark(i), &leaves(i), &thick[i])))
                .collect();
            blocks.push((name.into(), alone(item.clone()), parts));
        }
        let grove_whole = biomes_with(hills, &built, built.giants.clone());
        // The rebuilt whole is the fly-through's source, chunk for chunk.
        let fly = ForestSource::woods(hills, TreeDensity::Forest, Woods::Biomes, 8, Vec::new());
        for &c in &surface[..8] {
            let (mut a, mut b) = (Chunk::default(), Chunk::default());
            grove_whole.chunk(c, &mut a);
            fly.chunk(c, &mut b);
            assert_eq!(a, b, "{c:?}");
        }
        let grove_parts = (0..PARTS.len())
            .map(|p| {
                let giants = built
                    .giants
                    .iter()
                    .enumerate()
                    .map(|(i, it)| without(it, p, giant_bark(i), &leaves(i), &thick[i]))
                    .collect();
                Box::new(biomes_with(hills, &built, giants)) as Box<dyn WorldSource>
            })
            .collect();
        blocks.push((
            "grove core 8 x 8".into(),
            Box::new(grove_whole),
            grove_parts,
        ));

        let ctx = Block {
            column: &column,
            surface: &surface,
            ring: &ring,
            table: &table,
            classes: &classes,
            bare: &bare,
        };
        for (name, whole, parts) in &blocks {
            ctx.report(name, whole.as_ref(), parts);
        }
    }

    /// What every block's rows read against: its chunks, the bare ground's ring and reading,
    /// and the face classes.
    struct Block<'a> {
        column: &'a [ChunkCoord],
        surface: &'a [ChunkCoord],
        ring: &'a HashMap<ChunkCoord, Chunk>,
        table: &'a svet_world::MaterialTable,
        classes: &'a [u8],
        bare: &'a Read,
    }

    impl Block<'_> {
        /// Prints `name`'s whole row, a row per part (`parts`, by [`PARTS`]), the whole read
        /// again, and the overlap.
        fn report(&self, name: &str, whole: &dyn WorldSource, parts: &[Box<dyn WorldSource>]) {
            let (column, surface, ring, table, classes, bare) = (
                self.column,
                self.surface,
                self.ring,
                self.table,
                self.classes,
                self.bare,
            );
            let w = read(whole, column, surface);
            let w_faces = surface_slots(&w.chunks, ring, column, table, classes);
            let w_bricks = differ(&w.chunks, &bare.chunks, column);
            let w_mixed = mixed(&w.chunks, &w_bricks);
            let w_face = w_bricks.intersection(&w_faces).count();
            let own_ms = w.column_ms - bare.column_ms;
            println!(
                "{name} whole: bricks {} (mixed {w_mixed}, listing a face {w_face}); in the column {} mixed, {} listing a face; column {:.1} ms ({own_ms:.1} over bare), surface {:.1} ms ({:.1} over bare)",
                w_bricks.len(),
                mixed_all(&w.chunks),
                w_faces.len(),
                w.column_ms,
                w.surface_ms,
                w.surface_ms - bare.surface_ms
            );
            let mut sum = 0;
            for (p, src) in parts.iter().enumerate() {
                let r = read(src.as_ref(), column, surface);
                let faces = surface_slots(&r.chunks, ring, column, table, classes);
                let own = differ(&w.chunks, &r.chunks, column);
                if p < 5 {
                    sum += own.len();
                }
                let own_face = own.intersection(&w_faces).count();
                let saved_ms = w.column_ms - r.column_ms;
                println!(
                    "{name} {}: bricks {} (mixed {}, listing a face {own_face}, {:.0} % of the whole's); left out: mixed {:+}, listing a face {:+}, column ms {:+.1} ({:.0} % of the whole over bare saved), surface ms {:+.1}",
                    PARTS[p],
                    own.len(),
                    mixed(&w.chunks, &own),
                    100.0 * own_face as f64 / w_face.max(1) as f64,
                    mixed_all(&r.chunks) as i64 - mixed_all(&w.chunks) as i64,
                    faces.len() as i64 - w_faces.len() as i64,
                    -saved_ms,
                    100.0 * saved_ms / own_ms,
                    r.surface_ms - w.surface_ms
                );
            }
            // The whole read again after its parts: the drift of the block's timings.
            let again = read(whole, column, surface);
            println!(
                "{name} whole again: column {:.1} ms, surface {:.1} ms",
                again.column_ms, again.surface_ms
            );
            println!(
                "{name} overlap: parts' bricks {sum} - whole's {} = {}",
                w_bricks.len(),
                sum as i64 - w_bricks.len() as i64
            );
        }
    }

    /// The bark of giant item `i` of a build (the broadleaf's four variants, then the
    /// conifer's).
    fn giant_bark(i: usize) -> MaterialId {
        use flythrough::trees::species::{GIANT_BROADLEAF, GIANT_CONIFER};
        if i < 4 {
            GIANT_BROADLEAF.bark
        } else {
            GIANT_CONIFER.bark
        }
    }

    /// The level-1 coarse generation (`coarse_chunk`, the mip rule `Half`) of the 4 x 4 x 2
    /// level-1 clip chunks about the giant grove's core column at seed 1 (the core's surface
    /// clip layer and the one over it), the biomes' planted source at forest density with its
    /// drapes and with every item's drape removed: summed ms, the median of 3 passes, one
    /// thread.
    #[test]
    #[ignore = "reading"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn grove_far_drapes() {
        use svet_world::lod::{ClipCoord, MipRule};
        let hills = OutdoorSource::new(1);
        let core = crate::planted::reading::core_of(Kind::GiantGrove);
        let ground = hills.height(core[0], core[1]);
        let [cx, cy, cz] = [core[0], core[1], ground].map(|v| v.div_euclid(128));
        let ats: Vec<ClipCoord> = (cz..=cz + 1)
            .flat_map(|z| {
                (cy - 2..cy + 2)
                    .flat_map(move |y| (cx - 2..cx + 2).map(move |x| ClipCoord::new(1, [x, y, z])))
            })
            .collect();
        let built = build_classes(1, 8, true);
        let bare = |it: &Item| {
            let mut it = it.clone();
            it.drape = None;
            it
        };
        let with = biomes_with(hills, &built, built.giants.clone());
        let mut b = built.clone();
        b.trees = b.trees.iter().map(bare).collect();
        let without = biomes_with(hills, &b, built.giants.iter().map(bare).collect());
        let read = |s: &dyn WorldSource| -> (f64, Vec<Chunk>) {
            let mut passes = Vec::new();
            let mut outs = Vec::new();
            for _ in 0..3 {
                outs.clear();
                let start = Instant::now();
                for &at in &ats {
                    let mut out = Chunk::default();
                    s.coarse_chunk(at, MipRule::Half, &mut out);
                    outs.push(out);
                }
                passes.push(start.elapsed().as_secs_f64() * 1e3);
            }
            passes.sort_by(f64::total_cmp);
            (passes[1], outs)
        };
        let (w, wc) = read(&with);
        let (n, nc) = read(&without);
        let differ = wc.iter().zip(&nc).filter(|(a, b)| a != b).count();
        println!(
            "grove core {core:?}, ground {ground}: level 1, {} clip chunks: with drapes {w:.1} ms, without {n:.1} ms ({:+.1}); clip chunks the drapes change {differ}",
            ats.len(),
            w - n
        );
    }

    /// The roots' lay alone over `giant_parts`' column (768 chunks) and surface (64), per
    /// chunk as `PlantedSource` lays it, for the giant broadleaf v0 alone at the grove's core
    /// and for the grove's planted source: the whole drape of every plant whose box meets the
    /// chunk (`drape::lay`) against the culled one (`drape::lay_in`), each with a fresh column
    /// reader per chunk over the bare grove ground. Summed ms of the lays (the plant queries
    /// timed apart: `giant_parts`' left-out roots keep them), the median of 3 passes, the two
    /// interleaved per pass, one thread; the culled lay's voxels in each chunk equal the whole's.
    #[test]
    #[ignore = "reading"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn roots_lay() {
        use svet_world::plant::drape::{lay, lay_in};
        use svet_world::plant::{ColumnReader, Cut, Planting};
        let hills = OutdoorSource::new(1);
        let core = crate::planted::reading::core_of(Kind::GiantGrove);
        let ground = hills.height(core[0], core[1]);
        let cz = (ground - 16).div_euclid(64);
        let [cx, cy] = core.map(|v| v.div_euclid(64));
        let zhi = (ground + 600).div_euclid(64);
        let block = |lo: i32, hi: i32| -> Vec<ChunkCoord> {
            (lo..=hi)
                .flat_map(|z| {
                    (cy - 4..cy + 4)
                        .flat_map(move |y| (cx - 4..cx + 4).map(move |x| ChunkCoord([x, y, z])))
                })
                .collect()
        };
        let (column, surface) = (block(cz - 1, zhi), block(cz, cz));
        let built = build_classes(1, 8, true);
        let ground_src = hills.with_regions(regions(1));
        let alone = PlantedSource::new(
            ground_src,
            Listed(
                vec![built.giants[0].clone()],
                vec![Plant {
                    item: 0,
                    at: VoxelCoord([core[0], core[1], ground]),
                    rot: Rot::IDENTITY,
                    remap: 0,
                }],
            ),
        );
        let grove = biomes_with(hills, &built, built.giants.clone());

        // Per chunk of `coords`, every drape's voxels in it, whole or culled; the summed ms of
        // the lays alone and of the plant queries.
        fn pass<P: Planting>(
            src: &PlantedSource<impl WorldSource, P>,
            cuts: &[Option<Cut>],
            coords: &[ChunkCoord],
            culled: bool,
            out: &mut Vec<Vec<([i32; 3], MaterialId)>>,
        ) -> (f64, f64) {
            out.clear();
            let items = src.planting().items();
            let is_ground = |m| src.planting().is_ground(m);
            let (mut lays, mut queries) = (0.0, 0.0);
            for &c in coords {
                let lo = c.min_voxel().0;
                let hi = lo.map(|v| v + 63);
                let mut reader = ColumnReader::new(src.inner());
                let mut writes = Vec::new();
                let start = Instant::now();
                let plants = src.plants([lo[0], lo[1]], [hi[0] + 1, hi[1] + 1]);
                queries += start.elapsed().as_secs_f64() * 1e3;
                let start = Instant::now();
                for plant in plants {
                    let item = &items[plant.item as usize];
                    let (Some(d), Some(cut)) = (&item.drape, &cuts[plant.item as usize]) else {
                        continue;
                    };
                    let laid = if culled {
                        lay_in(
                            d,
                            cut,
                            plant.at,
                            plant.rot,
                            [lo, hi],
                            &mut reader,
                            &is_ground,
                        )
                    } else {
                        lay(d, plant.at, plant.rot, &mut reader, &is_ground)
                    };
                    laid.voxels(d.material, &mut writes);
                }
                lays += start.elapsed().as_secs_f64() * 1e3;
                writes.retain(|(v, _)| (0..3).all(|k| (lo[k]..=hi[k]).contains(&v[k])));
                writes.sort_unstable();
                out.push(writes);
            }
            (lays, queries)
        }
        let cuts = |items: &[Item]| -> Vec<Option<Cut>> {
            items
                .iter()
                .map(|i| i.drape.as_ref().map(Cut::new))
                .collect()
        };
        let alone_cuts = cuts(alone.planting().items());
        let grove_cuts = cuts(grove.planting().items());
        let run = |grove_too: bool, c: &[ChunkCoord], culled: bool, o: &mut Vec<_>| {
            if grove_too {
                pass(&grove, &grove_cuts, c, culled, o)
            } else {
                pass(&alone, &alone_cuts, c, culled, o)
            }
        };
        for (name, g) in [("giant broadleaf v0", false), ("grove core 8 x 8", true)] {
            for (part, coords) in [("column", &column), ("surface", &surface)] {
                let (mut whole, mut culled, mut queries) = (Vec::new(), Vec::new(), Vec::new());
                let (mut a, mut b) = (Vec::new(), Vec::new());
                for _ in 0..3 {
                    let (w, q) = run(g, coords, false, &mut a);
                    let (c, _) = run(g, coords, true, &mut b);
                    whole.push(w);
                    culled.push(c);
                    queries.push(q);
                }
                for v in [&mut whole, &mut culled, &mut queries] {
                    v.sort_by(f64::total_cmp);
                }
                let voxels: usize = a.iter().map(Vec::len).sum();
                let differ = a.iter().zip(&b).filter(|(x, y)| x != y).count();
                println!(
                    "{name} roots over the {part} ({} chunks): whole lay {:.1} ms, culled {:.1} ms (the plant queries beside them {:.1} ms); {voxels} root voxels, chunks differing {differ}",
                    coords.len(),
                    whole[1],
                    culled[1],
                    queries[1]
                );
                assert_eq!(differ, 0, "{name} {part}");
            }
        }
    }
}
