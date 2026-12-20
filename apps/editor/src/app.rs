//! The editor's window (ADR-0115): a `svet_app` app around the fly-through's. Each frame lays
//! the panels out with egui, hands the run an offscreen target the size of the scene panel,
//! then draws the panels into the surface with `egui-wgpu`, the scene target shown in its
//! panel at one texel per pixel. A panel's click is a protocol line answered over the run in
//! process ([`Flythrough::inspect_line`]).
//!
//! The input: while the panels have it, the shell's hook hands every event to egui and keeps
//! keys, buttons and the wheel from the run, and the cursor is free. `Tab` or a click in the
//! scene panel gives the view the input (the cursor grabbed, the keys the run's); `Esc` or
//! `Tab` gives it back.

use crate::chrome::{Chrome, glance_words};
pub use crate::chrome::{Layout, snap};
use crate::link::Link;
use crate::ui::overlay::{OverlayState, ViewportTextures, render_contour_rgba};
use crate::ui::{Model, TREE_EVERY_FRAMES};
use std::time::Duration;
use svet_app::winit::event::{ElementState, MouseButton, WindowEvent};
use svet_app::winit::keyboard::{KeyCode, PhysicalKey};
use svet_app::winit::window::Window;
use svet_app::{App, Axis, Cursor, Flow, Gpu, Input, PadButton, ShellTimes};
use svet_render::{PassTimer, wgpu};
use svet_runtime::inspect::{Glance, Roles, Session};

/// Redraw interval used by [`Editor`] when the hosted app is settled and no input is pending
/// (1 Hz glance heartbeat).
pub const IDLE_HEARTBEAT: Duration = Duration::from_secs(1);

/// Application seam wrapped by [`Editor`] (ADR-0115): any [`svet_app::App`] speaking the
/// `svet-inspect` line protocol can be hosted inside the editor window without linking
/// `flythrough`.
pub trait InspectApp: App {
    /// Answers one `svet-inspect` line in process, pushing reply lines into `out`.
    fn inspect_line(&mut self, session: &mut Session, line: &str, out: &mut Vec<String>);
    /// Last frame's timing figures for the glance overlay, `None` when unavailable.
    fn glance(&self, dt: f32) -> Option<Glance>;
    /// Whether the simulation tick is paused and the current tick count, `None` before start.
    fn held(&self) -> Option<(bool, u64)>;
    /// Camera `(forward, right, up)` basis for the axis gizmo, `None` before start.
    fn camera_basis(&self) -> Option<[[f32; 3]; 3]>;
    /// Current transient notice line, if any.
    fn notice(&self) -> Option<&str>;
    /// Static editor UI role hints (toolbar, wheel, main menus, fixed key rows).
    fn roles(&self) -> Roles {
        Roles::default()
    }
    /// Whether the hosted app is settled (camera still, tick held/idle, streamer and bake queue
    /// drained) so the editor may throttle redraws to [`IDLE_HEARTBEAT`]. Defaults to `false`.
    fn is_settled(&self) -> bool {
        false
    }
}

#[cfg(feature = "flythrough")]
impl InspectApp for flythrough::app::Flythrough {
    fn inspect_line(&mut self, session: &mut Session, line: &str, out: &mut Vec<String>) {
        flythrough::app::Flythrough::inspect_line(self, session, line, out);
    }

    fn glance(&self, dt: f32) -> Option<Glance> {
        flythrough::app::Flythrough::glance(self, dt)
    }

    fn held(&self) -> Option<(bool, u64)> {
        flythrough::app::Flythrough::held(self)
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        flythrough::app::Flythrough::camera_basis(self)
    }

    fn notice(&self) -> Option<&str> {
        flythrough::app::Flythrough::notice(self)
    }

    fn roles(&self) -> Roles {
        flythrough::inspect::roles::ROLES
    }

    fn is_settled(&self) -> bool {
        flythrough::app::Flythrough::is_settled(self)
    }
}

/// The run's offscreen target, at the scene panel's size, and its texture in egui.
struct Scene {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    id: egui::TextureId,
    size: [u32; 2],
}

/// The scene target's uses: the run renders into it, egui samples it, a test reads it back.
const SCENE_USAGE: wgpu::TextureUsages = wgpu::TextureUsages::RENDER_ATTACHMENT
    .union(wgpu::TextureUsages::TEXTURE_BINDING)
    .union(wgpu::TextureUsages::COPY_SRC);

/// Pinned reference capture texture's uses: GPU copy destination from the live scene, sampled by
/// egui for the A/B vertical split overlay, and readable by tests.
const REF_SCENE_USAGE: wgpu::TextureUsages = wgpu::TextureUsages::TEXTURE_BINDING
    .union(wgpu::TextureUsages::COPY_DST)
    .union(wgpu::TextureUsages::COPY_SRC);

/// The editor: any [`InspectApp`], its protocol session, and egui's state.
pub struct Editor<A> {
    app: A,
    session: Session,
    /// The panels' state: the model, the layout, the view's input, the maximised view.
    chrome: Chrome,
    ctx: egui::Context,
    /// egui's window state, made at the first window event; `None` headless.
    winit: Option<egui_winit::State>,
    /// The input egui-winit gathered for the next frame, taken at the window's redraw.
    raw: Option<egui::RawInput>,
    /// The last frame's cursor shape and other window requests, applied at the next redraw.
    platform: Option<egui::PlatformOutput>,
    renderer: Option<egui_wgpu::Renderer>,
    /// GPU timestamp timer around `egui-wgpu`'s render pass when `TIMESTAMP_QUERY` is available.
    egui_timer: Option<PassTimer>,
    /// Most recent resolved `egui-wgpu` GPU pass duration in milliseconds.
    egui_gpu_ms: Option<f64>,
    /// Resolved `egui-wgpu` GPU pass samples collected over the session for exit summaries.
    egui_gpu_samples: Vec<f64>,
    scene: Option<Scene>,
    /// Pinned reference capture (`A`) for the A/B vertical split comparison overlay.
    ref_scene: Option<Scene>,
    /// Rasterized top-down elevation/contour map texture managed by `egui`.
    contour_tex: Option<egui::TextureHandle>,
    /// Window scale factor (`pixels_per_point`) supplied before `init` and on DPI changes so
    /// `scene_guess_scaled` matches Frame 1's `scene_px` without reallocating (ADR-0124).
    scale_factor: f32,
    /// The size the run was last told of (its `init` or `resized`).
    run_size: [u32; 2],
    /// The scene panel's rect in pixels, `[x, y, w, h]`, from the last layout.
    scene_px: [u32; 4],
    /// Set when the view gave the input back: the next poll releases the keys the run holds.
    release: bool,
    /// Pending input, window event, or inspect command since the last settled frame.
    input_dirty: bool,
    /// Whether `egui` asked for an immediate repaint (zero delay) on the last frame.
    egui_repaint_now: bool,
    frames: u64,
}

/// The panels' link to the run: a line answered over it between frames.
struct RunLink<'a, A> {
    app: &'a mut A,
    session: &'a mut Session,
}

impl<A: InspectApp> Link for RunLink<'_, A> {
    fn send(&mut self, line: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.app.inspect_line(self.session, line, &mut out);
        out
    }
}

/// The device of `gpu` with the scene target's `size`: what the run renders with.
fn scene_gpu(gpu: &Gpu, size: [u32; 2]) -> Gpu {
    Gpu {
        adapter: gpu.adapter.clone(),
        device: gpu.device.clone(),
        queue: gpu.queue.clone(),
        surface_format: gpu.surface_format,
        surface_color_space: gpu.surface_color_space,
        size,
    }
}

/// Whether `event` feeds the run's input (a key, a button, the wheel).
fn is_input(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::KeyboardInput { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
    )
}

/// The key `event` presses, if any (a repeat counts).
fn pressed(event: &WindowEvent) -> Option<KeyCode> {
    match event {
        WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
            match event.physical_key {
                PhysicalKey::Code(c) => Some(c),
                PhysicalKey::Unidentified(_) => None,
            }
        }
        _ => None,
    }
}

impl<A: InspectApp> Editor<A> {
    /// The editor around `app`, in the default layout.
    pub fn new(app: A) -> Self {
        Self::with_layout(app, Layout::default())
    }

    /// The editor around `app` in `layout`.
    pub fn with_layout(app: A, layout: Layout) -> Self {
        let roles = app.roles();
        Self {
            app,
            session: Session::default(),
            chrome: Chrome {
                layout,
                roles,
                ..Chrome::default()
            },
            ctx: egui::Context::default(),
            winit: None,
            raw: None,
            platform: None,
            renderer: None,
            egui_timer: None,
            egui_gpu_ms: None,
            egui_gpu_samples: Vec::new(),
            scene: None,
            ref_scene: None,
            contour_tex: None,
            scale_factor: 1.0,
            run_size: [0, 0],
            scene_px: [0, 0, 0, 0],
            release: false,
            input_dirty: true,
            egui_repaint_now: false,
            frames: 0,
        }
    }

    /// Sets the window scale factor (`pixels_per_point`) used for HiDPI initial target sizing.
    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        if scale_factor.is_finite() && scale_factor > 0.0 {
            self.scale_factor = scale_factor;
        }
    }

    /// Initializes `run_size` using the HiDPI startup guess (`scene_guess_scaled`) for CPU-only
    /// layout tests that mirror [`App::init`].
    pub fn init_layout_for(&mut self, surface_size: [u32; 2]) -> [u32; 2] {
        let size = self
            .chrome
            .layout
            .scene_guess_scaled(surface_size, self.scale_factor);
        self.run_size = size;
        size
    }

    /// The size in physical pixels the hosted app was last initialised or resized to.
    pub fn run_size(&self) -> [u32; 2] {
        self.run_size
    }

    /// Whether a resizable panel splitter is currently being dragged.
    pub fn splitter_dragging(&self) -> bool {
        self.chrome.splitter_dragging
    }

    /// The scene panel's rect in pixels, `[x, y, w, h]`, from the last frame's layout.
    pub fn scene_rect(&self) -> [u32; 4] {
        self.scene_px
    }

    /// The run's offscreen target, once the first frame made it.
    pub fn scene_texture(&self) -> Option<&wgpu::Texture> {
        self.scene.as_ref().map(|s| &s.texture)
    }

    /// The pinned reference capture `A` texture, once captured.
    pub fn reference_texture(&self) -> Option<&wgpu::Texture> {
        self.ref_scene.as_ref().map(|s| &s.texture)
    }

    /// Viewport overlay state (top-down contour map and A/B vertical split).
    pub fn overlay(&self) -> &OverlayState {
        &self.chrome.overlay
    }

    /// Mutably borrow the viewport overlay state (marks the editor dirty so the next frame draws).
    pub fn overlay_mut(&mut self) -> &mut OverlayState {
        self.input_dirty = true;
        &mut self.chrome.overlay
    }

    /// The panels' fill, as the bytes of a pixel the panels cover and draw nothing on.
    pub fn panel_fill(&self) -> [u8; 4] {
        self.ctx.global_style().visuals.panel_fill.to_array()
    }

    /// Whether the view has the input.
    pub fn view_has_input(&self) -> bool {
        self.chrome.view
    }

    /// The panels' model.
    pub fn model(&self) -> &Model {
        &self.chrome.model
    }

    /// Borrow the hosted [`InspectApp`].
    pub fn app(&self) -> &A {
        &self.app
    }

    /// Mutably borrow the hosted [`InspectApp`].
    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    /// Most recent non-blocking `egui-wgpu` GPU pass duration in milliseconds.
    pub fn egui_gpu_ms(&self) -> Option<f64> {
        self.egui_gpu_ms
    }

    /// Blocking readback of the latest resolved `egui-wgpu` GPU pass duration in milliseconds.
    /// Returns `None` when the device lacks `TIMESTAMP_QUERY` or no pass has been timed yet.
    pub fn read_egui_gpu_ms(&mut self) -> Option<f64> {
        let timer = self.egui_timer.as_ref()?;
        let ms = timer.read_ms();
        self.egui_gpu_ms = Some(ms);
        self.egui_gpu_samples.push(ms);
        Some(ms)
    }

    /// Whether the editor is currently eligible to throttle redraws to [`IDLE_HEARTBEAT`].
    pub fn is_idle_throttled(&self) -> bool {
        self.frames > 0 && !self.input_dirty && !self.egui_repaint_now && self.app.is_settled()
    }

    /// Marks the editor dirty on input or external mutation so the next redraw runs immediately.
    pub fn mark_input_dirty(&mut self) {
        self.input_dirty = true;
    }

    /// Sends one `svet-inspect` command line directly into the hosted app and wakes the editor
    /// out of idle throttling so the next frame renders immediately.
    pub fn send_inspect_line(&mut self, line: &str) -> Vec<String> {
        self.input_dirty = true;
        let mut link = RunLink {
            app: &mut self.app,
            session: &mut self.session,
        };
        let replies = self.chrome.model.send(line, &mut link);
        self.chrome.status = format!(
            "{}  ->  {}",
            line.replace('\t', " "),
            replies
                .first()
                .map_or(String::new(), |r| r.replace('\t', " "))
        );
        replies
    }

    /// Records completion of one drawn frame for idle-throttle state tracking.
    pub fn note_frame_drawn(&mut self, egui_repaint_now: bool, sent_commands: bool) {
        self.egui_repaint_now = egui_repaint_now;
        self.input_dirty = sent_commands;
        self.frames += 1;
    }

    /// Makes the scene target `size` (the first, or a new size), registered with egui under
    /// one id, and tells the run of the size.
    fn fit_scene(&mut self, gpu: &Gpu, size: [u32; 2]) {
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
    fn capture_reference(&mut self, gpu: &Gpu) {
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
    fn refresh_contour(&mut self) {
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

    /// Runs one `egui` layout pass and sends any panel commands without touching a GPU device,
    /// returning `Some([w, h])` when `fit_scene` would reallocate and invoke `InspectApp::resized`
    /// (suppressed mid-splitter-drag and committed on pointer release, ADR-0124).
    pub fn step_ui_cpu(
        &mut self,
        raw: egui::RawInput,
        surface_size: [u32; 2],
        dt: f32,
    ) -> Option<[u32; 2]> {
        let textures = ViewportTextures {
            scene_size: (self.run_size[0] > 0 && self.run_size[1] > 0).then_some(self.run_size),
            ..ViewportTextures::default()
        };
        let (mut full, send, _, egui_repaint_now) =
            self.run_ui_pass(raw, textures, surface_size, dt);
        full.textures_delta.clear();
        self.send(&send);
        let target = [self.scene_px[2], self.scene_px[3]];
        let resize = (!self.chrome.splitter_dragging && self.run_size != target).then(|| {
            self.run_size = target;
            target
        });
        self.note_frame_drawn(egui_repaint_now, !send.is_empty());
        resize
    }

    /// Shared `egui` UI layout pass used by both [`App::frame`] and [`Self::step_ui_cpu`].
    fn run_ui_pass(
        &mut self,
        raw: egui::RawInput,
        textures: ViewportTextures,
        surface_size: [u32; 2],
        dt: f32,
    ) -> (egui::FullOutput, Vec<String>, bool, bool) {
        let ctx = self.ctx.clone();
        let mut send = Vec::new();
        let mut overlay_changed = false;
        let c = &mut self.chrome;
        c.glance = self.app.glance(dt).as_ref().map(glance_words);
        c.held = self.app.held();
        c.basis = self.app.camera_basis();
        if let Some(n) = self.app.notice()
            && c.model.log.lines.last().is_none_or(|(_, last)| last != n)
        {
            let at = ctx.input(|i| i.time);
            c.model.log.push(at, n);
        }
        let full = ctx.run_ui(raw, |ui| {
            (send, self.scene_px, overlay_changed) =
                self.chrome.panels_with_overlays(ui, textures, surface_size);
        });
        let egui_repaint_now = full
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .is_some_and(|v| v.repaint_delay.is_zero());
        (full, send, overlay_changed, egui_repaint_now)
    }

    /// Sends `lines` over the run, then the tree's ask when one is due.
    fn send(&mut self, lines: &[String]) {
        let mut link = RunLink {
            app: &mut self.app,
            session: &mut self.session,
        };
        for line in lines {
            let replies = self.chrome.model.send(line, &mut link);
            self.chrome.status = format!(
                "{}  ->  {}",
                line.replace('\t', " "),
                replies
                    .first()
                    .map_or(String::new(), |r| r.replace('\t', " "))
            );
        }
        if !lines.is_empty() || self.frames.is_multiple_of(TREE_EVERY_FRAMES) {
            self.chrome.model.refresh(&mut link);
        }
    }

    /// Draws egui's output into `surface` and submits it.
    fn paint(&mut self, gpu: &Gpu, surface: &wgpu::TextureView, mut full: egui::FullOutput) {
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

impl<A: InspectApp> App for Editor<A> {
    fn device_request(&mut self, adapter: &wgpu::Adapter) -> (wgpu::Features, wgpu::Limits) {
        let (mut features, limits) = self.app.device_request(adapter);
        features |= adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        (features, limits)
    }

    fn splash(&mut self, gpu: &Gpu, surface: &wgpu::TextureView) -> bool {
        self.app.splash(gpu, surface)
    }

    fn set_scale_factor(&mut self, scale_factor: f32) {
        Editor::set_scale_factor(self, scale_factor);
    }

    fn init(&mut self, gpu: &Gpu) {
        // Dithering off and nearest sampling: the scene's texels reach the surface as the run
        // wrote them.
        self.renderer = Some(egui_wgpu::Renderer::new(
            &gpu.device,
            gpu.surface_format,
            egui_wgpu::RendererOptions::PREDICTABLE,
        ));
        self.egui_timer = PassTimer::new(&gpu.device, &gpu.queue);
        let size = self
            .chrome
            .layout
            .scene_guess_scaled(gpu.size, self.scale_factor);
        self.run_size = size;
        self.app.init(&scene_gpu(gpu, size));
        self.fit_scene(gpu, size);
    }

    fn poll(&mut self, input: &mut Input) {
        if std::mem::take(&mut self.release) {
            input.release_all();
        }
        self.app.poll(input);
        let active = input.mouse_delta() != [0.0, 0.0]
            || input.scroll() != 0.0
            || Axis::ALL.iter().any(|&a| input.axis(a) != 0.0)
            || PadButton::ALL
                .iter()
                .any(|&b| input.pad_held(b) || input.pad_pressed(b));
        if active {
            self.input_dirty = true;
        }
    }

    fn shell_times(&mut self, times: ShellTimes) {
        self.app.shell_times(times);
    }

    fn window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        let winit = self.winit.get_or_insert_with(|| {
            egui_winit::State::new(
                self.ctx.clone(),
                egui::ViewportId::ROOT,
                window,
                Some(window.scale_factor() as f32),
                None,
                None,
            )
        });
        if matches!(event, WindowEvent::RedrawRequested) {
            if let Some(p) = self.platform.take() {
                winit.handle_platform_output(window, p);
            }
            self.raw = Some(winit.take_egui_input(window));
            return false;
        }
        self.input_dirty = true;
        let key = pressed(event);
        if key == Some(KeyCode::F11) {
            self.chrome.toggle_full();
            return true;
        }
        if self.chrome.view {
            if matches!(key, Some(KeyCode::Escape | KeyCode::Tab)) {
                self.chrome.view = false;
                self.release = true;
                return true;
            }
            if !is_input(event) {
                let _ = winit.on_window_event(window, event);
            }
            return false;
        }
        let click = matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            }
        );
        let ppp = self.ctx.pixels_per_point();
        let [x, y, w, h] = self.scene_px.map(|v| v as f32 / ppp);
        let in_scene = self.ctx.input(|i| i.pointer.latest_pos()).is_some_and(|p| {
            egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h)).contains(p)
                && !self.chrome.overlay.pointer_in_controls(p)
        });
        // A field being typed in (the console's) keeps its `Tab`.
        let tab = key == Some(KeyCode::Tab) && !self.ctx.egui_wants_keyboard_input();
        let click = click && in_scene;
        if tab || click {
            self.chrome.view = true;
            return true;
        }
        let _ = winit.on_window_event(window, event);
        is_input(event)
    }

    fn cursor(&self) -> Cursor {
        if self.chrome.view {
            Cursor::Grabbed
        } else {
            Cursor::Free
        }
    }

    fn frame(&mut self, gpu: &Gpu, input: &Input, dt: f32, surface: &wgpu::TextureView) -> Flow {
        if self.chrome.overlay.contour_on
            && (self.chrome.overlay.contour_dirty || self.contour_tex.is_none())
        {
            self.refresh_contour();
        }
        // Headless, the panels see a screen of the target's size at one pixel per point.
        let raw = self.raw.take().unwrap_or_else(|| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(gpu.size[0] as f32, gpu.size[1] as f32),
            )),
            ..Default::default()
        });
        let textures = ViewportTextures {
            scene: self.scene.as_ref().map(|s| s.id),
            scene_size: self.scene.as_ref().map(|s| s.size),
            reference: self.ref_scene.as_ref().map(|s| s.id),
            contour: self.contour_tex.as_ref().map(egui::TextureHandle::id),
        };
        let (full, send, overlay_changed, egui_repaint_now) =
            self.run_ui_pass(raw, textures, gpu.size, dt);
        self.send(&send);
        let [_, _, w, h] = self.scene_px;
        if self.scene.is_none() || !self.chrome.splitter_dragging {
            self.fit_scene(gpu, [w, h]);
        }
        let flow = match &self.scene {
            Some(s) => {
                let view = s.view.clone();
                let size = s.size;
                self.app.frame(&scene_gpu(gpu, size), input, dt, &view)
            }
            None => Flow::Continue,
        };
        let captured = self.chrome.overlay.pin_requested;
        if captured {
            self.capture_reference(gpu);
        }
        self.paint(gpu, surface, full);
        let pending_overlay = overlay_changed
            || captured
            || (self.chrome.overlay.contour_on && self.chrome.overlay.contour_dirty);
        self.note_frame_drawn(egui_repaint_now, !send.is_empty() || pending_overlay);
        if flow == Flow::Exit {
            if self.egui_gpu_samples.is_empty() && self.egui_timer.is_some() {
                let _ = self.read_egui_gpu_ms();
            }
            if !self.egui_gpu_samples.is_empty() {
                let mut sorted = self.egui_gpu_samples.clone();
                sorted.sort_by(f64::total_cmp);
                let n = sorted.len();
                let p50 = sorted[n / 2];
                let p99 = sorted[(n - 1) * 99 / 100];
                println!("egui GPU pass: p50 {p50:.3} ms, p99 {p99:.3} ms ({n} samples)");
            }
        }
        flow
    }

    fn idle_redraw_interval(&self) -> Option<Duration> {
        self.is_idle_throttled().then_some(IDLE_HEARTBEAT)
    }
}
