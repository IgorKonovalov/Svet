//! The tree the window draws: the `entry` rows of the last `tree` answer, kept in order, with
//! a flip's or a `get`'s new words written into its entry, the `node` rows of the last
//! `scene` answer and the `file` rows of the last `files` answer.

use crate::line::{EntryRow, Line, NodeRow};

/// Which multi-line response is currently being accumulated before [`Line::End`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Entries,
    Nodes,
    Files,
}

/// The entries of the last full `tree` answer and the nodes of the last `scene` answer, and
/// the ones being read.
#[derive(Debug, Default)]
pub struct Tree {
    pub entries: Vec<EntryRow>,
    pub nodes: Vec<NodeRow>,
    /// The last `files` answer: each file's kind and path.
    pub files: Vec<(String, String)>,
    /// Monotonic generation bumped whenever `entries` changes (used by inspector panel caching).
    pub generation: u64,
    reading: Vec<EntryRow>,
    reading_nodes: Vec<NodeRow>,
    reading_files: Vec<(String, String)>,
    expecting: Option<Pending>,
}

impl Tree {
    /// Marks the verb of the multi-line request whose reply lines follow (`tree`, `scene`, or
    /// `files`), so an empty response ending with [`Line::End`] clears stale rows for that list
    /// without disturbing the others.
    pub fn begin(&mut self, request: &str) {
        self.expecting = match request.split('\t').next() {
            Some("tree") => {
                self.reading.clear();
                Some(Pending::Entries)
            }
            Some("scene") => {
                self.reading_nodes.clear();
                Some(Pending::Nodes)
            }
            Some("files") => {
                self.reading_files.clear();
                Some(Pending::Files)
            }
            _ => None,
        };
    }

    /// Takes one line: an `entry`, a `node` or a `file` row joins the answer being read,
    /// `end` makes it the tree, the scene or the files, and an `ok LABEL WORDS ...` (a flip's,
    /// a step's or a set's) or a `value LABEL WORDS` sets that entry's words.
    pub fn take(&mut self, line: &Line) {
        match line {
            Line::Entry(e) => self.reading.push(e.clone()),
            Line::Node(n) => self.reading_nodes.push(n.clone()),
            Line::File { kind, path } => self.reading_files.push((kind.clone(), path.clone())),
            Line::End => {
                let expected = self.expecting.take();
                if expected == Some(Pending::Entries) || !self.reading.is_empty() {
                    let next = std::mem::take(&mut self.reading);
                    if next != self.entries {
                        self.entries = next;
                        self.generation = self.generation.wrapping_add(1);
                    }
                }
                if expected == Some(Pending::Nodes) || !self.reading_nodes.is_empty() {
                    self.nodes = std::mem::take(&mut self.reading_nodes);
                }
                if expected == Some(Pending::Files) || !self.reading_files.is_empty() {
                    self.files = std::mem::take(&mut self.reading_files);
                }
            }
            Line::Err { .. } => {
                self.expecting = None;
            }
            Line::Value { label, words } => self.set_words(label, words),
            Line::Ok(f) if f.len() >= 2 => self.set_words(&f[0], &f[1]),
            _ => {}
        }
    }

    fn set_words(&mut self, label: &str, words: &str) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.label == label)
            && e.words != words
        {
            words.clone_into(&mut e.words);
            self.generation = self.generation.wrapping_add(1);
        }
    }
}
