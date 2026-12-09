//! The tree the window draws: the `entry` rows of the last `tree` answer, kept in order, with
//! a flip's or a `get`'s new words written into its entry.

use crate::client::{EntryRow, Line};

/// The entries of the last full `tree` answer, and the one being read.
#[derive(Debug, Default)]
pub struct Tree {
    pub entries: Vec<EntryRow>,
    reading: Vec<EntryRow>,
}

impl Tree {
    /// Takes one line: an `entry` row joins the answer being read, `end` makes it the tree,
    /// and an `ok LABEL WORDS ...` (a flip's, a step's or a set's) or a `value LABEL WORDS`
    /// sets that entry's words.
    pub fn take(&mut self, line: &Line) {
        match line {
            Line::Entry(e) => self.reading.push(e.clone()),
            Line::End if !self.reading.is_empty() => {
                self.entries = std::mem::take(&mut self.reading);
            }
            Line::Value { label, words } => self.set_words(label, words),
            Line::Ok(f) if f.len() >= 2 => self.set_words(&f[0], &f[1]),
            _ => {}
        }
    }

    fn set_words(&mut self, label: &str, words: &str) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.label == label) {
            words.clone_into(&mut e.words);
        }
    }
}
