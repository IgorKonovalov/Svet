//! Consolidated CPU integration tests for `svet-world`.

mod support;

#[path = "cpu/bricks.rs"]
mod bricks;
#[path = "cpu/census.rs"]
mod census;
#[path = "cpu/clip.rs"]
mod clip;
#[path = "cpu/clip_edits.rs"]
mod clip_edits;
#[path = "cpu/clip_stream.rs"]
mod clip_stream;
#[path = "cpu/coarse.rs"]
mod coarse;
#[path = "cpu/collapse.rs"]
mod collapse;
#[path = "cpu/decorate.rs"]
mod decorate;
#[path = "cpu/decorate_vectors.rs"]
mod decorate_vectors;
#[path = "cpu/edits.rs"]
mod edits;
#[path = "cpu/errors.rs"]
mod errors;
#[path = "cpu/feed.rs"]
mod feed;
#[path = "cpu/grow.rs"]
mod grow;
#[path = "cpu/load_graph.rs"]
mod load_graph;
#[path = "cpu/log.rs"]
mod log;
#[path = "cpu/mip_vectors.rs"]
mod mip_vectors;
#[path = "cpu/mips.rs"]
mod mips;
#[path = "cpu/persist.rs"]
mod persist;
#[path = "cpu/prefab_build.rs"]
mod prefab_build;
#[path = "cpu/queries.rs"]
mod queries;
#[path = "cpu/shapes.rs"]
mod shapes;
#[path = "cpu/stamp.rs"]
mod stamp;
#[path = "cpu/stream.rs"]
mod stream;
#[path = "cpu/stress.rs"]
mod stress;
#[path = "cpu/walkable.rs"]
mod walkable;
