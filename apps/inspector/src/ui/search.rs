//! The search box's rule, the menu palette's: an entry matches when every word of the query
//! is a case-insensitive substring of its label, its words or its group.

use crate::client::EntryRow;

/// Whether `e` matches every word of `query`; every entry matches a query with no word.
pub fn matches(e: &EntryRow, query: &str) -> bool {
    let (label, words, group) = (
        e.label.to_lowercase(),
        e.words.to_lowercase(),
        e.group.to_lowercase(),
    );
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .all(|w| label.contains(&w) || words.contains(&w) || group.contains(&w))
}
