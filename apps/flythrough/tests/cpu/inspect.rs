//! The inspector's protocol (Plan 0118, ADR-0093): the session's answers over the menu's
//! entries, and a scripted client over the loopback socket. CPU only, no device, no window.
use flythrough::hud::menu::{Entry, EntryKind, entries, start_state};
use flythrough::inspect::{Glance, Server, Session, Sink};

/// The pages `hello` names.
const PAGES: &str = "place,perf,light,memory,notice";
use flythrough::toggles::press;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::Duration;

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
        assert!(f.len() == 8 || f.len() == 9, "{row}");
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

/// Steps `server` over `host`, each step waiting on the clients' channel, until `done` holds.
fn serve_until(server: &mut Server, host: &mut Sink, done: impl Fn(&Server) -> bool) {
    while !done(server) {
        server.serve_next(host);
    }
}

/// Steps `server` over `host` until it has taken `n` events from clients that neither connect
/// nor close meanwhile: `n` lines answered.
fn serve_lines(server: &mut Server, host: &mut Sink, n: usize) {
    let mut taken = 0;
    while taken < n {
        taken += server.serve_next(host);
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
    let expected = 1 + entries().count() + 1 + 1 + 1;
    let reader = std::thread::spawn(move || {
        let mut got = Vec::new();
        while got.len() < expected {
            got.push(a.line());
        }
        (a, got)
    });
    serve_lines(&mut server, &mut host, 4);
    let (mut a, replies) = reader.join().expect("the client reads");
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
    serve_lines(&mut server, &mut host, 1);
    assert_eq!(
        b.line(),
        format!("value\tlamp\t{}", lamp.words(&host.modes, &host.view))
    );

    // The first closes: its session ends, the second is still answered.
    drop(a);
    serve_until(&mut server, &mut host, |s| s.clients() == 1);
    server.frame(Some(&full), None);
    b.send("hello\t1");
    serve_lines(&mut server, &mut host, 1);
    assert_eq!(
        b.line(),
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
    let name = |c: &HudColor| match *c {
        HudColor::White => "white",
        HudColor::Amber => "yellow",
        HudColor::Red => "red",
        HudColor::Gray => "gray",
        HudColor::Cyan => "cyan",
        HudColor::Green => "green",
        HudColor::Slate => "slate",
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

/// The `scene` and `tree` answers of a sink at the start state of a run with `flags`.
fn scene_and_tree(flags: &[&str]) -> (Vec<String>, Vec<String>) {
    let args =
        flythrough::cli::parse_args_from(flags.iter().map(|f| (*f).to_owned())).expect("parses");
    let (m, v) = start_state(&args);
    let mut host = Sink::new(m, v);
    let mut s = Session::default();
    (
        ask(&mut s, &mut host, "scene"),
        ask(&mut s, &mut host, "tree"),
    )
}

/// The runs the scene tests read: the cave, the ruins and the level.
const SCENE_RUNS: [&[&str]; 3] = [&[], &["--source", "ruins"], &["--level"]];

/// The groups a `scene` answer's nodes name, and each node's fields checked: six fields, an id
/// once, a parent that came before it (or `-` for the first).
fn node_groups(scene: &[String]) -> Vec<String> {
    assert_eq!(scene.last().map(String::as_str), Some("end"));
    let mut ids: Vec<&str> = Vec::new();
    let mut groups = Vec::new();
    for row in &scene[..scene.len() - 1] {
        let f: Vec<&str> = row.split('\t').collect();
        assert_eq!(f.len(), 6, "{row}");
        assert_eq!(f[0], "node", "{row}");
        assert!(!ids.contains(&f[1]), "{row}: an id once");
        if ids.is_empty() {
            assert_eq!(f[2], "-", "{row}: the root first");
        } else {
            assert!(ids.contains(&f[2]), "{row}: its parent before it");
        }
        ids.push(f[1]);
        if f[5] != "-" {
            groups.extend(f[5].split(',').map(str::to_owned));
        }
    }
    groups
}

/// Plan 0138 Phase 2: every group a `scene` node names is a group of `tree`, on the cave, the
/// ruins and the level. Prints each run's answer (`--no-capture`) for the readings log.
#[test]
fn scene_names_only_groups_the_tree_has() {
    for flags in SCENE_RUNS {
        let (scene, tree) = scene_and_tree(flags);
        println!("scene of {flags:?}:\n{}", scene.join("\n"));
        let tree_groups: Vec<&str> = tree.iter().filter_map(|r| r.split('\t').nth(1)).collect();
        for g in node_groups(&scene) {
            assert!(tree_groups.contains(&g.as_str()), "{flags:?}: {g}");
        }
    }
}

/// Plan 0138 Phase 2: no entry of `tree` is unreachable from the hierarchy: its group is named
/// by some node of `scene`, on the cave, the ruins and the level.
#[test]
fn every_entry_is_under_some_node() {
    for flags in SCENE_RUNS {
        let (scene, tree) = scene_and_tree(flags);
        let named = node_groups(&scene);
        let rows = &tree[..tree.len() - 1];
        assert!(!rows.is_empty());
        for row in rows {
            let group = row.split('\t').nth(1).expect("a group");
            assert!(named.iter().any(|g| g == group), "{flags:?}: {row}");
        }
    }
}

/// A fixture directory for `files`: one `.vox` scene, one `.rig` model, and a file the run
/// takes no flag for; made fresh under the test's temporary root.
fn files_fixture() -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("inspect-files");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("models")).expect("fixture dir");
    for (name, bytes) in [
        ("hall.vox", &b"VOX "[..]),
        ("models/crawler.rig", b"rig"),
        ("notes.txt", b"none"),
    ] {
        std::fs::write(dir.join(name), bytes).expect("fixture file");
    }
    dir
}

/// Plan 0138 Phase 3: `files DIR` answers one `file` row per file the run takes, its kind
/// first, then each camera path by name (paths are compiled in, not files), then `end`; a
/// file with no flag is left out, and a directory that is none answers `err 2`.
#[test]
fn files_lists_by_kind() {
    let dir = files_fixture();
    let (mut s, mut host) = (Session::default(), sink());
    let out = ask(&mut s, &mut host, &format!("files\t{}", dir.display()));
    let mut want = vec![
        format!(
            "file\tmodel\t{}",
            dir.join("models").join("crawler.rig").display()
        ),
        format!("file\tscene\t{}", dir.join("hall.vox").display()),
    ];
    want.extend(
        flythrough::path::PATHS
            .iter()
            .map(|p| format!("file\tpath\t{}", p.name)),
    );
    want.push("end".to_owned());
    assert_eq!(out, want);
    let none = ask(
        &mut s,
        &mut host,
        &format!("files\t{}", dir.join("nope").display()),
    );
    assert_eq!(none.len(), 1);
    assert!(none[0].starts_with("err\t2\t"), "{none:?}");
}

/// Plan 0138 Phase 3: `open` takes a camera path by name or a file by its kind and hands the
/// host the kind and the value; a file the run takes no flag for answers `err 2` and opens
/// nothing.
#[test]
fn open_hands_the_host_the_kind() {
    let dir = files_fixture();
    let (mut s, mut host) = (Session::default(), sink());
    let vox = dir.join("hall.vox").display().to_string();
    assert_eq!(
        ask(&mut s, &mut host, &format!("open\t{vox}")),
        [format!("ok\topen\tscene\t{vox}")]
    );
    let path = flythrough::path::PATHS[0].name;
    assert_eq!(
        ask(&mut s, &mut host, &format!("open\t{path}")),
        [format!("ok\topen\tpath\t{path}")]
    );
    let txt = dir.join("notes.txt").display().to_string();
    let out = ask(&mut s, &mut host, &format!("open\t{txt}"));
    assert!(out[0].starts_with("err\t2\t"), "{out:?}");
    assert_eq!(host.opens, [("scene", vox), ("path", path.to_owned())]);
}

/// Plan 0138 Phase 4: every move the wheel makes in a window (the key table's wheel rows) has
/// an action a button takes, and each such entry answers `act`; every number entry answers
/// `step` (or what the run needs for it), so a field or a button reaches it. The toolbar's and the menus' labels are the
/// tree's.
#[test]
fn no_entry_needs_a_wheel() {
    use flythrough::hud::menu::FIXED_ROWS;
    use flythrough::inspect::roles::{MENUS, TOOLBAR, WHEEL};
    let wheel_rows = FIXED_ROWS
        .iter()
        .filter(|(k, _)| k.contains("wheel"))
        .count();
    assert!(wheel_rows > 0 && !WHEEL.is_empty());
    let (mut s, mut host) = (Session::default(), sink());
    for label in WHEEL {
        let e = entries()
            .find(|e| e.label == *label)
            .expect("a wheel entry");
        assert!(matches!(e.kind, EntryKind::Action(_)), "{label}");
        let out = ask(&mut s, &mut host, &format!("act\t{label}"));
        assert!(out[0].starts_with(&format!("ok\t{label}")), "{out:?}");
    }
    for e in entries().filter(|e| e.is_number()) {
        // A number this run lacks answers what it needs, as the menu greys it.
        let out = ask(&mut s, &mut host, &format!("step\t{}\t+1", e.label));
        let needs = out[0].starts_with("err\t2\t") && out[0].contains("needs");
        assert!(
            out[0].starts_with(&format!("ok\t{}", e.label)) || needs,
            "{out:?}"
        );
    }
    for label in TOOLBAR {
        assert!(entries().any(|e| e.label == *label), "{label}");
    }
    for (_, groups) in MENUS {
        for g in *groups {
            assert!(
                entries().any(|e| e.group == *g && matches!(e.kind, EntryKind::Action(_))),
                "{g:?} has an action"
            );
        }
    }
}

/// Plan 0138 Phase 4: `pause`, a bare `step` and `play` answer the hold and the tick; `step`
/// with a label stays the number's step.
#[test]
fn pause_and_step_answer_the_hold() {
    let (mut s, mut host) = (Session::default(), sink());
    assert_eq!(ask(&mut s, &mut host, "pause"), ["ok\tpaused\t0"]);
    assert_eq!(ask(&mut s, &mut host, "step"), ["ok\tpaused\t1"]);
    assert_eq!(ask(&mut s, &mut host, "play"), ["ok\tplaying\t1"]);
    let out = ask(&mut s, &mut host, "step\tdig radius\t+1");
    assert!(out[0].starts_with("ok\tdig radius\t"), "{out:?}");
}

/// Plan 0198 Phase 4: `belt` reports all 9 slots deterministically, `belt\tassign\t<1..9>\t<item|none>`
/// mutates slots without arming placement, and `belt\tselect\t<1..9|off>` arms or holsters.
#[test]
fn belt_verbs_query_assign_and_select_deterministically() {
    let (mut s, mut host) = (Session::default(), sink());
    let rows = ask(&mut s, &mut host, "belt");
    assert_eq!(rows.len(), 10, "9 slot rows + end: {rows:?}");
    assert_eq!(rows.last().map(String::as_str), Some("end"));
    for (idx, row) in rows[..9].iter().enumerate() {
        let f: Vec<&str> = row.split('\t').collect();
        assert_eq!(f.len(), 7, "{row}");
        assert_eq!(f[0], "slot");
        assert_eq!(f[1], (idx + 1).to_string());
        assert_eq!(f[6], "holstered");
    }

    assert_eq!(
        ask(&mut s, &mut host, "belt\tassign\t4\tlight:analytic"),
        ["ok\tbelt\tassign\t4\tlight:analytic"]
    );
    assert!(
        !host.modes.walkers.belt.on,
        "belt assign must not arm placement"
    );
    let rows = ask(&mut s, &mut host, "belt");
    assert!(
        rows[3].starts_with("slot\t4\tlight:analytic\t") && rows[3].ends_with("\tholstered"),
        "{}",
        rows[3]
    );

    assert_eq!(
        ask(&mut s, &mut host, "belt\tselect\t4"),
        ["ok\tbelt\tselect\t4\tlight:analytic"]
    );
    let rows = ask(&mut s, &mut host, "belt");
    assert!(rows[3].ends_with("\tarmed"), "{}", rows[3]);

    assert_eq!(
        ask(&mut s, &mut host, "belt\tselect\toff"),
        ["ok\tbelt\tselect\toff\toff"]
    );
    let rows = ask(&mut s, &mut host, "belt");
    assert!(rows[3].ends_with("\tholstered"), "{}", rows[3]);

    assert_eq!(
        ask(&mut s, &mut host, "belt\tassign\t4\tnone"),
        ["ok\tbelt\tassign\t4\tnone"]
    );
    let rows = ask(&mut s, &mut host, "belt");
    assert_eq!(rows[3], "slot\t4\tnone\t-\t-\tnone\tholstered");
}
