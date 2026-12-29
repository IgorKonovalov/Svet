//! Offscreen scene/reference target management, viewport input state machine and `egui-wgpu`
//! frame painting for [`Editor`] (split from `app.rs` in Plan 0189 Phase 3).

use super::{Editor, REF_SCENE_USAGE, SCENE_USAGE, Scene, scene_gpu};
use crate::chrome::ViewInput;
use crate::inspect_app::{InspectApp, ViewportEvent};
use crate::ui::import::{import_command, is_vox_path};
use crate::ui::overlay::render_contour_rgba;
use svet_app::Gpu;
use svet_app::winit::event::{ElementState, MouseButton};
use svet_app::winit::keyboard::KeyCode;
use svet_render::{PassTimer, wgpu};

impl<A: InspectApp> Editor<A> {
    /// Makes the scene target `size` (the first, or a new size), registered with egui under
    /// one id, and tells the run of the size.
    pub(super) fn fit_scene(&mut self, gpu: &Gpu, size: [u32; 2]) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        if self.scene.as_ref().is_none_or(|s| s.size != size) {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("editor scene"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: gpu.surface_format,
                usage: SCENE_USAGE,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let filter = wgpu::FilterMode::Nearest;
            let id = match &self.scene {
                Some(old) => {
                    renderer.update_egui_texture_from_wgpu_texture(
                        &gpu.device,
                        &view,
                        filter,
                        old.id,
                    );
                    old.id
                }
                None => renderer.register_native_texture(&gpu.device, &view, filter),
            };
            self.scene = Some(Scene {
                texture,
                view,
                id,
                size,
            });
        }
        if self.run_size != size {
            self.run_size = size;
            self.app.resized(&scene_gpu(gpu, size));
        }
    }

    /// Copies the current live scene texture into `self.ref_scene` on the GPU as reference A.
    pub(super) fn capture_reference(&mut self, gpu: &Gpu) {
        let (Some(renderer), Some(scene)) = (self.renderer.as_mut(), self.scene.as_ref()) else {
            return;
        };
        let size = scene.size;
        if self.ref_scene.as_ref().is_none_or(|r| r.size != size) {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("editor reference A"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: gpu.surface_format,
                usage: REF_SCENE_USAGE,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let filter = wgpu::FilterMode::Nearest;
            let id = match &self.ref_scene {
                Some(old) => {
                    renderer.update_egui_texture_from_wgpu_texture(
                        &gpu.device,
                        &view,
                        filter,
                        old.id,
                    );
                    old.id
                }
                None => renderer.register_native_texture(&gpu.device, &view, filter),
            };
            self.ref_scene = Some(Scene {
                texture,
                view,
                id,
                size,
            });
        }
        let Some(ref_scene) = self.ref_scene.as_ref() else {
            return;
        };
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("pin reference A"),
            });
        enc.copy_texture_to_texture(
            scene.texture.as_image_copy(),
            ref_scene.texture.as_image_copy(),
            wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
        );
        gpu.queue.submit([enc.finish()]);
        self.chrome.overlay.pinned = true;
        self.chrome.overlay.pin_requested = false;
    }

    /// Queries the hosted app via `svet-inspect` `contour` and uploads the rasterized top-down
    /// elevation/contour map into `self.contour_tex`.
    pub(super) fn refresh_contour(&mut self) {
        let cmd = self.chrome.overlay.contour_command();
        let mut out = Vec::new();
        self.app.inspect_line(&mut self.session, &cmd, &mut out);
        if self.chrome.overlay.apply_contour_reply(&out)
            && let Some(grid) = &self.chrome.overlay.grid
        {
            let (w, h, rgba) = render_contour_rgba(grid, self.chrome.overlay.contour_interval);
            let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            self.contour_tex = Some(self.ctx.load_texture(
                "editor_contour_map",
                img,
                egui::TextureOptions::NEAREST,
            ));
        } else {
            self.contour_tex = None;
        }
    }

    fn splitter_guard_pt(&self) -> f32 {
        self.ctx.global_style().interaction.resize_grab_radius_side + 3.0
    }

    /// Whether `pos` (in logical points) lies inside the bare 3D scene viewport and strictly
    /// outside all `egui` panels, splitter handles, popups, floating windows, viewport pills and
    /// overlay controls (Plan 0169 Phase 4b).
    fn pointer_in_scene(&self, pos: egui::Pos2) -> bool {
        let ppp = self.ctx.pixels_per_point().max(f32::EPSILON);
        let [x, y, w, h] = self.scene_px.map(|v| v as f32 / ppp);
        let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
        if !rect.contains(pos) {
            return false;
        }
        if self.chrome.splitter_dragging
            || self.chrome.import.open
            || self.chrome.pointer_in_viewport_ui(pos)
            || self
                .chrome
                .pointer_in_splitter_margin(pos, rect, self.splitter_guard_pt())
        {
            return false;
        }
        if self.ctx.egui_is_using_pointer() || egui::Popup::is_any_open(&self.ctx) {
            return false;
        }
        if let Some(layer) = self.ctx.layer_id_at(pos)
            && layer.order != egui::Order::Background
        {
            return false;
        }
        true
    }

    fn handle_dropped_file(&mut self, path: std::path::PathBuf) {
        self.chrome.hovered_file = None;
        if is_vox_path(&path) {
            let cmd = import_command(&path, false);
            self.send(&[cmd]);
        } else {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            let msg = format!("drop ignored: {name} is not a .vox file");
            self.chrome.status = msg.clone();
            self.chrome.model.last_err = Some(msg);
        }
    }

    fn finish_mmb_pan(&mut self, is_release: bool) {
        self.chrome.view_input = ViewInput::Free;
        self.release = true;
        if let Some((t0, p0)) = self.mmb_down.take()
            && is_release
        {
            let dt_ms = (self.ui_time - t0) * 1000.0;
            let pos = self
                .pointer_pos
                .or_else(|| self.ctx.input(|i| i.pointer.latest_pos()))
                .unwrap_or(p0);
            if dt_ms < 180.0 && pos.distance(p0) < 4.0 {
                self.send(&["belt\tpick".to_owned()]);
            }
        }
    }

    /// Routes one normalized viewport event through the LMB-focus / RMB-hold / MMB-pan /
    /// `Tab`-latch / `F11`-maximised state machine (ADR-0124, Plan 0169 Phase 4b). Returns
    /// `Some(consumed)` when handled without forwarding to `egui`, or `None` when `egui` should
    /// receive it and `is_input` decides.
    pub fn handle_viewport_event(&mut self, event: ViewportEvent) -> Option<bool> {
        self.input_dirty = true;
        match event {
            ViewportEvent::CursorMoved(pos) => {
                self.pointer_pos = Some(pos);
                return None;
            }
            ViewportEvent::Focused(false) => {
                if self.chrome.view_input.active() {
                    if !self.chrome.full {
                        self.chrome.view_input = ViewInput::Free;
                    }
                    self.release = true;
                }
                return None;
            }
            ViewportEvent::Focused(true) => return None,
            ViewportEvent::HoveredFile(path) => {
                self.chrome.hovered_file = Some(path);
                return Some(true);
            }
            ViewportEvent::HoveredFileCanceled => {
                self.chrome.hovered_file = None;
                return Some(true);
            }
            ViewportEvent::DroppedFile(path) => {
                self.handle_dropped_file(path);
                return Some(true);
            }
            ViewportEvent::Key {
                code: KeyCode::F11,
                state: ElementState::Pressed,
            } => {
                self.toggle_full();
                return Some(true);
            }
            ViewportEvent::Key {
                code: KeyCode::Escape,
                state: ElementState::Pressed,
            } if self.chrome.full => {
                self.exit_full();
                return Some(true);
            }
            _ => {}
        }

        match self.chrome.view_input {
            ViewInput::RmbFly => {
                if matches!(
                    event,
                    ViewportEvent::MouseButton {
                        button: MouseButton::Right,
                        state: ElementState::Released,
                    } | ViewportEvent::Key {
                        code: KeyCode::Escape,
                        state: ElementState::Pressed,
                    }
                ) {
                    self.chrome.view_input = ViewInput::Free;
                    self.release = true;
                    return Some(true);
                }
                Some(false)
            }
            ViewInput::MmbPan => {
                if matches!(
                    event,
                    ViewportEvent::MouseButton {
                        button: MouseButton::Middle,
                        state: ElementState::Released,
                    } | ViewportEvent::Key {
                        code: KeyCode::Escape,
                        state: ElementState::Pressed,
                    }
                ) {
                    let is_release = matches!(
                        event,
                        ViewportEvent::MouseButton {
                            button: MouseButton::Middle,
                            state: ElementState::Released,
                        }
                    );
                    self.finish_mmb_pan(is_release);
                    return Some(true);
                }
                Some(false)
            }
            ViewInput::Latched => {
                if let ViewportEvent::Key {
                    code,
                    state: ElementState::Pressed,
                } = event
                {
                    if code == KeyCode::Tab && self.chrome.full {
                        // In `F11` maximised view, `Tab` must not unfocus or open a hidden menu.
                        return Some(true);
                    }
                    if matches!(code, KeyCode::Escape | KeyCode::Tab) {
                        self.chrome.view_input = ViewInput::Free;
                        self.release = true;
                        return Some(true);
                    }
                }
                Some(false)
            }
            ViewInput::Free => {
                let pos = self
                    .pointer_pos
                    .or_else(|| self.ctx.input(|i| i.pointer.latest_pos()));
                let in_scene = pos.is_some_and(|p| self.pointer_in_scene(p));
                match event {
                    ViewportEvent::MouseButton {
                        button: MouseButton::Left,
                        state: ElementState::Pressed,
                    } if in_scene => {
                        if let Some(kind) = self.chrome.model.active_media_kind(&self.chrome.roles)
                        {
                            self.spawn_media_and_select(kind);
                            return Some(true);
                        }
                        self.chrome.view_input = ViewInput::Latched;
                        self.clear_egui_focus();
                        // Consume the focus-entry click so focusing the viewport does not dig.
                        Some(true)
                    }
                    ViewportEvent::MouseButton {
                        button: MouseButton::Right,
                        state: ElementState::Pressed,
                    } if in_scene => {
                        self.chrome.view_input = ViewInput::RmbFly;
                        // Forward RMB down so `Fly::update` sees `button_held(Right)` for wheel
                        // fly-speed scaling.
                        Some(false)
                    }
                    ViewportEvent::MouseButton {
                        button: MouseButton::Middle,
                        state: ElementState::Pressed,
                    } if in_scene => {
                        self.mmb_down = pos.map(|p| (self.ui_time, p));
                        self.chrome.view_input = ViewInput::MmbPan;
                        Some(false)
                    }
                    ViewportEvent::Key {
                        code: KeyCode::Tab,
                        state: ElementState::Pressed,
                    } if !self.ctx.egui_wants_keyboard_input() => {
                        self.chrome.view_input = ViewInput::Latched;
                        Some(true)
                    }
                    _ => None,
                }
            }
        }
    }

    /// Draws egui's output into `surface` and submits it.
    pub(super) fn paint(
        &mut self,
        gpu: &Gpu,
        surface: &wgpu::TextureView,
        mut full: egui::FullOutput,
    ) {
        let Some(renderer) = self.renderer.as_mut() else {
            // No renderer to take them: the deltas are dropped on purpose (epaint asserts in a
            // debug build that a delta is applied or cleared).
            full.textures_delta.clear();
            return;
        };
        let ppp = full.pixels_per_point;
        let prims = self.ctx.tessellate(full.shapes, ppp);
        for (id, deltas) in &full.textures_delta.set {
            for delta in deltas {
                renderer.update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: gpu.size,
            pixels_per_point: ppp,
        };
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("editor panels"),
            });
        let uploads =
            renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &prims, &screen);
        let timestamp_writes = self.egui_timer.as_ref().map(PassTimer::render_writes);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("editor panels"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: surface,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes,
                ..Default::default()
            });
            renderer.render(&mut pass.forget_lifetime(), &prims, &screen);
        }
        if let Some(timer) = &self.egui_timer {
            timer.resolve(&mut encoder);
        }
        gpu.queue
            .submit(uploads.into_iter().chain(std::iter::once(encoder.finish())));
        if let Some(timer) = &self.egui_timer
            && let Some(ms) = timer.try_read_ms()
        {
            self.egui_gpu_ms = Some(ms);
            self.egui_gpu_samples.push(ms);
        }
        for id in &full.textures_delta.free {
            renderer.free_texture(id);
        }
        // Applied above; epaint asserts in a debug build that a dropped delta is empty.
        full.textures_delta.clear();
        self.platform = Some(full.platform_output);
    }
}
