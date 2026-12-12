//! The look harness's shared helpers: the carved sphere, the rock ball and the error readings
//! `gpu_look` takes.

use super::*;
use svet_render::{
    LightSettings,
    settings::{LookSettings, NormalMode, ViewMode},
};

pub fn look(normal_mode: NormalMode, view: ViewMode) -> LookSettings {
    LookSettings {
        normal_mode,
        view,
        ..LookSettings::default()
    }
}

/// Cavity normal error (degrees) and pillar silhouette error (pixels) of `mode`.
pub fn metrics(mode: NormalMode) -> Option<(f64, usize)> {
    guardrails_of(mode).map(|g| (g.normal_error, g.silhouette))
}

/// The guardrails of the "not a Lego look" bar: the cavity's normal error (degrees), the
/// pillar's silhouette error (pixels) and the cavity's axis fraction `A`, the share of its
/// hit pixels whose shading normal lies within 5 degrees of a coordinate axis.
#[derive(Clone, Copy, Debug)]
pub struct Guardrails {
    pub normal_error: f64,
    pub silhouette: usize,
    pub axis_fraction: f64,
}

/// [`Guardrails`] of `mode`.
pub fn guardrails_of(mode: NormalMode) -> Option<Guardrails> {
    let look = |view| LookSettings {
        normal_mode: mode,
        view,
        ..LookSettings::default()
    };
    let cavity = cavity_world_with(look_table());
    let mut rig = LookRig::new(&cavity, None)?;
    let cam = cavity_camera();
    let normals = rig.render(&cam, &LightSettings::at_eye(), look(ViewMode::Normals));
    let normal_error = cavity_normal_error(&normals, &cam);
    let axis = axis_fraction(&normals);

    let pillar = pillar_world_with(flythrough::cave_materials());
    let mut rig = LookRig::on(rig.device, rig.queue, &pillar, None);
    let cam = pillar_camera();
    let mask = rig.render(&cam, &LightSettings::at_eye(), look(ViewMode::HitMask));
    let silhouette = pillar_silhouette_error(&mask, &cam);
    println!(
        "{}: cavity normal error {normal_error:.2} degrees, pillar silhouette error {silhouette} pixels, axis fraction {:.2} %",
        mode.name(),
        axis * 100.0
    );
    Some(Guardrails {
        normal_error,
        silhouette,
        axis_fraction: axis,
    })
}

/// The share of the hit pixels of a `view = Normals` render whose decoded normal lies within
/// 5 degrees of a coordinate axis, a miss (a decoded length under 0.5) not counted.
pub fn axis_fraction(rgba: &[u8]) -> f64 {
    let cos5 = 5f32.to_radians().cos();
    let (mut hits, mut axial) = (0usize, 0usize);
    for p in rgba.chunks(4) {
        let n = decode_normal(p);
        if n.length() < 0.5 {
            continue;
        }
        hits += 1;
        let n = n.normalize();
        if n.x.abs().max(n.y.abs()).max(n.z.abs()) >= cos5 {
            axial += 1;
        }
    }
    axial as f64 / hits.max(1) as f64
}
