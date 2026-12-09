//! The line protocol's client (ADR-0093): a connection whose reader thread parses each line
//! the fly-through sends into a [`Line`], and the sends of the verbs. It names no entry, group
//! or page: those arrive in the lines.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, channel};

/// The protocol version this client speaks; `hello` sends it.
pub const VERSION: u32 = 1;

/// An entry's kind as `tree` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A switch or a cycle: `flip` moves it on.
    Flip,
    /// A number in a range: `step` moves it.
    Number,
    /// An action: `act` runs it.
    Action,
}

/// One `entry` row of `tree`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryRow {
    pub group: String,
    pub label: String,
    pub kind: Kind,
    /// The entry's words as the window's menu row shows them.
    pub words: String,
    /// Its binds in words; empty for none.
    pub keys: String,
    /// A number's range in words; empty for none.
    pub range: String,
    /// Why the run cannot act on it now; `None` when it can.
    pub needs: Option<String>,
}

/// The figures of a `glance` line, ms; `None` for a figure the run did not have that frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlanceRow {
    pub frame_ms: f32,
    pub main_ms: f32,
    pub bake_ms: Option<f32>,
    pub gpu_ms: Option<f32>,
    pub fps: Option<f32>,
}

/// One `row` line of a `rows` answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowLine {
    pub page: String,
    /// The row's place on its page, from 1.
    pub n: u32,
    /// The colour's name: `white`, `yellow`, `red` or `gray`.
    pub color: String,
    pub text: String,
}

/// The pages a `hello` answer names (its sixth field), in its order; none for a line that is
/// not one.
pub fn hello_pages(fields: &[String]) -> Vec<String> {
    match fields {
        [proto, _, _, _, pages, ..] if proto == "svet-inspect" => pages
            .split(',')
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// A line the fly-through sent, parsed.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// `ok ...`: a verb's answer, its fields after `ok`.
    Ok(Vec<String>),
    /// `err FIELD WHY`.
    Err {
        field: u32,
        why: String,
    },
    Entry(EntryRow),
    /// `value LABEL WORDS`.
    Value {
        label: String,
        words: String,
    },
    Glance(GlanceRow),
    /// `notice TEXT`: the run's window named a change.
    Notice(String),
    /// `row PAGE N COLOUR TEXT`.
    Row(RowLine),
    /// The end of a multi-line answer.
    End,
    /// The connection closed.
    Closed,
    /// A line this client does not read, kept whole.
    Other(String),
}

fn dash(f: &str) -> String {
    if f == "-" {
        String::new()
    } else {
        f.to_owned()
    }
}

fn figure(f: &str) -> Option<f32> {
    f.parse().ok()
}

/// One line as the fly-through sent it, without its line break.
pub fn parse(line: &str) -> Line {
    let f: Vec<&str> = line.split('\t').collect();
    let other = || Line::Other(line.to_owned());
    match f[0] {
        "ok" => Line::Ok(f[1..].iter().map(|s| (*s).to_owned()).collect()),
        "err" if f.len() >= 3 => Line::Err {
            field: f[1].parse().unwrap_or(0),
            why: f[2..].join("\t"),
        },
        "entry" if f.len() == 8 => {
            let kind = match f[3] {
                "flip" => Kind::Flip,
                "number" => Kind::Number,
                "action" => Kind::Action,
                _ => return other(),
            };
            Line::Entry(EntryRow {
                group: f[1].to_owned(),
                label: f[2].to_owned(),
                kind,
                words: dash(f[4]),
                keys: dash(f[5]),
                range: dash(f[6]),
                needs: Some(dash(f[7])).filter(|n| !n.is_empty()),
            })
        }
        "value" if f.len() == 3 => Line::Value {
            label: f[1].to_owned(),
            words: f[2].to_owned(),
        },
        "glance" if f.len() == 6 => match (figure(f[1]), figure(f[2])) {
            (Some(frame_ms), Some(main_ms)) => Line::Glance(GlanceRow {
                frame_ms,
                main_ms,
                bake_ms: figure(f[3]),
                gpu_ms: figure(f[4]),
                fps: figure(f[5]),
            }),
            _ => other(),
        },
        "notice" if f.len() == 2 => Line::Notice(f[1].to_owned()),
        "row" if f.len() == 5 => match f[2].parse() {
            Ok(n) => Line::Row(RowLine {
                page: f[1].to_owned(),
                n,
                color: f[3].to_owned(),
                text: f[4].to_owned(),
            }),
            Err(_) => other(),
        },
        "end" => Line::End,
        _ => other(),
    }
}

/// A connection to a fly-through's `--inspect` port.
pub struct Client {
    stream: TcpStream,
    lines: Receiver<Line>,
}

impl Client {
    /// Connects to `addr` and starts the reader; `wake` runs after each line arrives (the
    /// window's repaint).
    pub fn connect(addr: &str, wake: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let stream = TcpStream::connect(addr)?;
        let _ = stream.set_nodelay(true);
        let read = stream.try_clone()?;
        let (tx, lines) = channel();
        std::thread::Builder::new()
            .name("inspector read".to_owned())
            .spawn(move || {
                for l in BufReader::new(read).lines() {
                    let Ok(l) = l else { break };
                    if tx.send(parse(&l)).is_err() {
                        return;
                    }
                    wake();
                }
                let _ = tx.send(Line::Closed);
                wake();
            })?;
        Ok(Self { stream, lines })
    }

    /// Sends one line of tab-separated `fields`.
    pub fn send(&mut self, fields: &[&str]) -> std::io::Result<()> {
        let mut line = fields.join("\t");
        line.push('\n');
        self.stream.write_all(line.as_bytes())
    }

    /// The lines that arrived since the last call, in order.
    pub fn poll(&mut self) -> impl Iterator<Item = Line> + '_ {
        self.lines.try_iter()
    }

    /// Every line until the next `end` (or the connection's close), waiting for each: a
    /// multi-line answer read whole, for the tests and an agent's script.
    pub fn until_end(&mut self) -> Vec<Line> {
        let mut out = Vec::new();
        while let Ok(l) = self.lines.recv() {
            let last = matches!(l, Line::End | Line::Closed);
            out.push(l);
            if last {
                break;
            }
        }
        out
    }

    /// The next line, waiting for it; `Closed` once the connection is gone.
    pub fn recv(&mut self) -> Line {
        self.lines.recv().unwrap_or(Line::Closed)
    }
}
