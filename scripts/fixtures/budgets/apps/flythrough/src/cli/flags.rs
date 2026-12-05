// Seeded for check-budgets.mjs: four flags count (one with an alias), the refused row and the
// test row do not.
fn rows() -> Vec<Flag<Parsing>> {
    vec![
        Flag::switch(&["--one"], "the first", |p| p.one = true),
        Flag::value(&["--two", "--deux"], "N", "the second, with an alias", |p, v| Ok(())),
        Flag::optional(
            &["--three"],
            "[N]",
            "the third, its names on the next line",
            |p, v| Ok(()),
        ),
        Flag::refused(&["--gone"], |f| format!("{f} is gone")),
    ]
}

#[cfg(test)]
mod tests {
    fn table() {
        let _ = Flag::switch(&["--only-in-a-test"], "not a flag of the binary", |_| {});
    }
}
