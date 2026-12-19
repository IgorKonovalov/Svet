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
        Flag::value(
            &["--apply-mib"],
            "N",
            "the MiB a frame applies of the bake thread's write lists at most, 1 to 16",
            |p: &mut Parsing, v| {
                p.args.bake.apply_mib = v
                    .text
                    .parse()
                    .ok()
                    .filter(|d| (1..=16).contains(d))
                    .ok_or_else(|| v.takes("1 to 16"))?;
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
        Flag::switch(
            &["--queue-rule-reading"],
            "count the jobs opened for chunks the zero rule would answer, and hash the zeroed chunks' blocks and the store's once the queue is empty and at the end (a reading)",
            |p: &mut Parsing| {
                p.args.bake.queue_rule_reading = true;
            },
        ),
    ]
}
