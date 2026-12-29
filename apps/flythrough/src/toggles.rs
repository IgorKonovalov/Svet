//! The fly-through's toggles: one table of key, name, HUD row, getter and flip over
//! [`hud::Modes`], which owns no GPU object. The run dispatches its keys through the table
//! (`run::keys`), the HUD's mode block shows each toggle's mode in the row the table names
//! ([`hud::Modes::write_rows`]), and a press prints that row.
//!
//! The keys that are actions with no mode are [`ACTIONS`]: binds, a label, a menu page, an
//! optional mode in words and the [`Act`] the run calls. Both tables are the menu's source
//! (`hud::menu::entries`): its pages, its palette, its Keys page and `flythrough --keys`.
//! An entry with no key (`Press::Menu`, an action with no binds) is the menu's only; the keys
//! that stay are the shortcuts of ADR-0061's key table.

use crate::cli::next_far_normal;
use crate::hud::menu::{Group, RunView};
use crate::hud::{self, HudRow, Modes};
use svet_app::{Input, KeyCode, PadButton};

/// What presses a toggle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// A key, and the pad button that does the same, if any.
    Key(KeyCode, Option<PadButton>),
    /// No key: the toggle is the menu's only.
    Menu,
}

/// One toggle: what presses it, its name, the HUD row that shows its mode, the mode in words
/// as that row shows it, and the change a press makes, its banner shown from the time given.
pub struct Toggle {
    pub press: Press,
    pub name: &'static str,
    /// The menu's page the toggle is an entry of.
    pub group: Group,
    pub row: HudRow,
    pub get: fn(&Modes) -> String,
    pub flip: fn(&mut Modes, f64),
    /// What the toggle needs of the run to act; `None` for always.
    pub needs: Option<Needs>,
    /// A number's step and range: `Enter` edits it with the arrows instead of `flip`
    /// (`hud::menu`); `None` for a switch or a cycle, which `Enter` flips.
    pub number: Option<Number>,
}

/// A number an entry edits: one step up (`1`) or down (`-1`), held in its range, and the
/// range in words as the edited row shows it after the value.
#[derive(Clone, Copy)]
pub struct Number {
    pub step: fn(&mut Modes, i32),
    pub range: fn(&Modes, &RunView) -> String,
}

impl Toggle {
    /// Whether `input` presses this toggle's key or pad button this frame.
    pub fn pressed(&self, input: &Input) -> bool {
        match self.press {
            Press::Key(key, pad) => input.pressed(key) || pad.is_some_and(|b| input.pad_pressed(b)),
            Press::Menu => false,
        }
    }
}

/// Flips `t` on `m` at `now` and gives the line a press prints: the toggle's HUD row with the
/// new mode. Its key's press and the menu's `Enter` both come here.
pub fn press(t: &Toggle, m: &mut Modes, now: f64) -> String {
    (t.flip)(m, now);
    m.row(t.row)
}

fn on(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

#[macro_use]
mod macros;
mod actions;
mod cycle;
mod needs;
pub use actions::*;
pub(crate) use cycle::{next_missing_light, next_reach};
pub use needs::Needs;

/// The queue's order in words.
fn order_words(m: &Modes) -> String {
    m.queue.order().words()
}

/// The `lights` row in words.
fn lights_words(m: &Modes) -> String {
    m.row(HudRow::Lights)
}

/// The largest angle weight `queue angle` steps up to.
pub const QUEUE_ANGLE_MAX: f32 = 8.0;

/// The queue's angle weight one step up (doubled, from 0 to 1/4, at most
/// [`QUEUE_ANGLE_MAX`]) or down (halved, to 0 under 1/64).
fn step_queue_angle(m: &mut Modes, d: i32) {
    let a = m.queue.angle;
    m.queue.angle = if d > 0 {
        if a > 0.0 {
            (a * 2.0).min(QUEUE_ANGLE_MAX)
        } else {
            0.25
        }
    } else if a * 0.5 < 1.0 / 64.0 {
        0.0
    } else {
        a * 0.5
    };
}

/// The toggle table: every key of the fly-through that switches a mode.
pub static TOGGLES: &[Toggle] = &[
    lighting!("filter iterations", Atrous, |m| {
        let mut out = String::new();
        m.write_filter_count(&mut out);
        out
    }),
    lighting!(F7, "lamp", Lamp, |m| format!(
        "lamp {}",
        on(m.lighting.lamp)
    )),
    lighting!("lamp bounce", LampBounce, |m| format!(
        "lamp bounce {}",
        on(m.lighting.lamp_bounce)
    )),
    lighting!("ore pulse", Pulse, |m| format!("ore pulse {}", on(m.pulse))),
    lighting!("exposure", Exposure, |m| format!(
        "exposure {}",
        m.exposure_mode()
    )),
    media!("aerial", Lighting, |m| m.aerial_word(), |m, _| m.aerial ^=
        true),
    Toggle {
        press: Press::Menu,
        name: "look",
        group: Group::Look,
        needs: None,
        number: None,
        row: HudRow::Look,
        get: |m| format!("look {}", m.preset.name),
        flip: cycle::next_look,
    },
    media!(
        "mist",
        Look,
        |m| hud::mist_word(m.media.mist, m.sun_z()),
        |m, _| { hud::next_mist(&mut m.media.mist) }
    ),
    hud::FOG_DENSITY,
    hud::FOG_FALLOFF,
    hud::FOG_ANISOTROPY,
    hud::FOG_HAZE,
    Toggle {
        press: Press::Menu,
        name: "far normal",
        group: Group::Look,
        needs: Some(Needs::FaceNormals),
        number: None,
        row: HudRow::Look,
        get: |m| crate::LookPreset::far_normal_words(m.look.normal_mode, m.look.far_normal),
        flip: |m, now| {
            m.look.far_normal = next_far_normal(m.look.far_normal);
            m.show_look(&m.preset.clone(), m.look.far_normal, now);
        },
    },
    cycle::FAR_FIELD,
    // The voxels' colour layers (ADR-0090), each named on the look row while on.
    color!("voxel color", hud::color_words, |m| {
        m.color = hud::next_color(m.color)
    }),
    color!("speckle amount", hud::speckle_words, hud::step_speckle),
    color!(
        "drift amount",
        hud::drift_amount_words,
        hud::step_drift_amount
    ),
    color!(
        "drift octave",
        |m| hud::octave_words(m.color),
        hud::step_octave
    ),
    color!("voxel grain", |m| hud::grain_words(m.color), |m| {
        m.color.grain = !m.color.grain
    }),
    // The bloom's level count (ADR-0096): off, 3 (the floor form), 5 (the rich one).
    Toggle {
        press: Press::Menu,
        name: "bloom",
        group: Group::Look,
        needs: None,
        number: None,
        row: HudRow::Look,
        get: |m| m.bloom.words(),
        flip: |m, _| m.bloom.levels = crate::cli::settings::BloomArgs::next_levels(m.bloom.levels),
    },
    Toggle {
        press: Press::Menu,
        name: "water reflection",
        group: Group::Look,
        needs: None,
        number: None,
        row: HudRow::Look,
        get: |m| format!("water reflection {}", m.water_reflection.name()),
        flip: |m, _| m.water_reflection = m.water_reflection.next(),
    },
    Toggle {
        press: Press::Menu,
        name: "volumetrics",
        group: Group::Look,
        needs: None,
        number: None,
        row: HudRow::Look,
        get: |m| format!("volumetrics {}", m.volumetrics.name()),
        flip: |m, _| m.volumetrics = m.volumetrics.next(),
    },
    hud::clouds::CLOUDS_QUALITY,
    hud::clouds::CLOUD_COVERAGE,
    hud::clouds::CLOUD_DENSITY,
    hud::clouds::CLOUD_BASE,
    hud::clouds::CLOUD_THICKNESS,
    hud::clouds::CLOUD_WIND_SPEED,
    hud::clouds::CLOUD_WIND_DIR,
    hud::clouds::CLOUD_CIRRUS_COVERAGE,
    hud::clouds::CLOUD_CIRRUS_OPTICAL_DEPTH,
    hud::weather::WEATHER_QUALITY,
    hud::weather::WEATHER_PRESET,
    hud::weather::WEATHER_CYCLE,
    hud::weather::WEATHER_RAIN,
    hud::weather::WEATHER_SNOW,
    hud::weather::WEATHER_WIND_SPEED,
    hud::weather::WEATHER_WIND_DIR,
    hud::weather::WEATHER_CLOUDS,
    hud::weather::WEATHER_HAZE,
    hud::weather::WEATHER_LIGHTNING,
    hud::weather::WEATHER_MOISTURE,
    Toggle {
        press: Press::Key(KeyCode::KeyU, None),
        name: "mirror pack",
        group: Group::Debug,
        needs: None,
        number: None,
        row: HudRow::Mirror,
        get: |m| crate::hud::mirror_pack_row(m.mirror_pack),
        flip: |m, _| m.mirror_pack = m.mirror_pack.next(),
    },
    Toggle {
        press: Press::Key(KeyCode::F9, None),
        name: "view",
        group: Group::Debug,
        needs: None,
        number: None,
        row: HudRow::Look,
        get: |m| format!("view {}", m.look.view.name()),
        flip: |m, now| {
            m.look.view = m.look.view.next();
            m.show_view(m.look.view, now);
        },
    },
    Toggle {
        press: Press::Key(KeyCode::F10, None),
        name: "upscaler",
        group: Group::Upscaler,
        needs: None,
        number: None,
        row: HudRow::Upscaler,
        get: |m| format!("upscaler {}", m.upscaler.mode.name()),
        flip: |m, now| {
            let mode = m.upscaler.mode.next();
            let scale = if mode == hud::UpscalerMode::Off {
                "1"
            } else {
                m.scale
            };
            m.upscaler.change(mode, scale, now);
        },
    },
    Toggle {
        press: Press::Menu,
        name: "sharpen",
        group: Group::Upscaler,
        needs: None,
        number: None,
        row: HudRow::Upscaler,
        get: |m| format!("sharpen {:.2}", m.upscaler.sharpen),
        flip: |m, now| {
            let s = hud::next_sharpen(m.upscaler.sharpen);
            m.upscaler.set_sharpen(s, now);
        },
    },
    Toggle {
        press: Press::Menu,
        name: "pan",
        group: Group::Upscaler,
        needs: Some(Needs::Pan),
        number: None,
        row: HudRow::Upscaler,
        get: |m| format!("pan {}", m.pan.as_ref().map_or("none", |p| on(p.on))),
        flip: |m, now| {
            if let Some(p) = m.pan.as_mut() {
                p.toggle(now);
            }
        },
    },
    Toggle {
        press: Press::Menu,
        name: "queue order",
        group: Group::Queue,
        needs: None,
        number: None,
        row: HudRow::Queue,
        get: order_words,
        flip: |m, _| {
            let q = &mut m.queue;
            (q.distance, q.tier) = match (q.distance, q.tier) {
                (false, false) => (false, true),
                (false, true) => (true, false),
                (true, _) => (false, false),
            };
        },
    },
    Toggle {
        press: Press::Menu,
        name: "queue angle",
        group: Group::Queue,
        needs: None,
        number: Some(Number {
            step: step_queue_angle,
            range: |_, _| format!("0..{QUEUE_ANGLE_MAX}, doubled or halved"),
        }),
        row: HudRow::Queue,
        get: |m| format!("angle {}", m.queue.angle),
        flip: |m, _| step_queue_angle(m, 1),
    },
    Toggle {
        press: Press::Menu,
        name: "queue withdraw",
        group: Group::Queue,
        needs: None,
        number: None,
        row: HudRow::Queue,
        get: |m| format!("withdraw {}", on(m.queue.withdraw)),
        flip: |m, _| m.queue.withdraw = !m.queue.withdraw,
    },
    Toggle {
        press: Press::Menu,
        name: "full-first",
        group: Group::Queue,
        needs: None,
        number: None,
        row: HudRow::Queue,
        get: |m| match m.queue.full_first {
            Some(r) => format!("full first {r}"),
            None => "full first off".to_owned(),
        },
        flip: |m, _| {
            m.queue.full_first = match m.queue.full_first {
                Some(_) => None,
                None => Some(svet_render::settings::QueueSettings::DEFAULT_NEAR),
            };
        },
    },
    Toggle {
        press: Press::Menu,
        name: "missing light",
        group: Group::Queue,
        needs: None,
        number: None,
        row: HudRow::Queue,
        get: |m| format!("missing light {}", m.queue.missing_light.name()),
        flip: |m, _| m.queue.missing_light = next_missing_light(m.queue.missing_light),
    },
    Toggle {
        press: Press::Menu,
        name: "reach",
        group: Group::Queue,
        needs: None,
        number: None,
        row: HudRow::Queue,
        get: |m| format!("reach {}", m.queue.reach.name()),
        flip: |m, _| m.queue.reach = next_reach(m.queue.reach),
    },
    Toggle {
        press: Press::Menu,
        name: "carry",
        group: Group::Lights,
        needs: None,
        number: None,
        row: HudRow::Lights,
        get: lights_words,
        flip: |m, now| {
            m.lights.toggle_carry();
            let words = format!("carry {}", on(m.lights.carry));
            m.show_lights(words, now);
        },
    },
    Toggle {
        press: Press::Menu,
        name: "color",
        group: Group::Lights,
        needs: None,
        number: None,
        row: HudRow::Lights,
        get: lights_words,
        flip: |m, now| {
            let name = m.lights.cycle_color();
            m.show_lights(format!("colour {name}"), now);
        },
    },
    Toggle {
        press: Press::Menu,
        name: "bounce",
        group: Group::Lights,
        needs: Some(Needs::Light),
        number: None,
        row: HudRow::Lights,
        get: lights_words,
        flip: |m, now| {
            let words = match m.lights.toggle_bounce() {
                Some(b) => format!("bounce {}", on(b)),
                None => "bounce: no light".to_string(),
            };
            m.show_lights(words, now);
        },
    },
    Toggle {
        press: Press::Key(KeyCode::KeyX, Some(PadButton::West)),
        name: "cutaway",
        group: Group::Debug,
        needs: None,
        number: None,
        row: HudRow::Controls,
        get: |m| format!("cutaway {}", m.cutaway.name()),
        flip: |m, _| m.cutaway = m.cutaway.next(),
    },
    Toggle {
        press: Press::Menu,
        name: "shadow ray",
        group: Group::Debug,
        needs: None,
        number: None,
        row: HudRow::Controls,
        get: |m| format!("shadow ray {}", on(m.shadow_ray)),
        flip: |m, _| m.shadow_ray = !m.shadow_ray,
    },
    diag!(
        "filter",
        |m| format!("filter {}", on(m.lighting.filter)),
        |m| {
            m.lighting.filter = !m.lighting.filter;
        }
    ),
    diag!(
        "key jitter",
        |m| format!("key jitter {}", on(!m.diag.hooks.key_no_jitter)),
        |m| {
            m.diag.hooks.key_no_jitter = !m.diag.hooks.key_no_jitter;
        }
    ),
    diag!(
        "stair rules",
        |m| format!("stair rules {}", on(!m.diag.hooks.no_stair)),
        |m| {
            m.diag.hooks.no_stair = !m.diag.hooks.no_stair;
        }
    ),
    diag!(
        "queue freeze",
        |m| format!("queue freeze {}", on(m.diag.queue_frozen)),
        |m| {
            m.diag.queue_frozen = !m.diag.queue_frozen;
        }
    ),
    diag!(
        "tone map",
        |m| format!(
            "tone map {}",
            if m.diag.hooks.hue_keeping_tone_map {
                "hue"
            } else {
                "aces"
            }
        ),
        |m| {
            m.diag.hooks.hue_keeping_tone_map = !m.diag.hooks.hue_keeping_tone_map;
        }
    ),
    Toggle {
        press: Press::Key(KeyCode::KeyO, None),
        name: "entity sun shadow",
        group: Group::Lighting,
        needs: None,
        number: None,
        row: HudRow::Lighting,
        get: |m| format!("entity sun shadow {}", m.lighting.entity_sun_shadow.name()),
        flip: |m, now| {
            m.lighting.entity_sun_shadow = m.lighting.entity_sun_shadow.next();
            m.banner_at = now;
        },
    },
    Toggle {
        press: Press::Menu,
        name: "time",
        group: Group::World,
        needs: Some(Needs::Sky),
        number: Some(Number {
            step: |m, d| m.clock.step_hours_held(d),
            range: |_, _| "00:00..23:59, an hour a step".to_owned(),
        }),
        row: HudRow::Lighting,
        get: |m| {
            let mut out = String::new();
            m.clock.write_time(&mut out);
            out
        },
        flip: |m, _| m.clock.step_hours_held(1),
    },
    Toggle {
        press: Press::Menu,
        name: "day cycle",
        group: Group::World,
        needs: Some(Needs::Sky),
        number: None,
        row: HudRow::Lighting,
        get: |m| format!("day cycle {}", on(m.clock.running)),
        flip: |m, now| {
            m.clock.running = !m.clock.running;
            m.banner_at = now;
        },
    },
    crate::night::MOON_PHASE,
    crate::night::SKY_BODIES,
    Toggle {
        press: Press::Menu,
        name: "dig radius",
        group: Group::Moving,
        needs: None,
        number: Some(Number {
            step: |m, d| {
                let (lo, hi) = m.dig_range();
                m.dig_radius = (m.dig_radius + i64::from(d) * m.dig_step()).clamp(lo, hi);
            },
            range: |m, _| {
                let (lo, hi) = m.dig_range();
                let to_m =
                    |r: i64| r as f64 * f64::from(m.voxel_size) / svet_world::FIXED_ONE as f64;
                format!("{:.1}..{:.1} m", to_m(lo), to_m(hi))
            },
        }),
        row: HudRow::Controls,
        get: |m| format!("dig radius {:.1} m", m.dig_radius_m()),
        flip: |m, _| {
            let (_, hi) = m.dig_range();
            m.dig_radius = (m.dig_radius + m.dig_step()).min(hi);
        },
    },
    Toggle {
        press: Press::Menu,
        name: "place as",
        group: Group::Structures,
        needs: None,
        number: None,
        row: HudRow::Structures,
        get: |m| format!("place as {}", m.place_as.name()),
        flip: |m, _| m.place_as = m.place_as.other(),
    },
    Toggle {
        press: Press::Menu,
        name: "clear box",
        group: Group::Structures,
        needs: None,
        number: None,
        row: HudRow::Structures,
        get: |m| format!("clear box {}", on(m.clear_box)),
        flip: |m, _| m.clear_box = !m.clear_box,
    },
    Toggle {
        press: Press::Menu,
        name: "build in stages",
        group: Group::Structures,
        needs: None,
        number: None,
        row: HudRow::Structures,
        get: |m| format!("build in stages {}", on(m.build_in_stages)),
        flip: |m, _| m.build_in_stages = !m.build_in_stages,
    },
    Toggle {
        press: Press::Menu,
        name: "foundation",
        group: Group::Structures,
        needs: None,
        number: None,
        row: HudRow::Structures,
        get: |m| format!("foundation {}", on(m.foundation)),
        flip: |m, _| m.foundation = !m.foundation,
    },
    Toggle {
        press: Press::Menu,
        name: "structure scale",
        group: Group::Structures,
        needs: None,
        number: Some(Number {
            step: |m, d| {
                m.structure_scale = (m.structure_scale as i32 + d).clamp(1, MAX_SCALE) as u32;
            },
            range: |_, _| format!("1..{MAX_SCALE}"),
        }),
        row: HudRow::Structures,
        get: |m| format!("structure scale {}", m.structure_scale),
        flip: |m, _| m.structure_scale = m.structure_scale % MAX_SCALE as u32 + 1,
    },
    Toggle {
        press: Press::Key(KeyCode::KeyF, Some(PadButton::DpadUp)),
        name: SNAP,
        group: Group::Structures,
        needs: None,
        number: None,
        row: HudRow::Structures,
        get: |m| format!("snap {}", m.snap.name()),
        flip: |m, _| m.snap = m.snap.other(),
    },
    Toggle {
        press: Press::Key(KeyCode::KeyH, None),
        name: SHOW_BELT,
        group: Group::Readings,
        needs: None,
        number: None,
        row: HudRow::Look,
        get: |m| format!("show belt {}", on(m.show_belt)),
        flip: |m, _| m.show_belt = !m.show_belt,
    },
];

/// The `readings` group's creative-belt visibility toggle (`H` key; Plan 0199 Phase 5).
pub const SHOW_BELT: &str = "show belt";

/// The `structures` group's snap toggle's name: its key's press says its row in the notice.
pub const SNAP: &str = "snap";

/// A structure's largest scale (`svet_assets::vox::MAX_SCALE`).
const MAX_SCALE: i32 = svet_assets::vox::MAX_SCALE as i32;
