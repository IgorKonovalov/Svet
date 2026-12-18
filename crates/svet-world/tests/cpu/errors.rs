//! Every public error type of `svet-world` is a `std::error::Error` with a message, so a
//! consumer can box it, `?` it into its own error and print it.

use std::error::Error;

use svet_world::decorate::{Order, OrderMismatch};
use svet_world::{
    ChunkCoord, EditError, StreamError, decorate::DecorateError, persist::SpillError,
    prefab::PrefabCollision, scatter::ScatterError, wire::WireError,
};

/// Takes any error and returns its message, which must say something.
fn takes(e: &dyn Error) -> String {
    let msg = e.to_string();
    assert!(!msg.is_empty(), "{e:?} has an empty message");
    msg
}

#[test]
fn every_error_type_is_an_error() {
    let chunk = ChunkCoord([1, -2, 3]);
    takes(&EditError::NotResident(chunk));
    takes(&WireError::BadMagic);
    takes(&PrefabCollision { id: 7 });
    takes(&ScatterError::TooManyLayers);
    takes(&OrderMismatch {
        chunk,
        order: Order::Threaded,
        ascending: 1,
        other: 2,
    });
    takes(&DecorateError::HaloOverCap { halo: 99 });
    for kind in [
        SpillError::Io,
        SpillError::Corrupt,
        SpillError::WorldMismatch,
        SpillError::Version,
    ] {
        takes(&kind);
    }

    let spill = StreamError::Spill {
        coord: chunk,
        kind: SpillError::Corrupt,
    };
    let msg = takes(&spill);
    assert!(msg.contains("[1, -2, 3]"), "{msg}");
    let source = spill.source().expect("a spill failure names its cause");
    assert_eq!(source.to_string(), SpillError::Corrupt.to_string());
}
