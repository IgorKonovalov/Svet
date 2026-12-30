//! Phase 3 counting-allocator zero-heap proof and cross-seed determinism verification for
//! `svet-physics` (Plan 0219 Phase 3, `docs/nfr.md` §§3, 6, 8).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::sync::Arc;

use svet_physics::{
    BodyId, BodyKind, BodyWorld, QUAT_Q30_IDENTITY, SolverSettings, quat_q30_from_axis_angle,
};
use svet_world::hash::{Fnv1a, SplitMix64};
use svet_world::{
    AIR, ChunkExtent, FIXED_ONE, Fixed3, FnSource, Material, MaterialFlags, MaterialTable, Prefab,
    World,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AllocTotals {
    alloc_count: u64,
    alloc_bytes: u64,
}

impl AllocTotals {
    fn since(self, before: Self) -> Self {
        Self {
            alloc_count: self.alloc_count.wrapping_sub(before.alloc_count),
            alloc_bytes: self.alloc_bytes.wrapping_sub(before.alloc_bytes),
        }
    }
}

thread_local! {
    static THREAD_ALLOCS: Cell<AllocTotals> = const {
        Cell::new(AllocTotals {
            alloc_count: 0,
            alloc_bytes: 0,
        })
    };
}

struct CountingAlloc;

#[inline]
fn record_thread_alloc(bytes: usize) {
    let _ = THREAD_ALLOCS.try_with(|cell| {
        let cur = cell.get();
        cell.set(AllocTotals {
            alloc_count: cur.alloc_count.wrapping_add(1),
            alloc_bytes: cur.alloc_bytes.wrapping_add(bytes as u64),
        });
    });
}

// SAFETY: every allocation operation delegates directly to `std::alloc::System`; per-thread
// counters live in a const-initialized TLS `Cell` accessed strictly through `try_with`, so
// neither allocation nor thread-teardown destruction can recurse or panic.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_thread_alloc(layout.size());
        // SAFETY: caller upholds `GlobalAlloc::alloc` contract, forwarded to `System`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_thread_alloc(layout.size());
        // SAFETY: caller upholds `GlobalAlloc::alloc_zeroed` contract, forwarded to `System`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` and `layout` were allocated from `System` via `CountingAlloc`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_thread_alloc(new_size);
        // SAFETY: `ptr`/`layout` came from `System` and caller upholds `realloc` preconditions.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn thread_allocs() -> AllocTotals {
    THREAD_ALLOCS.try_with(Cell::get).unwrap_or_default()
}

fn build_mixed_64_pile() -> (World, BodyWorld) {
    let mut table = MaterialTable::new();
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 2_800,
        hardness: 1_000,
        friction: 170,
        restitution: 16,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let stone = table.push(Material {
        density: 2_200,
        hardness: 550,
        friction: 165,
        restitution: 18,
        compressive_strength: 24_000,
        tensile_strength: 18_000,
        ..Material::named("tough stone")
    });
    let timber = table.push(Material {
        density: 760,
        hardness: 240,
        friction: 155,
        restitution: 22,
        compressive_strength: 18_000,
        tensile_strength: 22_000,
        ..Material::named("tough timber")
    });

    // Combine `Brick::Uniform` floor (`x >= 40`) and `Brick::Full` patterned tiles (`x < 40`)
    // so both uniform and full-brick narrowphase paths run on every tick.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [3, 3, 2]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 8 {
                if x < 40 && (x + y) % 2 == 0 {
                    stone
                } else {
                    bedrock
                }
            } else {
                AIR
            }
        }),
        &table,
    );

    // Multi-box compound shapes (L-block: 2 boxes, U-cradle: 3 boxes, slender L-beam >= 24 span).
    let compound_l = Arc::new(Prefab::from_fn([8, 8, 8], |[x, y, _z]| {
        Some(if x < 4 || y < 4 { stone } else { AIR })
    }));
    let compound_u = Arc::new(Prefab::from_fn([8, 8, 8], |[x, _y, z]| {
        Some(if !(2..6).contains(&x) || z < 3 {
            timber
        } else {
            AIR
        })
    }));
    let slender_l = Arc::new(Prefab::from_fn([24, 6, 4], |[x, y, _z]| {
        Some(if y < 3 || x < 4 { timber } else { AIR })
    }));

    // Single-box (1-box) Debris shapes.
    let single_8 = Arc::new(Prefab::new([8, 8, 8], vec![stone; 512], None));
    let single_6 = Arc::new(Prefab::new([7, 7, 7], vec![timber; 343], None));

    // Keep all 64 bodies awake across the entire 62-tick colliding window.
    let mut bw = BodyWorld::new(SolverSettings {
        sleep_ticks: 400,
        ..SolverSettings::default()
    });

    let mut compound_count = 0usize;
    let mut single_count = 0usize;
    for idx in 0..64usize {
        let layer = (idx / 16) as i64;
        let gy = ((idx / 4) % 4) as i64;
        let gx = (idx % 4) as i64;
        let is_compound = idx % 2 == 0;
        let is_slender_cap = idx == 48 || idx == 56;
        let (kind, prefab) = if is_compound {
            compound_count += 1;
            let p = if is_slender_cap {
                Arc::clone(&slender_l)
            } else if (idx / 2) % 2 == 0 {
                Arc::clone(&compound_l)
            } else {
                Arc::clone(&compound_u)
            };
            (BodyKind::Prop, p)
        } else {
            single_count += 1;
            let p = if (idx / 2) % 2 == 0 {
                Arc::clone(&single_8)
            } else {
                Arc::clone(&single_6)
            };
            (BodyKind::Debris, p)
        };

        let x = if is_slender_cap {
            36 * FIXED_ONE
        } else {
            (28 + gx * 8) * FIXED_ONE
        };
        let y = (28 + gy * 8) * FIXED_ONE;
        let z = if is_slender_cap {
            (12 + 4 * 8) * FIXED_ONE + 2
        } else {
            (12 + layer * 8) * FIXED_ONE + 2
        };
        let rot = if (gx + gy + layer) % 2 == 0 {
            QUAT_Q30_IDENTITY
        } else {
            quat_q30_from_axis_angle([0, 1, 0], 1300)
        };
        let id = bw
            .spawn(kind, prefab, &table, Fixed3([x, y, z]), rot)
            .expect("pile body spawns");
        let n_boxes = bw.get(id).expect("body exists").boxes.len();
        if is_compound {
            assert!(n_boxes >= 2, "compound Prop {id:?} must have >= 2 boxes");
        } else {
            assert_eq!(n_boxes, 1, "single-box Debris {id:?} must have 1 box");
        }
    }
    assert_eq!(compound_count, 32);
    assert_eq!(single_count, 32);
    (world, bw)
}

/// Plan 0219 Phase 3 done-when: after 2 warm-up ticks, 60 consecutive active colliding
/// `BodyWorld::step` ticks of a mixed 32-compound + 32-single-box pile perform `0` heap
/// allocations (`alloc_count == 0`, `alloc_bytes == 0`).
#[test]
fn sixty_steady_colliding_mixed_64_body_steps_perform_zero_heap_allocations() {
    // 1. Prove the thread-local counting allocator detects heap allocations on this thread.
    let probe_before = thread_allocs();
    let probe_box = black_box(vec![7u64; 8]);
    let probe_delta = thread_allocs().since(probe_before);
    drop(probe_box);
    assert!(
        probe_delta.alloc_count >= 1 && probe_delta.alloc_bytes >= 64,
        "CountingAlloc must observe thread heap allocations, got {probe_delta:?}"
    );

    let (world, mut bw) = build_mixed_64_pile();

    // 2. Run 2 warm-up ticks to populate reusable PhysicsScratch high-water capacities.
    let mut max_manifolds = 0usize;
    let mut max_contacts = 0usize;
    for warm in 1..=2u32 {
        let stats = bw.step(&world);
        max_manifolds = max_manifolds.max(bw.manifolds().len());
        max_contacts = max_contacts.max(stats.contacts_solved);
        assert_eq!(
            stats.active_bodies, 64,
            "warm-up tick {warm} must step all 64 bodies"
        );
        assert!(
            stats.contacts_solved >= 64,
            "warm-up tick {warm} must engage colliding contacts, got {}",
            stats.contacts_solved
        );
    }

    // 3. Measure 60 consecutive active colliding ticks: 0 allocations, 0 bytes.
    let start_allocs = thread_allocs();
    let mut total_contacts = 0usize;
    for tick in 1..=60u32 {
        let caps_before = bw.physics_scratch_capacities();
        let bytes_before = bw.physics_scratch_bytes();
        let tick_before = thread_allocs();
        let stats = bw.step(&world);
        let tick_delta = thread_allocs().since(tick_before);
        let caps_after = bw.physics_scratch_capacities();
        let bytes_after = bw.physics_scratch_bytes();
        max_manifolds = max_manifolds.max(bw.manifolds().len());
        max_contacts = max_contacts.max(stats.contacts_solved);
        assert_eq!(
            stats.active_bodies, 64,
            "all 64 bodies must stay active on tick {tick}"
        );
        assert!(
            stats.contacts_solved >= 48,
            "pile must remain actively colliding on tick {tick}, got {}",
            stats.contacts_solved
        );
        assert_eq!(
            tick_delta,
            AllocTotals {
                alloc_count: 0,
                alloc_bytes: 0
            },
            "BodyWorld::step allocated on steady colliding tick {tick}: {tick_delta:?} caps {caps_before:?}->{caps_after:?} bytes {bytes_before}->{bytes_after} manifolds={}",
            bw.manifolds().len()
        );
        total_contacts += stats.contacts_solved;
    }
    let total_delta = thread_allocs().since(start_allocs);
    assert_eq!(total_delta.alloc_count, 0);
    assert_eq!(total_delta.alloc_bytes, 0);
    assert!(total_contacts >= 60 * 48);
    assert!(
        bw.physics_scratch_bytes() < 256 * 1024,
        "expected PhysicsScratch < 256 KiB on 64-body pile, got {} B (max_manifolds={max_manifolds}, max_contacts={max_contacts}, caps={:?})",
        bw.physics_scratch_bytes(),
        bw.physics_scratch_capacities()
    );
}

/// Plan 0219 Phase 3 done-when: cross-seed determinism hashes across mixed compound + 1-box
/// colliding worlds match between warm scratch, cold per-tick scratch and forced general/full
/// rebuild paths, and match the pinned cross-platform FNV-1a digest to the bit.
#[test]
fn cross_seed_mixed_pile_determinism_hashes_match_to_the_bit() {
    let mut combined = Fnv1a::default();
    for seed in [0x0219_0001_u64, 0x0219_0002, 0x0219_0003, 0x0219_0004] {
        let (world, mut bw_warm) = build_mixed_64_pile();
        let mut rng = SplitMix64(seed);
        let mats = world.materials();
        let extra = Arc::new(Prefab::new([6, 6, 6], vec![2; 216], None));
        for k in 0..4u32 {
            let x = rng.range(26, 54) * FIXED_ONE;
            let y = rng.range(26, 54) * FIXED_ONE;
            let z = (46 + i64::from(k) * 7) * FIXED_ONE;
            let rot = quat_q30_from_axis_angle([1, 0, 0], rng.range(-3000, 3000) as i32);
            let vx = rng.range(-20, 20);
            let vy = rng.range(-20, 20);
            assert!(bw_warm.spawn_with_id(
                BodyId(200 + k),
                BodyKind::Debris,
                Arc::clone(&extra),
                &mats,
                (Fixed3([x, y, z]), rot),
                (Fixed3([vx, vy, -16]), [0; 3]),
            ));
        }
        drop(mats);

        let mut bw_ref = bw_warm.clone();
        bw_ref.set_force_compound_narrowphase(true);
        bw_ref.set_force_full_wake_manifold_rebuild(true);

        for _ in 0..32 {
            bw_ref.reset_physics_scratch();
            let s_warm = bw_warm.step(&world);
            let s_ref = bw_ref.step(&world);
            assert_eq!(s_warm, s_ref);
            assert_eq!(bw_warm.state_hash(), bw_ref.state_hash());
        }
        combined.write(&bw_warm.state_hash().to_le_bytes());
    }
    assert_eq!(combined.finish(), 13_733_797_925_974_319_432_u64);
}
