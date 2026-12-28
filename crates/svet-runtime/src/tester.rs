//! Shared tester launcher metadata and minimal JSON reader/writer (ADR-0054): scene and path
//! mode descriptors, build commit constant, string escaper, and the std-only JSON parser used
//! by `svet-tester` and `flythrough` without linking `flythrough` into the launcher.

use std::fmt::Write as _;

/// The commit the binary was built from: `SVET_COMMIT` at build time, `"unknown"` without it.
pub const COMMIT: &str = match option_env!("SVET_COMMIT") {
    Some(c) => c,
    None => "unknown",
};

/// The scene a camera path flies through, and the fly-through CLI flags that build it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// The streamed cave (`--source cave`, the default).
    Cave,
    /// The showcase hall (`--source showcase`).
    Showcase,
    /// The castle in the streamed cave's hall (`--castle`).
    Castle,
    /// The crusader fortress on the outdoor hills at golden sunset (`--source outdoor --castle
    /// --time 16:45`), with the hills' default sparse trees around it.
    CastleSun,
    /// The outdoor hills with sparse trees, under a fixed low southern sun (`--source outdoor
    /// --spawn outside --trees sparse --sun 10,180`).
    Outdoor,
    /// The grown woods by biome over the outdoor hills (`--source outdoor --spawn edge --trees
    /// sparse --woods biomes --sun 35,215`).
    Woods,
    /// The ruins demo world, planted and overgrown, at golden sunset (`--source ruins --time
    /// 16:45`).
    Ruins,
    /// Pre-April-2019 `5 cm` Notre-Dame de Paris and Ile de la Cite (`--source notre-dame`).
    NotreDame,
}

impl Scene {
    /// Every built-in scene in canonical order.
    pub const ALL: [Self; 8] = [
        Self::Cave,
        Self::Showcase,
        Self::Castle,
        Self::CastleSun,
        Self::Outdoor,
        Self::Woods,
        Self::Ruins,
        Self::NotreDame,
    ];

    /// The scenes the tester launcher offers in its menu order.
    pub const TESTER: [Self; 8] = Self::ALL;

    /// Canonical CLI name of this scene (also its primary `--path` name).
    pub fn name(self) -> &'static str {
        match self {
            Self::Cave => "cave",
            Self::Showcase => "showcase",
            Self::Castle => "castle",
            Self::CastleSun => "castle-sun",
            Self::Outdoor => "outdoor",
            Self::Woods => "woods",
            Self::Ruins => "ruins",
            Self::NotreDame => "notre-dame",
        }
    }

    /// Parses a scene by its canonical [`Self::name`].
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The fly-through CLI flags that construct this scene.
    pub fn flags(self) -> &'static [&'static str] {
        match self {
            Self::Cave => &["--source", "cave"],
            Self::Showcase => &["--source", "showcase"],
            Self::Castle => &["--castle"],
            Self::CastleSun => &["--source", "outdoor", "--castle", "--time", "16:45"],
            Self::Outdoor => &[
                "--source", "outdoor", "--spawn", "outside", "--trees", "sparse", "--sun", "10,180",
            ],
            Self::Woods => &[
                "--source", "outdoor", "--spawn", "edge", "--trees", "sparse", "--woods", "biomes",
                "--sun", "35,215",
            ],
            Self::Ruins => &["--source", "ruins", "--time", "16:45"],
            Self::NotreDame => &["--source", "notre-dame"],
        }
    }
}

/// How a camera path plays (`--path-mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathMode {
    /// Once by wall time, then exit.
    Bench,
    /// Looping until the tester takes the camera.
    Tour,
}

impl PathMode {
    /// Canonical CLI name (`"bench"` or `"tour"`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Bench => "bench",
            Self::Tour => "tour",
        }
    }

    /// Parses a mode by its canonical [`Self::name`].
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Bench, Self::Tour]
            .into_iter()
            .find(|m| m.name() == name)
    }

    /// Additional fly-through CLI flags for this mode (`--lamp off` for benchmarks, none for
    /// tours).
    pub fn flags(self) -> &'static [&'static str] {
        match self {
            Self::Bench => &["--lamp", "off"],
            Self::Tour => &[],
        }
    }
}

/// Appends `s` to `out` as a JSON string, quoted, with `"`, `\` and control characters escaped.
pub fn write_json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Minimal std-only JSON reader for `run.json` and `system.json` (objects, arrays, strings with
/// standard escapes plus `\uXXXX`, numbers, booleans and `null`).
pub mod json {
    /// A parsed JSON value; an object keeps its fields in insertion order.
    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        /// JSON `null`.
        Null,
        /// JSON `true` or `false`.
        Bool(bool),
        /// JSON number parsed as `f64`.
        Num(f64),
        /// Decoded JSON string.
        Str(String),
        /// JSON array of values.
        Arr(Vec<Value>),
        /// JSON object preserving field order.
        Obj(Vec<(String, Value)>),
    }

    impl Value {
        /// Looks up field `key` on a JSON object.
        pub fn get(&self, key: &str) -> Option<&Value> {
            match self {
                Value::Obj(f) => f.iter().find(|(k, _)| k == key).map(|(_, v)| v),
                _ => None,
            }
        }

        /// Returns the numeric value if this is [`Value::Num`].
        pub fn as_f64(&self) -> Option<f64> {
            match self {
                Value::Num(n) => Some(*n),
                _ => None,
            }
        }

        /// Returns the string slice if this is [`Value::Str`].
        pub fn as_str(&self) -> Option<&str> {
            match self {
                Value::Str(s) => Some(s),
                _ => None,
            }
        }

        /// Returns the element slice if this is [`Value::Arr`].
        pub fn as_array(&self) -> Option<&[Value]> {
            match self {
                Value::Arr(a) => Some(a),
                _ => None,
            }
        }
    }

    /// Parses one JSON value filling all of `s` apart from ASCII whitespace.
    ///
    /// # Errors
    /// Returns a human-readable syntax error when `s` is not valid JSON.
    pub fn parse(s: &str) -> Result<Value, String> {
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        let v = p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(v)
    }

    struct Parser<'a> {
        b: &'a [u8],
        i: usize,
    }

    impl Parser<'_> {
        fn ws(&mut self) {
            while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
        }

        fn peek(&mut self) -> Option<u8> {
            self.ws();
            self.b.get(self.i).copied()
        }

        fn expect(&mut self, c: u8) -> Result<(), String> {
            if self.peek() == Some(c) {
                self.i += 1;
                Ok(())
            } else {
                Err(format!("expected {:?} at {}", c as char, self.i))
            }
        }

        fn word(&mut self, w: &str, v: Value) -> Result<Value, String> {
            if self.b[self.i..].starts_with(w.as_bytes()) {
                self.i += w.len();
                Ok(v)
            } else {
                Err(format!("bad literal at {}", self.i))
            }
        }

        fn value(&mut self) -> Result<Value, String> {
            match self.peek() {
                Some(b'{') => {
                    self.i += 1;
                    let mut fields = Vec::new();
                    if self.peek() == Some(b'}') {
                        self.i += 1;
                        return Ok(Value::Obj(fields));
                    }
                    loop {
                        let k = self.string()?;
                        self.expect(b':')?;
                        fields.push((k, self.value()?));
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            Some(b'}') => {
                                self.i += 1;
                                return Ok(Value::Obj(fields));
                            }
                            _ => return Err(format!("expected , or }} at {}", self.i)),
                        }
                    }
                }
                Some(b'[') => {
                    self.i += 1;
                    let mut items = Vec::new();
                    if self.peek() == Some(b']') {
                        self.i += 1;
                        return Ok(Value::Arr(items));
                    }
                    loop {
                        items.push(self.value()?);
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            Some(b']') => {
                                self.i += 1;
                                return Ok(Value::Arr(items));
                            }
                            _ => return Err(format!("expected , or ] at {}", self.i)),
                        }
                    }
                }
                Some(b'"') => Ok(Value::Str(self.string()?)),
                Some(b't') => self.word("true", Value::Bool(true)),
                Some(b'f') => self.word("false", Value::Bool(false)),
                Some(b'n') => self.word("null", Value::Null),
                Some(c) if c == b'-' || c.is_ascii_digit() => {
                    let from = self.i;
                    while self.i < self.b.len()
                        && matches!(
                            self.b[self.i],
                            b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                        )
                    {
                        self.i += 1;
                    }
                    let text =
                        std::str::from_utf8(&self.b[from..self.i]).map_err(|e| e.to_string())?;
                    text.parse()
                        .map(Value::Num)
                        .map_err(|e| format!("number {text:?}: {e}"))
                }
                _ => Err(format!("unexpected byte at {}", self.i)),
            }
        }

        fn string(&mut self) -> Result<String, String> {
            self.expect(b'"')?;
            let mut out: Vec<u8> = Vec::new();
            loop {
                let Some(&c) = self.b.get(self.i) else {
                    return Err("unterminated string".to_owned());
                };
                self.i += 1;
                match c {
                    b'"' => break,
                    b'\\' => {
                        let Some(&e) = self.b.get(self.i) else {
                            return Err("unterminated escape".to_owned());
                        };
                        self.i += 1;
                        match e {
                            b'"' => out.push(b'"'),
                            b'\\' => out.push(b'\\'),
                            b'/' => out.push(b'/'),
                            b'n' => out.push(b'\n'),
                            b'r' => out.push(b'\r'),
                            b't' => out.push(b'\t'),
                            b'b' => out.push(8),
                            b'f' => out.push(12),
                            b'u' => {
                                let hex = self
                                    .b
                                    .get(self.i..self.i + 4)
                                    .and_then(|h| std::str::from_utf8(h).ok())
                                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                                    .ok_or("bad \\u escape")?;
                                self.i += 4;
                                let ch = char::from_u32(hex).unwrap_or('\u{fffd}');
                                let mut buf = [0; 4];
                                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                            }
                            _ => return Err(format!("bad escape at {}", self.i)),
                        }
                    }
                    c => out.push(c),
                }
            }
            String::from_utf8(out).map_err(|e| e.to_string())
        }
    }
}
