//! The frame's settings read back and applied as one value ([`crate::RenderSettings`],
//! ADR-0055).

use super::*;
use crate::settings::{ApplyClass, RenderSettings, SettingsChange, UpscalerChoice};

impl Frame {
    /// Every setting the frame holds: what its setters last set, the scale its sizes make (1
    /// without FSR 2, which renders at the output size), and the `Rebuild` values of the last
    /// [`Frame::built_with`].
    pub fn settings(&self) -> RenderSettings {
        let [internal, output] = [self.internal_size(), self.output];
        let scale = if self.scale.internal(output) == internal {
            self.scale
        } else {
            RenderScale::ALL
                .into_iter()
                .find(|s| s.internal(output) == internal)
                .unwrap_or(self.scale)
        };
        RenderSettings {
            lighting: self.state.lighting,
            look: self.state.look,
            color: self.state.color,
            lod: self.state.lod,
            scale,
            upscaler: UpscalerChoice::of(&self.up.kind),
            fsr2: self.up.fsr2,
            light_cap: self.light_cap(),
            probe_spacing: self.probe.spacing,
            missing_light: self.light().missing_light(),
            bake: self.light().bake_knobs(),
            bake_thread: self.light().bake_thread(),
            build: self.build,
            output_hint: self.output_hint,
            mark_colors: self.mark_colors,
            bloom_levels: self.up.bloom_knobs.levels,
            bloom_threshold: self.up.bloom_knobs.threshold,
            bloom_knee: self.up.bloom_knobs.knee,
            bloom_strength: self.up.bloom_knobs.strength,
            aerial: self.sky.aerial,
            water_reflection: self.state.water_reflection,
            water_foam: self.state.water_foam,
            water_caustics: self.state.water_caustics,
            volumetrics: self.media.quality,
            clouds: self.clouds.quality,
            weather: self.weather.quality,
            grass: self.subvoxel.grass,
            foliage_detail: self.subvoxel.foliage_detail,
            wind: self.subvoxel.wind,
        }
    }

    /// Applies every `Live` and `Settle` field of `s` as the frame takes it
    /// ([`RenderSettings::clamped`]: no FSR 2, scale 1) that differs from [`Frame::settings`]
    /// through the frame's setters, and names each changed field by its class. A change of the
    /// upscaler and the scale together replaces the targets once. The `Rebuild` fields are
    /// left as they are: the caller recreates what they need and then calls
    /// [`Frame::built_with`].
    pub fn apply_settings(&mut self, s: &RenderSettings) -> SettingsChange {
        let s = &s.clamped();
        let old = self.settings();
        if old == *s {
            return SettingsChange::default();
        }
        let changed = old.changed_fields(s);
        let mut out = SettingsChange::default();
        for &name in &changed {
            match RenderSettings::class_of(name).expect("a field of FIELDS") {
                ApplyClass::Live => out.live.push(name),
                ApplyClass::Settle => out.settled.push(name),
                ApplyClass::Rebuild => out.rebuild.push(name),
            }
        }
        let any = |prefix: &str| {
            changed.iter().any(|n| {
                n.starts_with(prefix) && RenderSettings::class_of(n) != Some(ApplyClass::Rebuild)
            })
        };
        if any("lighting.") {
            self.set_lighting(Lighting {
                bake_pool_bytes: old.lighting.bake_pool_bytes,
                ..s.lighting
            });
        }
        if any("look.") {
            self.set_look(s.look);
        }
        if any("color.") {
            self.set_color(s.color);
        }
        if any("lod.") {
            self.set_lod(s.lod);
        }
        if any("fsr2.") {
            self.up.fsr2 = s.fsr2;
            if self.up.kind.is_fsr2() && !any("upscaler") {
                self.set_upscaler_kind(UpscalerKind::Fsr2(s.fsr2));
            }
        }
        if any("upscaler") || any("scale") {
            self.scale = s.scale;
            self.up.requested = s.scale.internal(self.output);
            if any("upscaler") {
                // A change of upscaler replaces the targets at the requested size.
                self.set_upscaler_kind(s.upscaler.kind(s.fsr2));
            } else {
                self.set_sizes(self.up.requested, self.output);
            }
        }
        if any("light_cap") {
            self.set_light_cap(s.light_cap);
        }
        if any("probe_spacing") {
            self.set_probe_spacing(s.probe_spacing);
        }
        if any("missing_light") {
            self.light_mut().set_missing_light(s.missing_light);
        }
        if any("mark_colors") {
            self.set_mark_colors(s.mark_colors);
        }
        if any("bloom_levels") {
            self.set_bloom_levels(s.bloom_levels);
        }
        if any("bloom_threshold") {
            self.set_bloom_threshold(s.bloom_threshold);
        }
        if any("bloom_knee") {
            self.set_bloom_knee(s.bloom_knee);
        }
        if any("bloom_strength") {
            self.set_bloom_strength(s.bloom_strength);
        }
        if any("aerial") {
            self.set_aerial(s.aerial);
        }
        if any("water_reflection") {
            self.set_water_reflection(s.water_reflection);
        }
        if any("water_foam") {
            self.set_water_foam(s.water_foam);
        }
        if any("water_caustics") {
            self.set_water_caustics(s.water_caustics);
        }
        if any("volumetrics") {
            self.set_volumetrics(s.volumetrics);
        }
        if any("clouds") {
            self.set_clouds_quality(s.clouds);
        }
        if any("weather") {
            self.set_weather_quality(s.weather);
        }
        if any("grass") {
            self.set_grass(s.grass);
        }
        if any("foliage_detail") {
            self.set_foliage_detail(s.foliage_detail);
        }
        if any("wind.") {
            self.set_wind(s.wind);
        }
        if any("volumetrics") || any("clouds") || any("weather") {
            let cap = self.rubble_capacity();
            self.rubble.sync_capacity(cap);
        }
        if any("bake.") {
            let b = s.bake;
            self.light_mut().set_bake_slice(b.slice);
            self.light_mut().set_bake_coarse(b.coarse_samples, b.near);
            self.light_mut().set_bake_full_first(b.full_first);
            self.light_mut().set_bake_reach(b.reach);
            self.light_mut().set_bake_dig_reach(b.dig_reach);
            self.light_mut().set_bake_tiers(b.tiers);
        }
        if any("bake_thread") {
            self.light_mut().set_bake_thread(s.bake_thread);
        }
        out
    }

    /// Records the `Rebuild` fields of `s` as the ones the caller built the mirror, the
    /// streamer and the entity pool with: [`Frame::settings`] reads them from now on. A
    /// changed [`Lighting::bake_pool_bytes`] is applied here, which rebuilds an allocated store
    /// empty.
    pub fn built_with(&mut self, s: &RenderSettings) {
        self.build = s.build;
        self.output_hint = s.output_hint;
        if s.lighting.bake_pool_bytes != self.state.lighting.bake_pool_bytes {
            self.set_lighting(Lighting {
                bake_pool_bytes: s.lighting.bake_pool_bytes,
                ..self.state.lighting
            });
        }
    }
}
