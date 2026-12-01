//! The engine's testbed (milestone 1 in `docs/roadmap.md`): a window showing the ray-marched
//! cave lit by a headlamp. Fly, dig, and read the per-material counts each edit returns.
//!
//! The flags and keys are documented on `flythrough::cli`; the run lives in the library.

/// Under the frame profiler's feature, every allocation is counted for `allocs/frame`
/// (`flythrough::profiler::alloc`); the tester's build, without it, keeps `System`.
#[cfg(feature = "profiler")]
#[global_allocator]
static ALLOC: flythrough::profiler::alloc::Counting = flythrough::profiler::alloc::Counting;

fn main() {
    // The fly-through's own lines and the shell's teardown trace show by default; RUST_LOG
    // overrides.
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("error,svet_app=info,flythrough=info"),
    )
    .init();
    let start = flythrough::app::start_clock();
    let args = match flythrough::cli::parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("flythrough: {e}");
            std::process::exit(2);
        }
    };
    if args.help {
        print!("{}", flythrough::cli::help());
        return;
    }
    if args.keys {
        print!("{}", flythrough::hud::menu::keys_text(&args));
        return;
    }
    if args.library {
        print!("{}", flythrough::entities::library::library_text(&args));
        return;
    }
    if args.settings {
        print!(
            "{}",
            flythrough::cli::settings_lines(&args.render_settings())
        );
        return;
    }
    if args.check_args {
        println!("flythrough: arguments ok");
        return;
    }
    // Under `profiler-tracy`, Tracy's client runs before any scope (its macros expect one) and
    // before any thread is spawned; reading the flags runs neither.
    flythrough::profiler::tracy::start(args.profiler_tracy_sampling);
    if let Some(path) = &args.model
        && let Err(e) = flythrough::viewer::Viewer::open(path, args.clip.clone())
    {
        eprintln!("flythrough: {e}");
        std::process::exit(2);
    }
    let profiler =
        flythrough::profiler::Session::start(args.profiler_dump(), args.profiler_export());
    let app = flythrough::setup::flythrough(start, args);
    let result = flythrough::app::run(app);
    profiler.finish();
    log::info!("teardown: done, exiting the process");
    if let Err(e) = result {
        eprintln!("flythrough: {e}");
        std::process::exit(1);
    }
}
