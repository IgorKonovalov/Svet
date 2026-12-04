//! The loading screen's flags (ADR-0059): whether start-up steps behind loading frames, and the
//! diagnostics that read it.

use super::flags::Parsing;
use super::table::{Flag, Section};

/// The wall time a loading frame spends on start-up steps before it draws, in ms.
pub(crate) const LOAD_SLICE_MS: f64 = 25.0;

/// The loading frame's fade over the first world frames, in ms.
pub(crate) const LOADING_FADE_MS: f64 = 250.0;

/// `--loading-screen` and its diagnostics.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LoadingArgs {
    /// `--loading-screen on|off` as given; `None` is on in a window and off headless.
    pub(crate) screen: Option<bool>,
    /// `--load-slice MS`: the wall time a loading frame spends on steps.
    pub(crate) slice_ms: f64,
    /// `--loading-fade MS`: the loading frame fades out over the first world frames; 0 cuts.
    pub(crate) fade_ms: f64,
    /// `--quit-at-loading-frame N`: acts as `Esc` at loading frame `N`, for a test.
    pub(crate) quit_at: Option<u32>,
    /// `--pre-roll-stepped`: the pre-roll waits on the device before each step and has no
    /// box and no cap, so its outcome does not depend on the machine's pace. Headless only.
    pub(crate) pre_roll_stepped: bool,
    /// `--pipeline-threads N` as given: the start-up build creates its pipelines on `N` scoped
    /// threads (`svet_render::Frame::with_threads`), 1 to [`MAX_PIPELINE_THREADS`];
    /// `None` unset, which takes [`svet_render::ThreadPlan`]'s ([`super::Args::thread_plan`]).
    pub(crate) pipeline_threads: Option<usize>,
}

/// The most threads `--pipeline-threads` takes (the engine's start-up build's cap).
pub(crate) const MAX_PIPELINE_THREADS: usize = 8;

impl Default for LoadingArgs {
    fn default() -> Self {
        Self {
            screen: None,
            slice_ms: LOAD_SLICE_MS,
            fade_ms: LOADING_FADE_MS,
            quit_at: None,
            pre_roll_stepped: false,
            pipeline_threads: None,
        }
    }
}

impl LoadingArgs {
    /// Whether start-up steps behind loading frames: as given, else in a window only.
    pub(crate) fn screen_on(&self, headless: bool) -> bool {
        self.screen.unwrap_or(!headless)
    }

    /// `--pre-roll-stepped` holds the start-up for the device at every pre-roll step, a
    /// headless reading's mode: refused in a window.
    pub(crate) fn check(&self, headless: bool) -> Result<(), String> {
        if self.pre_roll_stepped && !headless {
            return Err(
                "--pre-roll-stepped steps a headless run's pre-roll by count; \
                        it needs --headless"
                    .to_owned(),
            );
        }
        Ok(())
    }
}

impl super::Args {
    /// The run's threads on this machine ([`super::Args::thread_plan_for`]).
    pub(crate) fn thread_plan(&self) -> svet_render::ThreadPlan {
        self.thread_plan_for(svet_render::threads::logical_cpus())
    }

    /// The run's threads on `logical` CPUs: [`svet_render::ThreadPlan`]'s for `--workers`, its
    /// start-up pipeline threads `--pipeline-threads`' where given.
    pub(crate) fn thread_plan_for(&self, logical: usize) -> svet_render::ThreadPlan {
        let plan = svet_render::ThreadPlan::for_logical(logical, self.workers);
        svet_render::ThreadPlan {
            pipelines: self.loading.pipeline_threads.unwrap_or(plan.pipelines),
            ..plan
        }
    }
}

/// The help's Loading and Diagnostics sections.
pub(crate) fn sections() -> [Section<Parsing>; 2] {
    [
        Section {
            title: "Loading",
            flags: loading_flags(),
        },
        Section {
            title: "Diagnostics",
            flags: diagnostic_flags(),
        },
    ]
}

/// The loading screen's rows.
pub(crate) fn loading_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--loading-screen"],
            "on|off",
            "step the start-up and the in-process rebuilds behind loading frames [on in a window, off headless]",
            |p: &mut Parsing, v| {
                p.args.loading.screen = Some(v.on_off()?);
                Ok(())
            },
        ),
        Flag::value(
            &["--pipeline-threads"],
            "N",
            "create the start-up pipelines (the frame's, the entity set's, the light pass arms') on N threads, 1 to 8 [4 on 16 or more logical CPUs, else 2]",
            |p: &mut Parsing, v| {
                p.args.loading.pipeline_threads = Some(v.parse_if(
                    |n: &usize| (1..=MAX_PIPELINE_THREADS).contains(n),
                    "a thread count from 1 to 8",
                )?);
                Ok(())
            },
        ),
        Flag::value(
            &["--reach-first"],
            "on|off",
            "the streamer loads the near chunks' light footprint before the rest of its full ball (off)",
            |p: &mut Parsing, v| {
                p.args.bake.reach_first = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--loading-fade"],
            "MS",
            "fade the loading frame out over the first world frames; 0 cuts [250]",
            |p: &mut Parsing, v| {
                p.args.loading.fade_ms = v.parse_if(
                    |ms: &f64| *ms >= 0.0 && ms.is_finite(),
                    "a time of 0 ms or more",
                )?;
                Ok(())
            },
        ),
    ]
}

/// The diagnostics' rows: flags for tests and readings.
pub(crate) fn diagnostic_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--load-slice"],
            "MS",
            "the start-up step time a loading frame spends before it draws [25]",
            |p: &mut Parsing, v| {
                p.args.loading.slice_ms =
                    v.parse_if(|ms: &f64| *ms > 0.0 && ms.is_finite(), "a time above 0 ms")?;
                Ok(())
            },
        ),
        Flag::value(
            &["--quit-at-loading-frame"],
            "N",
            "act as Esc at loading frame N (a test's)",
            |p: &mut Parsing, v| {
                p.args.loading.quit_at = Some(v.parse()?);
                Ok(())
            },
        ),
        Flag::switch(
            &["--pre-roll-stepped"],
            "with --headless: wait on the device before every light pre-roll step and end the pre-roll by its chunks only (no 5 s box, no 120 s cap), so its outcome does not depend on the machine's pace",
            |p: &mut Parsing| p.args.loading.pre_roll_stepped = true,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use crate::cli::parse_args_from;
    use crate::test_support::argv;

    /// The screen is on in a window and off headless unless given; `--loading-screen` takes
    /// `on` or `off` and nothing else.
    #[test]
    fn the_loading_screen_is_on_in_a_window_and_off_headless() {
        let a = parse_args_from(argv(&[])).expect("no flags parse");
        assert!(a.loading.screen_on(false));
        assert!(!a.loading.screen_on(true));
        let a = parse_args_from(argv(&["--loading-screen", "on"])).expect("on parses");
        assert!(a.loading.screen_on(true));
        let a = parse_args_from(argv(&["--loading-screen", "off"])).expect("off parses");
        assert!(!a.loading.screen_on(false));
        assert!(parse_args_from(argv(&["--loading-screen", "maybe"])).is_err());
    }

    /// `--loading-fade` takes 0 ms or more; the default is 250.
    #[test]
    fn the_loading_fade_takes_zero_or_more() {
        let a = parse_args_from(argv(&[])).expect("no flags parse");
        assert_eq!(a.loading.fade_ms, 250.0);
        let a = parse_args_from(argv(&["--loading-fade", "0"])).expect("0 parses");
        assert_eq!(a.loading.fade_ms, 0.0);
        assert!(parse_args_from(argv(&["--loading-fade", "-1"])).is_err());
    }

    /// `--load-slice` takes a time above 0 ms; the default is 25.
    #[test]
    fn the_load_slice_takes_a_positive_time() {
        let a = parse_args_from(argv(&[])).expect("no flags parse");
        assert_eq!(a.loading.slice_ms, 25.0);
        let a = parse_args_from(argv(&["--load-slice", "0.5"])).expect("0.5 parses");
        assert_eq!(a.loading.slice_ms, 0.5);
        assert!(parse_args_from(argv(&["--load-slice", "0"])).is_err());
        assert!(parse_args_from(argv(&["--load-slice", "inf"])).is_err());
    }

    /// `--pipeline-threads` takes 1 to 8; unset it is the thread plan's, 2 below 16 logical CPUs
    /// and 4 from 16 on, in a window and headless alike, and the thread plan's listers follow
    /// `--workers` whatever it is; 0, 9 and a word are refused. The `start-up:` line names
    /// the count (`1 thread`, `4 threads`), the build, its pipelines with their times in build
    /// order, and its wall time.
    #[test]
    fn the_pipeline_threads_take_one_to_eight_and_the_start_up_line_names_them() {
        let threads = |a: &[&str]| {
            parse_args_from(argv(a)).map(|r| {
                [8, 16].map(|logical| {
                    let p = r.thread_plan_for(logical);
                    (p.pipelines, p.workers, p.listers)
                })
            })
        };
        // Unset: the thread plan's (2 below 16 logical CPUs, 4 from 16 on); the workers and
        // the listers are the thread plan's for the workers chosen, whatever the pipeline count.
        assert_eq!(threads(&[]), Ok([(2, 4, 2), (4, 8, 6)]));
        assert_eq!(threads(&["--headless"]), Ok([(2, 4, 2), (4, 8, 6)]));
        assert_eq!(
            threads(&["--workers", "6", "--pipeline-threads", "3"]),
            Ok([(3, 6, 1), (3, 6, 8)])
        );
        for n in 1..=8 {
            assert_eq!(
                threads(&["--pipeline-threads", &n.to_string()]),
                Ok([(n, 4, 2), (n, 8, 6)])
            );
            assert_eq!(
                threads(&["--headless", "--pipeline-threads", &n.to_string()]),
                Ok([(n, 4, 2), (n, 8, 6)])
            );
        }
        for bad in ["0", "9", "four", "-1"] {
            let Err(e) = threads(&["--pipeline-threads", bad]) else {
                panic!("--pipeline-threads {bad} parsed");
            };
            assert!(e.contains("from 1 to 8"), "{bad}: {e}");
        }
        let times = [("hit", 310.4), ("hit field", 295.0), ("temporal", 1204.6)];
        assert_eq!(
            crate::run::start_up_text(1, crate::run::FRAME_SET, &times, 1810.2),
            "start-up: pipelines on 1 thread: the frame's 3 in 1810 ms (hit 310, hit field 295, temporal 1205)"
        );
        assert_eq!(
            crate::run::start_up_text(4, crate::run::ENTITY_SET, &times[..2], 612.0),
            "start-up: pipelines on 4 threads: the entity set's 2 in 612 ms (hit 310, hit field 295)"
        );
        assert_eq!(
            crate::run::start_up_text(4, crate::run::ARMS_SET, &[], 0.0),
            "start-up: pipelines on 4 threads: the light pass arms' 0 in 0 ms ()"
        );
    }

    /// `--pre-roll-stepped` is off by default, parses with `--headless` and is refused
    /// without it.
    #[test]
    fn the_stepped_pre_roll_is_headless_only_and_off_by_default() {
        let a = parse_args_from(argv(&["--headless"])).expect("no flags parse");
        assert!(!a.loading.pre_roll_stepped);
        let a = parse_args_from(argv(&["--headless", "--pre-roll-stepped"]))
            .expect("the flag parses headless");
        assert!(a.loading.pre_roll_stepped);
        let Err(e) = parse_args_from(argv(&["--pre-roll-stepped"])) else {
            panic!("--pre-roll-stepped parsed in a window");
        };
        assert!(e.contains("--headless"), "{e}");
    }
}
