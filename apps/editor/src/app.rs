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

use crate::link::Link;
use crate::ui::bottom::GlanceAt;
use crate::ui::{Arm, Model, TREE_EVERY_FRAMES};
use flythrough::app::Flythrough;
use flythrough::inspect::Session;
use svet_app::winit::event::{ElementState, MouseButton, WindowEvent};
use svet_app::winit::keyboard::{KeyCode, PhysicalKey};
use svet_app::winit::window::Window;
use svet_app::{App, Cursor, Flow, Gpu, Input, ShellTimes};
use svet_render::wgpu;

/// The fixed panels' sizes in points, each with its margins; the scene panel takes the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// The bar over everything.
    pub top: f32,
    /// The status bar under everything.
    pub bottom: f32,
    /// The dock (project, console, log, readings) under the scene, over the status bar: its
    /// start height when `resizable`; 0 leaves it out.
    pub dock: f32,
    /// The hierarchy on the left, between the two bars: its start width when `resizable`; 0
    /// leaves it out.
    pub left: f32,
    /// The inspector on the right, between the two bars: its start width when `resizable`.
    pub right: f32,
    /// Whether the inspector's edge drags.
    pub resizable: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            top: 24.0,
            bottom: 24.0,
            dock: 200.0,
            left: 220.0,
            right: 360.0,
            resizable: true,
        }
    }
}

impl Layout {
    /// The scene panel's size in pixels in a window of `size` at one pixel per point, before
    /// the first layout reads it.
    fn scene_guess(&self, size: [u32; 2]) -> [u32; 2] {
        let w = (size[0] as f32 - self.left - self.right).max(1.0);
        let h = (size[1] as f32 - self.top - self.bottom - self.dock).max(1.0);
        [w as u32, h as u32]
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

/// The editor: the fly-through's app, its protocol session, and egui's state.
pub struct Editor {
    fly: Flythrough,
    session: Session,
    model: Model,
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
    layout: Layout,
    /// Whether the view has the input rather than the panels.
    view: bool,
    /// Set when the view gave the input back: the next poll releases the keys the run holds.
    release: bool,
    /// The last line a panel sent and its first reply, on the status bar.
    status: String,
    /// The run's last frame's glance row, as the status bar or the view shows it.
    glance: Option<String>,
    frames: u64,
}

/// The glance row's words: the frame, the main thread, the bake thread and the GPU in
/// milliseconds, and the frames per second.
fn glance_words(g: &flythrough::inspect::Glance) -> String {
    let opt = |v: Option<f32>| v.map_or_else(|| "-".to_owned(), |v| format!("{v:.1}"));
    let fps = if g.frame_ms > 0.0 {
        1000.0 / g.frame_ms
    } else {
        0.0
    };
    format!(
        "{:.1} ms  main {:.1}  bake {}  gpu {}  {fps:.0} fps",
        g.frame_ms,
        g.main_ms,
        opt(g.bake_ms),
        opt(g.gpu_ms)
    )
}

/// The panels' link to the run: a line answered over it between frames.
struct RunLink<'a> {
    fly: &'a mut Flythrough,
    session: &'a mut Session,
}

impl Link for RunLink<'_> {
    fn send(&mut self, line: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.fly.inspect_line(self.session, line, &mut out);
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

/// `rect` (points) in whole pixels at `ppp` pixels per point, inside `screen`: `[x, y, w, h]`,
/// at least 1 x 1.
pub fn snap(rect: egui::Rect, ppp: f32, screen: [u32; 2]) -> [u32; 4] {
    let px = |v: f32, max: u32| ((v * ppp).round().max(0.0) as u32).min(max);
    let x0 = px(rect.min.x, screen[0].saturating_sub(1));
    let y0 = px(rect.min.y, screen[1].saturating_sub(1));
    let x1 = px(rect.max.x, screen[0]).max(x0 + 1);
    let y1 = px(rect.max.y, screen[1]).max(y0 + 1);
    [x0, y0, x1 - x0, y1 - y0]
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

impl Editor {
    /// The editor around `fly`, in the default layout.
    pub fn new(fly: Flythrough) -> Self {
        Self::with_layout(fly, Layout::default())
    }

    /// The editor around `fly` in `layout`.
    pub fn with_layout(fly: Flythrough, layout: Layout) -> Self {
        Self {
            fly,
            session: Session::default(),
            model: Model::default(),
            ctx: egui::Context::default(),
            winit: None,
            raw: None,
            platform: None,
            renderer: None,
            scene: None,
            run_size: [0, 0],
            scene_px: [0, 0, 0, 0],
            layout,
            view: false,
            release: false,
            status: String::new(),
            glance: None,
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
        self.view
    }

    /// The panels' model.
    pub fn model(&self) -> &Model {
        &self.model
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
            self.fly.resized(&scene_gpu(gpu, size));
        }
    }

    /// Sends `lines` over the run, then the tree's ask when one is due.
    fn send(&mut self, lines: &[String]) {
        let mut link = RunLink {
            fly: &mut self.fly,
            session: &mut self.session,
        };
        for line in lines {
            let replies = self.model.send(line, &mut link);
            self.status = format!(
                "{}  ->  {}",
                line.replace('\t', " "),
                replies
                    .first()
                    .map_or(String::new(), |r| r.replace('\t', " "))
            );
        }
        if !lines.is_empty() || self.frames.is_multiple_of(TREE_EVERY_FRAMES) {
            self.model.refresh(&mut link);
        }
    }

    /// The panels for one frame, into `ui`; the scene panel shows `scene` at the pixels it
    /// snaps to (`screen` the surface's size). Gives the lines the clicks send.
    fn panels(
        &mut self,
        ui: &mut egui::Ui,
        scene: Option<egui::TextureId>,
        screen: [u32; 2],
    ) -> Vec<String> {
        let l = self.layout;
        let hint = if self.view {
            "the view has the input: Esc or Tab gives it back"
        } else {
            "Tab or a click in the view gives it the input"
        };
        egui::Panel::top("bar")
            .exact_size(l.top)
            .resizable(false)
            .show(ui, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.strong("svet-editor");
                    ui.menu_button("View", |ui| {
                        for arm in Arm::ALL {
                            ui.radio_value(&mut self.model.arm, arm, arm.words());
                        }
                        ui.separator();
                        for at in GlanceAt::ALL {
                            ui.radio_value(&mut self.model.bottom.glance_at, at, at.words());
                        }
                    });
                    ui.separator();
                    ui.weak(self.model.arm.words());
                    ui.separator();
                    ui.weak(self.model.bottom.glance_at.words());
                    ui.separator();
                    ui.label(hint);
                });
            });
        egui::Panel::bottom("status")
            .exact_size(l.bottom)
            .resizable(false)
            .show(ui, |ui| {
                self.model
                    .draw_status(ui, self.glance.as_deref(), &self.status)
            });
        let mut send = Vec::new();
        if l.dock > 0.0 {
            let dock = egui::Panel::bottom("dock");
            let dock = if l.resizable {
                dock.default_size(l.dock).resizable(true)
            } else {
                dock.exact_size(l.dock).resizable(false)
            };
            dock.show(ui, |ui| send = self.model.draw_dock(ui));
        }
        if l.left > 0.0 {
            let left = egui::Panel::left("scene");
            let left = if l.resizable {
                left.default_size(l.left).resizable(true)
            } else {
                left.exact_size(l.left).resizable(false)
            };
            left.show(ui, |ui| self.model.draw_scene(ui));
        }
        let right = egui::Panel::right("inspector");
        let right = if l.resizable {
            right.default_size(l.right).resizable(true)
        } else {
            right.exact_size(l.right).resizable(false)
        };
        right.show(ui, |ui| send.extend(self.model.draw(ui)));
        let mut px = [0; 4];
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let ppp = ui.ctx().pixels_per_point();
                px = snap(ui.max_rect(), ppp, screen);
                if let Some(id) = scene {
                    let r = egui::Rect::from_min_size(
                        egui::pos2(px[0] as f32 / ppp, px[1] as f32 / ppp),
                        egui::vec2(px[2] as f32 / ppp, px[3] as f32 / ppp),
                    );
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(id, r, uv, egui::Color32::WHITE);
                }
                if let (Some(g), GlanceAt::View) = (&self.glance, self.model.bottom.glance_at) {
                    let at = ui.max_rect().left_top() + egui::vec2(6.0, 4.0);
                    let font = egui::FontId::monospace(13.0);
                    ui.painter()
                        .text(at, egui::Align2::LEFT_TOP, g, font, egui::Color32::WHITE);
                }
            });
        self.scene_px = px;
        send
    }

    /// Draws egui's output into `surface` and submits it.
    fn paint(&mut self, gpu: &Gpu, surface: &wgpu::TextureView, full: egui::FullOutput) {
        let Some(renderer) = self.renderer.as_mut() else {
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
        self.platform = Some(full.platform_output);
    }
}

impl App for Editor {
    fn device_request(&mut self, adapter: &wgpu::Adapter) -> (wgpu::Features, wgpu::Limits) {
        self.fly.device_request(adapter)
    }

    fn splash(&mut self, gpu: &Gpu, surface: &wgpu::TextureView) -> bool {
        self.fly.splash(gpu, surface)
    }

    fn init(&mut self, gpu: &Gpu) {
        // Dithering off and nearest sampling: the scene's texels reach the surface as the run
        // wrote them.
        self.renderer = Some(egui_wgpu::Renderer::new(
            &gpu.device,
            gpu.surface_format,
            egui_wgpu::RendererOptions::PREDICTABLE,
        ));
        let size = self.layout.scene_guess(gpu.size);
        self.run_size = size;
        self.fly.init(&scene_gpu(gpu, size));
        self.fit_scene(gpu, size);
    }

    fn poll(&mut self, input: &mut Input) {
        if std::mem::take(&mut self.release) {
            input.release_all();
        }
        self.fly.poll(input);
    }

    fn shell_times(&mut self, times: ShellTimes) {
        self.fly.shell_times(times);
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
        if self.view {
            if matches!(key, Some(KeyCode::Escape | KeyCode::Tab)) {
                self.view = false;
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
        if key == Some(KeyCode::Tab) || (click && in_scene) {
            self.view = true;
            return true;
        }
        let _ = winit.on_window_event(window, event);
        is_input(event)
    }

    fn cursor(&self) -> Cursor {
        if self.view {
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
        self.glance = self.fly.glance(dt).as_ref().map(glance_words);
        if let Some(n) = self.fly.notice()
            && self
                .model
                .log
                .lines
                .last()
                .is_none_or(|(_, last)| last != n)
        {
            let at = ctx.input(|i| i.time);
            self.model.log.push(at, n);
        }
        let full = ctx.run_ui(raw, |ui| send = self.panels(ui, scene, gpu.size));
        self.send(&send);
        let [_, _, w, h] = self.scene_px;
        self.fit_scene(gpu, [w, h]);
        let flow = match &self.scene {
            Some(s) => {
                let view = s.view.clone();
                self.fly.frame(&scene_gpu(gpu, [w, h]), input, dt, &view)
            }
            None => Flow::Continue,
        };
        self.paint(gpu, surface, full);
        self.frames += 1;
        flow
    }
}
