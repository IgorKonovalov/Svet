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
use crate::ui::{Model, TREE_EVERY_FRAMES};
use svet_app::winit::event::{ElementState, MouseButton, WindowEvent};
use svet_app::winit::keyboard::{KeyCode, PhysicalKey};
use svet_app::winit::window::Window;
use svet_app::{App, Cursor, Flow, Gpu, Input, ShellTimes};
use svet_render::wgpu;
use svet_runtime::inspect::{Glance, Roles, Session};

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
    scene: Option<Scene>,
    /// The size the run was last told of (its `init` or `resized`).
    run_size: [u32; 2],
    /// The scene panel's rect in pixels, `[x, y, w, h]`, from the last layout.
    scene_px: [u32; 4],
    /// Set when the view gave the input back: the next poll releases the keys the run holds.
    release: bool,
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
            scene: None,
            run_size: [0, 0],
            scene_px: [0, 0, 0, 0],
            release: false,
            frames: 0,
        }
    }

    /// The scene panel's rect in pixels, `[x, y, w, h]`, from the last frame's layout.
    pub fn scene_rect(&self) -> [u32; 4] {
        self.scene_px
    }

    /// The run's offscreen target, once the first frame made it.
    pub fn scene_texture(&self) -> Option<&wgpu::Texture> {
        self.scene.as_ref().map(|s| &s.texture)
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
                ..Default::default()
            });
            renderer.render(&mut pass.forget_lifetime(), &prims, &screen);
        }
        gpu.queue
            .submit(uploads.into_iter().chain(std::iter::once(encoder.finish())));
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
        self.app.device_request(adapter)
    }

    fn splash(&mut self, gpu: &Gpu, surface: &wgpu::TextureView) -> bool {
        self.app.splash(gpu, surface)
    }

    fn init(&mut self, gpu: &Gpu) {
        // Dithering off and nearest sampling: the scene's texels reach the surface as the run
        // wrote them.
        self.renderer = Some(egui_wgpu::Renderer::new(
            &gpu.device,
            gpu.surface_format,
            egui_wgpu::RendererOptions::PREDICTABLE,
        ));
        let size = self.chrome.layout.scene_guess(gpu.size);
        self.run_size = size;
        self.app.init(&scene_gpu(gpu, size));
        self.fit_scene(gpu, size);
    }

    fn poll(&mut self, input: &mut Input) {
        if std::mem::take(&mut self.release) {
            input.release_all();
        }
        self.app.poll(input);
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
        // Headless, the panels see a screen of the target's size at one pixel per point.
        let raw = self.raw.take().unwrap_or_else(|| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(gpu.size[0] as f32, gpu.size[1] as f32),
            )),
            ..Default::default()
        });
        let ctx = self.ctx.clone();
        let scene = self.scene.as_ref().map(|s| s.id);
        let mut send = Vec::new();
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
            (send, self.scene_px) = self.chrome.panels(ui, scene, gpu.size);
        });
        self.send(&send);
        let [_, _, w, h] = self.scene_px;
        self.fit_scene(gpu, [w, h]);
        let flow = match &self.scene {
            Some(s) => {
                let view = s.view.clone();
                self.app.frame(&scene_gpu(gpu, [w, h]), input, dt, &view)
            }
            None => Flow::Continue,
        };
        self.paint(gpu, surface, full);
        self.frames += 1;
        flow
    }
}
