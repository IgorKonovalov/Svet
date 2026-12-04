// Seeded for check-budgets.mjs: a row whose names are a const, the fourth flag.
fn dump_all_flag() -> Flag<Parsing> {
    const NAMES: &[&str] = &["--four"];
    if !BUILT {
        return Flag::refused(NAMES, |_| String::new());
    }
    Flag::switch(NAMES, "the fourth, behind a feature", |p| p.four = true)
}
