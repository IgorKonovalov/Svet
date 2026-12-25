//! Parsing, validation, canonical formatting and warnings for `.rig` files.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use svet_entity::{Quat, SCALE_MAX, SCALE_MIN, SCALE_ONE};

use super::{
    Axis, DEFAULT_RATE, Line, MAX_DEGREES, Rig, RigBodyLine, RigClip, RigError, RigHide, RigKey,
    RigMaterial, RigPart, RigRemap, RigSwap, RigVariant, VoxSource, err, key_rotation,
};

/// A length token: a decimal that is a whole multiple of 1/256, as 1/256 units.
fn length(line: usize, tok: &str) -> Result<i32, RigError> {
    let bad = || err(line, format!("`{tok}` is not a length"));
    let (neg, body) = match tok.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, tok.strip_prefix('+').unwrap_or(tok)),
    };
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    if int.is_empty() && frac.is_empty()
        || !int.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(bad());
    }
    let int: i64 = if int.is_empty() {
        0
    } else {
        int.parse()
            .ok()
            .filter(|&v: &i64| v <= 1 << 20)
            .ok_or_else(|| err(line, format!("`{tok}` is out of range")))?
    };
    let frac = frac.trim_end_matches('0');
    // 1/256 has eight decimals; a ninth significant one is never a multiple of it.
    if frac.len() > 8 {
        return Err(err(line, format!("`{tok}` is not a multiple of 1/256")));
    }
    let digits: i64 = if frac.is_empty() {
        0
    } else {
        frac.parse().map_err(|_| bad())?
    };
    let scale = 10i64.pow(frac.len() as u32);
    if digits * 256 % scale != 0 {
        return Err(err(line, format!("`{tok}` is not a multiple of 1/256")));
    }
    let v = int * 256 + digits * 256 / scale;
    Ok((if neg { -v } else { v }) as i32)
}

/// A 1/256 value printed as the shortest exact decimal.
fn write_length(out: &mut String, v: i32) {
    let a = i64::from(v).abs();
    let sign = if v < 0 { "-" } else { "" };
    let (int, rem) = (a / 256, a % 256);
    if rem == 0 {
        let _ = write!(out, "{sign}{int}");
    } else {
        // rem / 256 = rem * 390625 / 10^8, exactly.
        let frac = format!("{:08}", rem * 390_625);
        let _ = write!(out, "{sign}{int}.{}", frac.trim_end_matches('0'));
    }
}

fn count<T: std::str::FromStr>(line: usize, tok: &str, what: &str) -> Result<T, RigError> {
    if !tok.bytes().all(|b| b.is_ascii_digit()) {
        return Err(err(line, format!("`{tok}` is not {what}")));
    }
    tok.parse()
        .map_err(|_| err(line, format!("`{tok}` is not {what}")))
}

fn name(line: usize, tok: &str) -> Result<String, RigError> {
    if tok.is_empty()
        || !tok
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return Err(err(
            line,
            format!("`{tok}` is not a name (letters, digits, `_`, `-`)"),
        ));
    }
    Ok(tok.to_owned())
}

/// The tokens of one statement, with the line to blame.
struct Toks<'a> {
    line: usize,
    it: std::iter::Peekable<std::str::SplitAsciiWhitespace<'a>>,
    last: &'a str,
}

impl<'a> Toks<'a> {
    fn next(&mut self, what: &str) -> Result<&'a str, RigError> {
        match self.it.next() {
            Some(t) => {
                self.last = t;
                Ok(t)
            }
            None => Err(err(
                self.line,
                format!("expected {what} after `{}`", self.last),
            )),
        }
    }

    fn peek(&mut self) -> Option<&'a str> {
        self.it.peek().copied()
    }

    fn opt(&mut self) -> Option<&'a str> {
        let t = self.it.next()?;
        self.last = t;
        Some(t)
    }

    fn lengths(&mut self, what: &str) -> Result<[i32; 3], RigError> {
        let mut v = [0; 3];
        for c in &mut v {
            *c = length(self.line, self.next(what)?)?;
        }
        Ok(v)
    }

    fn end(&mut self) -> Result<(), RigError> {
        match self.it.next() {
            None => Ok(()),
            Some(t) => Err(err(self.line, format!("unexpected `{t}`"))),
        }
    }
}

fn parse_part(t: &mut Toks<'_>) -> Result<RigPart, RigError> {
    let line = t.line;
    let part_name = name(line, t.next("a part name")?)?;
    let (mut source, mut parent, mut at, mut pivot, mut detail) = (None, None, None, None, None);
    while let Some(kw) = t.opt() {
        let dup = |seen: bool| {
            if seen {
                Err(err(line, format!("`{kw}` given twice")))
            } else {
                Ok(())
            }
        };
        match kw {
            "node" => {
                dup(source.is_some())?;
                source = Some(VoxSource::Node(name(line, t.next("a node name")?)?));
            }
            "model" => {
                dup(source.is_some())?;
                let tok = t.next("a model index")?;
                source = Some(VoxSource::Model(count(line, tok, "a model index")?));
            }
            "parent" => {
                dup(parent.is_some())?;
                parent = Some(name(line, t.next("a parent part")?)?);
            }
            "at" => {
                dup(at.is_some())?;
                at = Some(t.lengths("three lengths")?);
            }
            "pivot" => {
                dup(pivot.is_some())?;
                pivot = Some(t.lengths("three lengths")?);
            }
            "detail" => {
                dup(detail.is_some())?;
                let tok = t.next("a detail")?;
                detail = Some(match tok {
                    "1" => 1,
                    "2" => 2,
                    "4" => 4,
                    _ => return Err(err(line, format!("detail `{tok}` is not 1, 2 or 4"))),
                });
            }
            _ => return Err(err(line, format!("unknown part keyword `{kw}`"))),
        }
    }
    let source = source.ok_or_else(|| {
        err(
            line,
            format!("part `{part_name}` names neither a `node` nor a `model`"),
        )
    })?;
    let pivot = pivot.ok_or_else(|| err(line, format!("part `{part_name}` has no `pivot`")))?;
    Ok(RigPart {
        name: part_name,
        source,
        parent,
        at: at.unwrap_or_default(),
        pivot,
        detail: detail.unwrap_or(1),
        line: Line(line),
    })
}

/// A scale factor token: a multiple of 1/256 in `[0.25, 4]` (`SCALE_MIN..=SCALE_MAX`, ADR-0064).
fn scale_factor(line: usize, tok: &str) -> Result<u16, RigError> {
    let v = length(line, tok)?;
    if v < i32::from(SCALE_MIN) || v > i32::from(SCALE_MAX) {
        return Err(err(line, format!("scale `{tok}` is outside 0.25..=4")));
    }
    Ok(v as u16)
}

fn parse_key(t: &mut Toks<'_>) -> Result<RigKey, RigError> {
    let line = t.line;
    let tick = count(line, t.next("a tick")?, "a tick")?;
    let part = name(line, t.next("a part name")?)?;
    let mut rots = Vec::new();
    let mut moved = None;
    let mut scale = None;
    while let Some(kw) = t.opt() {
        match kw {
            "rot" => {
                let ax = t.next("an axis")?;
                let axis = match ax {
                    "x" => Axis::X,
                    "y" => Axis::Y,
                    "z" => Axis::Z,
                    _ => return Err(err(line, format!("`{ax}` is not an axis (x, y or z)"))),
                };
                let tok = t.next("whole degrees")?;
                let digits = tok.strip_prefix('-').unwrap_or(tok);
                if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(err(
                        line,
                        format!("`{tok}` is not a whole number of degrees"),
                    ));
                }
                let deg: i32 = tok
                    .parse()
                    .ok()
                    .filter(|d: &i32| d.abs() <= MAX_DEGREES)
                    .ok_or_else(|| err(line, format!("`{tok}` degrees is past +-{MAX_DEGREES}")))?;
                rots.push((axis, deg));
            }
            "move" => {
                if moved.is_some() {
                    return Err(err(line, "`move` given twice"));
                }
                moved = Some(t.lengths("three lengths")?);
            }
            "scale" => {
                if scale.is_some() {
                    return Err(err(line, "`scale` given twice"));
                }
                let sx = scale_factor(line, t.next("a scale factor")?)?;
                let next_is_kw = matches!(t.peek(), None | Some("rot" | "move" | "scale"));
                scale = Some(if next_is_kw {
                    [sx; 3]
                } else {
                    let sy = scale_factor(line, t.next("a scale factor")?)?;
                    let sz = scale_factor(line, t.next("a scale factor")?)?;
                    [sx, sy, sz]
                });
            }
            _ => return Err(err(line, format!("unknown key keyword `{kw}`"))),
        }
    }
    Ok(RigKey {
        tick,
        part,
        rots,
        moved: moved.unwrap_or_default(),
        scale: scale.unwrap_or([SCALE_ONE; 3]),
        line: Line(line),
    })
}

/// A length of at least zero.
fn non_negative(line: usize, tok: &str) -> Result<i32, RigError> {
    let v = length(line, tok)?;
    if v < 0 {
        return Err(err(line, format!("`{tok}` is negative")));
    }
    Ok(v)
}

/// A length of more than zero.
fn positive(line: usize, tok: &str) -> Result<i32, RigError> {
    let v = length(line, tok)?;
    if v <= 0 {
        return Err(err(line, format!("`{tok}` is not more than zero")));
    }
    Ok(v)
}

/// The rest of a `body` line: its kind, then its keywords in any order, each once.
fn parse_body(t: &mut Toks<'_>) -> Result<RigBodyLine, RigError> {
    let line = t.line;
    let kind = t.next("`ground` or `surface`")?;
    let (needs, optional): (&[&str], &str) = match kind {
        "ground" => (&["radius", "height"], "step"),
        "surface" => (&["radius"], "reach"),
        _ => {
            return Err(err(
                line,
                format!("`{kind}` is not a body; use `ground` or `surface`"),
            ));
        }
    };
    let mut got: BTreeMap<&str, i32> = BTreeMap::new();
    while let Some(kw) = t.opt() {
        if !(needs.contains(&kw) || kw == optional) || got.contains_key(kw) {
            return Err(err(line, format!("unexpected `{kw}`")));
        }
        let tok = t.next("a length")?;
        let v = if kw == optional && kind == "ground" {
            non_negative(line, tok)?
        } else {
            positive(line, tok)?
        };
        got.insert(kw, v);
    }
    if let Some(m) = needs.iter().find(|k| !got.contains_key(**k)) {
        return Err(err(line, format!("`body {kind}` needs `{m}`")));
    }
    Ok(match kind {
        "ground" => RigBodyLine::Ground {
            radius: got["radius"],
            height: got["height"],
            step: got.get("step").copied(),
            line: Line(line),
        },
        _ => RigBodyLine::Surface {
            radius: got["radius"],
            reach: got.get("reach").copied(),
            line: Line(line),
        },
    })
}

fn parse_swap(t: &mut Toks<'_>) -> Result<RigSwap, RigError> {
    let line = t.line;
    let part = name(line, t.next("a part name")?)?;
    let (mut source, mut pivot) = (None, None);
    while let Some(kw) = t.opt() {
        let dup = |seen: bool| {
            if seen {
                Err(err(line, format!("`{kw}` given twice")))
            } else {
                Ok(())
            }
        };
        match kw {
            "node" => {
                dup(source.is_some())?;
                source = Some(VoxSource::Node(name(line, t.next("a node name")?)?));
            }
            "model" => {
                dup(source.is_some())?;
                let tok = t.next("a model index")?;
                source = Some(VoxSource::Model(count(line, tok, "a model index")?));
            }
            "pivot" => {
                dup(pivot.is_some())?;
                pivot = Some(t.lengths("three lengths")?);
            }
            _ => return Err(err(line, format!("unknown swap keyword `{kw}`"))),
        }
    }
    let source = source.ok_or_else(|| {
        err(
            line,
            format!("swap `{part}` names neither a `node` nor a `model`"),
        )
    })?;
    Ok(RigSwap {
        part,
        source,
        pivot,
        line: Line(line),
    })
}

fn parse_clip(t: &mut Toks<'_>, clips: &[RigClip]) -> Result<RigClip, RigError> {
    let line = t.line;
    let clip_name = name(line, t.next("a clip name")?)?;
    if clips.iter().any(|c| c.name == clip_name) {
        return Err(err(line, format!("clip `{clip_name}` declared twice")));
    }
    let kw = t.next("`ticks`")?;
    if kw != "ticks" {
        return Err(err(line, format!("expected `ticks`, found `{kw}`")));
    }
    let tok = t.next("a length in ticks")?;
    let ticks: u32 = count(line, tok, "a length in ticks")?;
    if ticks == 0 {
        return Err(err(line, "`ticks 0`: a clip is at least one tick"));
    }
    let mut looped = false;
    let mut stride = None;
    while let Some(tok) = t.opt() {
        match tok {
            "loop" if !looped && stride.is_none() => looped = true,
            "stride" if stride.is_none() => {
                stride = Some(non_negative(line, t.next("a stride")?)?);
            }
            _ => return Err(err(line, format!("unexpected `{tok}`"))),
        }
    }
    Ok(RigClip {
        name: clip_name,
        ticks,
        looped,
        stride: stride.unwrap_or(0),
        keys: Vec::new(),
        line: Line(line),
    })
}

fn parse_variant_stmt(
    stmt: &str,
    t: &mut Toks<'_>,
    variants: &mut Vec<RigVariant>,
) -> Result<(), RigError> {
    let line = t.line;
    match stmt {
        "variant" => {
            let vname = name(line, t.next("a variant name")?)?;
            t.end()?;
            if vname == "base" {
                return Err(err(line, "variant name `base` is reserved for variant 0"));
            }
            if variants.iter().any(|v| v.name == vname) {
                return Err(err(line, format!("variant `{vname}` declared twice")));
            }
            if variants.len() >= svet_entity::MAX_VARIANTS - 1 {
                return Err(err(
                    line,
                    format!(
                        "more than {} variants in a rig",
                        svet_entity::MAX_VARIANTS - 1
                    ),
                ));
            }
            variants.push(RigVariant {
                name: vname,
                hides: Vec::new(),
                swaps: Vec::new(),
                remaps: Vec::new(),
                line: Line(line),
            });
        }
        "hide" => {
            let part = name(line, t.next("a part name")?)?;
            t.end()?;
            let Some(v) = variants.last_mut() else {
                return Err(err(line, "a `hide` before any `variant`"));
            };
            if v.hides.iter().any(|h| h.part == part) {
                return Err(err(
                    line,
                    format!("part `{part}` hidden twice in variant `{}`", v.name),
                ));
            }
            if v.swaps.iter().any(|s| s.part == part) {
                return Err(err(
                    line,
                    format!(
                        "part `{part}` both hidden and swapped in variant `{}`",
                        v.name
                    ),
                ));
            }
            v.hides.push(RigHide {
                part,
                line: Line(line),
            });
        }
        "swap" => {
            let s = parse_swap(t)?;
            let Some(v) = variants.last_mut() else {
                return Err(err(line, "a `swap` before any `variant`"));
            };
            if v.swaps.iter().any(|x| x.part == s.part) {
                return Err(err(
                    line,
                    format!("part `{}` swapped twice in variant `{}`", s.part, v.name),
                ));
            }
            if v.hides.iter().any(|h| h.part == s.part) {
                return Err(err(
                    line,
                    format!(
                        "part `{}` both hidden and swapped in variant `{}`",
                        s.part, v.name
                    ),
                ));
            }
            v.swaps.push(s);
        }
        "remap" => {
            let from = name(line, t.next("a source material name")?)?;
            let to = name(line, t.next("a target material name")?)?;
            t.end()?;
            let Some(v) = variants.last_mut() else {
                return Err(err(line, "a `remap` before any `variant`"));
            };
            if from == to {
                return Err(err(
                    line,
                    format!(
                        "material `{from}` remapped to itself in variant `{}`",
                        v.name
                    ),
                ));
            }
            if v.remaps.iter().any(|r| r.from == from) {
                return Err(err(
                    line,
                    format!("material `{from}` remapped twice in variant `{}`", v.name),
                ));
            }
            v.remaps.push(RigRemap {
                from,
                to,
                line: Line(line),
            });
        }
        _ => unreachable!(),
    }
    Ok(())
}

impl Rig {
    /// Parses a rig. Every error carries its line and quotes the token. Names are checked:
    /// a `key`'s part, a `part`'s parent and a variant's `hide`/`swap` parts must be parts of
    /// the file, the parents must not form a cycle, names and material indices are unique, a
    /// key lies inside its clip and one part's keys in a clip rise in tick.
    pub fn parse(text: &str) -> Result<Self, RigError> {
        let mut vox = None;
        let mut rate = None;
        let mut materials: Vec<RigMaterial> = Vec::new();
        let mut parts: Vec<RigPart> = Vec::new();
        let mut variants: Vec<RigVariant> = Vec::new();
        let mut clips: Vec<RigClip> = Vec::new();
        let mut body: Option<RigBodyLine> = None;
        for (i, raw) in text.lines().enumerate() {
            let line = i + 1;
            let code = raw.split_once('#').map_or(raw, |(b, _)| b);
            let mut t = Toks {
                line,
                it: code.split_ascii_whitespace().peekable(),
                last: "",
            };
            let Some(stmt) = t.opt() else { continue };
            match stmt {
                "vox" => {
                    if vox.is_some() {
                        return Err(err(line, "`vox` given twice"));
                    }
                    vox = Some(t.next("a path")?.to_owned());
                }
                "rate" => {
                    if rate.is_some() {
                        return Err(err(line, "`rate` given twice"));
                    }
                    let tok = t.next("ticks per second")?;
                    let r: u32 = count(line, tok, "ticks per second")?;
                    if r == 0 {
                        return Err(err(line, "`rate` 0: a rate is at least 1"));
                    }
                    rate = Some(r);
                }
                "material" => {
                    let tok = t.next("a palette index")?;
                    let index: u8 = count(line, tok, "a palette index from 1 to 255")?;
                    if index == 0 {
                        return Err(err(line, "palette index `0` is empty; use 1 to 255"));
                    }
                    if materials.iter().any(|m| m.index == index) {
                        return Err(err(line, format!("palette index `{index}` mapped twice")));
                    }
                    let name = name(line, t.next("a material name")?)?;
                    materials.push(RigMaterial {
                        index,
                        name,
                        line: Line(line),
                    });
                }
                "part" => {
                    let p = parse_part(&mut t)?;
                    if parts.iter().any(|q| q.name == p.name) {
                        return Err(err(line, format!("part `{}` declared twice", p.name)));
                    }
                    if parts.len() >= svet_entity::MAX_PARTS {
                        return Err(err(
                            line,
                            format!("more than {} parts in a rig", svet_entity::MAX_PARTS),
                        ));
                    }
                    parts.push(p);
                    continue;
                }
                "clip" => {
                    clips.push(parse_clip(&mut t, &clips)?);
                    continue;
                }
                "variant" | "hide" | "swap" | "remap" => {
                    parse_variant_stmt(stmt, &mut t, &mut variants)?;
                    continue;
                }
                "body" => {
                    if body.is_some() {
                        return Err(err(line, "`body` given twice"));
                    }
                    body = Some(parse_body(&mut t)?);
                }
                "key" => {
                    let k = parse_key(&mut t)?;
                    let Some(clip) = clips.last_mut() else {
                        return Err(err(line, "a `key` before any `clip`"));
                    };
                    if k.tick > clip.ticks {
                        return Err(err(
                            line,
                            format!(
                                "key tick `{}` is past clip `{}`'s {} ticks",
                                k.tick, clip.name, clip.ticks
                            ),
                        ));
                    }
                    if let Some(prev) = clip.keys.iter().rev().find(|p| p.part == k.part)
                        && prev.tick >= k.tick
                    {
                        return Err(err(
                            line,
                            format!(
                                "key tick `{}` for part `{}` is not after its key at tick {}",
                                k.tick, k.part, prev.tick
                            ),
                        ));
                    }
                    clip.keys.push(k);
                    continue;
                }
                _ => return Err(err(line, format!("unknown statement `{stmt}`"))),
            }
            t.end()?;
        }
        let vox = vox.ok_or_else(|| RigError {
            line: None,
            message: "no `vox` line".into(),
        })?;
        let rig = Self {
            vox,
            rate: rate.unwrap_or(DEFAULT_RATE),
            materials,
            parts,
            body,
            variants,
            clips,
        };
        rig.check_names()?;
        Ok(rig)
    }

    pub(super) fn part_index(&self, name: &str) -> Option<usize> {
        self.parts.iter().position(|p| p.name == name)
    }

    pub(super) fn check_names(&self) -> Result<(), RigError> {
        for p in &self.parts {
            if let Some(parent) = &p.parent
                && self.part_index(parent).is_none()
            {
                return Err(err(p.line.0, format!("unknown parent part `{parent}`")));
            }
        }
        // Walk up from each part; coming back to it is a cycle, blamed on the member declared
        // last (the line that closed it).
        for p in &self.parts {
            let mut members = vec![p];
            let mut at = p;
            while let Some(parent) = &at.parent {
                if *parent == p.name {
                    let last = members
                        .iter()
                        .max_by_key(|m| m.line.0)
                        .expect("a member at least");
                    let parent = last.parent.as_deref().unwrap_or_default();
                    return Err(err(
                        last.line.0,
                        format!(
                            "parent `{parent}` of part `{}` closes a parent cycle",
                            last.name
                        ),
                    ));
                }
                if members.len() > self.parts.len() {
                    break;
                }
                at = &self.parts[self.part_index(parent).expect("checked above")];
                members.push(at);
            }
        }
        for v in &self.variants {
            for h in &v.hides {
                if self.part_index(&h.part).is_none() {
                    return Err(err(h.line.0, format!("unknown part `{}`", h.part)));
                }
            }
            for s in &v.swaps {
                if self.part_index(&s.part).is_none() {
                    return Err(err(s.line.0, format!("unknown part `{}`", s.part)));
                }
            }
        }
        for c in &self.clips {
            for k in &c.keys {
                if self.part_index(&k.part).is_none() {
                    return Err(err(k.line.0, format!("unknown part `{}`", k.part)));
                }
            }
        }
        Ok(())
    }

    /// The rig in a canonical form: `vox`, `rate`, the materials, the parts, the body, then each clip
    /// and its keys, single spaces, lengths as the shortest exact decimal. Comments and
    /// alignment are not kept; [`Rig::parse`] reads it back to an equal rig.
    pub fn write(&self) -> String {
        let mut o = String::new();
        let _ = writeln!(o, "vox {}", self.vox);
        let _ = writeln!(o, "rate {}", self.rate);
        for m in &self.materials {
            let _ = writeln!(o, "material {} {}", m.index, m.name);
        }
        let triple = |o: &mut String, kw: &str, v: [i32; 3]| {
            let _ = write!(o, " {kw}");
            for c in v {
                o.push(' ');
                write_length(o, c);
            }
        };
        for p in &self.parts {
            let _ = write!(o, "part {}", p.name);
            match &p.source {
                VoxSource::Node(n) => {
                    let _ = write!(o, " node {n}");
                }
                VoxSource::Model(i) => {
                    let _ = write!(o, " model {i}");
                }
            }
            if let Some(parent) = &p.parent {
                let _ = write!(o, " parent {parent}");
            }
            if p.at != [0; 3] {
                triple(&mut o, "at", p.at);
            }
            triple(&mut o, "pivot", p.pivot);
            let _ = writeln!(o, " detail {}", p.detail);
        }
        let one = |o: &mut String, kw: &str, v: i32| {
            let _ = write!(o, " {kw} ");
            write_length(o, v);
        };
        match &self.body {
            None => {}
            Some(RigBodyLine::Ground {
                radius,
                height,
                step,
                ..
            }) => {
                o.push_str("body ground");
                one(&mut o, "radius", *radius);
                one(&mut o, "height", *height);
                if let Some(s) = step {
                    one(&mut o, "step", *s);
                }
                o.push('\n');
            }
            Some(RigBodyLine::Surface { radius, reach, .. }) => {
                o.push_str("body surface");
                one(&mut o, "radius", *radius);
                if let Some(r) = reach {
                    one(&mut o, "reach", *r);
                }
                o.push('\n');
            }
        }
        for v in &self.variants {
            let _ = writeln!(o, "variant {}", v.name);
            for h in &v.hides {
                let _ = writeln!(o, "hide {}", h.part);
            }
            for s in &v.swaps {
                let _ = write!(o, "swap {}", s.part);
                match &s.source {
                    VoxSource::Node(n) => {
                        let _ = write!(o, " node {n}");
                    }
                    VoxSource::Model(i) => {
                        let _ = write!(o, " model {i}");
                    }
                }
                if let Some(pivot) = s.pivot {
                    triple(&mut o, "pivot", pivot);
                }
                o.push('\n');
            }
            for r in &v.remaps {
                let _ = writeln!(o, "remap {} {}", r.from, r.to);
            }
        }
        for c in &self.clips {
            let _ = write!(o, "clip {} ticks {}", c.name, c.ticks);
            if c.looped {
                o.push_str(" loop");
            }
            if c.stride != 0 {
                one(&mut o, "stride", c.stride);
            }
            o.push('\n');
            for k in &c.keys {
                let _ = write!(o, "key {} {}", k.tick, k.part);
                for (axis, deg) in &k.rots {
                    let _ = write!(o, " rot {} {deg}", axis.name());
                }
                if k.moved != [0; 3] {
                    triple(&mut o, "move", k.moved);
                }
                if k.scale != [SCALE_ONE; 3] {
                    if k.scale[0] == k.scale[1] && k.scale[1] == k.scale[2] {
                        one(&mut o, "scale", i32::from(k.scale[0]));
                    } else {
                        triple(&mut o, "scale", k.scale.map(i32::from));
                    }
                }
                o.push('\n');
            }
        }
        o
    }

    /// Notes on a parsed rig that are not errors: a key pair on one part more than 90
    /// degrees apart, where the blend turns noticeably unevenly between them.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        for c in &self.clips {
            let mut last: BTreeMap<&str, (u32, Quat)> = BTreeMap::new();
            for k in &c.keys {
                let q = key_rotation(&k.rots);
                if let Some(&(tick, prev)) = last.get(k.part.as_str()) {
                    // The turn between two rotations exceeds 90 degrees when
                    // |dot| < cos 45 degrees, that is 2 dot^2 < 1 in Q14 squared.
                    let dot: i64 = (0..4)
                        .map(|i| i64::from(prev.0[i]) * i64::from(q.0[i]))
                        .sum();
                    let one = 1i128 << 28;
                    if 2 * i128::from(dot) * i128::from(dot) < one * one {
                        out.push(format!(
                            "clip `{}`, part `{}`: the keys at ticks {tick} and {} are more \
                             than 90 degrees apart; the blend turns unevenly between them",
                            c.name, k.part, k.tick
                        ));
                    }
                }
                last.insert(&k.part, (k.tick, q));
            }
        }
        out
    }
}
