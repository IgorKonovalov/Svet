//! The grown items the planted tests share, cached on disk (`fixtures.rs`): the class set
//! [`crate::trees::grown::build_classes`] gives, and single rows of
//! [`crate::trees::species::grow_row`]. An item round-trips whole: its prefab, anchor,
//! weight, drape, rest, footing, remaps and far copies.

use std::sync::Arc;

use crate::trees::grown::{self, Built};
use svet_world::grow::{GrowEnd, Node, Skeleton};
use svet_world::plant::{Drape, DrapeProfile, FarCopy, Item};
use svet_world::wire::{Reader, WireError, Writer};
use svet_world::{Fixed3, Prefab, Rot};

use super::fixtures;

/// The source the grown items are built from: the trees' and the hills' modules of the
/// fly-through (rows, palettes, the far rule) and every module of `svet-world` (growth,
/// rasterizing, far copies). A file the growth reaches outside these leaves the cache stale.
pub const GROWTH_SOURCES: &[&str] = &[
    "apps/flora/src",
    "apps/flythrough/src/trees.rs",
    "apps/flythrough/src/trees",
    "apps/flythrough/src/outdoor.rs",
    "apps/flythrough/src/outdoor",
    "crates/svet-world/src",
];

/// The codec's version, in the key: a change to the encoding below moves every key.
const CODEC: u64 = 3;

fn key(parts: &[u64]) -> u64 {
    let mut h = svet_world::hash::Fnv1a::default();
    h.write(&CODEC.to_le_bytes());
    h.write(&fixtures::source_key(GROWTH_SOURCES).to_le_bytes());
    for p in parts {
        h.write(&p.to_le_bytes());
    }
    h.finish()
}

/// `build_classes(seed, threads, classes)`, from the cache when its key matches.
pub fn classes(seed: u64, classes: bool) -> Built {
    let name = format!("grown-classes-{}", u8::from(classes));
    fixtures::cached(
        &name,
        key(&[seed, u64::from(classes)]),
        encode_built,
        |b| decode_built(b).ok(),
        || grown::build_classes(seed, 4, classes),
    )
}

/// The default grown forest (`Woods::Sizes`) over `base` at `density`, built from the disk
/// cache so tests do not re-grow every species prefab on every run.
pub fn forest(
    base: crate::outdoor::OutdoorSource,
    density: crate::trees::TreeDensity,
) -> crate::trees::ForestSource {
    let built = classes(base.seed, true);
    crate::trees::ForestSource::woods_built(
        base,
        density,
        crate::trees::Woods::default(),
        built,
        Vec::new(),
    )
}

/// `grow_row(seed, index, 0)` for each seed of `seeds`, from the cache when its key matches.
pub fn rows(index: usize, seeds: std::ops::Range<u64>) -> Vec<Item> {
    let name = format!("grown-row{index}");
    fixtures::cached(
        &name,
        key(&[index as u64, seeds.start, seeds.end]),
        |items: &Vec<Item>| encode_items(items),
        |b| decode_items(&mut Reader::new(b)).ok(),
        || {
            seeds
                .map(|s| crate::trees::species::grow_row(s, index, 0))
                .collect()
        },
    )
}

pub fn encode_built(b: &Built) -> Vec<u8> {
    let mut out = Vec::new();
    for set in [&b.trees, &b.shrubs, &b.logs, &b.tall, &b.giants] {
        out.extend(encode_items(set));
    }
    out
}

pub fn decode_built(bytes: &[u8]) -> Result<Built, WireError> {
    let mut r = Reader::new(bytes);
    let b = Built {
        trees: decode_items(&mut r)?,
        shrubs: decode_items(&mut r)?,
        logs: decode_items(&mut r)?,
        tall: decode_items(&mut r)?,
        giants: decode_items(&mut r)?,
    };
    if !r.is_empty() {
        return Err(WireError::Truncated { at: r.pos() });
    }
    Ok(b)
}

pub fn encode_items(items: &[Item]) -> Vec<u8> {
    let mut out = Vec::new();
    Writer::new(&mut out).u32(items.len() as u32);
    for i in items {
        encode_item(i, &mut out);
    }
    out
}

pub fn decode_items(r: &mut Reader<'_>) -> Result<Vec<Item>, WireError> {
    let n = r.u32()?;
    (0..n).map(|_| decode_item(r)).collect()
}

fn encode_item(item: &Item, out: &mut Vec<u8>) {
    item.prefab.encode(out);
    let mut w = Writer::new(out);
    w.i32x3(item.anchor);
    w.u16(item.weight);
    w.u8(u8::from(item.rest));
    w.u16(item.footing.map_or(0, |d| 0x100 | u16::from(d)));
    let fm = item.fill_materials().unwrap_or(&[]);
    w.u32(fm.len() as u32);
    for &m in fm {
        w.u16(m);
    }
    w.u32(item.remaps.len() as u32);
    for m in &item.remaps {
        w.u32(m.len() as u32);
        for &(a, b) in m.iter() {
            w.u16(a);
            w.u16(b);
        }
    }
    match &item.drape {
        None => w.u8(0),
        Some(d) => {
            match d.profile {
                DrapeProfile::Round => w.u8(1),
                DrapeProfile::Dorsal {
                    crest_extra,
                    shoulder,
                } => {
                    w.u8(2);
                    w.u8(crest_extra);
                    w.u8(shoulder);
                }
            }
            w.u16(d.material);
            w.i32(d.sink);
            w.u32(d.skeleton.rounds);
            w.u8(match d.skeleton.end {
                GrowEnd::Exhausted => 0,
                GrowEnd::NoPointInReach => 1,
                GrowEnd::Stalled => 2,
                GrowEnd::Capped => 3,
            });
            w.u32(d.skeleton.nodes.len() as u32);
            for n in &d.skeleton.nodes {
                w.fixed3(n.pos);
                w.u32(n.parent.map_or(u32::MAX, |p| p));
                w.i64(n.radius);
            }
        }
    }
    for level in 1..=svet_world::lod::CLIP_LEVELS {
        match item.far_copy(level, Rot::IDENTITY) {
            None => Writer::new(out).u8(0),
            Some(c) => {
                Writer::new(out).u8(1);
                c.cells.encode(out);
                let mut w = Writer::new(out);
                w.i32x3(c.origin);
                w.u8(c.rot.index());
            }
        }
    }
}

fn decode_item(r: &mut Reader<'_>) -> Result<Item, WireError> {
    let bad = |r: &Reader<'_>| WireError::Truncated { at: r.pos() };
    let prefab = Prefab::decode(r)?;
    let anchor = r.i32x3()?;
    let weight = r.u16()?;
    let mut item = Item::new(Arc::new(prefab), anchor, weight);
    if r.u8()? == 1 {
        item = item.resting();
    }
    let footing = r.u16()?;
    if footing & 0x100 != 0 {
        item = item.with_footing(footing as u8);
    }
    let fm_len = r.u32()?;
    if fm_len > 0 {
        let fm: Vec<u16> = (0..fm_len)
            .map(|_| r.u16())
            .collect::<Result<Vec<_>, WireError>>()?;
        item = item.with_fill_materials(fm);
    }
    let remaps = (0..r.u32()?)
        .map(|_| {
            (0..r.u32()?)
                .map(|_| Ok((r.u16()?, r.u16()?)))
                .collect::<Result<Vec<_>, WireError>>()
        })
        .collect::<Result<Vec<_>, WireError>>()?;
    if !remaps.is_empty() {
        item = item.with_remaps(remaps);
    }
    let drape_tag = r.u8()?;
    if drape_tag == 1 || drape_tag == 2 {
        let profile = if drape_tag == 2 {
            DrapeProfile::Dorsal {
                crest_extra: r.u8()?,
                shoulder: r.u8()?,
            }
        } else {
            DrapeProfile::Round
        };
        let material = r.u16()?;
        let sink = r.i32()?;
        let rounds = r.u32()?;
        let end = match r.u8()? {
            0 => GrowEnd::Exhausted,
            1 => GrowEnd::NoPointInReach,
            2 => GrowEnd::Stalled,
            3 => GrowEnd::Capped,
            _ => return Err(bad(r)),
        };
        let nodes = (0..r.u32()?)
            .map(|_| {
                let pos: Fixed3 = r.fixed3()?;
                let parent = r.u32()?;
                Ok(Node {
                    pos,
                    parent: (parent != u32::MAX).then_some(parent),
                    radius: r.i64()?,
                })
            })
            .collect::<Result<Vec<_>, WireError>>()?;
        item = item.with_drape(Drape {
            skeleton: Skeleton { nodes, end, rounds },
            material,
            sink,
            profile,
        });
    }
    let mut far: [Option<FarCopy>; svet_world::lod::CLIP_LEVELS as usize] = Default::default();
    for slot in &mut far {
        if r.u8()? == 1 {
            let cells = Prefab::decode(r)?;
            let origin = r.i32x3()?;
            let rot = Rot::from_index(r.u8()?).ok_or_else(|| bad(r))?;
            let mut c = FarCopy::new(Arc::new(cells), origin);
            c.rot = rot;
            *slot = Some(c);
        }
    }
    Ok(item.with_far_copies(far))
}

/// Whether `a` and `b` are the same item: equal prefab ids, anchors, weights, drapes, rests,
/// footings, remaps and far copies (cells' ids, origins, turns).
pub fn same_item(a: &Item, b: &Item) -> bool {
    let far = |i: &Item| {
        (1..=svet_world::lod::CLIP_LEVELS)
            .map(|l| {
                i.far_copy(l, Rot::IDENTITY)
                    .map(|c| (c.cells.id(), c.origin, c.rot.index()))
            })
            .collect::<Vec<_>>()
    };
    a.prefab.id() == b.prefab.id()
        && a.prefab.size() == b.prefab.size()
        && a.anchor == b.anchor
        && a.weight == b.weight
        && a.drape.as_ref().map(|d| (&d.skeleton, d.material, d.sink))
            == b.drape.as_ref().map(|d| (&d.skeleton, d.material, d.sink))
        && a.rest == b.rest
        && a.footing == b.footing
        && a.remaps == b.remaps
        && far(a) == far(b)
}

/// The disk cache the grown tests share: a fixture is built once per key and read after; a
/// key that moves (a source file edited) or a file that does not decode builds it again, and
/// the file of the old key goes.
#[test]
fn a_fixture_is_rebuilt_when_its_key_changes() {
    use std::cell::Cell;
    let root = fixtures::dir().join(format!("fixture-key-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (src, cache) = (root.join("src"), root.join("cache"));
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::write(src.join("a.rs"), "fn a() {}").unwrap();
    std::fs::write(src.join("sub/b.rs"), "fn b() {}").unwrap();
    let key = || fixtures::source_key_under(&root, &["src"]);
    let builds = Cell::new(0u32);
    let get = |k: u64| {
        fixtures::cached_in(
            &cache,
            "n",
            k,
            |v: &u64| v.to_le_bytes().to_vec(),
            |b| Some(u64::from_le_bytes(b.try_into().ok()?)),
            || {
                builds.set(builds.get() + 1);
                k ^ 1
            },
        )
    };
    let k1 = key();
    assert_eq!((get(k1), builds.get()), (k1 ^ 1, 1));
    assert_eq!((get(k1), builds.get()), (k1 ^ 1, 1), "read, not built");
    std::fs::write(src.join("sub/b.rs"), "fn b() { }").unwrap();
    let k2 = key();
    assert_ne!(k1, k2, "an edited source moves the key");
    assert_eq!((get(k2), builds.get()), (k2 ^ 1, 2));
    let file = |k: u64| cache.join(format!("n-{k:016x}.bin"));
    assert!(!file(k1).exists(), "the old key's file is removed");
    std::fs::write(file(k2), b"cut").unwrap();
    assert_eq!(
        (get(k2), builds.get()),
        (k2 ^ 1, 3),
        "a file that does not decode"
    );
    std::fs::write(src.join("c.rs"), "").unwrap();
    assert_ne!(key(), k2, "an added source moves the key");
    let _ = std::fs::remove_dir_all(&root);
}

/// The cache's codec keeps every part of a grown item: a shrub (its roots' drape), a small
/// tree with its palette remaps, and a log (it rests), each with its far copies.
#[test]
fn a_grown_item_round_trips_through_the_cache() {
    use crate::trees::grown::{TREES, grow_log, grow_species, grow_undergrowth_slot, remap_small};
    let tree = remap_small(1, vec![grow_species(1, &TREES[0], 0, 0)]);
    let items: Vec<_> = [grow_undergrowth_slot(1, 0), grow_log(1, 0)]
        .into_iter()
        .chain(tree)
        .collect();
    assert!(items.iter().any(|i| i.drape.is_some()), "a drape");
    assert!(items.iter().any(|i| !i.remaps.is_empty()), "a remap");
    assert!(items.iter().any(|i| i.rest), "a resting item");
    assert!(
        items
            .iter()
            .all(|i| i.far_copy(1, svet_world::Rot::IDENTITY).is_some()),
        "far copies"
    );
    let bytes = encode_items(&items);
    let back = decode_items(&mut svet_world::wire::Reader::new(&bytes)).unwrap();
    assert_eq!(back.len(), items.len());
    for (a, b) in items.iter().zip(&back) {
        assert!(same_item(a, b));
    }
}
