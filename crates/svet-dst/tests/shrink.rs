//! The shrink: a planted fault that depends on one step shrinks to that step, one whose trigger
//! is two steps keeps both and no third, and the command writes the minimal scenario and names
//! it in a JSON line that parses.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use svet_dst::report::write_scenario;
use svet_dst::shrink::MAX_TRIALS;
use svet_dst::{
    Invariant, Plant, Scenario, ShapeSpec, Start, Step, run_scenario, run_traced, scenario_text,
    shrink,
};
use svet_world::{AIR, Mode};

fn out_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

#[test]
fn a_planted_count_on_seed_0_shrinks_to_its_one_step_and_the_file_reproduces_it() {
    let mut sc = Scenario::generate(0, 256);
    let start = Start::new(sc.world);
    let (r, fired) = run_traced(&start, &sc, Some(Plant::Counts), &mut |_| {});
    let f = r.expect_err("the plant fails the run");
    assert_eq!(
        (f.invariant, fired),
        (Invariant::Counts, Some(f.step)),
        "{f}"
    );
    sc.plant = Some((Plant::Counts, f.step - 1));

    let s = shrink(&start, &sc, &f);
    assert_eq!(s.minimal.steps.len(), 1, "{:?}", s.minimal.steps);
    assert!(
        matches!(s.minimal.steps[0], Step::Edit { .. }),
        "{}",
        s.minimal.steps[0]
    );
    assert_eq!(s.minimal.plant, Some((Plant::Counts, 0)));
    assert_eq!(
        (s.failure.step, s.failure.invariant),
        (1, Invariant::Counts)
    );
    assert!(s.trials <= MAX_TRIALS, "{}", s.trials);

    let path = write_scenario(&out_dir("shrink-counts"), "0x0.dst", &s).unwrap();
    let back = scenario_text::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back, s.minimal);
    let again = run_scenario(&back, &mut |_| {}).expect_err("the file fails");
    assert_eq!(again, s.failure);
}

/// Seed 3's world has a hilltop above `z = 0` whose columns lie inside the box below; carving
/// the box's one brick layer under it cuts it loose, so only a collapse after that carve finds
/// a region, and the support plant on the collapse fires.
const WORLD: &str = "seed 0x3\nworld noise seed 0x1d0b14e4db018fed\n";
const CARVE: &str = "edit box -56 -24 -8 -16 16 0 carve";
const COLLAPSE: &str = "collapse 0x1";

/// Edits that change materials and never solidity: replaces into a solid, non-indestructible
/// material, drawn by the scenario generator.
fn fillers(n: usize) -> Vec<String> {
    Scenario::generate(11, 4096)
        .steps
        .into_iter()
        .filter(|s| {
            matches!(
                s,
                Step::Edit {
                    shape: ShapeSpec::Sphere { .. } | ShapeSpec::Capsule { .. },
                    mode: Mode::Replace { to, .. },
                } if *to != AIR && *to != 4
            )
        })
        .take(n)
        .map(|s| s.to_string())
        .collect()
}

fn scenario(lines: &[&str], plant_on: Option<&str>) -> Scenario {
    let mut text = WORLD.to_string();
    if let Some(p) = plant_on.and_then(|on| lines.iter().position(|l| *l == on)) {
        text += &format!("plant support step {}\n", p + 1);
    }
    for l in lines {
        text += l;
        text.push('\n');
    }
    scenario_text::parse(&text).unwrap()
}

#[test]
fn a_fault_triggered_by_a_carve_and_its_collapse_keeps_both_and_no_third() {
    let f = fillers(16);
    assert_eq!(f.len(), 16);
    let mut lines: Vec<&str> = f[..6].iter().map(String::as_str).collect();
    lines.push(CARVE);
    lines.extend(f[6..12].iter().map(String::as_str));
    lines.push(COLLAPSE);
    lines.extend(f[12..].iter().map(String::as_str));
    let full = scenario(&lines, Some(COLLAPSE));
    assert_eq!(full.steps.len(), 18);

    // Neither step alone fires the plant.
    let without_carve: Vec<&str> = lines.iter().copied().filter(|l| *l != CARVE).collect();
    run_scenario(&scenario(&without_carve, Some(COLLAPSE)), &mut |_| {})
        .unwrap_or_else(|f| panic!("without the carve: {f}"));
    let without_collapse: Vec<&str> = lines.iter().copied().filter(|l| *l != COLLAPSE).collect();
    run_scenario(&scenario(&without_collapse, None), &mut |_| {})
        .unwrap_or_else(|f| panic!("without the collapse: {f}"));

    let start = Start::new(full.world);
    let fail = run_scenario(&full, &mut |_| {}).expect_err("the plant fires");
    assert_eq!(
        (fail.step, fail.invariant),
        (14, Invariant::Support),
        "{fail}"
    );

    let s = shrink(&start, &full, &fail);
    let m = &s.minimal;
    assert_eq!(m.steps.len(), 2, "{}", scenario_text::format(m, None));
    assert!(
        matches!(
            m.steps[0],
            Step::Edit {
                shape: ShapeSpec::Box { .. },
                mode: Mode::Carve
            }
        ),
        "{}",
        m.steps[0]
    );
    assert_eq!(m.steps[1], Step::Collapse(1));
    assert_eq!(m.plant, Some((Plant::Support, 1)));
    assert_eq!(
        (s.failure.step, s.failure.invariant),
        (2, Invariant::Support)
    );
}

/// A flat JSON object of string and integer values.
fn parse_json(line: &str) -> BTreeMap<String, String> {
    let body = line
        .strip_prefix('{')
        .and_then(|l| l.strip_suffix('}'))
        .unwrap_or_else(|| panic!("not an object: {line}"));
    let mut out = BTreeMap::new();
    let mut chars = body.chars().peekable();
    let string = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>| {
        assert_eq!(chars.next(), Some('"'), "{line}");
        let mut s = String::new();
        loop {
            match chars.next().expect("a closed string") {
                '"' => return s,
                '\\' => match chars.next().expect("an escape") {
                    'n' => s.push('\n'),
                    'u' => {
                        let hex: String = chars.by_ref().take(4).collect();
                        s.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
                    }
                    c => s.push(c),
                },
                c => s.push(c),
            }
        }
    };
    while chars.peek().is_some() {
        let key = string(&mut chars);
        assert_eq!(chars.next(), Some(':'), "{line}");
        let value = if chars.peek() == Some(&'"') {
            string(&mut chars)
        } else {
            let mut n = String::new();
            while let Some(c) = chars.next_if(|c| *c != ',') {
                n.push(c);
            }
            assert!(n.parse::<u64>().is_ok(), "{key}: {n}");
            n
        };
        assert!(out.insert(key, value).is_none(), "{line}");
        if chars.peek() == Some(&',') {
            chars.next();
        }
    }
    out
}

fn dst(args: &[&str]) -> (i32, Vec<String>) {
    let o = Command::new(env!("CARGO_BIN_EXE_svet-dst"))
        .args(args)
        .output()
        .unwrap();
    let lines = String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    (o.status.code().unwrap_or(-1), lines)
}

#[test]
fn the_command_writes_the_minimal_file_and_a_json_line_naming_it() {
    let dir = out_dir("shrink-command");
    let d = dir.to_str().unwrap();
    let (code, lines) = dst(&["--seed", "0", "--plant", "counts", "--out", d]);
    assert_eq!(code, 1);
    let j = parse_json(lines.last().unwrap());
    let keys: Vec<&str> = j.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "detail",
            "file",
            "invariant",
            "minimal",
            "minimal_detail",
            "minimal_step",
            "seed",
            "step",
            "steps",
            "trials"
        ]
    );
    assert_eq!(
        (j["seed"].as_str(), j["invariant"].as_str()),
        ("0x0", "counts")
    );
    assert_eq!((j["steps"].as_str(), j["minimal"].as_str()), ("256", "1"));
    let failed = format!("seed 0x0 step {} counts: {}", j["step"], j["detail"]);
    assert_eq!(lines[lines.len() - 2], failed);
    let file = PathBuf::from(&j["file"]);
    assert_eq!(file, dir.join("0x0.dst"));
    assert!(file.is_file(), "{}", file.display());

    let (code, lines) = dst(&["--scenario", &j["file"], "--out", d]);
    assert_eq!(code, 1);
    let again = format!("seed 0x0 step 1 counts: {}", j["minimal_detail"]);
    assert_eq!(lines[lines.len() - 2], again);
    assert_eq!(j["minimal_step"], "1");
}
