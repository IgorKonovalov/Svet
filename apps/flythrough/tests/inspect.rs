//! The inspector's protocol (Plan 0118, ADR-0093): the session's answers over the menu's
//! entries, and a scripted client over the loopback socket. CPU only, no device, no window.
#![allow(
    clippy::disallowed_methods,
    reason = "the scripted client bounds its waits for the server's threads by wall-clock time"
)]

use flythrough::hud::menu::{EntryKind, entries, start_state};
use flythrough::inspect::{Glance, Server, Session, Sink};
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
        [format!("ok\tsvet-inspect\t1\tflythrough\t{version}")]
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
        format!("ok\tsvet-inspect\t1\tflythrough\t{version}")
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
        server.frame(&full);
    }
    for _ in 0..3 {
        assert_eq!(a.line(), "glance\t16.8\t9.1\t4.0\t7.2\t59.5");
    }
    server.frame(&Glance {
        bake_ms: None,
        gpu_ms: None,
        ..full
    });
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
    server.frame(&full);
    b.send("hello\t1");
    let reader = std::thread::spawn(move || b.line());
    while !reader.is_finished() {
        server.serve(&mut host);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        reader.join().expect("reads"),
        format!("ok\tsvet-inspect\t1\tflythrough\t{version}")
    );
}
