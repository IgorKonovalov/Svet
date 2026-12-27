//! The line protocol's replies (ADR-0093, kept by ADR-0115) parsed into a [`Line`]. It names no
//! entry, group or page: those arrive in the lines.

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
    /// Pipe-separated enum choices from the optional 9th `entry` field (Plan 0169 Phase 4);
    /// empty when omitted or for non-choice entries.
    pub choices: Vec<String>,
    /// Optional trailing metadata from the 10th `entry` field (metric `[metres]` and `[source]`
    /// layer tags, ADR-0058); empty when omitted.
    pub meta: String,
}

/// One `node` row of `scene`: a thing of the run and the groups of `tree` that are its
/// settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeRow {
    pub id: String,
    /// The parent's id; `None` for the root.
    pub parent: Option<String>,
    pub kind: String,
    pub label: String,
    pub groups: Vec<String>,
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

/// One `slot` line of a `belt` answer (Plan 0198 Phase 4):
/// `slot\t<1..9>\t<item_id|none>\t<label>\t<kind>\t<tile_id|none>\t<armed|holstered>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotRow {
    pub slot: u32,
    pub item_id: Option<String>,
    pub label: String,
    pub kind: String,
    pub tile_id: Option<u32>,
    pub armed: bool,
}

/// One `specimen` catalog row (`specimen\t<id>\t<category>\t<label>`, Plan 0199 Phase 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecimenRow {
    pub id: String,
    pub category: String,
    pub label: String,
}

/// Control type of one `knob` row (`int` slider or `enum` selector).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KnobKind {
    Int { min: i32, max: i32 },
    Enum(Vec<String>),
}

/// One typed `knob` row (`knob\t<key>\t<int|enum>\t<val>\t<range_or_choices>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnobRow {
    pub key: String,
    pub value: String,
    pub kind: KnobKind,
}

/// One `stat` row (`stat\t<key>\t<val>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatRow {
    pub key: String,
    pub value: String,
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
    Node(NodeRow),
    /// `file KIND PATH`: a file the run takes, or a camera path by name.
    File {
        kind: String,
        path: String,
    },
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
    /// `slot N ITEM LABEL KIND TILE STATE`.
    Slot(SlotRow),
    /// `specimen ID CATEGORY LABEL`.
    Specimen(SpecimenRow),
    /// `knob KEY KIND VAL RANGE_OR_CHOICES`.
    Knob(KnobRow),
    /// `stat KEY VAL`.
    Stat(StatRow),
    /// The end of a multi-line answer.
    End,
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
        "entry" if (8..=10).contains(&f.len()) => {
            let kind = match f[3] {
                "flip" => Kind::Flip,
                "number" => Kind::Number,
                "action" => Kind::Action,
                _ => return other(),
            };
            let choices = f
                .get(8)
                .copied()
                .filter(|c| !c.is_empty() && *c != "-")
                .map(|c| {
                    c.split('|')
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let meta = f.get(9).copied().map(dash).unwrap_or_default();
            Line::Entry(EntryRow {
                group: f[1].to_owned(),
                label: f[2].to_owned(),
                kind,
                words: dash(f[4]),
                keys: dash(f[5]),
                range: dash(f[6]),
                needs: Some(dash(f[7])).filter(|n| !n.is_empty()),
                choices,
                meta,
            })
        }
        "node" if f.len() == 6 => Line::Node(NodeRow {
            id: f[1].to_owned(),
            parent: Some(dash(f[2])).filter(|p| !p.is_empty()),
            kind: f[3].to_owned(),
            label: dash(f[4]),
            groups: f[5]
                .split(',')
                .filter(|g| !g.is_empty() && *g != "-")
                .map(str::to_owned)
                .collect(),
        }),
        "file" if f.len() == 3 => Line::File {
            kind: f[1].to_owned(),
            path: f[2].to_owned(),
        },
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
        "slot" if f.len() == 7 => match f[1].parse::<u32>() {
            Ok(slot) if (1..=9).contains(&slot) => Line::Slot(SlotRow {
                slot,
                item_id: (f[2] != "none" && f[2] != "-").then(|| f[2].to_owned()),
                label: dash(f[3]),
                kind: dash(f[4]),
                tile_id: f[5].parse::<u32>().ok(),
                armed: f[6] == "armed",
            }),
            _ => other(),
        },
        "specimen" if f.len() == 4 => Line::Specimen(SpecimenRow {
            id: f[1].to_owned(),
            category: f[2].to_owned(),
            label: dash(f[3]),
        }),
        "knob" if f.len() == 5 => match f[2] {
            "int" => match f[4].split_once("..") {
                Some((lo, hi)) => match (lo.parse::<i32>(), hi.parse::<i32>()) {
                    (Ok(min), Ok(max)) => Line::Knob(KnobRow {
                        key: f[1].to_owned(),
                        value: f[3].to_owned(),
                        kind: KnobKind::Int { min, max },
                    }),
                    _ => other(),
                },
                None => other(),
            },
            "enum" => Line::Knob(KnobRow {
                key: f[1].to_owned(),
                value: f[3].to_owned(),
                kind: KnobKind::Enum(
                    f[4].split('|')
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect(),
                ),
            }),
            _ => other(),
        },
        "stat" if f.len() == 3 => Line::Stat(StatRow {
            key: f[1].to_owned(),
            value: f[2].to_owned(),
        }),
        "end" => Line::End,
        _ => other(),
    }
}
