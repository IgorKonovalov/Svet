//! `--watch-shaders [DIR]`: the renderer's WGSL modules read again from disk while the
//! fly-through runs. [`ShaderWatch`] keeps each module file's modified time
//! ([`svet_render::SHADER_MODULES`]), polls them every [`POLL_SECONDS`] from the frame loop and,
//! on a change, reads every module into an override map and hands it to the reload
//! (`Frame::reload_shaders`). A clean reload prints and shows `shaders: reloaded <files>, <n>
//! pipelines, <ms> ms`; an error prints wgpu's message, and its first rows stay at the window's
//! top in red ([`ShaderWatch::band`]) until a reload compiles, while the old pipelines keep
//! drawing. The constants Rust defines (the prelude of `frame/compose.rs`, a pass's pipeline
//! constants) and the bind group layouts are not read from disk: a change to one is a rebuild.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::hud::menu::Group;
use crate::toggles::{Act, Action, Needs};
use svet_render::{ModuleOverrides, Reloaded, SHADER_MODULES};

/// Seconds between two reads of the modules' modified times.
pub const POLL_SECONDS: f64 = 0.25;

/// The most rows the error band takes.
pub const BAND_ROWS: usize = 3;

/// Every band row starts with this ([`is_band_row`]).
pub const BAND_PREFIX: &str = "shader error: ";

/// The shaders directory of the tree this binary was built from, which a `cargo run` reads.
pub fn default_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/svet-render/src/shaders")
}

/// Whether `line` is a row of the error band ([`ShaderWatch::band`]), drawn red.
pub fn is_band_row(line: &str) -> bool {
    line.starts_with(BAND_PREFIX)
}

/// The debug page's `shaders` entry: its row reads `off`, `watching <dir>` or `error
/// (<file>:<line>)`; `Enter` reads the modules again and reloads at once. Grey without
/// `--watch-shaders`.
pub const ENTRY: Action = Action {
    binds: &[],
    label: "shaders",
    group: Group::Debug,
    mode: Some(|m, _| mode_words(&m.shaders)),
    act: Act::ReloadShaders,
    needs: Some(Needs::Shaders),
    range: None,
};

/// The entry's words for the run's watch mode (`m.shaders`, empty without a watch).
fn mode_words(mode: &str) -> String {
    if mode.is_empty() {
        "off".to_owned()
    } else {
        mode.to_owned()
    }
}

/// The modules' files under a directory, their modified times as last read, and the standing
/// error.
pub struct ShaderWatch {
    dir: PathBuf,
    stamps: Vec<Option<SystemTime>>,
    polled_at: Option<f64>,
    /// The last reload's error (wgpu's message, `file:line: ...` first), kept until one
    /// compiles.
    error: Option<String>,
    /// The last clean reload's words and the first poll after it (s), for
    /// [`ShaderWatch::banner_row`]: the next frame's, so the stall of the reload and of the
    /// first frame drawn with the new pipelines does not eat the row's time.
    reloaded: Option<(String, Option<f64>)>,
}

/// What a poll did.
#[derive(Debug, PartialEq)]
pub enum Polled {
    /// The reload compiled: the words to print and show.
    Reloaded(String),
    /// The reload did not compile: wgpu's full message.
    Failed(String),
}

impl ShaderWatch {
    /// A watch over `dir`, the files' times read now, so the first change reloads.
    pub fn new(dir: PathBuf) -> Self {
        let stamps = stamps(&dir);
        Self {
            dir,
            stamps,
            polled_at: None,
            error: None,
            reloaded: None,
        }
    }

    /// The directory watched.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The watch's mode in words: `watching <dir>`, or `error (<file>:<line>)` while an error
    /// stands.
    pub fn mode(&self) -> String {
        match &self.error {
            Some(e) => format!("error ({})", location(e)),
            None => format!("watching {}", self.dir.display()),
        }
    }

    /// The error band's rows while an error stands: the message's header, its lines before
    /// the first blank one (`file:line: <naga's headline>`, the pass), at most [`BAND_ROWS`],
    /// each led by [`BAND_PREFIX`]; none otherwise.
    pub fn band(&self) -> Vec<String> {
        self.error.as_deref().map_or_else(Vec::new, |e| {
            e.lines()
                .map(str::trim)
                .take_while(|l| !l.is_empty())
                .take(BAND_ROWS)
                .map(|l| format!("{BAND_PREFIX}{l}"))
                .collect()
        })
    }

    /// The last clean reload's words (`shaders: reloaded composite.wgsl, 3 pipelines, 412 ms`)
    /// until the next poll and for [`crate::hud::BANNER_MS`] after it, at `now` (s), while no
    /// error stands; none otherwise.
    pub fn banner_row(&self, now: f64) -> Option<&str> {
        let (words, at) = self.reloaded.as_ref()?;
        let young = at.is_none_or(|at| (now - at) * 1000.0 < crate::hud::BANNER_MS);
        (young && self.error.is_none()).then_some(words.as_str())
    }

    /// Reads the files' times again at the next poll whatever the clock, and reloads then.
    pub fn force(&mut self) {
        self.polled_at = None;
        self.stamps.clear();
    }

    /// Once [`POLL_SECONDS`] has passed since the last read (`now` in seconds): reads the
    /// files' modified times and, when one changed, every module's text into the overrides
    /// and calls `reload` with them. `None` when it did not try.
    pub fn poll(
        &mut self,
        now: f64,
        reload: impl FnOnce(&ModuleOverrides) -> Result<Reloaded, String>,
    ) -> Option<Polled> {
        if let Some((_, at @ None)) = &mut self.reloaded {
            *at = Some(now);
        }
        if self.polled_at.is_some_and(|t| now - t < POLL_SECONDS) {
            return None;
        }
        self.polled_at = Some(now);
        let stamps = stamps(&self.dir);
        if stamps == self.stamps {
            return None;
        }
        let changed: Vec<&str> = SHADER_MODULES
            .iter()
            .enumerate()
            .filter(|&(i, _)| self.stamps.get(i) != stamps.get(i))
            .map(|(_, (name, _))| *name)
            .collect();
        self.stamps = stamps;
        let overrides: ModuleOverrides = SHADER_MODULES
            .iter()
            .filter_map(|(name, _)| {
                let text = std::fs::read_to_string(self.dir.join(name)).ok()?;
                Some(((*name).to_owned(), text))
            })
            .collect();
        match reload(&overrides) {
            Ok(r) => {
                self.error = None;
                let words = format!(
                    "shaders: reloaded {}, {} pipelines, {:.0} ms",
                    if changed.len() > 3 {
                        format!("{} modules", changed.len())
                    } else {
                        changed.join(" ")
                    },
                    r.passes.len(),
                    r.ms
                );
                self.reloaded = Some((words.clone(), None));
                Some(Polled::Reloaded(words))
            }
            Err(e) => {
                self.error = Some(e.clone());
                Some(Polled::Failed(e))
            }
        }
    }
}

/// The run's watch for `--watch-shaders`: `None` without the flag, and `None` with `shaders:
/// no directory` printed when its directory does not hold the modules (a tester archive ships
/// no sources).
pub(crate) fn watch(args: &crate::cli::Args) -> Option<ShaderWatch> {
    let dir = args.watch_shaders.clone()?;
    if !dir.join("composite.wgsl").is_file() {
        println!(
            "shaders: no directory ({} holds no composite.wgsl)",
            dir.display()
        );
        return None;
    }
    let w = ShaderWatch::new(dir);
    println!("shaders: {}", w.mode());
    Some(w)
}

impl crate::run::Run {
    /// The watch's poll ([`ShaderWatch::poll`]) into the frame's reload: the words of a clean
    /// reload printed and said; an error's full message printed, its band kept on screen;
    /// the mode row ([`crate::hud::Modes::shaders`]) written either way.
    pub(crate) fn poll_shaders(&mut self) {
        let now = crate::app::ms_since(self.start) / 1000.0;
        let (Some(w), Some(gfx)) = (self.shaders.as_mut(), self.gfx.as_mut()) else {
            return;
        };
        let polled = w.poll(now, |o| gfx.frame.reload_shaders(o).map_err(|e| e.message));
        self.modes.shaders = w.mode();
        match polled {
            Some(Polled::Reloaded(words)) => self.say(words),
            Some(Polled::Failed(message)) => println!("shaders: {message}"),
            None => {}
        }
    }
}

/// Each module file's modified time under `dir`, in [`SHADER_MODULES`]' order.
fn stamps(dir: &Path) -> Vec<Option<SystemTime>> {
    SHADER_MODULES
        .iter()
        .map(|(name, _)| {
            std::fs::metadata(dir.join(name))
                .and_then(|m| m.modified())
                .ok()
        })
        .collect()
}

/// `file:line` of a message led by `file:line: ` (`Frame::reload_shaders`' errors), else its
/// first word.
fn location(message: &str) -> &str {
    let mut parts = message.splitn(3, ':');
    match (parts.next(), parts.next()) {
        (Some(file), Some(line))
            if !line.is_empty() && line.chars().all(|c| c.is_ascii_digit()) =>
        {
            &message[..file.len() + 1 + line.len()]
        }
        _ => message.split_whitespace().next().unwrap_or(""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reloaded(n: usize) -> Reloaded {
        Reloaded {
            passes: vec!["composite"; n],
            ms: 412.0,
        }
    }

    /// A temp directory holding every module file of the table.
    fn tree(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("svet-shader-watch-{tag}-{}", std::process::id()));
        for (name, text) in SHADER_MODULES {
            let p = dir.join(name);
            std::fs::create_dir_all(p.parent().expect("a parent")).expect("mkdir");
            std::fs::write(&p, text).expect("write");
        }
        dir
    }

    /// Sets `name`'s modified time `secs` seconds later than it was written.
    fn touch(dir: &Path, name: &str, secs: u64) {
        let f = std::fs::File::options()
            .append(true)
            .open(dir.join(name))
            .expect("open");
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000 + secs);
        f.set_modified(t).expect("set the time");
    }

    /// With no change in 2 s of fed time the reload is not called; a touched file calls it
    /// once with that file among the overrides and the words name it; an error sets the mode
    /// `error (composite.wgsl:214)` and the band's rows; a later clean reload clears both.
    #[test]
    fn the_watch_reloads_on_a_change_and_keeps_the_error_until_a_clean_one() {
        let dir = tree("cycle");
        let mut w = ShaderWatch::new(dir.clone());
        assert_eq!(w.mode(), format!("watching {}", dir.display()));
        let mut t = 0.0;
        while t <= 2.0 {
            assert_eq!(w.poll(t, |_| panic!("no change, no reload")), None);
            t += 0.05;
        }
        // Past the poll interval since the loop's last read, so the next poll reads the files.
        t += 2.0 * POLL_SECONDS;

        touch(&dir, "composite.wgsl", 1);
        let mut calls = 0;
        let got = w.poll(t, |o| {
            calls += 1;
            assert!(o.contains_key("composite.wgsl"));
            assert_eq!(o.len(), SHADER_MODULES.len());
            Ok(reloaded(3))
        });
        assert_eq!(calls, 1);
        assert_eq!(
            got,
            Some(Polled::Reloaded(
                "shaders: reloaded composite.wgsl, 3 pipelines, 412 ms".into()
            ))
        );
        assert!(w.mode().starts_with("watching "));
        // The banner row stands until the next poll (the next frame's, after the stall) and
        // for BANNER_MS after it.
        let words = "shaders: reloaded composite.wgsl, 3 pipelines, 412 ms";
        assert_eq!(w.banner_row(t + 60.0), Some(words));
        assert_eq!(w.poll(t + 5.0, |_| panic!("reloaded once")), None);
        assert_eq!(w.banner_row(t + 5.0 + 2.9), Some(words));
        assert_eq!(w.banner_row(t + 5.0 + 3.1), None);
        t += 5.0;

        touch(&dir, "composite.wgsl", 2);
        let message = "composite.wgsl:214: expected ';'\nin pass composite\n  more\n  and more\n\nwgpu's text";
        let got = w.poll(t + 0.6, |_| Err(message.to_owned()));
        assert_eq!(got, Some(Polled::Failed(message.to_owned())));
        assert_eq!(w.mode(), "error (composite.wgsl:214)");
        assert_eq!(
            w.banner_row(t + 0.7),
            None,
            "an error hides the last reload's row"
        );
        assert_eq!(
            w.band(),
            [
                "shader error: composite.wgsl:214: expected ';'",
                "shader error: in pass composite",
                "shader error: more",
            ]
        );
        assert!(w.band().iter().all(|r| is_band_row(r)));
        assert_eq!(w.poll(t + 0.9, |_| panic!("no change")), None);
        assert_eq!(w.band().len(), 3, "the band stands until a clean reload");

        touch(&dir, "light.wgsl", 3);
        let got = w.poll(t + 1.2, |_| Ok(reloaded(5)));
        assert_eq!(
            got,
            Some(Polled::Reloaded(
                "shaders: reloaded light.wgsl, 5 pipelines, 412 ms".into()
            ))
        );
        assert!(w.band().is_empty());
        assert!(w.mode().starts_with("watching "));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The debug page's `shaders` row reads `off` (grey, `needs --watch-shaders`), `watching
    /// <dir>` and `error (composite.wgsl:214)` as the run's mode moves, the mode block carries
    /// the same words, and the band's rows are red in the banner.
    #[test]
    fn the_debug_row_reads_the_three_states_and_the_band_is_red() {
        use crate::hud::menu::{Entry, RunView, group_entries};
        let mut m = crate::hud::Modes::new(
            svet_render::settings::Lighting::default(),
            svet_render::settings::LightingResolution::Half,
            0.0,
        );
        let v = RunView {
            walking: false,
            audio: None,
            path: false,
            castle: false,
            model: false,
            placed: false,
            streaming: true,
            coarse: false,
            far: false,
            inert: crate::inert::Inert::default(),
            stats: None,
        };
        let row: Entry = group_entries(Group::Debug)
            .find(|e| e.label == "shaders")
            .expect("the debug page has the shaders row");
        assert_eq!(row.words(&m, &v), "shaders: off");
        assert_eq!(row.available(&m, &v), Err("needs --watch-shaders"));
        let mut block = String::new();
        m.write_rows(&mut block);
        assert!(!block.contains("shaders:"), "{block}");

        let dir = tree("rows");
        let mut w = ShaderWatch::new(dir.clone());
        m.shaders = w.mode();
        assert_eq!(
            row.words(&m, &v),
            format!("shaders: watching {}", dir.display())
        );
        assert_eq!(row.available(&m, &v), Ok(()));

        touch(&dir, "composite.wgsl", 1);
        let _ = w.poll(0.0, |_| {
            Err("composite.wgsl:214: expected ';'\nnext".to_owned())
        });
        m.shaders = w.mode();
        assert_eq!(row.words(&m, &v), "shaders: error (composite.wgsl:214)");
        let mut block = String::new();
        m.write_rows(&mut block);
        assert!(
            block
                .lines()
                .any(|l| l == "shaders: error (composite.wgsl:214)"),
            "{block}"
        );
        let band = w.band();
        assert_eq!(
            band,
            [
                "shader error: composite.wgsl:214: expected ';'",
                "shader error: next"
            ]
        );
        for r in &band {
            assert_eq!(
                crate::run::hud_lines::banner_color(r),
                svet_render::hud::HudColor::Red,
                "{r}"
            );
        }
        assert_eq!(
            crate::run::hud_lines::banner_color(
                "shaders: reloaded composite.wgsl, 2 pipelines, 9 ms"
            ),
            svet_render::hud::HudColor::Yellow
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_mode_words_and_the_location() {
        assert_eq!(mode_words(""), "off");
        assert_eq!(mode_words("watching x"), "watching x");
        assert_eq!(location("light.wgsl:12: bad"), "light.wgsl:12");
        assert_eq!(location("composite: no span"), "composite:");
        assert!(default_dir().join("composite.wgsl").is_file());
    }
}
