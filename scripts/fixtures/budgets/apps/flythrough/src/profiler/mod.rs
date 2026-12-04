// Seeded for check-budgets.mjs: rows whose names are consts, the fourth and fifth flags.
fn dump_all_flag() -> Flag<Parsing> {
    const NAMES: &[&str] = &["--four"];
    if !BUILT {
        return Flag::refused(NAMES, |_| String::new());
    }
    Flag::switch(NAMES, "the fourth, behind a feature", |p| p.four = true)
}

// A second function's const of the same name: the row below takes this one, the fifth flag.
fn dump_wgpu_flag() -> Flag<Parsing> {
    const NAMES: &[&str] = &["--five"];
    Flag::switch(NAMES, "the fifth, a const named like the fourth's", |p| p.five = true)
}
