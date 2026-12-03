//! The `one_frame` example as the render API's contract (ADR-0057), on the CPU: its consumer
//! code stays short, the README quotes it byte for byte, and the crate doc quotes it whole as a
//! doctest. `gpu_one_frame.rs` runs it.

const EXAMPLE: &str = include_str!("../examples/one_frame.rs");
const README: &str = include_str!("../../../README.md");
const LIB: &str = include_str!("../src/lib.rs");

/// The example's consumer code holds fewer lines than this.
const MAX_CONSUMER_LINES: usize = 60;

/// The README line right before the quoted fence.
const README_MARKER: &str =
    "<!-- quoted from crates/svet-render/examples/one_frame.rs, from its first use line -->";

/// The example from its first `use` line to its end.
fn from_first_use() -> &'static str {
    let at = EXAMPLE.find("\nuse ").expect("a use line") + 1;
    &EXAMPLE[at..]
}

/// The lines after the example's `use` block that are neither blank nor a comment: what a
/// consumer writes to go from a world to an image.
#[test]
fn the_examples_consumer_code_is_under_60_lines() {
    let lines: Vec<&str> = EXAMPLE.lines().collect();
    let last_use = lines
        .iter()
        .rposition(|l| l.starts_with("use "))
        .expect("a use line");
    let code = lines[last_use + 1..]
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("//"))
        .count();
    println!("{code} lines of consumer code");
    assert!(code < MAX_CONSUMER_LINES, "{code} lines of consumer code");
}

/// The `rust` fence after the README's marker line is the example from its first `use` line
/// on. The fence is `rust ignore`: `svet-world` compiles the README's fences as its doctests,
/// and it does not depend on this crate.
#[test]
fn the_readme_quotes_the_example() {
    let open = format!("{README_MARKER}\n```rust ignore\n");
    assert_eq!(
        README.matches(&open).count(),
        1,
        "the marker and fence once"
    );
    let start = README.find(&open).expect("counted") + open.len();
    let len = README[start..].find("```\n").expect("the fence closes");
    assert_eq!(&README[start..start + len], from_first_use());
}

/// The crate doc includes the example file itself as a `no_run` doctest, so
/// `cargo test --doc -p svet-render` compiles it.
#[test]
fn the_crate_doc_quotes_the_example() {
    let line =
        r#"#![doc = concat!("```no_run\n", include_str!("../examples/one_frame.rs"), "```")]"#;
    assert_eq!(LIB.lines().filter(|l| *l == line).count(), 1);
}
