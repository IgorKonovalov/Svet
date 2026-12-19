//! The verbs that move an entry, each the menu's own move on it: `flip` (`Enter` on a switch
//! or a cycle), `step` (an arrow on a number), `act` (`Enter` on an action) and `set` (those
//! moves repeated until the entry reads the words asked for).

use super::session::{MenuHost, err};
use super::tree::{field, find, kind, nearest};
use crate::hud::menu::{Activated, Entry, EntryKind};

/// The most moves `set` makes in one direction before it gives up: past any cycle's length
/// and any number's steps across its range.
pub const SET_MOVES: usize = 4096;

/// The entry labelled `label`, or the error line naming the nearest.
pub(super) fn entry_at(label: Option<&str>) -> Result<Entry, String> {
    let Some(label) = label else {
        return Err(err(2, "needs an entry's label"));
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

/// Whether `e` reads `want` now: its words, its words without its label, its mode, or for a
/// number its value without the unit.
fn reads(e: &Entry, want: &str, host: &dyn MenuHost) -> bool {
    let (m, v) = (host.modes(), host.view());
    let number = e.number_words(m, &v);
    e.words(m, &v) == want
        || number == want
        || e.value(m, &v).as_deref() == Some(want)
        || (e.is_number() && number.split_whitespace().next() == Some(want))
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
    if reads(&e, want, host) {
        return done(&e, host, &[]);
    }
    if let Some(t) = flipped(&e) {
        return set_cycle(&e, t, want, host);
    }
    if e.is_number() {
        return set_number(&e, want, host);
    }
    err(1, format!("{}, not set", kind(&e)))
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

fn set_number(e: &Entry, want: &str, host: &mut dyn MenuHost) -> String {
    let start = words(e, host);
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
        }
        for _ in 0..=moved {
            if words(e, host) == start {
                break;
            }
            host.activate(step_of(e, -d));
        }
    }
    let range = e.range(host.modes(), &host.view()).unwrap_or_default();
    err(3, format!("out of range: {range}"))
}
