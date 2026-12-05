// Seeded for check-budgets.mjs: three FIELDS rows; RICH_FIELDS is not FIELDS.
impl RenderSettings {
    pub const RICH_FIELDS: &'static [&'static str] = &["a"];
    pub const FIELDS: &'static [(&'static str, ApplyClass)] = &[
        ("lighting.a", Live),
        ("lighting.b", Live),
        ("scale", Settle),
    ];
}
