//! A material table as a text file in the `.rig` line grammar (ADR-0065).
//!
//! ```text
//! # a comment runs to the end of its line
//! material rock               # opens a row; the name is the rest of the line
//!   color #6b615a             # sRGB, decoded exactly to linear albedo
//!   roughness 0.9
//!   acoustic 0.1 0.6 0        # absorption, transmission, resonance
//! material blue glass
//!   albedo 0.25 0.35 0.85     # linear
//!   flags translucent
//!   opacity 0.4
//! material ore
//!   emission 2.0 1.2 0.5
//! ```
//!
//! A `material` line opens a row; the statements under it, until the next `material`, set its
//! fields: `color #rrggbb` or `albedo r g b`, `roughness`, `metallic`, `emission r g b`, `opacity`,
//! `hardness <u16>`, `acoustic A T R`, `payload <u64>`, `density <u16>`, `friction <u8>`,
//! `restitution <u8>`, `compressive_strength <u16>`, `tensile_strength <u16>`,
//! `debris <u16 | "<row name>">` and `flags` with any of
//! `indestructible` and `translucent`. A field left out keeps `Material::named`'s default. Rows take
//! ids in file order from 1; air is row 0 and is not written. Every error names its line.

use std::fmt::Write as _;

use svet_world::{LiquidOptics, MAX_MATERIALS, Material, MaterialFlags, MaterialTable};

use crate::rows::srgb_to_linear;

/// A material file's error: its line (1-based) and what is wrong, quoting the token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialFileError {
    /// The 1-based line.
    pub line: usize,
    /// What is wrong, quoting the token.
    pub message: String,
}

impl std::fmt::Display for MaterialFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "materials line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for MaterialFileError {}

fn err(line: usize, message: impl Into<String>) -> MaterialFileError {
    MaterialFileError {
        line,
        message: message.into(),
    }
}

/// The flag words and their bits, in the order [`MaterialFile::canonical`] writes them.
const FLAGS: [(&str, MaterialFlags); 3] = [
    ("indestructible", MaterialFlags::INDESTRUCTIBLE),
    ("translucent", MaterialFlags::TRANSLUCENT),
    ("liquid", MaterialFlags::LIQUID),
];

/// A parsed material file: its rows in file order, which take ids 1, 2, ... in a table.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialFile {
    /// The rows in file order; row `k` takes id `k + 1`.
    pub rows: Vec<Material>,
}

fn parse_uint<T: std::str::FromStr>(
    line: usize,
    kw: &str,
    toks: &[&str],
) -> Result<T, MaterialFileError> {
    let [t] = toks else {
        return Err(err(line, format!("`{kw}` takes one whole number")));
    };
    t.parse()
        .map_err(|_| err(line, format!("`{t}` is not a whole number")))
}

fn floats<const N: usize>(
    line: usize,
    kw: &str,
    toks: &[&str],
) -> Result<[f32; N], MaterialFileError> {
    if toks.len() != N {
        return Err(err(
            line,
            format!("`{kw}` takes {N} number(s), found {}", toks.len()),
        ));
    }
    let mut out = [0.0; N];
    for (o, t) in out.iter_mut().zip(toks) {
        let v = t
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| err(line, format!("`{t}` is not a number")))?;
        *o = if v == 0.0 { 0.0 } else { v };
    }
    Ok(out)
}

fn color(line: usize, toks: &[&str]) -> Result<[f32; 3], MaterialFileError> {
    let bad = || err(line, "`color` takes #rrggbb: 6 hex digits");
    let [tok] = toks else { return Err(bad()) };
    let hex = tok.strip_prefix('#').ok_or_else(bad)?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).expect("checked hex");
    Ok([0, 2, 4].map(|i| srgb_to_linear(byte(i))))
}

/// `raw` without its comment: from the first `#`, except the `#` that opens a `color` line's
/// colour.
fn strip_comment(raw: &str) -> &str {
    let t = raw.trim_start();
    if let Some(rest) = t.strip_prefix("color")
        && rest.starts_with(char::is_whitespace)
    {
        let r = rest.trim_start();
        if r.starts_with('#') {
            let at = raw.len() - r.len() + 1;
            return raw[at..].find('#').map_or(raw, |i| &raw[..at + i]);
        }
    }
    raw.split_once('#').map_or(raw, |(b, _)| b)
}

impl MaterialFile {
    /// Parses a material file. A field before any `material`, an unknown statement or flag, a
    /// malformed number or colour, an empty name or two rows of one name is an error naming
    /// its line.
    pub fn parse(text: &str) -> Result<Self, MaterialFileError> {
        let mut rows: Vec<Material> = Vec::new();
        let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut named_debris: Vec<(usize, usize, String)> = Vec::new();
        for (i, raw) in text.lines().enumerate() {
            let line = i + 1;
            let body = strip_comment(raw);
            let toks: Vec<&str> = body.split_ascii_whitespace().collect();
            let Some((&kw, args)) = toks.split_first() else {
                continue;
            };
            if kw == "material" {
                let name = args.join(" ");
                if name.is_empty() {
                    return Err(err(line, "`material` needs a name"));
                }
                if !seen.insert(name.clone()) {
                    return Err(err(line, format!("material `{name}` named twice")));
                }
                if rows.len() >= MAX_MATERIALS - 1 {
                    return Err(err(
                        line,
                        format!("more than {} materials in a file", MAX_MATERIALS - 1),
                    ));
                }
                rows.push(Material::named(name));
                continue;
            }
            let row_idx = rows.len().checked_sub(1);
            let Some(m) = rows.last_mut() else {
                return Err(err(line, format!("`{kw}` before any `material`")));
            };
            match kw {
                "color" => m.albedo = color(line, args)?,
                "albedo" => {
                    let v = floats(line, kw, args)?;
                    if v.iter().any(|&x| x < 0.0) {
                        return Err(err(line, "`albedo` components must be >= 0"));
                    }
                    m.albedo = v;
                }
                "roughness" => {
                    let [v] = floats(line, kw, args)?;
                    if !(0.0..=1.0).contains(&v) {
                        return Err(err(line, "`roughness` must be in 0..=1"));
                    }
                    m.roughness = v;
                }
                "metallic" => {
                    let [v] = floats(line, kw, args)?;
                    if !(0.0..=1.0).contains(&v) {
                        return Err(err(line, "`metallic` must be in 0..=1"));
                    }
                    m.metallic = if v == 0.0 { 0.0 } else { v };
                }
                "emission" => {
                    let v = floats(line, kw, args)?;
                    if v.iter().any(|&x| x < 0.0) {
                        return Err(err(line, "`emission` components must be >= 0"));
                    }
                    m.emission = v;
                }
                "opacity" => {
                    let [v] = floats(line, kw, args)?;
                    if !(0.0..=1.0).contains(&v) {
                        return Err(err(line, "`opacity` must be in 0..=1"));
                    }
                    m.opacity = v;
                }
                "hardness" => m.hardness = parse_uint(line, kw, args)?,
                "acoustic" => {
                    let v = floats(line, kw, args)?;
                    if v.iter().any(|&x| !(0.0..=1.0).contains(&x)) {
                        return Err(err(line, "`acoustic` components must be in 0..=1"));
                    }
                    m.acoustic = v;
                }
                "payload" => m.payload = parse_uint(line, kw, args)?,
                "density" => m.density = parse_uint(line, kw, args)?,
                "friction" => m.friction = parse_uint(line, kw, args)?,
                "restitution" => m.restitution = parse_uint(line, kw, args)?,
                "compressive_strength" => m.compressive_strength = parse_uint(line, kw, args)?,
                "tensile_strength" => m.tensile_strength = parse_uint(line, kw, args)?,
                "debris" => {
                    let rest = body
                        .trim_start()
                        .strip_prefix("debris")
                        .unwrap_or("")
                        .trim();
                    if rest.starts_with('"') {
                        if rest.len() < 2 || !rest.ends_with('"') {
                            return Err(err(line, "`debris` quoted name is unterminated"));
                        }
                        let target = &rest[1..rest.len() - 1];
                        if target.is_empty() || target.contains('"') {
                            return Err(err(
                                line,
                                "`debris` quoted name must be non-empty without embedded quotes",
                            ));
                        }
                        named_debris.push((row_idx.expect("row exists"), line, target.to_owned()));
                    } else {
                        m.debris = parse_uint(line, kw, args)?;
                    }
                }
                "flags" => {
                    let mut f = MaterialFlags::empty();
                    for t in args {
                        let (_, bit) = FLAGS.iter().find(|(n, _)| n == t).ok_or_else(|| {
                            err(
                                line,
                                format!(
                                    "unknown flag `{t}`: one of indestructible, translucent, liquid"
                                ),
                            )
                        })?;
                        f = f | *bit;
                    }
                    if f.contains(MaterialFlags::LIQUID) {
                        f = f | MaterialFlags::TRANSLUCENT;
                        m.liquid.get_or_insert_with(LiquidOptics::default);
                    }
                    m.flags = f;
                }
                "absorption" => {
                    let v = floats(line, kw, args)?;
                    if v.iter().any(|&x| x < 0.0) {
                        return Err(err(line, "`absorption` components must be >= 0"));
                    }
                    m.liquid
                        .get_or_insert_with(LiquidOptics::default)
                        .absorption_m = v;
                }
                "scattering" => {
                    let [v] = floats(line, kw, args)?;
                    if v < 0.0 {
                        return Err(err(line, "`scattering` must be >= 0"));
                    }
                    m.liquid
                        .get_or_insert_with(LiquidOptics::default)
                        .scattering_m = v;
                }
                "ior" => {
                    let [v] = floats(line, kw, args)?;
                    if v < 1.0 {
                        return Err(err(line, "`ior` must be >= 1"));
                    }
                    m.liquid.get_or_insert_with(LiquidOptics::default).ior = v;
                }
                "wave_scale" => {
                    let [v] = floats(line, kw, args)?;
                    if v < 0.0 {
                        return Err(err(line, "`wave_scale` must be >= 0"));
                    }
                    m.liquid
                        .get_or_insert_with(LiquidOptics::default)
                        .wave_scale = v;
                }
                _ => return Err(err(line, format!("unknown statement `{kw}`"))),
            }
        }
        for (idx, line, target) in named_debris {
            let pos = rows
                .iter()
                .position(|r| r.name == target)
                .ok_or_else(|| err(line, format!("unknown debris material `{target}`")))?;
            rows[idx].debris = (pos + 1) as u16;
        }
        Ok(Self { rows })
    }

    /// Name of the row referenced by `row.debris` inside this file, or `None` when `row.debris`
    /// is `0` (`AIR`) or points past this file's rows.
    pub fn debris_name(&self, row: &Material) -> Option<&str> {
        usize::from(row.debris)
            .checked_sub(1)
            .and_then(|i| self.rows.get(i))
            .map(|m| m.name.as_str())
    }

    /// Appends every row of `other` whose name is not already present in `self`, remapping
    /// each appended row's `debris` id by target row name into `self`'s 1-based id space.
    pub fn append_missing(&mut self, other: &Self) {
        let mut added: Vec<(usize, Option<String>)> = Vec::new();
        for row in &other.rows {
            if self.rows.len() >= MAX_MATERIALS - 1 {
                break;
            }
            if self.row(&row.name).is_none() {
                let debris_target = other.debris_name(row).map(str::to_owned);
                let idx = self.rows.len();
                self.rows.push(row.clone());
                added.push((idx, debris_target));
            }
        }
        for (idx, target) in added {
            if let Some(name) = target {
                self.rows[idx].debris = self.row(&name).map_or(0, |(id, _)| id);
            }
        }
    }

    /// The file's rows as a table: air, then the rows from id 1 in file order.
    pub fn table(&self) -> MaterialTable {
        self.rows.iter().cloned().collect()
    }

    /// The file of `table`'s rows past air, as [`MaterialFile::table`] reads it back.
    pub fn of_table(table: &MaterialTable) -> Self {
        Self {
            rows: table.rows().iter().skip(1).cloned().collect(),
        }
    }

    /// The row named `name`, with its id in [`MaterialFile::table`].
    pub fn row(&self, name: &str) -> Option<(u16, &Material)> {
        self.rows
            .iter()
            .position(|m| m.name == name)
            .map(|i| (i as u16 + 1, &self.rows[i]))
    }

    /// The file in canonical form: each row's `material` line, then each field that differs
    /// from `Material::named`'s default on its own indented line, colours as linear `albedo`,
    /// numbers in Rust's shortest form that parses back to the same `f32`. Comments are not
    /// kept; [`MaterialFile::parse`] reads it back to an equal file.
    pub fn canonical(&self) -> String {
        let mut o = String::new();
        let d = Material::named("");
        let three = |o: &mut String, kw: &str, v: [f32; 3]| {
            let _ = writeln!(o, "  {kw} {:?} {:?} {:?}", v[0], v[1], v[2]);
        };
        for m in &self.rows {
            let _ = writeln!(o, "material {}", m.name);
            if m.albedo != d.albedo {
                three(&mut o, "albedo", m.albedo);
            }
            if m.roughness != d.roughness {
                let _ = writeln!(o, "  roughness {:?}", m.roughness);
            }
            if m.metallic != d.metallic {
                let _ = writeln!(o, "  metallic {:?}", m.metallic);
            }
            if m.emission != d.emission {
                three(&mut o, "emission", m.emission);
            }
            if m.hardness != d.hardness {
                let _ = writeln!(o, "  hardness {}", m.hardness);
            }
            if m.flags != d.flags {
                let names: Vec<&str> = FLAGS
                    .iter()
                    .filter(|(_, b)| m.flags.contains(*b))
                    .map(|(n, _)| *n)
                    .collect();
                let _ = writeln!(o, "  flags {}", names.join(" "));
            }
            if m.acoustic != d.acoustic {
                three(&mut o, "acoustic", m.acoustic);
            }
            if m.payload != d.payload {
                let _ = writeln!(o, "  payload {}", m.payload);
            }
            if m.opacity != d.opacity {
                let _ = writeln!(o, "  opacity {:?}", m.opacity);
            }
            if m.density != d.density {
                let _ = writeln!(o, "  density {}", m.density);
            }
            if m.friction != d.friction {
                let _ = writeln!(o, "  friction {}", m.friction);
            }
            if m.restitution != d.restitution {
                let _ = writeln!(o, "  restitution {}", m.restitution);
            }
            if m.compressive_strength != d.compressive_strength {
                let _ = writeln!(o, "  compressive_strength {}", m.compressive_strength);
            }
            if m.tensile_strength != d.tensile_strength {
                let _ = writeln!(o, "  tensile_strength {}", m.tensile_strength);
            }
            if m.debris != d.debris {
                let _ = writeln!(o, "  debris {}", m.debris);
            }
            if let Some(liq) = m.liquid {
                let dl = LiquidOptics::default();
                let mut wrote_any = false;
                if liq.absorption_m != dl.absorption_m {
                    three(&mut o, "absorption", liq.absorption_m);
                    wrote_any = true;
                }
                if liq.scattering_m != dl.scattering_m {
                    let _ = writeln!(o, "  scattering {:?}", liq.scattering_m);
                    wrote_any = true;
                }
                if liq.ior != dl.ior || (!wrote_any && !m.is_liquid()) {
                    let _ = writeln!(o, "  ior {:?}", liq.ior);
                }
                if liq.wave_scale != dl.wave_scale {
                    let _ = writeln!(o, "  wave_scale {:?}", liq.wave_scale);
                }
            }
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_debris_resolves_forward_backward_self_and_append_missing() {
        let a_text = "\
material ashlar
  density 2400
  hardness 550
  compressive_strength 2500
  tensile_strength 180
  debris \"rubble core\"
material rubble core
  density 2100
  hardness 300
  compressive_strength 1350
  tensile_strength 100
  debris \"rubble core\"
material numeric_ref
  debris 2
";
        let a = MaterialFile::parse(a_text).expect("named debris parses");
        assert_eq!(a.row("ashlar").unwrap().1.debris, 2);
        assert_eq!(a.row("rubble core").unwrap().1.debris, 2);
        assert_eq!(a.row("numeric_ref").unwrap().1.debris, 2);
        assert_eq!(a.debris_name(&a.rows[0]), Some("rubble core"));
        assert_eq!(MaterialFile::parse(&a.canonical()).unwrap(), a);
        assert_eq!(MaterialFile::of_table(&a.table()), a);

        let mut base = MaterialFile::parse("material rock\nmaterial ore\n").unwrap();
        base.append_missing(&a);
        let (rubble_id, _) = base.row("rubble core").unwrap();
        assert_eq!(rubble_id, 4);
        assert_eq!(base.row("ashlar").unwrap().1.debris, rubble_id);
        assert_eq!(base.row("rubble core").unwrap().1.debris, rubble_id);
        assert_eq!(base.row("numeric_ref").unwrap().1.debris, rubble_id);

        let err = MaterialFile::parse("material a\n  debris \"missing row\"\n").unwrap_err();
        assert_eq!(err.line, 2);
        assert!(err.message.contains("missing row"), "{err}");

        let bad_q = MaterialFile::parse("material a\n  debris \"unterminated\n").unwrap_err();
        assert_eq!(bad_q.line, 2);
    }

    #[test]
    fn parse_rejects_out_of_range_floats_and_append_missing_caps_at_max_materials() {
        for bad in [
            "material a\n  albedo -0.1 0.2 0.3\n",
            "material a\n  albedo NaN 0.2 0.3\n",
            "material a\n  roughness 1.2\n",
            "material a\n  roughness -0.01\n",
            "material a\n  emission 0.0 -1.0 0.0\n",
            "material a\n  opacity 1.5\n",
            "material a\n  acoustic 0.1 0.2 1.1\n",
            "material a\n  ior 0.95\n",
            "material a\n  wave_scale -0.5\n",
        ] {
            assert!(MaterialFile::parse(bad).is_err(), "accepted {bad:?}");
        }

        let mut full = MaterialFile {
            rows: (0..MAX_MATERIALS - 2)
                .map(|i| Material::named(format!("m{i}")))
                .collect(),
        };
        let extra = MaterialFile::parse(
            "material extra_a\n  debris \"extra_b\"\nmaterial extra_b\nmaterial extra_c\n",
        )
        .unwrap();
        full.append_missing(&extra);
        assert_eq!(full.rows.len(), MAX_MATERIALS - 1);
        assert_eq!(full.table().len(), MAX_MATERIALS);
        assert_eq!(full.row("extra_a").unwrap().1.debris, 0);
    }
}
