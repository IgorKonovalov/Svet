//! The editor names nothing of the fly-through's (ADR-0093, ADR-0115 part 4): no string
//! literal in its source equals an entry's label, a group's name or a page's name, read from the
//! fly-through's own tables, so a renamed entry cannot leave a stale copy here. The protocol's
//! own reply words (`session::REPLIES`) are the editor's to name, a page's name among them.

#[cfg(feature = "flythrough")]
use flythrough::hud::menu::{Group, entries};
#[cfg(feature = "flythrough")]
use flythrough::inspect::session::{PAGES, REPLIES};
#[cfg(feature = "flythrough")]
use std::path::Path;

/// The string literals of a Rust source: the text between unescaped double quotes outside
/// comments. A plain scan: enough for this crate's sources, which hold no raw strings.
fn literals(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in source.lines() {
        let code = line.trim_start();
        if code.starts_with("//") {
            continue;
        }
        let mut chars = line.chars();
        let mut current: Option<String> = None;
        while let Some(c) = chars.next() {
            match (&mut current, c) {
                (None, '/') if chars.clone().next() == Some('/') => break,
                (None, '"') => current = Some(String::new()),
                (Some(s), '\\') => {
                    if let Some(n) = chars.next() {
                        s.push('\\');
                        s.push(n);
                    }
                }
                (Some(_), '"') => out.push(current.take().unwrap_or_default()),
                (Some(s), c) => s.push(c),
                (None, _) => {}
            }
        }
    }
    out
}

#[cfg(feature = "flythrough")]
fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).expect("reads the source directory") {
        let p = e.expect("an entry").path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[cfg(feature = "flythrough")]
#[test]
fn the_editors_source_names_no_entry() {
    let mut names: Vec<String> = entries().map(|e| e.label.to_owned()).collect();
    names.extend(Group::ALL.iter().map(|g| g.name().to_owned()));
    names.extend(PAGES.iter().map(|p| (*p).to_owned()));
    names.retain(|n| !REPLIES.contains(&n.as_str()));
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(!files.is_empty());
    let mut found = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).expect("reads");
        for l in literals(&text) {
            if names.contains(&l) {
                found.push(format!("{}: \"{l}\"", f.display()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "literals naming the fly-through's tables: {found:#?}"
    );
}

#[test]
fn the_scan_reads_literals() {
    let src = "let a = \"lamp\"; // \"not this\"\n// \"nor this\"\nf(\"x\\\"y\", \"z\");";
    assert_eq!(literals(src), ["lamp", "x\\\"y", "z"]);
}
