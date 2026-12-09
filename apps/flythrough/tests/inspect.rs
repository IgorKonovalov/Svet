//! The inspector's protocol (Plan 0118, ADR-0093): the session's answers over the menu's
//! entries, and a scripted client over the loopback socket. CPU only, no device, no window.
#![allow(
    clippy::disallowed_methods,
    reason = "the scripted client bounds its waits for the server's threads by wall-clock time"
)]

use flythrough::hud::menu::{Entry, EntryKind, entries, start_state};
use flythrough::inspect::{Glance, Server, Session, Sink};

/// The pages `hello` names.
const PAGES: &str = "place,perf,light,memory,notice";
use flythrough::toggles::press;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// A sink at the modes and run flags a plain run starts with.
fn sink() -> Sink {
    let args = flythrough::cli::parse_args_from(Vec::<String>::new()).expect("parses");
    let (m, v) = start_state(&args);
    Sink::new(m, v)
}

/// The session's reply lines to `line`.
fn ask(s: &mut Session, host: &mut Sink, line: &str) -> Vec<String> {
    let mut out = Vec::new();
    s.handle(line, host, &mut out);
    out
}

/// Plan 0118 Phase 1: `tree` is one `entry` row per menu entry, in the tree's order, with the
/// entry's group, label, kind, words, binds and what it needs, then `end`.
#[test]
fn the_tree_lists_every_entry_once() {
    let mut host = sink();
    let (m, v) = (host.modes.clone(), host.view);
    let rows = ask(&mut Session::default(), &mut host, "tree");
    let all: Vec<_> = entries().collect();
    assert_eq!(rows.len(), all.len() + 1, "a row per entry and `end`");
    assert_eq!(rows.last().map(String::as_str), Some("end"));
    let dash = |s: String| if s.is_empty() { "-".to_owned() } else { s };
    for (row, e) in rows.iter().zip(&all) {
        let f: Vec<&str> = row.split('\t').collect();
        assert_eq!(f.len(), 8, "{row}");
        assert_eq!(f[0], "entry");
        assert_eq!(f[1], e.group.name(), "{row}");
        assert_eq!(f[2], e.label, "{row}");
        let kind = match e.kind {
            _ if e.is_number() => "number",
            EntryKind::Toggle(_) => "flip",
            EntryKind::Action(_) => "action",
        };
        assert_eq!(f[3], kind, "{row}");
        assert_eq!(f[4], e.words(&m, &v), "{row}");
        assert_eq!(f[5], dash(e.keys()), "{row}");
        assert_eq!(f[6], dash(e.range(&m, &v).unwrap_or_default()), "{row}");
        let needs = e.available(&m, &v).err().unwrap_or("");
        assert_eq!(f[7], dash(needs.to_owned()), "{row}");
    }
    let mut labels: Vec<&str> = all.iter().map(|e| e.label).collect();
    labels.sort_unstable();
    labels.dedup();
    assert_eq!(labels.len(), all.len(), "every label once");
}

/// Plan 0118 Phase 1: `flip lamp` is the menu's `Enter` on `lamp`: the reply and `get` read
/// its new words, the modes are those `toggles::press` leaves, and the notice is the new words
/// (held in the line `press` prints); a miss names the nearest labels; an unavailable entry
/// changes nothing; `hello` checks the version.
#[test]
fn a_flip_is_the_menus_enter() {
    let mut host = sink();
    let mut s = Session::default();
    let lamp = entries().find(|e| e.label == "lamp").expect("a lamp entry");
    let EntryKind::Toggle(t) = lamp.kind else {
        panic!("lamp is a toggle")
    };
    let mut expected = host.modes.clone();
    let line = press(t, &mut expected, host.now_ms);
    let words = lamp.words(&expected, &host.view);
    assert_ne!(
        words,
        lamp.words(&host.modes, &host.view),
        "a flip changes lamp"
    );

    assert_eq!(
        ask(&mut s, &mut host, "flip\tlamp"),
        [format!("ok\tlamp\t{words}")]
    );
    assert_eq!(
        ask(&mut s, &mut host, "get\tlamp"),
        [format!("value\tlamp\t{words}")]
    );
    assert_eq!(host.modes.line(), expected.line(), "the modes press leaves");
    // The notice names the entry's new words, which the line a key press prints (the
    // toggle's whole HUD row) holds.
    assert_eq!(host.notice.as_deref(), Some(words.as_str()));
    assert!(line.contains(&words), "`{line}` holds `{words}`");

    assert_eq!(
        ask(&mut s, &mut host, "flip\tlampp"),
        ["err\t2\tno entry \"lampp\"; nearest: lamp, lamp bounce"]
    );

    // The first switch or cycle the run cannot act on at its start (from the table).
    let unavailable = entries()
        .find(|e| {
            matches!(e.kind, EntryKind::Toggle(t) if t.number.is_none())
                && e.available(&host.modes, &host.view).is_err()
        })
        .expect("an unavailable flip entry at the start");
    let why = unavailable.available(&host.modes, &host.view).unwrap_err();
    let before = unavailable.words(&host.modes, &host.view);
    let notice = host.notice.clone();
    assert_eq!(
        ask(&mut s, &mut host, &format!("flip\t{}", unavailable.label)),
        [format!("err\t2\t{}: {why}", unavailable.label)]
    );
    assert_eq!(
        unavailable.words(&host.modes, &host.view),
        before,
        "unchanged"
    );
    assert_eq!(host.notice, notice, "no notice");

    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        ask(&mut s, &mut host, "hello\t1"),
        [format!(
            "ok\tsvet-inspect\t1\tflythrough\t{version}\t{PAGES}"
        )]
    );
    assert_eq!(
        ask(&mut s, &mut host, "hello\t9"),
        ["err\t2\tprotocol 9; this fly-through speaks 1"]
    );
}

/// A client's line reader with a timeout, so a missing reply fails the test instead of
/// hanging it.
struct Client {
    write: TcpStream,
    read: BufReader<TcpStream>,
}

impl Client {
    fn connect(addr: std::net::SocketAddr) -> Self {
        let write = TcpStream::connect(addr).expect("connects");
        write
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        let read = BufReader::new(write.try_clone().expect("clone"));
        Self { write, read }
    }

    fn send(&mut self, line: &str) {
        self.write
            .write_all(format!("{line}\n").as_bytes())
            .expect("sends");
    }

    fn line(&mut self) -> String {
        let mut l = String::new();
        self.read.read_line(&mut l).expect("a line within 5 s");
        l.trim_end().to_owned()
    }
}

/// Steps `server` over `host` until `done` holds or 5 s pass.
fn serve_until(server: &mut Server, host: &mut Sink, done: impl Fn(&Server) -> bool) {
    let t = Instant::now();
    while !done(server) {
        assert!(t.elapsed() < Duration::from_secs(5), "timed out serving");
        server.serve(host);
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Plan 0118 Phase 1: a `Server` on port 0 stepped by the test answers a scripted client's
/// `hello`, `tree`, `flip` and `watch glance`, sends a `glance` line per fed frame, answers a
/// second client beside the first, and ends a closed client's session.
#[test]
fn a_scripted_client_over_tcp() {
    let mut host = sink();
    let mut server = Server::bind("127.0.0.1:0").expect("binds");
    let addr = server.addr();
    assert_ne!(addr.port(), 0);
    let mut a = Client::connect(addr);
    serve_until(&mut server, &mut host, |s| s.clients() == 1);

    let version = env!("CARGO_PKG_VERSION");
    for line in ["hello\t1", "tree", "flip\tlamp", "watch\tglance"] {
        a.send(line);
    }
    let mut replies = Vec::new();
    let t = Instant::now();
    let expected = 1 + entries().count() + 1 + 1 + 1;
    let reader = std::thread::spawn(move || {
        let mut got = Vec::new();
        while got.len() < expected {
            got.push(a.line());
        }
        (a, got)
    });
    while !reader.is_finished() {
        assert!(t.elapsed() < Duration::from_secs(5));
        server.serve(&mut host);
        std::thread::sleep(Duration::from_millis(1));
    }
    let (mut a, got) = reader.join().expect("the client reads");
    replies.extend(got);
    assert_eq!(
        replies[0],
        format!("ok\tsvet-inspect\t1\tflythrough\t{version}\t{PAGES}")
    );
    assert!(replies[1].starts_with("entry\t"), "{}", replies[1]);
    assert_eq!(replies[expected - 3], "end");
    let lamp = entries().find(|e| e.label == "lamp").expect("lamp");
    assert_eq!(
        replies[expected - 2],
        format!("ok\tlamp\t{}", lamp.words(&host.modes, &host.view))
    );
    assert_eq!(replies[expected - 1], "ok\twatch\tglance");

    let full = Glance {
        frame_ms: 16.8,
        main_ms: 9.1,
        bake_ms: Some(4.0),
        gpu_ms: Some(7.2),
    };
    for _ in 0..3 {
        server.frame(Some(&full), None);
    }
    for _ in 0..3 {
        assert_eq!(a.line(), "glance\t16.8\t9.1\t4.0\t7.2\t59.5");
    }
    server.frame(
        Some(&Glance {
            bake_ms: None,
            gpu_ms: None,
            ..full
        }),
        None,
    );
    assert_eq!(a.line(), "glance\t16.8\t9.1\t-\t-\t59.5");

    // A second client while the first is up.
    let mut b = Client::connect(addr);
    serve_until(&mut server, &mut host, |s| s.clients() == 2);
    b.send("get\tlamp");
    let reader = std::thread::spawn(move || {
        let l = b.line();
        (b, l)
    });
    while !reader.is_finished() {
        server.serve(&mut host);
        std::thread::sleep(Duration::from_millis(1));
    }
    let (mut b, l) = reader.join().expect("the second client reads");
    assert_eq!(
        l,
        format!("value\tlamp\t{}", lamp.words(&host.modes, &host.view))
    );

    // The first closes: its session ends, the second is still answered.
    drop(a);
    serve_until(&mut server, &mut host, |s| s.clients() == 1);
    server.frame(Some(&full), None);
    b.send("hello\t1");
    let reader = std::thread::spawn(move || b.line());
    while !reader.is_finished() {
        server.serve(&mut host);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        reader.join().expect("reads"),
        format!("ok\tsvet-inspect\t1\tflythrough\t{version}\t{PAGES}")
    );
}

/// The entry labelled `label`.
fn entry(label: &str) -> Entry {
    entries()
        .find(|e| e.label == label)
        .unwrap_or_else(|| panic!("an entry `{label}`"))
}

/// Plan 0118 Phase 2: `step dig radius +1` answers the new words and the range; stepping past
/// the range's end answers the end's words with `held`, never past it; `set` reaches a value
/// by steps and names the range for one outside it.
#[test]
fn a_number_steps_within_its_range() {
    let mut host = sink();
    let mut s = Session::default();
    let dig = entry("dig radius");
    assert!(dig.is_number());
    let (start, range) = (
        dig.words(&host.modes, &host.view),
        dig.range(&host.modes, &host.view).expect("a range"),
    );
    let up = ask(&mut s, &mut host, "step\tdig radius\t+1");
    let next = dig.words(&host.modes, &host.view);
    assert_ne!(next, start);
    assert_eq!(up, [format!("ok\tdig radius\t{next}\t{range}")]);
    assert_eq!(host.notice.as_deref(), Some(next.as_str()));

    // Up until a step holds: the last reply is the end's words and `held`.
    let mut last = Vec::new();
    for _ in 0..1000 {
        last = ask(&mut s, &mut host, "step\tdig radius\t+1");
        if last[0].ends_with("\theld") {
            break;
        }
    }
    let end = dig.words(&host.modes, &host.view);
    assert_eq!(last, [format!("ok\tdig radius\t{end}\t{range}\theld")]);
    assert_eq!(
        ask(&mut s, &mut host, "step\tdig radius\t+1"),
        [format!("ok\tdig radius\t{end}\t{range}\theld")],
        "never past the end"
    );

    // `set` back to the start's value in words, by steps.
    let start_value = start.strip_prefix("dig radius ").expect("label first");
    assert_eq!(
        ask(
            &mut s,
            &mut host,
            &format!("set\tdig radius\t{start_value}")
        ),
        [format!("ok\tdig radius\t{start}")]
    );
    assert_eq!(dig.words(&host.modes, &host.view), start);
    assert_eq!(
        ask(&mut s, &mut host, "set\tdig radius\t9 km"),
        [format!("err\t3\tout of range: {range}")]
    );
    assert_eq!(dig.words(&host.modes, &host.view), start, "unchanged");
    assert_eq!(
        ask(&mut s, &mut host, "step\tlamp\t+1"),
        ["err\t1\tflip, not step"]
    );
}

/// Plan 0118 Phase 2: for a three-state cycle of the table (picked by kind and by its
/// states, not by name), `set` to each state reads it back, and a word of no state answers the
/// states with the entry unchanged.
#[test]
fn set_reaches_a_cycles_state_or_names_them() {
    let host = sink();
    // The states of each available switch or cycle, flipped round on a copy of the modes.
    let cycle = entries()
        .filter(|e| {
            matches!(e.kind, EntryKind::Toggle(t) if t.number.is_none())
                && e.available(&host.modes, &host.view).is_ok()
        })
        .find_map(|e| {
            let EntryKind::Toggle(t) = e.kind else {
                return None;
            };
            let mut m = host.modes.clone();
            let first = e.words(&m, &host.view);
            let mut states = vec![e.number_words(&m, &host.view)];
            for _ in 0..8 {
                press(t, &mut m, 0.0);
                if e.words(&m, &host.view) == first {
                    return (states.len() == 3).then_some((e, states));
                }
                states.push(e.number_words(&m, &host.view));
            }
            None
        });
    let (e, states) = cycle.expect("a three-state cycle in the table");
    let mut host = host;
    let mut s = Session::default();
    for want in states.iter().rev().chain(&states) {
        let reply = ask(&mut s, &mut host, &format!("set\t{}\t{want}", e.label));
        let words = e.words(&host.modes, &host.view);
        assert_eq!(reply, [format!("ok\t{}\t{words}", e.label)]);
        assert_eq!(&e.number_words(&host.modes, &host.view), want);
    }
    let before = e.words(&host.modes, &host.view);
    let at = e.number_words(&host.modes, &host.view);
    let i = states.iter().position(|x| *x == at).expect("a state");
    let from_here: Vec<&str> = states[i..]
        .iter()
        .chain(&states[..i])
        .map(String::as_str)
        .collect();
    assert_eq!(
        ask(
            &mut s,
            &mut host,
            &format!("set\t{}\tno such words", e.label)
        ),
        [format!(
            "err\t3\tno such state; states: {}",
            from_here.join(", ")
        )]
    );
    assert_eq!(e.words(&host.modes, &host.view), before, "unchanged");
}

/// Plan 0118 Phase 2: `act` on an action with no mode answers `ok LABEL` and the host's
/// action list holds it once; `act` on a flip entry answers `err 1 flip, not act`.
#[test]
fn an_action_runs_once() {
    let mut host = sink();
    let mut s = Session::default();
    let action = entries()
        .find_map(|e| match e.kind {
            EntryKind::Action(a)
                if a.mode.is_none()
                    && a.range.is_none()
                    && e.available(&host.modes, &host.view).is_ok() =>
            {
                Some((e, a))
            }
            _ => None,
        })
        .expect("an available action with no mode");
    let (e, a) = action;
    assert_eq!(
        ask(&mut s, &mut host, &format!("act\t{}", e.label)),
        [format!("ok\t{}", e.label)]
    );
    assert_eq!(host.acts, [a.act]);
    assert_eq!(
        ask(&mut s, &mut host, "act\tlamp"),
        ["err\t1\tflip, not act"]
    );
    assert_eq!(host.acts.len(), 1);
}

/// Plan 0118 Phase 2: `watch notices` sends each new notice once, as `notice TEXT`, and none
/// for a frame whose notice did not change.
#[test]
fn notices_stream_each_change_once() {
    let mut host = sink();
    let mut s = Session::default();
    assert_eq!(
        ask(&mut s, &mut host, "watch\tnotices"),
        ["ok\twatch\tnotices"]
    );
    let mut out = Vec::new();
    s.frame(None, Some(("lamp on", 10.0)), &mut out);
    s.frame(None, Some(("lamp on", 10.0)), &mut out);
    s.frame(None, Some(("lamp on", 20.0)), &mut out);
    s.frame(None, None, &mut out);
    assert_eq!(out, ["notice\tlamp on", "notice\tlamp on"]);
}

/// Stats with every row on: each optional row set, two modes rows.
fn every_row() -> flythrough::hud::HudStats {
    use flythrough::hud::*;
    HudStats {
        over: Some(Default::default()),
        allocs: Some(Default::default()),
        pace: Some("fifo"),
        lighting: Some(LightingRow {
            passes: vec![("light", 1.25), ("fsr2 accumulate", 0.5)],
            store: Some(Default::default()),
            sizes: Some(FrameSizes {
                upscaling: true,
                ..Default::default()
            }),
            ..Default::default()
        }),
        exposure: Some(Default::default()),
        sky: Some(Default::default()),
        aliasing: Some("aliasing taa".to_owned()),
        queue: Some("in view: 0 waiting".to_owned()),
        modes: "source level\nlighting lamp off".to_owned(),
        cutaway: Some("slab"),
        steps: Some(Default::default()),
        cracks: Some(Default::default()),
        pressure: Some(Pressure {
            pressure: 0.5,
            budget_bytes: 3_221_225_472,
            ..Default::default()
        }),
        pad: Some(Default::default()),
        profile: "profile: floor".to_owned(),
        ..HudStats::fixed()
    }
}

/// The `row` lines `rows PAGE` would send for `text` and `colors`.
fn row_lines(page: &str, text: &str, colors: &[svet_render::hud::HudColor]) -> Vec<String> {
    use svet_render::hud::HudColor;
    let name = |c: &HudColor| match c {
        HudColor::White => "white",
        HudColor::Yellow => "yellow",
        HudColor::Red => "red",
        HudColor::Gray => "gray",
    };
    text.lines()
        .zip(colors)
        .enumerate()
        .map(|(n, (l, c))| format!("row\t{page}\t{}\t{}\t{l}", n + 1, name(c)))
        .collect()
}

/// Plan 0118 Phase 3: `rows memory` is the rows `pages::write(Page::Memory)` hands the
/// overlay, text and colour, with the bytes in MB (the mirror as used of its capacity, Phase
/// 4); an unknown page names the pages.
#[test]
fn rows_of_a_page_equal_the_overlays() {
    use flythrough::hud::pages::{self, Page};
    let mut host = sink();
    host.stats = every_row();
    host.stats.mirror_bytes = 3_221_014_080;
    host.stats.upload_ms = 2.0;
    let mut s = Session::default();
    for page in Page::ALL {
        let (mut text, mut colors) = (String::new(), Vec::new());
        pages::write(page, &host.stats, None, &mut text, &mut colors);
        assert!(!colors.is_empty(), "{page:?}");
        let mut want = row_lines(page.name(), &text, &colors);
        want.push("end".to_owned());
        assert_eq!(
            ask(&mut s, &mut host, &format!("rows\t{}", page.name())),
            want
        );
    }
    let memory = ask(&mut s, &mut host, "rows\tmemory");
    assert!(
        memory
            .iter()
            .any(|l| l.ends_with("\tmirror 3072 / 3072 MB (100 %)")),
        "{memory:?}"
    );
    assert!(
        memory
            .iter()
            .any(|l| l.contains("\tyellow\tupload 1 MB, 3 chunks, 2.000 ms")),
        "{memory:?}"
    );
    assert_eq!(
        ask(&mut s, &mut host, "rows\tnowhere"),
        ["err\t2\tno page \"nowhere\"; pages: place, perf, light, memory, notice"]
    );
}

/// Plan 0118 Phase 3: every row the stats HUD writes is on exactly one page, read from the
/// writers: the pages' rows, in order, are the whole set's rows of that home; the modes rows
/// are on none; the whole dump keeps every row, its bytes in B; the profiler's page's two rows
/// stand in `perf` alone.
#[test]
fn the_pages_hold_every_stats_row_once() {
    use flythrough::hud::pages::{self, Home, Page};
    use flythrough::hud::profiler_page;
    let stats = every_row();
    let (mut all, mut colors, mut homes) = (String::new(), Vec::new(), Vec::new());
    stats.write_homes(&mut all, &mut colors, &mut homes);
    let all: Vec<&str> = all.lines().collect();
    assert_eq!(all.len(), homes.len());
    assert_eq!(all.len(), colors.len());
    let mut dump = (String::new(), Vec::new());
    stats.write_rows(&mut dump.0, &mut dump.1);
    assert_eq!(
        dump.0.lines().count(),
        all.len(),
        "the dump keeps every row"
    );
    assert!(dump.0.contains(" B live"), "{}", dump.0);
    let mut seen = vec![0usize; all.len()];
    for page in Page::ALL {
        let (mut text, mut c) = (String::new(), Vec::new());
        stats.write_page(page, &mut text, &mut c);
        let want: Vec<&str> = all
            .iter()
            .zip(&homes)
            .filter(|(_, h)| **h == Home::Page(page))
            .map(|(l, _)| *l)
            .collect();
        assert!(!want.is_empty(), "{page:?} holds a row");
        assert_eq!(text.lines().collect::<Vec<_>>(), want, "{page:?}");
        for (i, h) in homes.iter().enumerate() {
            if *h == Home::Page(page) {
                seen[i] += 1;
            }
        }
    }
    for (i, h) in homes.iter().enumerate() {
        let on = usize::from(*h != Home::Modes);
        assert_eq!(seen[i], on, "{:?} {}", h, all[i]);
    }
    let modes: Vec<&str> = stats.modes.lines().collect();
    let in_modes: Vec<&str> = all
        .iter()
        .zip(&homes)
        .filter(|(_, h)| **h == Home::Modes)
        .map(|(l, _)| *l)
        .collect();
    assert_eq!(in_modes, modes);
    let profiler = profiler_page::Page::default();
    let (mut want, mut want_c) = (String::new(), Vec::new());
    profiler.write(&mut want, &mut want_c);
    assert_eq!(want.lines().count(), 2);
    for page in Page::ALL {
        let (mut text, mut c) = (String::new(), Vec::new());
        pages::write(page, &stats, Some(&profiler), &mut text, &mut c);
        let holds = want.lines().all(|l| text.lines().any(|t| t == l));
        assert_eq!(holds, page == Page::Perf, "{page:?}: {text}");
        if page == Page::Perf {
            assert_eq!(
                (text.as_str(), c.as_slice()),
                (want.as_str(), want_c.as_slice())
            );
        }
    }
}
