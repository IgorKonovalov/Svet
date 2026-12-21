//! The logic a session runs (native or a component) and the replay of a saved session's log
//! file through it.

use crate::cave::{CaveSource, OreKinds};
use crate::logic::DigLogic;
use crate::scene::{cave_materials, with_ore_kind_rows};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use svet_net::{Logic, ResimError, Server};
use svet_world::{ChunkExtent, LogFile, MaterialTable, OpLog, World, wire::WireError};

/// The cave versions a save replays from ([`CaveSource::version`]): one kind, and three.
pub const KNOWN_VERSIONS: [u32; 2] = [1, 2];

/// Where `scripts/build-guests.sh` places the logic component, relative to the workspace root.
pub const DEFAULT_COMPONENT: &str = "target/guests/flythrough-logic.wasm";

/// Why `--logic wasm` is refused by a build without the `wasm` feature.
pub const WASM_NEEDS_FEATURE: &str =
    "--logic wasm needs a build with --features wasm (cargo run -p flythrough --features wasm)";

/// Which build of [`DigLogic`] the server runs: `--logic native` or `--logic wasm[=path]`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LogicChoice {
    /// [`DigLogic`] linked into the binary.
    #[default]
    Native,
    /// The `flythrough-logic` component at this path, hosted by `svet-script-wasm`.
    Wasm(PathBuf),
}

impl LogicChoice {
    /// Parses `native`, `wasm` (the component at [`DEFAULT_COMPONENT`]) or `wasm=PATH`.
    pub fn parse(v: &str) -> Result<Self, String> {
        match v.split_once('=') {
            None if v == "native" => Ok(Self::Native),
            None if v == "wasm" => Ok(Self::Wasm(DEFAULT_COMPONENT.into())),
            Some(("wasm", path)) if !path.is_empty() => Ok(Self::Wasm(path.into())),
            _ => Err(format!("--logic takes native, wasm or wasm=PATH, not {v}")),
        }
    }

    /// A fresh logic of this choice. For [`LogicChoice::Wasm`], loads and compiles the
    /// component under the default `WasmConfig`; fails with the load error, or with
    /// [`WASM_NEEDS_FEATURE`] in a build without the `wasm` feature.
    pub fn load(&self) -> Result<Box<dyn Logic>, String> {
        match self {
            Self::Native => Ok(Box::new(DigLogic::default())),
            Self::Wasm(path) => load_component(path),
        }
    }
}

impl std::fmt::Display for LogicChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Native => write!(f, "native"),
            Self::Wasm(path) => write!(f, "wasm ({})", path.display()),
        }
    }
}

#[cfg(feature = "wasm")]
fn load_component(path: &Path) -> Result<Box<dyn Logic>, String> {
    let config = svet_script_wasm::WasmConfig::default();
    match svet_script_wasm::WasmLogic::load(path, &config) {
        Ok(logic) => Ok(Box::new(logic)),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(not(feature = "wasm"))]
fn load_component(_path: &Path) -> Result<Box<dyn Logic>, String> {
    Err(WASM_NEEDS_FEATURE.to_owned())
}

/// How [`replay_file`] rebuilds a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Applies the op log.
    Ops,
    /// Re-simulates the input log through a fresh [`DigLogic`], with the op log for the
    /// boundaries of directly submitted ops.
    Inputs,
}

/// Why a save did not replay.
#[derive(Debug)]
pub enum ReplayError {
    Io(std::io::Error),
    Wire(WireError),
    /// The save was written by a cave version not in [`KNOWN_VERSIONS`].
    SourceVersion {
        file: u32,
    },
    /// A three-kind save replayed over a table without the kinds' rows.
    KindRows,
    /// The save's extent is not the one the caller replays (the bounded level's, for the
    /// binary); checked before anything is generated.
    Extent {
        file: ChunkExtent,
    },
    /// The save's logs are not a session's, or run past [`REPLAY_MAX_TICK`]
    /// ([`Mode::Inputs`] only).
    Resim(ResimError),
}

/// The last tick a save may log and still re-simulate. A save's last tick is a number in the
/// file, and re-simulation runs the logic once per tick up to it, idle ticks included, so
/// this is what bounds the work a corrupt save can ask for. The binary ticks once a frame:
/// 2^26 ticks are 12 days at 60 a second.
pub const REPLAY_MAX_TICK: u64 = 1 << 26;

impl std::fmt::Display for ReplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Wire(e) => write!(f, "{e}"),
            Self::SourceVersion { file: 3 } => write!(
                f,
                "saved with cave version 3: a save at a non-default --beacon-share, which does \
                 not replay (this build replays {} and {})",
                KNOWN_VERSIONS[0], KNOWN_VERSIONS[1]
            ),
            Self::SourceVersion { file } => write!(
                f,
                "saved with cave version {file}, this build reads {} and {}",
                KNOWN_VERSIONS[0], KNOWN_VERSIONS[1]
            ),
            Self::KindRows => write!(
                f,
                "a three-kind save needs the table's ore dim and ore beacon rows"
            ),
            Self::Extent { file } => write!(
                f,
                "saved over chunks {:?}..{:?}, not the level's extent",
                file.min.0, file.max.0
            ),
            Self::Resim(e) => write!(f, "the save does not re-simulate: {e}"),
        }
    }
}

impl std::error::Error for ReplayError {}

/// Reads the save at `path` and rebuilds its world (see [`replay_log`]) with
/// [`cave_materials`], plus the ore's kinds' rows ([`with_ore_kind_rows`]) for a three-kind
/// save, refusing a save whose extent is not `extent`. Returns the world and its voxel hash.
pub fn replay_file(
    path: impl AsRef<std::path::Path>,
    mode: Mode,
    extent: ChunkExtent,
) -> Result<(World, u64), ReplayError> {
    replay_file_with(path, mode, extent, Box::new(DigLogic::default()))
}

/// [`replay_file`] with `logic` re-simulating the inputs under [`Mode::Inputs`] (unused under
/// [`Mode::Ops`]): a fresh [`DigLogic`], native or hosted.
pub fn replay_file_with(
    path: impl AsRef<std::path::Path>,
    mode: Mode,
    extent: ChunkExtent,
    logic: Box<dyn Logic>,
) -> Result<(World, u64), ReplayError> {
    let file = read_log_file(path)?;
    let table = if file.source_version == 2 {
        with_ore_kind_rows(&cave_materials())
    } else {
        cave_materials()
    };
    let (world, _) = replay_log_with(&file, mode, extent, &table, logic)?;
    let hash = world.voxel_hash();
    Ok((world, hash))
}

/// Writes `file` to `path` as `--save` does: to `<path>.tmp`, synced, then renamed over
/// `path` ([`svet_world::persist::write_durable`]), so a power cut leaves the old save or the whole new
/// one.
pub fn write_log_file(path: &Path, file: &LogFile) -> std::io::Result<()> {
    svet_world::persist::write_durable(path, &file.encode())
}

/// Reads and decodes the save at `path`.
pub fn read_log_file(path: impl AsRef<std::path::Path>) -> Result<LogFile, ReplayError> {
    let mut f = std::fs::File::open(path).map_err(ReplayError::Io)?;
    LogFile::read_from(&mut f).map_err(ReplayError::Wire)
}

/// Rebuilds a save's world: the bounded cave of its seed over its extent, which must equal
/// `extent` (so a corrupt header cannot ask for an unbounded world), its ore in one kind for a
/// version-1 save and in three for a version-2 one (the ids from `table`'s rows,
/// [`OreKinds::three`]), generated with `table`,
/// then its op log replayed ([`Mode::Ops`]) or its input log re-simulated through
/// a fresh [`DigLogic`] seeded with the save's seed ([`Mode::Inputs`]). Returns the world and
/// the op log it was rebuilt from: the save's, or the one re-simulation produced.
pub fn replay_log(
    file: &LogFile,
    mode: Mode,
    extent: ChunkExtent,
    table: &MaterialTable,
) -> Result<(World, OpLog), ReplayError> {
    replay_log_with(file, mode, extent, table, Box::new(DigLogic::default()))
}

/// [`replay_log`] with `logic` re-simulating the inputs under [`Mode::Inputs`] (unused under
/// [`Mode::Ops`]): a fresh [`DigLogic`], native or hosted, initialised with the save's seed.
pub fn replay_log_with(
    file: &LogFile,
    mode: Mode,
    extent: ChunkExtent,
    table: &MaterialTable,
    logic: Box<dyn Logic>,
) -> Result<(World, OpLog), ReplayError> {
    replay_log_on(file, mode, extent, table, logic, false)
}

/// [`replay_log_with`] on the cave generated with the `--vault` room when `vault` is set. The
/// save's header does not record the room (its placement at generation is not an op), so a
/// session saved with `--vault` replays to its world only with `vault` set.
pub fn replay_log_on(
    file: &LogFile,
    mode: Mode,
    extent: ChunkExtent,
    table: &MaterialTable,
    logic: Box<dyn Logic>,
    vault: bool,
) -> Result<(World, OpLog), ReplayError> {
    if file.extent != extent {
        return Err(ReplayError::Extent { file: file.extent });
    }
    let kinds = match file.source_version {
        1 => OreKinds::ONE,
        2 => OreKinds::three(table).ok_or(ReplayError::KindRows)?,
        v => return Err(ReplayError::SourceVersion { file: v }),
    };
    let source = CaveSource::new(file.seed, file.extent).with_ore_kinds(kinds);
    let world = if vault {
        World::generate(file.extent, &source.with_vault(), table)
    } else {
        World::generate(file.extent, &source, table)
    };
    match mode {
        Mode::Ops => {
            let (mut writer, _) = world.into_writer();
            let _ = writer.append_materials(&file.materials);
            let mut bw = svet_physics::BodyWorld::default();
            let _ = writer.replay_with_dynamics(&file.ops, &file.prefabs, &mut bw);
            let world = Arc::clone(writer.world());
            drop(writer);
            let world = Arc::into_inner(world).expect("the writer and its residency are dropped");
            Ok((world, file.ops.clone()))
        }
        Mode::Inputs => {
            let (mut writer, _) = world.into_writer();
            let _ = writer.append_materials(&file.materials);
            let world = Arc::clone(writer.world());
            let ops = Server::resimulate_with_dynamics(
                writer,
                logic,
                file.seed,
                &file.prefabs,
                &file.ops,
                &file.inputs,
                REPLAY_MAX_TICK,
                Some(Box::new(svet_physics::BodyWorld::default())),
            )
            .map_err(ReplayError::Resim)?;
            let world = Arc::into_inner(world).expect("the re-simulation's server is dropped");
            Ok((world, ops))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logic_choice_parses_native_wasm_and_a_path() {
        assert_eq!(LogicChoice::parse("native"), Ok(LogicChoice::Native));
        assert_eq!(
            LogicChoice::parse("wasm"),
            Ok(LogicChoice::Wasm(DEFAULT_COMPONENT.into()))
        );
        assert_eq!(
            LogicChoice::parse("wasm=a/b.wasm"),
            Ok(LogicChoice::Wasm("a/b.wasm".into()))
        );
        for bad in ["", "wasm=", "lua", "native=x"] {
            assert!(LogicChoice::parse(bad).is_err(), "{bad:?}");
        }
    }

    /// Without the `wasm` feature a hosted logic is refused with a message naming it.
    #[cfg(not(feature = "wasm"))]
    #[test]
    fn a_build_without_the_wasm_feature_refuses_the_component() {
        let e = LogicChoice::Wasm(DEFAULT_COMPONENT.into())
            .load()
            .err()
            .expect("refused");
        assert!(e.contains("--features wasm"), "{e}");
        assert!(LogicChoice::Native.load().is_ok());
    }
}
