//! The flight's reading flags: the once-a-second `flight:` line, a run ended by wall time and a
//! scripted jump of the camera (`run::flight_trace`).

use super::flags::Parsing;
use super::table::Flag;

/// `--jump-at S,DX,DY,DZ`: at `at_s` wall seconds after the first world frame the camera, and
/// with it the streamer's focus, moves by `by` voxels, once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Jump {
    pub(crate) at_s: f64,
    pub(crate) by: [i32; 3],
}

/// `--flight-trace`, `--exit-after` and `--jump-at`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct FlightArgs {
    /// `--flight-trace`: the `flight:` line once a second and the `flight summary:` line at the
    /// end.
    pub(crate) trace: bool,
    /// `--exit-after S`: the run ends `S` wall seconds after the first world frame.
    pub(crate) exit_after_s: Option<f64>,
    pub(crate) jump: Option<Jump>,
}

impl FlightArgs {
    /// Whether the run keeps a flight trace: any of the three flags reads the first world
    /// frame's time.
    pub(crate) fn any(&self) -> bool {
        self.trace || self.exit_after_s.is_some() || self.jump.is_some()
    }

    /// `--jump-at` moves the camera, which a `--path` drives: refused with one.
    pub(crate) fn check(&self, path: bool) -> Result<(), String> {
        if path && self.jump.is_some() {
            return Err("--path drives the camera; it does not take --jump-at".to_owned());
        }
        Ok(())
    }
}

/// `S,DX,DY,DZ`: a time of 0 s or more and an integer voxel offset.
fn parse_jump(text: &str) -> Option<Jump> {
    let mut it = text.split(',');
    let at_s: f64 = it.next()?.trim().parse().ok()?;
    if !(at_s.is_finite() && at_s >= 0.0) {
        return None;
    }
    let mut by = [0i32; 3];
    for d in &mut by {
        *d = it.next()?.trim().parse().ok()?;
    }
    it.next().is_none().then_some(Jump { at_s, by })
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
        Flag::value(
            &["--jump-at"],
            "S,DX,DY,DZ",
            "at S wall seconds after the first world frame move the camera by DX,DY,DZ voxels, once; the in-view landing is read again from the jump",
            |p: &mut Parsing, v| {
                p.args.flight.jump = Some(
                    parse_jump(v.text)
                        .ok_or_else(|| v.takes("S,DX,DY,DZ (S 0 or more, whole voxels)"))?,
                );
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

    /// The three flags parse into the run's `FlightArgs`; none given leaves the trace off.
    #[test]
    fn the_flight_flags_parse() {
        let a = parse_args_from(argv(&[])).expect("no flags parse");
        assert_eq!(a.flight, FlightArgs::default());
        assert!(!a.flight.any());
        let a = parse_args_from(argv(&[
            "--flight-trace",
            "--exit-after",
            "60",
            "--jump-at",
            "120,3200,0,-5",
        ]))
        .expect("the flight flags parse");
        assert_eq!(
            a.flight,
            FlightArgs {
                trace: true,
                exit_after_s: Some(60.0),
                jump: Some(Jump {
                    at_s: 120.0,
                    by: [3200, 0, -5],
                }),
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

    /// `--jump-at` refuses a negative time, a short or long offset and a fractional voxel, and
    /// refuses `--path`.
    #[test]
    fn jump_at_refuses_a_negative_time_and_a_path() {
        for v in ["-1,0,0,0", "5,1,2", "5,1,2,3,4", "5,1.5,0,0"] {
            let e = parse_args_from(argv(&["--jump-at", v])).err();
            assert_eq!(
                e.as_deref(),
                Some(&*format!(
                    "--jump-at takes S,DX,DY,DZ (S 0 or more, whole voxels), not {v}"
                ))
            );
        }
        assert!(parse_args_from(argv(&["--jump-at", "0,1,2,3"])).is_ok());
        assert!(parse_args_from(argv(&["--source", "cave", "--path", "cave"])).is_ok());
        let e = parse_args_from(argv(&[
            "--source",
            "cave",
            "--path",
            "cave",
            "--jump-at",
            "10,64,0,0",
        ]))
        .err();
        assert_eq!(
            e.as_deref(),
            Some("--path drives the camera; it does not take --jump-at")
        );
    }
}
