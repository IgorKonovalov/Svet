//! `inspector [--url ADDR]`: the inspector's window, connected to a fly-through started with
//! `--inspect` (or `--inspector`, which starts this beside it).

use inspector::ui::App;

/// The address the fly-through's `--inspect` opens with none given.
const DEFAULT_URL: &str = "127.0.0.1:8586";

const HELP: &str = "inspector [--url ADDR]: the fly-through's inspector window, over the \
loopback port a `flythrough --inspect [ADDR]` run opens (`flythrough --inspector` starts both) \
[127.0.0.1:8586]. Built on eframe 0.37.0 (glow) and egui 0.37.0.";

fn main() -> Result<(), String> {
    let mut url = DEFAULT_URL.to_owned();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--url" => url = args.next().ok_or("--url needs ADDR")?,
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            other => return Err(format!("unknown argument {other:?}; {HELP}")),
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("inspector {url}"))
            .with_inner_size([520.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "inspector",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(url, &cc.egui_ctx)))),
    )
    .map_err(|e| e.to_string())
}
