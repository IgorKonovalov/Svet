//! Standalone 100-carve benchmark logic exported as a WebAssembly component.

mod logic;
pub use logic::*;

svet_script_wasm::export_logic!(logic::BenchLogic);
