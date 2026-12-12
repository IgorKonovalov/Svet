//! The tree the window draws: the `entry` rows of the last `tree` answer, kept in order, with
//! a flip's or a `get`'s new words written into its entry, the `node` rows of the last
//! `scene` answer and the `file` rows of the last `files` answer.

use crate::line::{EntryRow, Line, NodeRow};

/// The entries of the last full `tree` answer and the nodes of the last `scene` answer, and
/// the ones being read.
#[derive(Debug, Default)]
pub struct Tree {
    pub entries: Vec<EntryRow>,
    pub nodes: Vec<NodeRow>,
    /// The last `files` answer: each file's kind and path.
    pub files: Vec<(String, String)>,
    reading: Vec<EntryRow>,
    reading_nodes: Vec<NodeRow>,
    reading_files: Vec<(String, String)>,
}

impl Tree {
    /// Takes one line: an `entry`, a `node` or a `file` row joins the answer being read,
    /// `end` makes it the tree, the scene or the files, and an `ok LABEL WORDS ...` (a flip's,
    /// a step's or a set's) or a `value LABEL WORDS` sets that entry's words.
    pub fn take(&mut self, line: &Line) {
        match line {
            Line::Entry(e) => self.reading.push(e.clone()),
            Line::Node(n) => self.reading_nodes.push(n.clone()),
            Line::File { kind, path } => self.reading_files.push((kind.clone(), path.clone())),
            Line::End => {
                if !self.reading.is_empty() {
                    self.entries = std::mem::take(&mut self.reading);
                }
                if !self.reading_nodes.is_empty() {
                    self.nodes = std::mem::take(&mut self.reading_nodes);
                }
                if !self.reading_files.is_empty() {
                    self.files = std::mem::take(&mut self.reading_files);
                }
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
