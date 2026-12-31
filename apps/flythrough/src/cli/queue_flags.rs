//! The live queue's own rows: the bake thread and the reading switches.

use super::flags::Parsing;
use super::table::Flag;

/// The live queue's thread and reading switches.
pub(super) fn queue_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--bake-thread"],
            "on|off",
            "run the live queue's sliced steps on the bake thread",
            |p: &mut Parsing, v| {
                p.args.bake.thread = Some(v.on_off()?);
                Ok(())
            },
        ),
        Flag::switch(
            &["--queue-census"],
            "read the queue's view census at every opening, its listing once",
            |p: &mut Parsing| {
                p.args.bake.queue_census = true;
            },
        ),
    ]
}
