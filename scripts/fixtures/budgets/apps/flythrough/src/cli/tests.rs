// Seeded for check-budgets.mjs: a tests.rs file is not read for flags.
fn t() {
    let _ = Flag::switch(&["--in-tests-rs"], "not counted", |_| {});
}
