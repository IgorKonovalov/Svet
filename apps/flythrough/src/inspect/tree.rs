//! The protocol's rows over the menu's entries: `tree`'s `entry` rows, an entry found by its
//! label, and the nearest labels a miss names.

use crate::hud::Modes;
use crate::hud::menu::{Entry, EntryKind, RunView, entries};

/// An entry's kind as the protocol names it: `flip` (a switch or a cycle `Enter` flips),
/// `number` (stepped up or down in its range) or `action` (run once).
pub fn kind(e: &Entry) -> &'static str {
    if e.is_number() {
        "number"
    } else {
        match e.kind {
            EntryKind::Toggle(_) => "flip",
            EntryKind::Action(_) => "action",
        }
    }
}

/// `text` as one field: a tab or a line break in it becomes a space, so it cannot split the
/// line; an empty field is `-`.
pub fn field(text: &str) -> String {
    if text.is_empty() {
        return "-".to_owned();
    }
    text.replace(['\t', '\n', '\r'], " ")
}

/// The `entry` row of `e` at `m` and `v`: `entry GROUP LABEL KIND WORDS KEYS RANGE NEEDS`,
/// tab-separated, `-` for no keys, no range or nothing needed.
pub fn entry_row(e: &Entry, m: &Modes, v: &RunView) -> String {
    let needs = e.available(m, v).err().unwrap_or("");
    [
        "entry",
        &field(e.group.name()),
        &field(e.label),
        kind(e),
        &field(&e.words(m, v)),
        &field(&e.keys()),
        &field(&e.range(m, v).unwrap_or_default()),
        &field(needs),
    ]
    .join("\t")
}

/// The entry labelled `label` exactly.
pub fn find(label: &str) -> Option<Entry> {
    entries().find(|e| e.label == label)
}

/// The two labels nearest `label`: the longest shared start first, then the fewest edits.
pub fn nearest(label: &str) -> Vec<&'static str> {
    let mut all: Vec<(usize, usize, &'static str)> = entries()
        .map(|e| {
            let shared = label
                .chars()
                .zip(e.label.chars())
                .take_while(|(a, b)| a == b)
                .count();
            (usize::MAX - shared, edits(label, e.label), e.label)
        })
        .collect();
    all.sort();
    all.dedup_by_key(|x| x.2);
    all.into_iter().take(2).map(|x| x.2).collect()
}

/// The edit distance between `a` and `b` (insertions, deletions and substitutions of chars).
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diag + usize::from(ca != cb)).min(up + 1).min(row[j] + 1);
            diag = up;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_count_single_changes() {
        assert_eq!(edits("lampp", "lamp"), 1);
        assert_eq!(edits("lamp", "lamp"), 0);
        assert_eq!(edits("", "abc"), 3);
        assert_eq!(edits("kitten", "sitting"), 3);
    }

    #[test]
    fn a_field_keeps_one_line() {
        assert_eq!(field("a\tb\nc"), "a b c");
        assert_eq!(field(""), "-");
    }
}
