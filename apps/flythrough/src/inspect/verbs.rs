//! The verbs that move an entry, each the menu's own move on it: `flip` (`Enter` on a switch
//! or a cycle), `step` (an arrow on a number), `act` (`Enter` on an action) and `set` (those
//! moves repeated until the entry reads the words asked for).

use super::session::{MenuHost, err};
use super::tree::{field, find, kind, nearest};
use crate::hud::menu::{Activated, Entry, EntryKind};
use crate::toggles::Act;

/// The most moves `set` makes in one direction before it gives up: past any cycle's length
/// and any number's steps across its range.
pub const SET_MOVES: usize = 4096;

/// The entry labelled `label`, or the error line naming the nearest.
pub(super) fn entry_at(label: Option<&str>) -> Result<Entry, String> {
    let label = match label {
        Some("entity: into the world") => "entity into the world",
        Some(label) => label,
        None => return Err(err(2, "needs an entry's label")),
    };
    find(label).ok_or_else(|| {
        err(
            2,
            format!(
                "no entry \"{label}\"; nearest: {}",
                nearest(label).join(", ")
            ),
        )
    })
}

/// The entry at `label` when the run can act on it, else the error line.
fn ready(label: Option<&str>, host: &dyn MenuHost) -> Result<Entry, String> {
    let e = entry_at(label)?;
    e.available(host.modes(), &host.view())
        .map_err(|why| err(2, format!("{}: {why}", e.label)))?;
    Ok(e)
}

fn words(e: &Entry, host: &dyn MenuHost) -> String {
    e.words(host.modes(), &host.view())
}

/// The entry's words in the reply and the notice: `ok LABEL WORDS`, the words shown.
fn done(e: &Entry, host: &mut dyn MenuHost, extra: &[&str]) -> String {
    let w = words(e, host);
    let mut reply = format!("ok\t{}\t{}", e.label, field(&w));
    for x in extra {
        reply.push('\t');
        reply.push_str(x);
    }
    host.show(e.label, w);
    reply
}

/// A switch or a cycle: the toggle `flip` moves.
fn flipped(e: &Entry) -> Option<&'static crate::toggles::Toggle> {
    match e.kind {
        EntryKind::Toggle(t) if t.number.is_none() => Some(t),
        _ => None,
    }
}

/// The move one step `d` (1 or -1) on a number makes.
fn step_of(e: &Entry, d: i32) -> Activated {
    match e.kind {
        EntryKind::Toggle(t) => Activated::Step(t, d),
        EntryKind::Action(a) => Activated::Action(a.act.signed(d)),
    }
}

/// `flip LABEL`: the menu's `Enter` on a switch or a cycle.
pub(super) fn flip(label: Option<&str>, host: &mut dyn MenuHost) -> String {
    let e = match entry_at(label) {
        Ok(e) => e,
        Err(line) => return line,
    };
    let Some(t) = flipped(&e) else {
        return err(1, format!("{}, not flip", kind(&e)));
    };
    if let Err(line) = ready(label, host) {
        return line;
    }
    host.activate(Activated::Toggle(t));
    done(&e, host, &[])
}

/// `step LABEL +1|-1`: one arrow on a number: `ok LABEL WORDS RANGE`, and `held` after them
/// when the step met the range's end and the words did not move.
pub(super) fn step(label: Option<&str>, dir: Option<&str>, host: &mut dyn MenuHost) -> String {
    let e = match entry_at(label) {
        Ok(e) => e,
        Err(line) => return line,
    };
    if !e.is_number() {
        return err(1, format!("{}, not step", kind(&e)));
    }
    let d = match dir {
        Some("+1" | "1" | "+") => 1,
        Some("-1" | "-") => -1,
        Some(x) => return err(3, format!("\"{x}\" is no step; +1 or -1")),
        None => return err(3, "step needs +1 or -1"),
    };
    if let Err(line) = ready(label, host) {
        return line;
    }
    let before = words(&e, host);
    host.activate(step_of(&e, d));
    let range = e.range(host.modes(), &host.view()).unwrap_or_default();
    let held = words(&e, host) == before;
    let range = field(&range);
    let extra: &[&str] = if held { &[&range, "held"] } else { &[&range] };
    done(&e, host, extra)
}

/// `act LABEL`: the menu's `Enter` on an action that is no number.
pub(super) fn act(label: Option<&str>, host: &mut dyn MenuHost) -> String {
    let e = match entry_at(label) {
        Ok(e) => e,
        Err(line) => return line,
    };
    let a = match e.kind {
        EntryKind::Action(a) if a.range.is_none() => a,
        _ => return err(1, format!("{}, not act", kind(&e))),
    };
    if let Err(line) = ready(label, host) {
        return line;
    }
    let before = host.notice().map(str::to_owned);
    host.activate(Activated::Action(a.act));
    if a.mode.is_some() {
        done(&e, host, &[])
    } else {
        // The action's own line (`profiler: dump written to ...`) stays the notice; an action
        // that says nothing shows its label.
        if host.notice() == before.as_deref() {
            host.show(e.label, e.label.to_owned());
        }
        format!("ok\t{}", e.label)
    }
}

/// Whether `e` reads `want` now: its words, its words without its label (or leading `:`), its
/// mode, or for a number its value without the unit.
fn reads(e: &Entry, want: &str, host: &dyn MenuHost) -> bool {
    let (m, v) = (host.modes(), host.view());
    let number = e.number_words(m, &v);
    let trimmed = number
        .strip_prefix(':')
        .map_or(number.as_str(), str::trim_start);
    e.words(m, &v) == want
        || number == want
        || trimmed == want
        || e.value(m, &v).as_deref() == Some(want)
        || (e.is_number() && trimmed.split_whitespace().next() == Some(want))
}

/// `set LABEL WORDS`: a switch or a cycle flipped, or a number stepped, until it reads
/// `WORDS` (a number's words without its unit, `0.7` of `0.7 m`, read too); else back where it was and `err 3` with the cycle's states or the range.
pub(super) fn set(label: Option<&str>, want: Option<&str>, host: &mut dyn MenuHost) -> String {
    let e = match ready(label, host) {
        Ok(e) => e,
        Err(line) => return line,
    };
    let Some(want) = want else {
        return err(3, "set needs the words to reach");
    };
    let is_picker = matches!(
        e.kind,
        EntryKind::Action(a)
            if matches!(
                a.act,
                Act::Picker
                    | Act::StructurePicker
                    | Act::LightPicker
                    | Act::MediaPicker
                    | Act::ClipSelect
                    | Act::VariantSelect
            )
    );
    if e.label == "time"
        && let Ok(mins) = crate::daylight::parse_time(want.trim())
        && host.set_time_minutes(mins)
    {
        return done(&e, host, &[]);
    }
    if !is_picker && reads(&e, want, host) {
        return done(&e, host, &[]);
    }
    if let Some(t) = flipped(&e) {
        return set_cycle(&e, t, want, host);
    }
    if e.is_number() {
        return set_number(&e, want, host);
    }
    if let EntryKind::Action(a) = e.kind {
        if a.act == Act::Profile {
            return set_profile(&e, want, host);
        }
        if a.act == Act::NextSource {
            return match host.open_source(want) {
                Ok(()) => format!("ok\t{}\tsource {}", e.label, field(want)),
                Err(why) => err(3, why),
            };
        }
        if a.act == Act::Picker {
            return set_entity(&e, want, host);
        }
        if a.act == Act::StructurePicker {
            return set_structure(&e, want, host);
        }
        if a.act == Act::LightPicker {
            return set_light_place(&e, want, host);
        }
        if a.act == Act::MediaPicker {
            return set_media_place(&e, want, host);
        }
        if a.act == Act::ClipSelect {
            return set_clip(&e, want, host);
        }
        if a.act == Act::VariantSelect {
            return set_variant(&e, want, host);
        }
    }
    err(1, format!("{}, not set", kind(&e)))
}

fn set_entity(e: &Entry, want: &str, host: &mut dyn MenuHost) -> String {
    if want.eq_ignore_ascii_case("none") || want.eq_ignore_ascii_case("off") {
        host.clear_placement();
        host.show(e.label, "placement off".to_owned());
        return format!("ok\t{}\tnone", e.label);
    }
    let found = host
        .modes()
        .walkers
        .library
        .entries
        .iter()
        .position(|entry| entry.name == want);
    let Some(index) = found else {
        let names: Vec<&str> = host
            .modes()
            .walkers
            .library
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        return err(
            3,
            format!("no entity \"{want}\"; available: {}", names.join(", ")),
        );
    };
    host.activate(Activated::Choose {
        item: crate::entities::belt::Item::Entity(index),
    });
    let name = host
        .modes()
        .walkers
        .library
        .entries
        .get(index)
        .map_or(want, |entry| entry.name.as_str())
        .to_owned();
    host.show(e.label, format!("entity: {name}"));
    format!("ok\t{}\t{}", e.label, field(&name))
}

fn set_structure(e: &Entry, want: &str, host: &mut dyn MenuHost) -> String {
    if want.eq_ignore_ascii_case("none") || want.eq_ignore_ascii_case("off") {
        host.clear_placement();
        host.show(e.label, "placement off".to_owned());
        return format!("ok\t{}\tnone", e.label);
    }
    let found = host
        .modes()
        .structures
        .entries
        .iter()
        .position(|entry| entry.name == want);
    let Some(index) = found else {
        let names: Vec<&str> = host
            .modes()
            .structures
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        return err(
            3,
            format!("no structure \"{want}\"; available: {}", names.join(", ")),
        );
    };
    host.activate(Activated::Choose {
        item: crate::entities::belt::Item::Structure(index),
    });
    let name = host
        .modes()
        .structures
        .entries
        .get(index)
        .map_or(want, |entry| entry.name.as_str())
        .to_owned();
    host.show(e.label, format!("structure: {name}"));
    format!("ok\t{}\t{}", e.label, field(&name))
}

fn set_light_place(e: &Entry, want: &str, host: &mut dyn MenuHost) -> String {
    if want.eq_ignore_ascii_case("none") || want.eq_ignore_ascii_case("off") {
        host.set_light_place(None);
        host.show(e.label, "light placement off".to_owned());
        return format!("ok\t{}\tnone", e.label);
    }
    let Some(kind) = crate::lights::LightPlaceKind::parse(want) else {
        return err(
            3,
            format!(
                "no light kind \"{want}\"; available: none, {}, {}",
                crate::lights::LightPlaceKind::Analytic.name(),
                crate::lights::LightPlaceKind::VoxelLamp.name()
            ),
        );
    };
    host.set_light_place(Some(kind));
    host.show(e.label, format!("place light: {}", kind.name()));
    format!("ok\t{}\t{}", e.label, field(kind.name()))
}

fn set_media_place(e: &Entry, want: &str, host: &mut dyn MenuHost) -> String {
    if want.eq_ignore_ascii_case("none") || want.eq_ignore_ascii_case("off") {
        host.set_media_place(None);
        host.show(e.label, "media placement off".to_owned());
        return format!("ok\t{}\tnone", e.label);
    }
    let Some(kind) = crate::lights::MediaPlaceKind::parse(want) else {
        return err(
            3,
            format!(
                "no media kind \"{want}\"; available: none, {}, {}, {}",
                crate::lights::MediaPlaceKind::FogBox.name(),
                crate::lights::MediaPlaceKind::SmokePlume.name(),
                crate::lights::MediaPlaceKind::FirePlume.name(),
            ),
        );
    };
    host.set_media_place(Some(kind));
    host.show(e.label, format!("place media: {}", kind.name()));
    format!("ok\t{}\t{}", e.label, field(kind.name()))
}

fn set_clip(e: &Entry, want: &str, host: &mut dyn MenuHost) -> String {
    match host.set_clip(want) {
        Ok(name) => {
            host.show(e.label, format!("clip: {name}"));
            format!("ok\t{}\t{}", e.label, field(&name))
        }
        Err(why) => err(3, why),
    }
}

fn set_variant(e: &Entry, want: &str, host: &mut dyn MenuHost) -> String {
    match host.set_variant(want) {
        Ok(name) => {
            host.show(e.label, format!("variant: {name}"));
            format!("ok\t{}\t{}", e.label, field(&name))
        }
        Err(why) => err(3, why),
    }
}

fn profile_matches(e: &Entry, want: &str, host: &dyn MenuHost) -> bool {
    if reads(e, want, host) {
        return true;
    }
    let number = e.number_words(host.modes(), &host.view());
    let trimmed = number
        .strip_prefix(':')
        .map_or(number.as_str(), str::trim_start);
    trimmed.split_whitespace().next() == Some(want)
}

fn set_profile(e: &Entry, want: &str, host: &mut dyn MenuHost) -> String {
    if profile_matches(e, want, host) {
        return done(e, host, &[]);
    }
    let start = words(e, host);
    let mut states = vec![e.number_words(host.modes(), &host.view())];
    for _ in 0..=svet_render::Profile::ALL.len() {
        host.activate(Activated::Action(Act::Profile));
        if profile_matches(e, want, host) {
            return done(e, host, &[]);
        }
        if words(e, host) == start {
            return err(3, format!("no such state; states: {}", states.join(", ")));
        }
        states.push(e.number_words(host.modes(), &host.view()));
    }
    err(3, format!("no such state; states: {}", states.join(", ")))
}

fn set_cycle(
    e: &Entry,
    t: &'static crate::toggles::Toggle,
    want: &str,
    host: &mut dyn MenuHost,
) -> String {
    let start = words(e, host);
    let mut states = vec![e.number_words(host.modes(), &host.view())];
    for _ in 0..SET_MOVES {
        host.activate(Activated::Toggle(t));
        if reads(e, want, host) {
            return done(e, host, &[]);
        }
        if words(e, host) == start {
            return err(3, format!("no such state; states: {}", states.join(", ")));
        }
        states.push(e.number_words(host.modes(), &host.view()));
    }
    err(3, format!("no such state in {SET_MOVES} flips"))
}

/// First finite numeric token inside `text` (for snapping continuous slider values to the
/// nearest discrete step of a number entry).
fn first_number(text: &str) -> Option<f64> {
    let b = text.as_bytes();
    let mut pos = 0;
    while pos < b.len() {
        let start = pos;
        let mut i = start;
        if matches!(b[i], b'+' | b'-') {
            i += 1;
        }
        let int_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let int_digits = i - int_start;
        let mut frac_digits = 0;
        if i < b.len() && b[i] == b'.' && b.get(i + 1) != Some(&b'.') {
            i += 1;
            let frac_start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            frac_digits = i - frac_start;
        }
        if int_digits == 0 && frac_digits == 0 {
            pos = start + 1;
            continue;
        }
        if i < b.len() && matches!(b[i], b'e' | b'E') {
            let mut e = i + 1;
            if e < b.len() && matches!(b[e], b'+' | b'-') {
                e += 1;
            }
            let exp_start = e;
            while e < b.len() && b[e].is_ascii_digit() {
                e += 1;
            }
            if e > exp_start {
                i = e;
            }
        }
        pos = i;
        if let Ok(v) = text[start..i].parse::<f64>()
            && v.is_finite()
        {
            return Some(v);
        }
    }
    None
}

fn parse_range(range: &str) -> Option<(f64, f64)> {
    let (lo, hi) = range.split_once("..")?;
    Some((first_number(lo)?, first_number(hi)?))
}

fn current_number(e: &Entry, host: &dyn MenuHost) -> Option<f64> {
    first_number(&e.number_words(host.modes(), &host.view()))
}

fn set_number(e: &Entry, want: &str, host: &mut dyn MenuHost) -> String {
    let range = e.range(host.modes(), &host.view()).unwrap_or_default();
    let want_num = want.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    if let (Some(wn), Some((lo, hi))) = (want_num, parse_range(&range)) {
        let (min, max) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        if wn < min - 1e-6 || wn > max + 1e-6 {
            return err(3, format!("out of range: {range}"));
        }
    }
    let start = words(e, host);
    let mut best: Option<(f64, i32, usize)> =
        want_num.and_then(|wn| current_number(e, host).map(|cur| ((cur - wn).abs(), 0, 0)));
    for d in [1, -1] {
        let mut moved = 0;
        while moved < SET_MOVES {
            let before = words(e, host);
            host.activate(step_of(e, d));
            if words(e, host) == before {
                break;
            }
            moved += 1;
            if reads(e, want, host) {
                return done(e, host, &[]);
            }
            if let (Some(wn), Some(cur)) = (want_num, current_number(e, host)) {
                let err_abs = (cur - wn).abs();
                if best.is_none_or(|(b, _, _)| err_abs < b) {
                    best = Some((err_abs, d, moved));
                }
            }
        }
        for _ in 0..=moved {
            if words(e, host) == start {
                break;
            }
            host.activate(step_of(e, -d));
        }
    }
    // Snap continuous slider values inside `[lo, hi]` to the nearest discrete step.
    if let Some((_, dir, steps)) = best
        && want_num.is_some()
    {
        for _ in 0..steps {
            host.activate(step_of(e, dir));
        }
        return done(e, host, &[]);
    }
    err(3, format!("out of range: {range}"))
}
