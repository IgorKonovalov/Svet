//! The flight's reading flags: the once-a-second `flight:` line and a run ended by wall time
//! (`run::flight_trace`).

use super::flags::Parsing;
use super::table::Flag;

/// `--flight-trace` and `--exit-after`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct FlightArgs {
    /// `--flight-trace`: the `flight:` line once a second and the `flight summary:` line at the
    /// end.
    pub(crate) trace: bool,
    /// `--exit-after S`: the run ends `S` wall seconds after the first world frame.
    pub(crate) exit_after_s: Option<f64>,
}

impl FlightArgs {
    /// Whether the run keeps a flight trace: either flag reads the first world frame's time.
    pub(crate) fn any(&self) -> bool {
        self.trace || self.exit_after_s.is_some()
    }
}

/// The flight's rows, in the Diagnostics section.
pub(super) fn flight_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::switch(
            &["--flight-trace"],
            "print a `flight:` line once a second (frame p99 and max, the mirror's pending chunks, the world's scans, the resident chunks, the streamer's queued jobs) and a `flight summary:` line at the end",
            |p: &mut Parsing| p.args.flight.trace = true,
        ),
        Flag::value(
            &["--exit-after"],
            "S",
            "end the run S wall seconds after the first world frame",
            |p: &mut Parsing, v| {
                p.args.flight.exit_after_s =
                    Some(v.parse_if(|s: &f64| s.is_finite() && *s > 0.0, "a time over 0 seconds")?);
                Ok(())
            },
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse_args_from;
    use crate::test_support::argv;

    /// The two flags parse into the run's `FlightArgs`; none given leaves the trace off.
    #[test]
    fn the_flight_flags_parse() {
        let a = parse_args_from(argv(&[])).expect("no flags parse");
        assert_eq!(a.flight, FlightArgs::default());
        assert!(!a.flight.any());
        let a = parse_args_from(argv(&["--flight-trace", "--exit-after", "60"]))
            .expect("the flight flags parse");
        assert_eq!(
            a.flight,
            FlightArgs {
                trace: true,
                exit_after_s: Some(60.0),
            }
        );
    }

    /// `--exit-after` refuses 0 and a negative time.
    #[test]
    fn exit_after_refuses_zero() {
        for s in ["0", "-1", "nan"] {
            let e = parse_args_from(argv(&["--exit-after", s])).err();
            assert_eq!(
                e.as_deref(),
                Some(&*format!(
                    "--exit-after takes a time over 0 seconds, not {s}"
                ))
            );
        }
    }
}
