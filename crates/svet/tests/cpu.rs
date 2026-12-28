//! CPU integration tests for the `svet` umbrella facade crate (ADR-0145).
//!
//! Runs both under default features and under headless subsets such as
//! `--no-default-features --features world,sim,physics,net`.

#[cfg(feature = "world")]
#[test]
fn world_carve_through_umbrella_facade() {
    use svet::world::{
        AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, Material, MaterialTable, Mode, World,
    };

    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let ground = FnSource(move |[_, _, z]: [i32; 3]| if z < 32 { rock } else { AIR });
    let world = World::generate(ChunkExtent::new([0; 3], [1; 3]), &ground, &table);
    let (mut writer, _residency) = world.into_writer();
    let dug = writer
        .apply(&EditOp::sphere(
            Fixed3::voxels([32, 32, 24]),
            4 * FIXED_ONE,
            Mode::Carve,
        ))
        .expect("carve inside chunk");
    assert_eq!(dug.changed_from, [(rock, 280)]);
}

#[cfg(all(
    feature = "world",
    feature = "sim",
    feature = "physics",
    feature = "net"
))]
#[test]
fn headless_subset_composes_world_sim_physics_and_net() {
    use svet::net::{Client, NoLogic, Server, mem_pair};
    use svet::physics::{BodyWorld, SolverSettings};
    use svet::sim::{CharacterController, CharacterState, ControllerSettings, MoveInput};
    use svet::world::{AIR, ChunkExtent, FIXED_ONE, Fixed3, FnSource, Material, MaterialTable};

    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let source = FnSource(move |[_, _, z]: [i32; 3]| if z < 16 { rock } else { AIR });
    let world = svet::world::World::generate(ChunkExtent::new([0; 3], [1; 3]), &source, &table);

    let controller = CharacterController::new(ControllerSettings::default());
    let mut state = CharacterState::new(Fixed3::voxels([32, 32, 16]));
    let move_res = controller.tick(
        &world,
        &mut state,
        &MoveInput {
            wish: [FIXED_ONE / 2, 0],
            ..MoveInput::default()
        },
    );
    assert!(state.grounded);
    assert!(!move_res.blocked);

    let defaults = SolverSettings::default();
    let bodies = BodyWorld::new(defaults);
    assert_eq!(bodies.settings(), &defaults);

    let (writer, _residency) = world.into_writer();
    let mut server = Server::new(writer, Box::new(NoLogic), 7);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(server.world().clone(), near);
    server.tick();
    assert!(client.poll().is_empty());
}

#[cfg(all(
    feature = "entity",
    feature = "assets",
    feature = "audio",
    feature = "render",
    feature = "app",
    feature = "runtime"
))]
#[test]
fn default_features_reexport_all_core_crates() {
    let entities = svet::entity::EntitySet::new();
    assert_eq!(entities.len(), 0);

    let parsed = svet::assets::VoxText::parse("color a 1 90 90 90\nmodel unit\nlayer\na\n")
        .expect("valid voxtext");
    assert_eq!(parsed.models.len(), 1);

    assert_eq!(svet::audio::RATE, 48_000);

    let settings = svet::render::RenderSettings::profile(svet::render::Profile::Floor);
    assert_eq!(
        settings,
        svet::render::RenderSettings::profile(svet::render::Profile::Floor)
    );
    assert!(!svet::render::RenderSettings::FIELDS.is_empty());

    let shell = svet::app::ShellConfig::default();
    assert_eq!(shell.size, [1280, 720]);

    let mut step = svet::runtime::tick::FixedStep::new(60, 4);
    assert_eq!(step.advance(1_000_000 / 60), 1);
}

#[cfg(feature = "script-wasm")]
#[test]
fn script_wasm_feature_reexports_host_crate() {
    assert_eq!(svet::script_wasm::ANSWER_APPLIED, 0);
}

#[cfg(feature = "profiler")]
#[test]
fn profiler_feature_enables_runtime_profiler() {
    let _counting = svet::runtime::profiler::Counting;
}
