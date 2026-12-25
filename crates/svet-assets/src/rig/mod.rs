//! The `.rig` text file: which `.vox` node is which part, where each part pivots and hangs,
//! which palette entries are which material, and the clips (ADR-0051).
//!
//! One statement a line; `#` starts a comment; tokens are separated by whitespace.
//!
//! ```text
//! vox walker.vox                       # the .vox file, relative to the rig
//! rate 30                              # ticks per second, for viewers (default 30)
//! material 9 glow_amber                # palette index -> a material name
//! part torso node torso pivot 4 3 0 detail 2         # z is up: the torso's bottom center
//! part head  node head  parent torso at 0 0 12  pivot 3 3 0 detail 2
//! part leg_l model 2    parent torso at -2 0 0  pivot 1.5 1.5 8 detail 2
//! body ground radius 4 height 26 step 4  # optional: what moves the model
//! clip walk ticks 40 loop stride 16    # stride optional: one cycle's distance
//! key 0  leg_l rot x 30
//! key 20 leg_l rot x -30 move 0 0 0.5
//! key 40 leg_l rot x 30
//! ```
//!
//! - **`material <index> <name>`** maps a palette index to the table's row of that name;
//!   `auto` leaves the index to its palette row (as no line does), `air` writes air and `skip`
//!   leaves the world alone. Every index no line decides takes its palette row (ADR-0065).
//! - **`part <name>`** takes, in any order: `node <name>` (the `.vox` transform node of that
//!   name, whose shape gives the voxels) or `model <index>`; `pivot x y z` (required, in the
//!   part's model voxels); `parent <part>` and `at x y z` (the pivot's rest place from the
//!   parent's pivot, in the parent's model voxels, or from the root in the part's own for a part
//!   with no parent); `detail 1|2|4` (default 1). A parent may be declared later in the file.
//! - **`key <tick> <part>`** then any of `rot <x|y|z> <whole degrees>`, `move x y z` (an
//!   offset from the rest place, in the parent's model voxels as `at`), and `scale u` or
//!   `scale x y z` (per-axis scale in `[0.25, 4]`, replacing the rest scale of 1, ADR-0064).
//!   Several `rot` compose in the order written: the product `r1 * r2 * ...`, each later turn
//!   about the axes the earlier ones turned. A key belongs to the clip above it; one part's keys
//!   rise in tick.
//! - **`body ground radius R height H [step S]`** or **`body surface radius R [reach A]`**, at
//!   most one: the body a mover gives the model (a ground body for the character controller,
//!   a surface body for the surface mover, ADR-0062), in the root part's model voxels.
//!   `step` defaults to the radius and `reach` to half the radius plus one world voxel, both
//!   taken in world units at build. The words carry no meaning past which mover fits.
//! - **`clip <name> ticks <n> [loop] [stride D]`**: `stride` is the distance one cycle of the
//!   clip carries the body, in the root part's model voxels, at least 0 (0, the default, is
//!   in place).
//! - **`variant <name>`** (up to `MAX_VARIANTS - 1` = 15 non-base variants; `base` is reserved
//!   for variant `0`, ADR-0068), followed by any of:
//!   - **`hide <part>`**: hides `part` while keeping its pose and GPU slot;
//!   - **`swap <part> (node <name> | model <index>) [pivot x y z]`**: replaces `part`'s volume
//!     with an alternate from the `.vox` (inheriting `part`'s pivot when `pivot` is omitted);
//!   - **`remap <from> <to>`**: remaps material row `<from>` to `<to>` across every part.
//! - **Lengths** are decimals that are whole multiples of 1/256 (`1.5`, `-0.25`, `0.00390625`).
//!   At build a length in model voxels becomes 1/256 world voxel by dividing by the detail,
//!   rounded half away from zero.
//! - **Degrees** become Q14 through a committed table of sines (never the platform's `sin`).
//!
//! The rest layout goes into a rest [`Pose`] (the part has no rest offset of its own); a key's
//! translation is an offset from it (see [`svet_entity::sample`]).

mod build;
mod parse;

use svet_entity::{Clip, Model, Pose, Quat};

use crate::sines::sin_cos_half_degrees;

/// A source line number, 1-based. It does not count toward equality, so a rig written back
/// and parsed again equals the first parse.
#[derive(Clone, Copy, Debug, Default)]
pub struct Line(pub usize);

impl std::hash::Hash for Line {
    /// Nothing: equal rigs hash alike whatever their lines.
    fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
}

impl PartialEq for Line {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Line {}

/// A rig error: the line it was found on (`None` for one found against the `.vox` that has no
/// single line) and a message that quotes the token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RigError {
    /// The 1-based line, or `None` for an error found against the `.vox` file.
    pub line: Option<usize>,
    /// What is wrong, quoting the offending token.
    pub message: String,
}

impl std::fmt::Display for RigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(n) => write!(f, "rig line {n}: {}", self.message),
            None => write!(f, "rig: {}", self.message),
        }
    }
}

impl std::error::Error for RigError {}

pub(super) fn err(line: usize, message: impl Into<String>) -> RigError {
    RigError {
        line: Some(line),
        message: message.into(),
    }
}

/// Where a part's voxels come from in the `.vox` file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum VoxSource {
    /// The transform node of this name; its child shape's first model.
    Node(String),
    /// The model of this index.
    Model(u32),
}

/// An axis of a `rot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    /// The x axis.
    X,
    /// The y axis.
    Y,
    /// The z axis (up).
    Z,
}

impl Axis {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Z => "z",
        }
    }
}

/// A `material` line: a palette index and a material name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RigMaterial {
    /// The palette index.
    pub index: u8,
    /// The material table row's name, or `auto`, `air` or `skip`.
    pub name: String,
    /// Where the line was written.
    pub line: Line,
}

/// A `part` line. Lengths are in 1/256 model voxel.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RigPart {
    /// The part's name.
    pub name: String,
    /// Where its voxels come from.
    pub source: VoxSource,
    /// The parent part's name; `None` for the root.
    pub parent: Option<String>,
    /// The pivot's rest place from the parent's pivot, in 1/256 of the parent's model voxel (of
    /// the part's own for a part with no parent).
    pub at: [i32; 3],
    /// The pivot in the part's space, 1/256 model voxel.
    pub pivot: [i32; 3],
    /// Voxels per model voxel along each axis: 1, 2 or 4.
    pub detail: u8,
    /// Where the line was written.
    pub line: Line,
}

/// A `key` line.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RigKey {
    /// The tick the key sits at, from the clip's start.
    pub tick: u32,
    /// The part it poses.
    pub part: String,
    /// In the order written, whole degrees.
    pub rots: Vec<(Axis, i32)>,
    /// The offset from the rest place, in 1/256 of the parent's model voxel as [`RigPart::at`].
    pub moved: [i32; 3],
    /// Per-axis scale in 1/256 (`SCALE_ONE` = 256, `64..=1024`; ADR-0064).
    pub scale: [u16; 3],
    /// Where the line was written.
    pub line: Line,
}

/// A `clip` line and the keys under it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RigClip {
    /// The clip's name.
    pub name: String,
    /// Its length in ticks, at least 1.
    pub ticks: u32,
    /// Whether it repeats from tick 0 at its end.
    pub looped: bool,
    /// One cycle's distance, 1/256 of the root part's model voxel; 0 is in place.
    pub stride: i32,
    /// The keys under the clip, in file order.
    pub keys: Vec<RigKey>,
    /// Where the line was written.
    pub line: Line,
}

/// A `body` line, lengths in 1/256 of the root part's model voxel as written; the defaults
/// are applied at build.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RigBodyLine {
    /// `body ground`: a vertical cylinder for the character controller.
    Ground {
        /// The cylinder's radius.
        radius: i32,
        /// The cylinder's height.
        height: i32,
        /// The step height; `None` takes the radius.
        step: Option<i32>,
        /// Where the line was written.
        line: Line,
    },
    /// `body surface`: a sphere for the surface mover.
    Surface {
        /// The sphere's radius.
        radius: i32,
        /// The attach reach; `None` takes half the radius plus one world voxel.
        reach: Option<i32>,
        /// Where the line was written.
        line: Line,
    },
}

/// A built body, lengths in 1/256 world voxel: which mover fits the model and its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RigBody {
    /// A vertical cylinder for the character controller.
    Ground {
        /// The cylinder's radius.
        radius: i64,
        /// The cylinder's height.
        height: i64,
        /// The highest step it climbs.
        step: i64,
    },
    /// A sphere for the surface mover; `reach` is its attach reach.
    Surface {
        /// The sphere's radius.
        radius: i64,
        /// How far it reaches to attach to a face.
        reach: i64,
    },
}

/// A `hide` line inside a `variant` block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RigHide {
    /// The part name to hide.
    pub part: String,
    /// Where the line was written.
    pub line: Line,
}

/// A `swap` line inside a `variant` block: replaces a part's volume with an alternate from the
/// `.vox` file, optionally overriding its local pivot.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RigSwap {
    /// The part name to swap.
    pub part: String,
    /// Where the alternate's voxels come from.
    pub source: VoxSource,
    /// Alternate local pivot in 1/256 model voxel; `None` inherits the part's own pivot.
    pub pivot: Option<[i32; 3]>,
    /// Where the line was written.
    pub line: Line,
}

/// A `remap` line inside a `variant` block: replaces one material row with another.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RigRemap {
    /// The source material name.
    pub from: String,
    /// The replacement material name.
    pub to: String,
    /// Where the line was written.
    pub line: Line,
}

/// A `variant` block (ADR-0068): hidden parts, volume swaps and material remaps.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RigVariant {
    /// The variant's name (never `"base"`).
    pub name: String,
    /// Parts hidden in this variant, in file order.
    pub hides: Vec<RigHide>,
    /// Part volume swaps in this variant, in file order.
    pub swaps: Vec<RigSwap>,
    /// Material remaps in this variant, in file order.
    pub remaps: Vec<RigRemap>,
    /// Where the `variant` line was written.
    pub line: Line,
}

/// A parsed rig: every statement as written, checked for names and order but not yet against
/// the `.vox` file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Rig {
    /// The `.vox` path as written, relative to the rig file.
    pub vox: String,
    /// Ticks per second, for viewers.
    pub rate: u32,
    /// The `material` lines, in file order.
    pub materials: Vec<RigMaterial>,
    /// In file order.
    pub parts: Vec<RigPart>,
    /// The `body` line, if any.
    pub body: Option<RigBodyLine>,
    /// The non-base variants (`1..=variants.len()`), in file order.
    pub variants: Vec<RigVariant>,
    /// The clips, in file order.
    pub clips: Vec<RigClip>,
}

/// A rig built against its `.vox` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RigModel {
    /// The parts, parents before children (file order otherwise), with any declared variants.
    pub model: Model,
    /// The part names in the model's order.
    pub part_names: Vec<String>,
    /// The non-base variant names in variant order (`variant_names[i]` is variant `(i + 1) as u8`;
    /// variant `0` is always `"base"`).
    pub variant_names: Vec<String>,
    /// The rest layout: each part's rest place from its parent in [`svet_entity::PartPose::t`],
    /// rotations the identity, the root at the origin. The `rest` argument of
    /// [`svet_entity::sample`].
    pub rest: Pose,
    /// The clips in file order, each with its stride in 1/256 world voxel.
    pub clips: Vec<(String, Clip)>,
    /// The `body` line in 1/256 world voxel, by the root part's detail.
    pub body: Option<RigBody>,
}

impl RigModel {
    /// Variant index for `name`: `"base"` returns `Some(0)`, declared variants return
    /// `Some(1..=variant_names.len())`.
    pub fn variant_index(&self, name: &str) -> Option<u8> {
        if name == "base" {
            return Some(0);
        }
        self.variant_names
            .iter()
            .position(|v| v == name)
            .map(|i| (i + 1) as u8)
    }

    /// Variant name for `index`: `0` returns `Some("base")`, declared variants return their name.
    pub fn variant_name(&self, index: u8) -> Option<&str> {
        if index == 0 {
            return Some("base");
        }
        self.variant_names
            .get(usize::from(index - 1))
            .map(String::as_str)
    }
}

/// Ticks per second when the rig names no `rate`.
pub const DEFAULT_RATE: u32 = 30;
/// The largest whole-degree value a `rot` takes, either sign.
pub const MAX_DEGREES: i32 = 3600;

/// A length in 1/256 model voxel at `detail` as 1/256 world voxel, rounded half away from zero.
pub(super) fn to_world(v: [i32; 3], detail: u8) -> [i32; 3] {
    let d = i32::from(detail);
    v.map(|c| {
        let q = (2 * c.abs() + d) / (2 * d);
        if c < 0 { -q } else { q }
    })
}

/// One whole-degree turn about an axis as a Q14 quaternion: `(cos h, sin h * axis)` with `h`
/// half the angle, from the committed table.
pub fn axis_rotation(axis: Axis, degrees: i32) -> Quat {
    // Half the angle in degrees is `degrees` half-degree steps.
    let (s, c) = sin_cos_half_degrees(i64::from(degrees));
    match axis {
        Axis::X => Quat([c, s, 0, 0]),
        Axis::Y => Quat([c, 0, s, 0]),
        Axis::Z => Quat([c, 0, 0, s]),
    }
}

/// A key's rotations composed in the order written: `r1 * r2 * ...`. No rotation is the
/// identity, and a single one is its table value exactly.
pub fn key_rotation(rots: &[(Axis, i32)]) -> Quat {
    let mut it = rots.iter().map(|&(a, d)| axis_rotation(a, d));
    let Some(first) = it.next() else {
        return Quat::IDENTITY;
    };
    it.fold(first, |acc, q| acc * q)
}
