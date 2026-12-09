//! The inspector's client against a fixture server (Plan 0118 Phase 1): a thread with a
//! listener answering a fixed `tree` and a `glance` line. CPU only.

use inspector::client::{Client, EntryRow, GlanceRow, Kind, Line};
use inspector::tree::Tree;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

/// The fixture's `tree` answer: a flip entry, a number with its range, an unavailable action.
const TREE: &str = "entry\tg one\ta\tflip\ta on\tF7\t-\t-\n\
entry\tg one\tb\tnumber\tb 0.5 m\t-\t0.1 m..4 m\t-\n\
entry\tg two\tc\taction\tc\tpad East\t-\tneeds --x\n\
end\n";

/// A server that answers its first client's `tree` with [`TREE`] and `watch` with one
/// `glance` line, then closes.
fn fixture() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
    let addr = listener.local_addr().expect("addr").to_string();
    std::thread::spawn(move || {
        let (s, _) = listener.accept().expect("a client");
        let mut w = s.try_clone().expect("clone");
        for line in BufReader::new(s).lines().map_while(Result::ok) {
            let reply = match line.split('\t').next() {
                Some("tree") => TREE.to_owned(),
                Some("watch") => "ok\twatch\tglance\nglance\t16.8\t9.1\t-\t7.2\t59.5\n".to_owned(),
                _ => "err\t1\tno verb\n".to_owned(),
            };
            w.write_all(reply.as_bytes()).expect("writes");
        }
    });
    addr
}

#[test]
fn the_client_parses_the_tree_and_a_glance() {
    let mut c = Client::connect(&fixture(), || {}).expect("connects");
    c.send(&["tree"]).expect("sends");
    let lines = c.until_end();
    let mut tree = Tree::default();
    for l in &lines {
        tree.take(l);
    }
    assert_eq!(
        tree.entries,
        [
            EntryRow {
                group: "g one".into(),
                label: "a".into(),
                kind: Kind::Flip,
                words: "a on".into(),
                keys: "F7".into(),
                range: String::new(),
                needs: None,
            },
            EntryRow {
                group: "g one".into(),
                label: "b".into(),
                kind: Kind::Number,
                words: "b 0.5 m".into(),
                keys: String::new(),
                range: "0.1 m..4 m".into(),
                needs: None,
            },
            EntryRow {
                group: "g two".into(),
                label: "c".into(),
                kind: Kind::Action,
                words: "c".into(),
                keys: "pad East".into(),
                range: String::new(),
                needs: Some("needs --x".into()),
            },
        ]
    );
    c.send(&["watch", "glance"]).expect("sends");
    assert_eq!(c.recv(), Line::Ok(vec!["watch".into(), "glance".into()]));
    assert_eq!(
        c.recv(),
        Line::Glance(GlanceRow {
            frame_ms: 16.8,
            main_ms: 9.1,
            bake_ms: None,
            gpu_ms: Some(7.2),
            fps: Some(59.5),
        })
    );
    // A flip's answer writes the entry's new words.
    tree.take(&Line::Ok(vec!["a".into(), "a off".into()]));
    assert_eq!(tree.entries[0].words, "a off");
}
