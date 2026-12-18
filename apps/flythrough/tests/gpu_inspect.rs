//! The inspector's protocol against a running fly-through (Plan 0118 Phase 1): a headless run
//! on the software adapter with `--inspect 127.0.0.1:0` prints its port, and a client's
//! `flip lamp` is taken by the frame loop and read back from the notice on a later frame.
use flythrough::test_support as support;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// The frames the run draws: the flip and the read-back go in after the first, about 60 ms a
/// frame on lavapipe at 64 x 36.
const FRAMES: u32 = 48;

/// The run, killed if the test ends before it does.
struct Killed(std::process::Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `flythrough --headless --level --frames 48 --inspect 127.0.0.1:0` (lavapipe, 64 x 36, no
/// light pre-roll): the run prints `inspector: listening on 127.0.0.1:PORT`; after its first
/// frame a client's `flip lamp` answers `ok lamp lamp ...` with the lamp's new words, and its
/// `rows notice` on a later frame reads the notice row, `lamp: VALUE (profile: ...)`; the run then ends at
/// its frame count with exit 0. About 41 s on lavapipe (the level's start-up and first frame
/// under a shared hold), over the soak line.
#[test]
#[ignore = "soak"]
fn a_client_flips_the_lamp_of_a_running_flythrough() {
    if !support::has_software_adapter() {
        return;
    }
    let mut child = Killed(
        Command::new(env!("CARGO_BIN_EXE_flythrough"))
            .args([
                "--headless",
                "--adapter",
                "llvmpipe",
                "--level",
                "--frames",
                &FRAMES.to_string(),
                "--render",
                "64x36",
                "--pre-roll",
                "off",
                "--near",
                "0",
                "--coarse",
                "0",
                "--inspect",
                "127.0.0.1:0",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the fly-through starts"),
    );
    let (tx, lines) = mpsc::channel();
    let stdout = child.0.stdout.take().expect("piped");
    let drain = std::thread::spawn(move || {
        for l in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = tx.send(l);
        }
    });
    // The stdout lines wait on the channel; the run ending closes it, so a run that never
    // prints the line fails here instead of waiting.
    let addr = loop {
        let l = lines.recv().expect("the listening line");
        if let Some(a) = l.strip_prefix("inspector: listening on ") {
            break a.to_owned();
        }
    };
    // The first frame holds the start-up's work for seconds; the flip goes in after it, so
    // the notice is read back on a frame within the window's 3 s.
    loop {
        let l = lines.recv().expect("the first frame's line");
        if l.starts_with("first frame after") {
            break;
        }
    }
    let mut s = TcpStream::connect(&addr).expect("connects");
    s.set_read_timeout(Some(Duration::from_secs(60)))
        .expect("timeout");
    let mut read = BufReader::new(s.try_clone().expect("clone"));
    let mut line = || {
        let mut l = String::new();
        read.read_line(&mut l).expect("a reply");
        l.trim_end().to_owned()
    };
    s.write_all(b"flip\tlamp\n").expect("sends");
    let ok = line();
    let words = ok
        .strip_prefix("ok\tlamp\t")
        .unwrap_or_else(|| panic!("flip's reply: {ok}"))
        .to_owned();
    assert!(words.starts_with("lamp "), "{ok}");
    s.write_all(b"rows\tnotice\n").expect("sends");
    // The lamp writes a profile field: the notice names its value and the profile's while
    // off it (`lamp: on (profile: off)` on the level).
    let value = words.strip_prefix("lamp ").expect("the lamp's words");
    let notice = line();
    assert!(
        notice.starts_with(&format!("row\tnotice\t1\twhite\tlamp: {value} (profile: ")),
        "{notice}"
    );
    assert_eq!(line(), "end");
    drop(s);
    let status = child.0.wait().expect("the run ends");
    drain.join().expect("stdout drained");
    assert!(status.success(), "{status}");
}
