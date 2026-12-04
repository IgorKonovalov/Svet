//! The flight's reading flags: the once-a-second `flight:` line, a run ended by wall time, a
//! scripted jump of the camera (`run::flight_trace`) and the mirror's change feed pull limit.

use super::flags::Parsing;
use super::table::Flag;
use svet_render::GpuWorldConfig;

/// The mirror's default pull limit, which `--feed-max` leaves unnamed.
pub(crate) const DEFAULT_PULL_MAX: usize = GpuWorldConfig::DEFAULT_PULL_MAX;

/// `--jump-at S,DX,DY,DZ`: at `at_s` wall seconds after the first world frame the camera, and
/// with it the streamer's focus, moves by `by` voxels, once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Jump {
    pub(crate) at_s: f64,
    pub(crate) by: [i32; 3],
}

/// `--flight-trace`, `--exit-after`, `--jump-at` and `--feed-max`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct FlightArgs {
    /// `--flight-trace`: the `flight:` line once a second and the `flight summary:` line at the
    /// end.
    pub(crate) trace: bool,
    /// `--exit-after S`: the run ends `S` wall seconds after the first world frame.
    pub(crate) exit_after_s: Option<f64>,
    pub(crate) jump: Option<Jump>,
    /// `--feed-max N`: the change feed entries the mirror's sync pulls at most
    /// (`GpuWorldConfig::pull_max`); `None` keeps the default. Not a reading: no trace.
    pub(crate) feed_max: Option<usize>,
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
        Flag::value(
            &["--feed-max"],
            "N",
            "the change feed entries the mirror's sync pulls at most, and the chunks each of its sliced passes visits (default 2048); named in the banner's mirror row when not the default",
            |p: &mut Parsing, v| {
                let n = v.parse_if(|n: &usize| *n > 0, "a count over 0")?;
                p.args.flight.feed_max = (n != DEFAULT_PULL_MAX).then_some(n);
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
                feed_max: None,
            }
        );
    }

    /// `--feed-max` parses a count over 0, leaves the default unnamed, keeps the trace off and
    /// names a set limit in the banner's mirror row.
    #[test]
    fn feed_max_parses_and_names_itself_off_the_default() {
        let a = parse_args_from(argv(&["--feed-max", "512"])).expect("--feed-max 512 parses");
        assert_eq!(a.flight.feed_max, Some(512));
        assert!(!a.flight.any());
        assert_eq!(
            crate::hud::mirror_sync_row(a.sync_time, a.flight.feed_max),
            "mirror sync 6 ms a frame, feed max 512"
        );
        let a = parse_args_from(argv(&["--feed-max", "2048"])).expect("the default parses");
        assert_eq!(a.flight.feed_max, None);
        for v in ["0", "-1", "x"] {
            let e = parse_args_from(argv(&["--feed-max", v])).err();
            assert_eq!(
                e.as_deref(),
                Some(&*format!("--feed-max takes a count over 0, not {v}"))
            );
        }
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
