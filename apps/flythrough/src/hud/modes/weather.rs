//! Live cosmetic weather state, presets, `Tab`/Inspector sliders and derived moisture/washout
//! readout (`ADR-0031`, `Plan 0036`).

use crate::hud::menu::Group;
use crate::hud::{HudRow, Modes};
use crate::toggles::{Needs, Number, Press, Toggle};
use svet_render::{
    StormFront, SurfaceMoisture, Weather, WeatherCycle, WeatherEvent, WeatherQuality, WeatherState,
    WeatherZone, WeatherZoneKind,
};

/// Named starting weather preset accepted by `--weather` and the `weather preset` menu entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeatherPreset {
    #[default]
    Clear,
    Rain,
    Storm,
    Snow,
    Fog,
    Cycle,
    Front,
    Drip,
    Spores,
    Arcs,
}

impl WeatherPreset {
    pub const ALL: [Self; 10] = [
        Self::Clear,
        Self::Rain,
        Self::Storm,
        Self::Snow,
        Self::Fog,
        Self::Cycle,
        Self::Front,
        Self::Drip,
        Self::Spores,
        Self::Arcs,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Rain => "rain",
            Self::Storm => "storm",
            Self::Snow => "snow",
            Self::Fog => "fog",
            Self::Cycle => "cycle",
            Self::Front => "front",
            Self::Drip => "drip",
            Self::Spores => "spores",
            Self::Arcs => "arcs",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&p| p == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub const fn state(self) -> WeatherState {
        match self {
            Self::Clear | Self::Cycle | Self::Front | Self::Drip | Self::Spores | Self::Arcs => {
                WeatherState::clear()
            }
            Self::Rain => WeatherState::rain(),
            Self::Storm => WeatherState::storm(),
            Self::Snow => WeatherState::snow(),
            Self::Fog => WeatherState::fog(),
        }
    }

    /// Subterranean [`WeatherZoneKind`] associated with this preset in caves/caverns, if any.
    pub const fn zone_kind(self) -> Option<WeatherZoneKind> {
        match self {
            Self::Drip => Some(WeatherZoneKind::Drip),
            Self::Snow => Some(WeatherZoneKind::Snow),
            Self::Spores => Some(WeatherZoneKind::Spores),
            Self::Arcs => Some(WeatherZoneKind::Arcs),
            _ => None,
        }
    }
}

/// Pending lightning strike queued for `svet-audio`'s delayed thunder synthesizer (`ADR-0134`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PendingThunder {
    /// World-metre contact point of the strike.
    pub pos_m: [f32; 3],
    /// Strike intensity (`~0.6..1.4`).
    pub strength: f32,
    /// Deterministic seed shaping crack and pressure-rumble envelopes.
    pub seed: u32,
}

/// Per-session live cosmetic weather state held on [`Modes`] and stepped by the frame loop,
/// `Tab` menu and Inspector `tree`.
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherModes {
    /// Active named preset (for menu display and start notice).
    pub preset: WeatherPreset,
    /// Clock-free tick-stepped weather simulation handed to [`svet_render::Frame::set_weather`].
    pub sim: Weather,
    /// Horizontal wind speed in `m/s` paired with `wind_dir_deg`.
    pub wind_speed: f32,
    /// Horizontal wind direction in degrees (`0..360`, `+X` east, `+Y` north).
    pub wind_dir_deg: f32,
    /// Sub-tick accumulator in seconds for stepping `sim` at `sim.tick_hz()`.
    tick_accum_s: f32,
    /// Strikes emitted since the last audio drain (consumed by `--audio`).
    pending_thunder: Vec<PendingThunder>,
    /// Last `StormFront` strike index forwarded to thunder audio (deduplicates per bolt).
    last_front_strike: Option<u8>,
    /// Last subterranean `Arcs` window forwarded to close-range cavern thunder.
    last_arc_window: Option<u64>,
}

impl Default for WeatherModes {
    fn default() -> Self {
        Self {
            preset: WeatherPreset::Clear,
            sim: Weather::default(),
            wind_speed: 0.0,
            wind_dir_deg: 20.0,
            tick_accum_s: 0.0,
            pending_thunder: Vec::new(),
            last_front_strike: None,
            last_arc_window: None,
        }
    }
}

impl WeatherModes {
    /// Seeds a deterministic weather simulation from `seed` and `preset`.
    pub fn from_preset(seed: u64, preset: WeatherPreset) -> Self {
        let mut m = Self {
            preset,
            sim: Weather::new(seed),
            wind_speed: 0.0,
            wind_dir_deg: 20.0,
            tick_accum_s: 0.0,
            pending_thunder: Vec::new(),
            last_front_strike: None,
            last_arc_window: None,
        };
        m.apply_preset(preset, true);
        m
    }

    /// Applies `preset` to the simulator; when `immediate` is true, snaps state and equilibrium
    /// moisture so starting with `--weather storm|rain|snow|fog|front` shows the look on Frame 0.
    pub fn apply_preset(&mut self, preset: WeatherPreset, immediate: bool) {
        self.preset = preset;
        if preset == WeatherPreset::Front {
            self.sim.set_cycle(WeatherCycle {
                enabled: false,
                ..self.sim.cycle()
            });
            let front = StormFront {
                origin_xy_m: self.sim.front_observer_xy_m(),
                bearing_rad: 2.65,
                span_m: 3300.0,
                duration_ticks: 3_600,
                seed: self.sim.seed(),
            };
            self.sim.set_tick(if immediate { 420 } else { 0 });
            self.sim.set_storm_front(Some(front));
            if immediate {
                self.sim.set_moisture(SurfaceMoisture::default());
            }
        } else if preset == WeatherPreset::Cycle {
            self.sim.set_storm_front(None);
            let cycle = WeatherCycle {
                enabled: true,
                ..WeatherCycle::default()
            };
            self.sim.set_cycle(cycle);
            let st = cycle.state_at(self.sim.seed(), self.sim.tick());
            if immediate {
                self.sim.set_state_immediate(st);
            } else {
                self.sim.set_target(st);
            }
        } else {
            self.sim.set_storm_front(None);
            self.sim.set_cycle(WeatherCycle {
                enabled: false,
                ..self.sim.cycle()
            });
            let st = preset.state();
            if immediate {
                self.sim.set_state_immediate(st);
                let eq = match preset {
                    WeatherPreset::Clear
                    | WeatherPreset::Fog
                    | WeatherPreset::Cycle
                    | WeatherPreset::Front
                    | WeatherPreset::Drip
                    | WeatherPreset::Spores
                    | WeatherPreset::Arcs => SurfaceMoisture::default(),
                    WeatherPreset::Rain => SurfaceMoisture {
                        wetness: 0.85,
                        leaf_water: 0.90,
                        puddles: 0.65,
                        snow_cover: 0.0,
                        aerosol_washout: 0.50,
                    },
                    WeatherPreset::Storm => SurfaceMoisture {
                        wetness: 1.0,
                        leaf_water: 1.0,
                        puddles: 1.0,
                        snow_cover: 0.0,
                        aerosol_washout: 0.75,
                    },
                    WeatherPreset::Snow => SurfaceMoisture {
                        wetness: 0.10,
                        leaf_water: 0.0,
                        puddles: 0.0,
                        snow_cover: 0.95,
                        aerosol_washout: 0.25,
                    },
                };
                self.sim.set_moisture(eq);
            } else {
                self.sim.set_target(st);
            }
        }
        self.sync_wind_polar_from_sim();
    }

    /// Updates the horizontal Z-up observer position `(x_m, y_m)` used by [`StormFront`].
    pub fn set_observer_xy_m(&mut self, xy_m: [f32; 2]) {
        self.sim.set_front_observer_xy_m(xy_m);
        if self.preset == WeatherPreset::Front
            && let Some(mut front) = self.sim.storm_front()
            && self.sim.tick() <= 420
            && front.origin_xy_m == [0.0, 0.0]
            && (xy_m[0] != 0.0 || xy_m[1] != 0.0)
        {
            front.origin_xy_m = xy_m;
            self.sim.set_storm_front(Some(front));
        }
    }

    fn sync_wind_polar_from_sim(&mut self) {
        let [wx, wy] = self.sim.target().wind_m_s;
        self.wind_speed = wx.hypot(wy);
        if self.wind_speed > 1e-3 {
            self.wind_dir_deg = wy.atan2(wx).to_degrees().rem_euclid(360.0);
        }
    }

    fn sync_wind_vec_to_sim(&mut self) {
        let rad = self.wind_dir_deg.to_radians();
        let mut st = self.sim.target();
        st.wind_m_s = [self.wind_speed * rad.cos(), self.wind_speed * rad.sin()];
        self.sim.set_state_immediate(st);
    }

    /// Steps the weather simulator at the camera's voxel position and voxel size.
    pub fn step_at(&mut self, dt_s: f32, cam_vox: [f32; 3], voxel_size: f32) {
        self.set_observer_xy_m([cam_vox[0] * voxel_size, cam_vox[1] * voxel_size]);
        self.step_dt(dt_s);
    }

    /// Steps the weather simulator by `dt_s` seconds (accumulating whole integer ticks).
    pub fn step_dt(&mut self, dt_s: f32) {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        let hz = self.sim.tick_hz() as f32;
        self.tick_accum_s += dt_s;
        let ticks = (self.tick_accum_s * hz).floor() as u64;
        if ticks > 0 {
            self.tick_accum_s -= (ticks as f32) / hz;
            let events = self.sim.step(ticks.min(600));
            let obs = self.sim.front_observer_xy_m();
            for ev in events {
                let WeatherEvent::LightningFlash {
                    tick,
                    intensity,
                    azimuth_rad,
                } = ev;
                let h = (tick.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.sim.seed()) as u32;
                let dist_m = 220.0 + 620.0 * ((h & 0xFFFF) as f32 / 65536.0);
                self.pending_thunder.push(PendingThunder {
                    pos_m: [
                        obs[0] + dist_m * azimuth_rad.cos(),
                        obs[1] + dist_m * azimuth_rad.sin(),
                        0.0,
                    ],
                    strength: intensity,
                    seed: h,
                });
            }
            if let Some(s) = self.sim.storm_sample() {
                if let Some(idx) = s.strike_index
                    && s.strike_age_s >= 0.0
                    && s.strike_strength > 0.0
                    && self.last_front_strike != Some(idx)
                {
                    self.last_front_strike = Some(idx);
                    self.pending_thunder.push(PendingThunder {
                        pos_m: s.strike_pos_m,
                        strength: s.strike_strength,
                        seed: s.strike_seed,
                    });
                }
            } else {
                self.last_front_strike = None;
            }
            if self.preset == WeatherPreset::Arcs {
                let period = (u64::from(self.sim.tick_hz()) * 7 / 2).max(1);
                let win = self.sim.tick() / period;
                if self.last_arc_window != Some(win) {
                    self.last_arc_window = Some(win);
                    let h = (win.wrapping_mul(0xBF58_476D_1CE4_E5B9) ^ self.sim.seed()) as u32;
                    let ang = ((h & 0xFFFF) as f32 / 65536.0) * std::f32::consts::TAU;
                    let r = 18.0 + 24.0 * (((h >> 16) & 0xFFFF) as f32 / 65536.0);
                    self.pending_thunder.push(PendingThunder {
                        pos_m: [obs[0] + r * ang.cos(), obs[1] + r * ang.sin(), 0.0],
                        strength: 0.65,
                        seed: h,
                    });
                }
            } else {
                self.last_arc_window = None;
            }
            // Cap queue when `--audio` is not active so it never grows unbounded.
            if self.pending_thunder.len() > 8 {
                let drop_n = self.pending_thunder.len() - 8;
                self.pending_thunder.drain(0..drop_n);
            }
            if self.preset == WeatherPreset::Front
                && let Some(mut front) = self.sim.storm_front()
                && self.sim.tick() >= front.duration_ticks
            {
                front.seed = front.seed.wrapping_add(1);
                front.origin_xy_m = self.sim.front_observer_xy_m();
                self.sim.set_tick(0);
                self.last_front_strike = None;
                self.sim.set_storm_front(Some(front));
            }
            if self.sim.cycle().enabled || self.sim.storm_front().is_some() {
                self.sync_wind_polar_from_sim();
            }
        }
    }

    /// Drains queued lightning strike contacts for `svet-audio`'s delayed thunder synthesizer.
    pub fn drain_pending_thunder(&mut self) -> Vec<PendingThunder> {
        std::mem::take(&mut self.pending_thunder)
    }

    /// Builds subterranean [`WeatherZone`] volumes for cave/showcase presets (`drip`, `snow`,
    /// `spores`, `arcs`; empty outdoors or on clear presets).
    pub fn active_zones(
        &self,
        mode: crate::cli::RunMode,
        quality: WeatherQuality,
        cam_vox: [f32; 3],
        voxel_size: f32,
    ) -> Vec<WeatherZone> {
        if quality == WeatherQuality::Off {
            return Vec::new();
        }
        let Some(kind) = self.preset.zone_kind() else {
            return Vec::new();
        };
        let is_subterranean = matches!(
            mode,
            crate::cli::RunMode::Cave
                | crate::cli::RunMode::Crystals
                | crate::cli::RunMode::Showcase
        );
        if !is_subterranean && self.preset == WeatherPreset::Snow {
            // Outdoor `--weather snow` runs open-sky snowfall, not a cave zone.
            return Vec::new();
        }
        let cx = ((cam_vox[0] * voxel_size) / 32.0).round() * 32.0;
        let cy = ((cam_vox[1] * voxel_size) / 32.0).round() * 32.0;
        let cz = cam_vox[2] * voxel_size;
        let ceiling_z_m = if mode == crate::cli::RunMode::Showcase {
            (cz + 18.0).max(24.0)
        } else {
            cz + 14.0
        };
        vec![WeatherZone {
            aabb_min_m: [cx - 48.0, cy - 48.0, cz - 24.0],
            ceiling_z_m,
            aabb_max_m: [cx + 48.0, cy + 48.0, ceiling_z_m + 2.0],
            intensity: 0.90,
            wind_m_s: [0.5, 0.2],
            kind,
        }]
    }

    /// True when weather should drive coupled cloud coverage/wind (`Plan 0187` stacking):
    /// clear default weather leaves `Clouds` 100% untouched.
    pub fn couples_clouds(&self, quality: WeatherQuality) -> bool {
        if quality == WeatherQuality::Off {
            return false;
        }
        let st = self.sim.state();
        self.sim.cycle().enabled
            || self.sim.storm_front().is_some()
            || !self.sim.is_clear()
            || st.cloud_coverage > 0.0
            || st.wind_m_s[0] != 0.0
            || st.wind_m_s[1] != 0.0
    }

    /// Formats the derived surface moisture and aerosol washout readout concisely to fit the
    /// `256 pt` Inspector panel width.
    pub fn moisture_readout(&self) -> String {
        let m = self.sim.moisture();
        format!(
            "w{:.2} l{:.2} p{:.2} s{:.2} a{:.2}",
            m.wetness, m.leaf_water, m.puddles, m.snow_cover, m.aerosol_washout
        )
    }
}

fn ensure_weather_on(m: &mut Modes) {
    if m.weather == WeatherQuality::Off {
        m.weather = WeatherQuality::Medium;
    }
}

fn edit_target_immediate(m: &mut Modes, f: impl FnOnce(&mut WeatherState)) {
    ensure_weather_on(m);
    let mut cycle = m.weather_modes.sim.cycle();
    cycle.enabled = false;
    m.weather_modes.sim.set_cycle(cycle);
    m.weather_modes.sim.set_storm_front(None);
    let mut st = m.weather_modes.sim.state();
    f(&mut st);
    m.weather_modes.sim.set_state_immediate(st);
}

fn step_rain(m: &mut Modes, d: i32) {
    edit_target_immediate(m, |st| {
        st.rain = (((st.rain + 0.05 * d as f32) * 20.0).round() / 20.0).clamp(0.0, 1.0);
    });
}

fn step_snow(m: &mut Modes, d: i32) {
    edit_target_immediate(m, |st| {
        st.snow = (((st.snow + 0.05 * d as f32) * 20.0).round() / 20.0).clamp(0.0, 1.0);
    });
}

fn step_wind_speed(m: &mut Modes, d: i32) {
    ensure_weather_on(m);
    m.weather_modes.wind_speed =
        ((m.weather_modes.wind_speed + 2.0 * d as f32).round()).clamp(0.0, 30.0);
    m.weather_modes.sync_wind_vec_to_sim();
}

fn step_wind_dir(m: &mut Modes, d: i32) {
    ensure_weather_on(m);
    m.weather_modes.wind_dir_deg =
        ((m.weather_modes.wind_dir_deg + 15.0 * d as f32).round()).rem_euclid(360.0);
    m.weather_modes.sync_wind_vec_to_sim();
}

fn step_cloud_cover(m: &mut Modes, d: i32) {
    edit_target_immediate(m, |st| {
        st.cloud_coverage =
            (((st.cloud_coverage + 0.05 * d as f32) * 20.0).round() / 20.0).clamp(0.0, 1.0);
    });
}

fn step_haze(m: &mut Modes, d: i32) {
    edit_target_immediate(m, |st| {
        st.haze = (((st.haze + 0.05 * d as f32) * 20.0).round() / 20.0).clamp(0.0, 1.0);
    });
}

fn step_lightning(m: &mut Modes, d: i32) {
    edit_target_immediate(m, |st| {
        st.lightning_per_minute =
            ((st.lightning_per_minute + 1.0 * d as f32).round()).clamp(0.0, 30.0);
    });
}

/// Quality tier toggle (`RenderSettings::weather`: `off | low | medium | high`).
pub const WEATHER_QUALITY: Toggle = Toggle {
    press: Press::Menu,
    name: "weather",
    group: Group::Weather,
    needs: None,
    number: None,
    row: HudRow::Look,
    get: |m| format!("weather {}", m.weather.name()),
    flip: |m, _| m.weather = m.weather.next(),
};

/// Named weather preset cycle (`clear | rain | storm | snow | fog | cycle | front | drip | spores | arcs`).
pub const WEATHER_PRESET: Toggle = Toggle {
    press: Press::Menu,
    name: "preset",
    group: Group::Weather,
    needs: None,
    number: None,
    row: HudRow::Lighting,
    get: |m| format!("weather {}", m.weather_modes.preset.name()),
    flip: |m, _| {
        ensure_weather_on(m);
        let next = m.weather_modes.preset.next();
        m.weather_modes.apply_preset(next, true);
    },
};

/// Autonomous `WeatherCycle` toggle (`on | off`).
pub const WEATHER_CYCLE: Toggle = Toggle {
    press: Press::Menu,
    name: "weather cycle",
    group: Group::Weather,
    needs: Some(Needs::Sky),
    number: None,
    row: HudRow::Lighting,
    get: |m| {
        format!(
            "weather cycle {}",
            if m.weather_modes.sim.cycle().enabled {
                "on"
            } else {
                "off"
            }
        )
    },
    flip: |m, _| {
        ensure_weather_on(m);
        let mut c = m.weather_modes.sim.cycle();
        c.enabled = !c.enabled;
        m.weather_modes.sim.set_cycle(c);
        if c.enabled {
            m.weather_modes.preset = WeatherPreset::Cycle;
        }
    },
};

/// Rain rate slider (`0.00..1.00`, `0.05` step).
pub const WEATHER_RAIN: Toggle = Toggle {
    press: Press::Menu,
    name: "rain",
    group: Group::Weather,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_rain,
        range: |_, _| "0.00..1.00, 0.05 a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("rain {:.2}", m.weather_modes.sim.state().rain),
    flip: |m, _| step_rain(m, 1),
};

/// Snowfall rate slider (`0.00..1.00`, `0.05` step).
pub const WEATHER_SNOW: Toggle = Toggle {
    press: Press::Menu,
    name: "snow",
    group: Group::Weather,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_snow,
        range: |_, _| "0.00..1.00, 0.05 a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("snow {:.2}", m.weather_modes.sim.state().snow),
    flip: |m, _| step_snow(m, 1),
};

/// Horizontal wind speed slider (`0..30 m/s`, `2 m/s` step).
pub const WEATHER_WIND_SPEED: Toggle = Toggle {
    press: Press::Menu,
    name: "wind",
    group: Group::Weather,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_wind_speed,
        range: |_, _| "0..30 m/s, 2 m/s a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("wind {:.0} m/s", m.weather_modes.wind_speed),
    flip: |m, _| step_wind_speed(m, 1),
};

/// Horizontal wind direction slider (`0..360 deg`, `15 deg` step).
pub const WEATHER_WIND_DIR: Toggle = Toggle {
    press: Press::Menu,
    name: "wind dir",
    group: Group::Weather,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_wind_dir,
        range: |_, _| "0..360 deg, 15 deg a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("wind dir {:.0} deg", m.weather_modes.wind_dir_deg),
    flip: |m, _| step_wind_dir(m, 1),
};

/// Weather cloud coverage slider (`0.00..1.00`, `0.05` step).
pub const WEATHER_CLOUDS: Toggle = Toggle {
    press: Press::Menu,
    name: "overcast",
    group: Group::Weather,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_cloud_cover,
        range: |_, _| "0.00..1.00, 0.05 a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("overcast {:.2}", m.weather_modes.sim.state().cloud_coverage),
    flip: |m, _| step_cloud_cover(m, 1),
};

/// Koschmieder humidity haze slider (`0.00..1.00`, `0.05` step).
pub const WEATHER_HAZE: Toggle = Toggle {
    press: Press::Menu,
    name: "haze",
    group: Group::Weather,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_haze,
        range: |_, _| "0.00..1.00, 0.05 a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("haze {:.2}", m.weather_modes.sim.state().haze),
    flip: |m, _| step_haze(m, 1),
};

/// Seeded lightning strike rate slider (`0..30 /min`, `1 /min` step).
pub const WEATHER_LIGHTNING: Toggle = Toggle {
    press: Press::Menu,
    name: "lightning",
    group: Group::Weather,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_lightning,
        range: |_, _| "0..30 /min, 1 /min a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| {
        format!(
            "lightning {:.0}/min",
            m.weather_modes.sim.state().lightning_per_minute
        )
    },
    flip: |m, _| step_lightning(m, 1),
};

/// Derived multi-rate moisture and aerosol washout readout (`Enter` toggles soaked/dry).
pub const WEATHER_MOISTURE: Toggle = Toggle {
    press: Press::Menu,
    name: "moisture",
    group: Group::Weather,
    needs: Some(Needs::Sky),
    number: None,
    row: HudRow::Lighting,
    get: |m| m.weather_modes.moisture_readout(),
    flip: |m, _| {
        if m.weather_modes.sim.moisture().is_dry()
            && m.weather_modes.sim.moisture().aerosol_washout <= 0.0
        {
            let st = m.weather_modes.sim.state();
            let wet = if st.rain > 0.0 { st.rain } else { 1.0 };
            m.weather_modes.sim.set_moisture(SurfaceMoisture {
                wetness: wet,
                leaf_water: wet,
                puddles: wet,
                snow_cover: st.snow,
                aerosol_washout: 0.5 * wet,
            });
        } else {
            m.weather_modes.sim.set_moisture(SurfaceMoisture::default());
        }
    },
};

/// Appends non-default weather quality suffix onto `HudRow::Look`.
pub fn write_look_words(out: &mut String, quality: WeatherQuality) {
    use std::fmt::Write as _;
    if quality != WeatherQuality::default() {
        let _ = write!(out, ", weather {}", quality.name());
    }
}

/// Appends active weather fields onto `HudRow::Lighting` (prints nothing at clear default).
pub fn write_lighting_words(out: &mut String, modes: &WeatherModes) {
    use std::fmt::Write as _;
    let def = WeatherModes::default();
    let st = modes.sim.state();
    let m = modes.sim.moisture();
    if modes.preset != def.preset {
        let _ = write!(out, "weather {}, ", modes.preset.name());
    }
    if modes.sim.cycle().enabled {
        out.push_str("weather cycle on, ");
    }
    if st.rain > 0.0 {
        let _ = write!(out, "rain {:.2}, ", st.rain);
    }
    if st.snow > 0.0 {
        let _ = write!(out, "snow {:.2}, ", st.snow);
    }
    if (modes.wind_speed - def.wind_speed).abs() > 0.5 {
        let _ = write!(out, "wind {:.0} m/s, ", modes.wind_speed);
    }
    if (modes.wind_dir_deg - def.wind_dir_deg).abs() > 0.5 {
        let _ = write!(out, "wind dir {:.0} deg, ", modes.wind_dir_deg);
    }
    if st.cloud_coverage > 0.0 {
        let _ = write!(out, "overcast {:.2}, ", st.cloud_coverage);
    }
    if st.haze > 0.0 {
        let _ = write!(out, "haze {:.2}, ", st.haze);
    }
    if st.lightning_per_minute > 0.0 {
        let _ = write!(out, "lightning {:.0}/min, ", st.lightning_per_minute);
    }
    if !m.is_dry() || m.aerosol_washout > 0.0 {
        let _ = write!(out, "{}, ", modes.moisture_readout());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse_args_from;
    use crate::hud::menu::{EntryKind, RunView};
    use crate::inspect::tree;
    use crate::test_support::argv;

    #[test]
    fn weather_flag_follows_profile_supports_presets_and_rejects_unknown() {
        let floor = parse_args_from(argv(&[])).expect("floor");
        assert_eq!(floor.render_settings().weather, WeatherQuality::Medium);
        let portable = parse_args_from(argv(&["--profile", "portable"])).expect("portable");
        assert_eq!(portable.render_settings().weather, WeatherQuality::Low);
        let rich = parse_args_from(argv(&["--profile", "rich"])).expect("rich");
        assert_eq!(rich.render_settings().weather, WeatherQuality::High);

        for tier in WeatherQuality::ALL {
            let args = parse_args_from(argv(&["--weather", tier.name()])).expect("tier parses");
            assert_eq!(args.render_settings().weather, tier);
            assert!(args.look.weather_given);
        }
        for preset in WeatherPreset::ALL {
            let args = parse_args_from(argv(&["--weather", preset.name()])).expect("preset parses");
            assert_eq!(args.look.weather_preset, preset);
            assert!(args.look.weather_given);
        }
        assert!(parse_args_from(argv(&["--weather", "tornado"])).is_err());
    }

    #[test]
    fn weather_menu_group_sliders_cycle_and_readout_update_via_tree() {
        let mut m = parse_args_from(argv(&["--source", "outdoor"]))
            .expect("parses")
            .start_modes(0.0);
        let rv = RunView::default();
        let entries = [
            "weather",
            "preset",
            "rain",
            "snow",
            "wind",
            "wind dir",
            "overcast",
            "haze",
            "lightning",
            "weather cycle",
        ];
        for name in entries {
            let entry = tree::find(name).unwrap_or_else(|| panic!("missing tree entry `{name}`"));
            assert_eq!(
                entry.group,
                Group::Weather,
                "`{name}` must be in weather group"
            );
            let before = tree::entry_row(&entry, &m, &rv);
            match entry.kind {
                EntryKind::Toggle(t) => {
                    if let Some(num) = t.number {
                        (num.step)(&mut m, 1);
                    } else {
                        (t.flip)(&mut m, 0.0);
                    }
                }
                EntryKind::Action(_) => panic!("expected toggle for `{name}`"),
            }
            let after = tree::entry_row(&entry, &m, &rv);
            assert_ne!(before, after, "tree entry `{name}` did not mutate state");
        }
        assert!(m.weather_modes.sim.cycle().enabled);

        // Derived moisture/washout readout reflects stepped simulation state via `tree`.
        let readout_entry = tree::find("moisture").expect("moisture entry");
        assert_eq!(readout_entry.group, Group::Weather);
        m.weather_modes.apply_preset(WeatherPreset::Storm, false);
        let dry_row = tree::entry_row(&readout_entry, &m, &rv);
        m.weather_modes.step_dt(20.0);
        let wet_row = tree::entry_row(&readout_entry, &m, &rv);
        assert_ne!(
            dry_row, wet_row,
            "moisture readout must advance after stepping storm"
        );
        assert!(wet_row.contains("w0."), "{wet_row}");
        assert!(wet_row.contains(" l0."), "{wet_row}");
        assert!(wet_row.contains(" p0."), "{wet_row}");
        assert!(wet_row.contains(" s0."), "{wet_row}");
        assert!(wet_row.contains(" a0."), "{wet_row}");
    }

    #[test]
    fn clear_weather_leaves_clouds_untouched_while_storm_couples_coverage_and_wind() {
        let clear = parse_args_from(argv(&["--source", "outdoor"]))
            .expect("parses")
            .start_modes(0.0);
        assert!(!clear.weather_modes.couples_clouds(clear.weather));
        let storm = parse_args_from(argv(&["--source", "outdoor", "--weather", "storm"]))
            .expect("parses")
            .start_modes(0.0);
        assert!(storm.weather_modes.couples_clouds(storm.weather));
        assert!(storm.weather_modes.sim.state().cloud_coverage > 0.9);
        assert!(
            storm.weather_modes.sim.state().lightning_per_minute > 0.0,
            "storm preset drives 5-stage 3D forked and sheet lightning (Plan 0182)"
        );
    }
}
