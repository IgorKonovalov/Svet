//! Consolidated CPU integration tests for `svet-audio`.

mod support;

#[path = "cpu/balance.rs"]
mod balance;
#[path = "cpu/hrtf.rs"]
mod hrtf;
#[path = "cpu/mixer.rs"]
mod mixer;
#[path = "cpu/motion.rs"]
mod motion;
#[path = "cpu/occlusion.rs"]
mod occlusion;
#[path = "cpu/output_hash.rs"]
mod output_hash;
#[path = "cpu/reentry.rs"]
mod reentry;
#[path = "cpu/reflections.rs"]
mod reflections;
#[path = "cpu/reverb.rs"]
mod reverb;
#[path = "cpu/room.rs"]
mod room;
#[path = "cpu/stream.rs"]
mod stream;
#[path = "cpu/walking.rs"]
mod walking;
#[path = "cpu/weather_rain.rs"]
mod weather_rain;
