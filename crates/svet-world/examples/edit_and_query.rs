//! A world, its edits and its queries, with no GPU: a slab of rock over an indestructible
//! floor, a carve that reports what it removed, a fill, a replace, the coarse grid's change
//! list, a box count, a point query and a ray.
//!
//!     cargo run -p svet-world --example edit_and_query
//!
//! `docs/consumer-guide.md` quotes this file from its first `use` line, and
//! `scripts/check-guide-examples.mjs` holds the quote equal to it.

use svet_world::{AIR, ChunkExtent, CoarseGrid, EditOp, FIXED_ONE, Fixed3, FnSource, Material};
use svet_world::{MaterialFlags, MaterialTable, Mode, World};

fn main() {
    // Each row carries what the game reads: `payload` is opaque to the engine (a loot table's
    // id, say), and `INDESTRUCTIBLE` makes a carve skip the material.
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let mut ore = Material::named("ore");
    ore.payload = 42;
    let ore = table.push(ore);
    let mut shell = Material::named("shell");
    shell.flags = MaterialFlags::INDESTRUCTIBLE;
    let shell = table.push(shell);

    // One chunk, 64 voxels a side (6.4 m at the default 0.1 m a voxel): the shell below
    // z = 8, rock up to z = 32 with an ore seam at z = 20, air above.
    let source = FnSource(move |[_, _, z]: [i32; 3]| match z {
        z if z < 8 => shell,
        20 => ore,
        z if z < 32 => rock,
        _ => AIR,
    });
    let (mut writer, _residency) =
        World::generate(ChunkExtent::new([0; 3], [1; 3]), &source, &table).into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut grid = CoarseGrid::build(&world);

    // A ball 16 voxels in radius reaches the shell, which stays: the result counts each
    // material removed and names the box it touched.
    let dug = writer.apply(&EditOp::sphere(
        Fixed3::voxels([32, 32, 24]),
        16 * FIXED_ONE,
        Mode::Carve,
    ));
    let dug = dug.expect("inside the world");
    assert_eq!(dug.changed_from, [(rock, 13784), (ore, 772)]);
    assert_eq!(world.materials().get(ore).map(|m| m.payload), Some(42));

    // The coarse grid (one cell per 8-voxel brick, 0.8 m) answers with the cells that changed.
    let cells = grid.update(&world, &dug);
    assert_eq!(cells.len(), 48);

    // A fill and a replace are ops too, with results of the same shape.
    let wall = EditOp::box_(
        Fixed3::voxels([20, 20, 24]),
        Fixed3::voxels([44, 22, 32]),
        Mode::Fill(rock),
    );
    assert_eq!(writer.apply(&wall).unwrap().changed_from, [(AIR, 340)]);
    let glint = EditOp::box_(
        Fixed3::voxels([0; 3]),
        Fixed3::voxels([64; 3]),
        Mode::Replace {
            from: ore,
            to: rock,
        },
    );
    assert_eq!(writer.apply(&glint).unwrap().changed_from, [(ore, 3324)]);

    // The queries: a box count by material, a point, and a ray down into the crater.
    let counts = world.count_in_box([16, 16, 8], [47, 47, 39]).unwrap();
    assert_eq!(counts, [(AIR, 22408), (rock, 10360)]);
    assert_eq!(world.material_at([32, 32, 4]), Some(shell));
    let hit = world.raycast(
        Fixed3::voxels([32, 32, 60]),
        [0, 0, -FIXED_ONE],
        64 * FIXED_ONE,
    );
    assert_eq!(hit.unwrap().map(|h| h.voxel.0), Some([32, 32, 7]));
    println!(
        "dug {:?}, {} cells changed, {counts:?} in the box",
        dug.changed_from,
        cells.len()
    );
}
