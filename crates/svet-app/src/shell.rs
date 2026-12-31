//! The window and frame loop: a `winit` 0.30 `ApplicationHandler` that opens one window,
//! creates the `wgpu` device and surface on first resume, and hands each frame to an [`App`].

use std::sync::Arc;
use std::time::{Duration, Instant};

#[path = "shell_health.rs"]
mod health;
use health::{ShellDeviceHealth, ValidationAction, ValidationEpisode};

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{Window, WindowId};

use crate::cursor::grab;
pub use crate::cursor::{Cursor, CursorState};
use crate::input::Input;
pub use crate::pacing::Pacing;

/// What the shell created for the app: the device, its queue and the surface's state.
pub struct Gpu {
    /// The adapter the device was created on.
    pub adapter: wgpu::Adapter,
    /// The device every GPU resource is created on.
    pub device: wgpu::Device,
    /// The device's queue; work submitted here runs in order.
    pub queue: wgpu::Queue,
    /// Format of the surface textures handed to [`App::frame`].
    pub surface_format: wgpu::TextureFormat,
    /// The colour space the surface was configured with; `None` headless, where no display
    /// reads the target. `Auto` when the surface offers no `Srgb` space for the format.
    pub surface_color_space: Option<wgpu::SurfaceColorSpace>,
    /// Surface size in physical pixels.
    pub size: [u32; 2],
}

/// Whether the loop keeps running after a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// Keep running: the shell requests the next frame.
    Continue,
    /// Leave the event loop after this frame.
    Exit,
}

/// The user side of the shell.
pub trait App {
    /// Features and limits to request from `adapter`. The default asks for none beyond the
    /// `wgpu` defaults. An app that renders through `svet-render` asks for the features and
    /// limits of the mirror it will build:
    /// `svet_render::GpuWorldConfig::device_request(&config, adapter)`.
    fn device_request(&mut self, adapter: &wgpu::Adapter) -> (wgpu::Features, wgpu::Limits) {
        let _ = adapter;
        (wgpu::Features::empty(), wgpu::Limits::default())
    }

    /// Called once the device exists and the surface is configured, before [`init`](Self::init):
    /// draws the window's first frame into `surface` and submits it, so the window shows
    /// something while `init` and the rest of start-up run. Returns whether it drew; the shell
    /// presents the frame only then. The default draws nothing. Not called without a window.
    fn splash(&mut self, gpu: &Gpu, surface: &wgpu::TextureView) -> bool {
        let _ = (gpu, surface);
        false
    }

    /// Called once the window exists, before [`init`](Self::init), and on monitor DPI changes,
    /// with the window's scale factor (`window.scale_factor() as f32`). Not called without a
    /// window.
    fn set_scale_factor(&mut self, scale_factor: f32) {
        let _ = scale_factor;
    }

    /// Called once the device exists, before the first frame.
    fn init(&mut self, gpu: &Gpu);

    /// Called after the surface was reconfigured to `gpu.size`.
    fn resized(&mut self, gpu: &Gpu) {
        let _ = gpu;
    }

    /// Called before every [`frame`](Self::frame) with the input the frame will see, so the
    /// app can feed sources the shell does not read (a gamepad's axes and buttons). The
    /// default does nothing.
    fn poll(&mut self, input: &mut Input) {
        let _ = input;
    }

    /// Called before every [`frame`](Self::frame) with the shell's own spans since the frame
    /// before ([`ShellTimes`]), which lie inside that frame's `dt`. The default does nothing.
    fn shell_times(&mut self, times: ShellTimes) {
        let _ = times;
    }

    /// A window event before the shell's own handling of it, with the window it came to;
    /// `true` keeps a key, button or wheel event out of [`Input`] (the app's interface took it).
    /// The shell still handles the window's own events (close, resize, redraw, focus) after it.
    /// The default consumes nothing. Not called without a window.
    fn window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        let _ = (window, event);
        false
    }

    /// How the shell holds the pointer from the next frame; asked before every frame, and the
    /// shell grabs or frees the cursor on a change. The default, [`Cursor::Grabbed`], keeps
    /// [`ShellConfig::lock_cursor`]'s choice.
    fn cursor(&self) -> Cursor {
        Cursor::Grabbed
    }

    /// Draws one frame into `surface` and submits the work; the shell presents afterwards.
    /// `dt` is the time since the previous frame in seconds.
    fn frame(&mut self, gpu: &Gpu, input: &Input, dt: f32, surface: &wgpu::TextureView) -> Flow;

    /// Optional idle redraw interval when the app is settled (`None` keeps normal pacing).
    /// When `Some(interval)`, the shell sleeps via `ControlFlow::WaitUntil(last_frame + interval)`
    /// instead of requesting continuous redraws, waking immediately on any window or device input.
    /// The default returns `None`.
    fn idle_redraw_interval(&self) -> Option<Duration> {
        None
    }
}

/// What the shell's `about_to_wait` schedules for the next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedrawPlan {
    /// Request a redraw immediately under the given event-loop control flow.
    RedrawNow(ControlFlow),
    /// Sleep until `at` (`ControlFlow::WaitUntil`) without requesting a redraw yet.
    WaitUntil(Instant),
}

/// Fallback frame interval (~30 Hz) used while the window is unfocused and the app is still
/// actively loading, streaming or baking (`idle_redraw_interval().is_none()`), avoiding Wayland
/// compositor frame-callback starvation without spinning unthrottled (Plan 0169 Phase 4b).
pub const UNFOCUSED_ACTIVE_INTERVAL: Duration = Duration::from_millis(33);

/// Whether the shell should call `Window::pre_present_notify()` before presenting a frame.
/// Skipped when the window is unfocused so Wayland compositors that stop delivering
/// `wl_surface.frame` callbacks to unfocused windows cannot pause background loading, streaming
/// or baking (Plan 0169 Phase 4b).
pub fn should_request_frame_callback(
    pacing: Pacing,
    focused: bool,
    idle_interval: Option<Duration>,
) -> bool {
    let _ = idle_interval;
    pacing.frame_callback() && focused
}

/// Decides whether `about_to_wait` requests a redraw now or sleeps until a deadline.
/// When `idle_interval` is `Some(interval)` and `wake_now` is `false`, the shell sleeps until
/// `last_frame + interval` (such as a 1 Hz glance heartbeat) and wakes immediately on any input
/// or dirty transition (`wake_now` or `idle_interval == None`).
pub fn plan_redraw(
    now: Instant,
    last_frame: Option<Instant>,
    next_deadline: Option<Instant>,
    pacing: Pacing,
    idle_interval: Option<Duration>,
    wake_now: bool,
) -> RedrawPlan {
    plan_redraw_for_focus(
        now,
        last_frame,
        next_deadline,
        pacing,
        idle_interval,
        wake_now,
        true,
    )
}

/// Focus-aware redraw scheduler used by `Shell::about_to_wait` (Plan 0169 Phase 4b).
/// While unfocused and unsettled (`!focused && idle_interval.is_none()`) under compositor-paced
/// modes, schedules a ~30 Hz (`UNFOCUSED_ACTIVE_INTERVAL`) `WaitUntil` fallback instead of
/// blocking on compositor frame callbacks so loading, streaming and baking finish in the
/// background. Once settled (`idle_interval == Some(interval)`), keeps the `1 Hz` idle sleep.
pub fn plan_redraw_for_focus(
    now: Instant,
    last_frame: Option<Instant>,
    next_deadline: Option<Instant>,
    pacing: Pacing,
    idle_interval: Option<Duration>,
    wake_now: bool,
    focused: bool,
) -> RedrawPlan {
    if let Some(interval) = idle_interval {
        if wake_now {
            return RedrawPlan::RedrawNow(pacing.control_flow());
        }
        if let Some(last) = last_frame {
            let at = last + interval;
            if now < at {
                return RedrawPlan::WaitUntil(at);
            }
        }
        return RedrawPlan::RedrawNow(ControlFlow::Wait);
    }
    if !focused && pacing.frame_callback() {
        if let Some(last) = last_frame {
            let fallback = last + UNFOCUSED_ACTIVE_INTERVAL;
            let at = next_deadline.map_or(fallback, |d| d.max(fallback));
            if now < at {
                return RedrawPlan::WaitUntil(at);
            }
        }
        return RedrawPlan::RedrawNow(ControlFlow::Wait);
    }
    match next_deadline {
        Some(at) if now < at => RedrawPlan::WaitUntil(at),
        _ => RedrawPlan::RedrawNow(pacing.control_flow()),
    }
}

/// The shell's spans around the app's frames, in ms, handed to [`App::shell_times`]: both lie
/// between the previous frame's start and this one's, inside this frame's `dt`. Each is one
/// pair of clock reads on the thread that runs the frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShellTimes {
    /// This frame's surface acquire (`get_current_texture`), with any acquire since the
    /// previous frame that gave no texture; 0 headless.
    pub acquire_ms: f64,
    /// The previous frame's present (the frame-callback request and `Queue::present`);
    /// headless, the wait for the device to go idle after the previous frame, which stands
    /// for it. 0 before the first frame.
    pub present_ms: f64,
}

/// How [`run`] opens the window and picks the adapter, surface and pacing.
#[derive(Clone, Debug)]
pub struct ShellConfig {
    /// The window's title.
    pub title: String,
    /// Requested inner size in physical pixels; the window manager may override it.
    pub size: [u32; 2],
    /// Hide and lock the cursor so mouse motion is relative (mouse look).
    pub lock_cursor: bool,
    /// The surface's present mode. `AutoNoVsync` presents as fast as frames finish;
    /// `AutoVsync` waits for the display.
    pub present_mode: wgpu::PresentMode,
    /// Which adapter the shell asks for.
    pub power_preference: wgpu::PowerPreference,
    /// A substring of the adapter's name, or a short name: the first adapter that can present
    /// to the surface and whose name contains it ([`pick_adapter`]); no such adapter is an
    /// error; `None` asks by `power_preference`.
    pub adapter: Option<String>,
    /// Pick an sRGB surface format, where the hardware encodes on write. `false` picks a
    /// non-sRGB format, for an app that writes display-encoded values itself;
    /// [`pick_surface_format`] orders the offered formats.
    pub prefer_srgb: bool,
    /// When the next frame starts; the default, [`Pacing::Unthrottled`], asks the compositor
    /// for no frame callback ([`Pacing::Compositor`] and [`Pacing::cap`] pace to the display or a
    /// rate cap).
    pub pacing: Pacing,
    /// The instant the shell's `start-up:` lines (window, instance, surface, adapter, device,
    /// the first present) are timed from: the process's start when the app passes it, else
    /// [`run`]'s entry.
    pub start: Option<Instant>,
}

impl Default for ShellConfig {
    /// A 1280 x 720 window titled `svet`, cursor free, presenting without vsync on the
    /// high-performance adapter, a non-sRGB surface and unthrottled frames.
    fn default() -> Self {
        Self {
            title: "svet".to_owned(),
            size: [1280, 720],
            lock_cursor: false,
            present_mode: wgpu::PresentMode::AutoNoVsync,
            power_preference: wgpu::PowerPreference::HighPerformance,
            adapter: None,
            prefer_srgb: false,
            pacing: Pacing::Unthrottled,
            start: None,
        }
    }
}

/// The present mode `wgpu` configures for a `requested` one among the surface's `offered`
/// modes: the requested mode when offered, else for `AutoVsync` the first offered of
/// `FifoRelaxed` and `Fifo`, for `AutoNoVsync` of `Immediate`, `Mailbox` and `Fifo`
/// (wgpu-core's fallback rule); `None` when nothing fits.
fn granted_present_mode(
    requested: wgpu::PresentMode,
    offered: &[wgpu::PresentMode],
) -> Option<wgpu::PresentMode> {
    use wgpu::PresentMode as P;
    if offered.contains(&requested) {
        return Some(requested);
    }
    let fallbacks: &[P] = match requested {
        P::AutoVsync => &[P::FifoRelaxed, P::Fifo],
        P::AutoNoVsync => &[P::Immediate, P::Mailbox, P::Fifo],
        _ => &[],
    };
    fallbacks.iter().copied().find(|m| offered.contains(m))
}

/// Why [`run`] could not start or keep the window.
#[derive(Debug)]
#[non_exhaustive]
pub enum ShellError {
    /// `winit`'s event loop failed to build or run.
    EventLoop(winit::error::EventLoopError),
    /// Window, surface, adapter or device creation failed. A `String`: the message of
    /// whichever of `winit`'s or `wgpu`'s several error types failed, kept as text.
    Setup(String),
}

impl std::fmt::Display for ShellError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ShellError::EventLoop(e) => write!(f, "event loop: {e}"),
            ShellError::Setup(e) => write!(f, "setup: {e}"),
        }
    }
}

impl std::error::Error for ShellError {}

/// Runs `app` in a window until it returns [`Flow::Exit`] or the window closes.
///
/// Teardown runs after the event loop returns, in a fixed order with each stage logged at
/// `info` (target `svet_app::shell`), so a hang at exit names the stage it hangs in: the app,
/// the surface (its swapchain waits for the device to idle), the queue (waits for submitted
/// work and pending presents), the device and adapter, then the window. `run_app` consumes
/// the event loop, so it is gone before the first stage.
pub fn run<A: App>(config: ShellConfig, app: A) -> Result<(), ShellError> {
    let event_loop = EventLoop::new().map_err(ShellError::EventLoop)?;
    log::info!(
        "pacing: {} ({})",
        config.pacing.word(),
        if config.pacing.frame_callback() {
            "a frame callback before each present"
        } else {
            "no frame callback"
        }
    );
    event_loop.set_control_flow(config.pacing.control_flow());
    let started = config.start.unwrap_or_else(now);
    let (cursor, _) = CursorState::initial(config.lock_cursor, &app);
    let mut shell = Shell {
        started,
        presented: false,
        config,
        app,
        state: None,
        input: Input::default(),
        last_frame: None,
        next_deadline: None,
        times: ShellTimes::default(),
        cursor,
        gate: WindowGate::new([1, 1]),
        wake_now: false,
        error: None,
    };
    let ran = event_loop.run_app(&mut shell);
    log::info!("teardown: event loop returned");
    let error = shell.teardown();
    ran.map_err(ShellError::EventLoop)?;
    error.map_or(Ok(()), Err)
}

/// Whether this build links DXC into wgpu's DX12 backend: the workspace builds `wgpu` with
/// `static-dxc` (ADR-0035), which `wgpu-hal` honours only on x86_64 and i686 Windows MSVC.
const STATIC_DXC: bool = cfg!(all(
    windows,
    target_env = "msvc",
    not(target_arch = "aarch64")
));

/// The backend for a startup line: its name, and on DX12 the shader compiler the build and the
/// environment request (`WGPU_DX12_COMPILER` when set, else static DXC where it is linked, else
/// `Dx12Compiler::Auto`'s fallback). It reports the request, not what `wgpu-hal` loaded.
pub fn backend_label(backend: wgpu::Backend) -> String {
    if backend != wgpu::Backend::Dx12 {
        return format!("{backend:?}");
    }
    let compiler = match std::env::var("WGPU_DX12_COMPILER") {
        Ok(value) => format!("WGPU_DX12_COMPILER={value}"),
        Err(_) if STATIC_DXC => "static DXC".to_owned(),
        Err(_) => "dxcompiler.dll if found, else FXC".to_owned(),
    };
    format!("{backend:?}, shader compiler: {compiler}")
}

/// What [`run_headless`] creates: the target's size and format, and the adapter it asks for.
#[derive(Clone, Debug)]
pub struct HeadlessConfig {
    /// The offscreen target's size in pixels, handed to the app as [`Gpu::size`].
    pub size: [u32; 2],
    /// The offscreen target's format, handed to the app as [`Gpu::surface_format`].
    pub format: wgpu::TextureFormat,
    /// Which adapter to ask for when `adapter` names none.
    pub power_preference: wgpu::PowerPreference,
    /// A substring of the adapter's name, or a short name: the first adapter whose name
    /// contains it ([`pick_adapter`]); no such adapter is [`ShellError::Setup`]; `None` asks by
    /// `power_preference`.
    pub adapter: Option<String>,
}

impl Default for HeadlessConfig {
    /// A 1280 x 720 `Rgba8Unorm` target on the high-performance adapter.
    fn default() -> Self {
        Self {
            size: [1280, 720],
            format: wgpu::TextureFormat::Rgba8Unorm,
            power_preference: wgpu::PowerPreference::HighPerformance,
            adapter: None,
        }
    }
}

/// Runs `app` without a window until it returns [`Flow::Exit`]: a device on `config`'s
/// adapter and an offscreen target in place of the surface, the same calls as in a window
/// ([`App::device_request`], [`App::init`], then [`App::frame`] with an empty [`Input`] and
/// the measured `dt`), the device polled to idle after each frame as presenting would wait.
/// The instance reads `wgpu`'s environment variables (`WGPU_BACKEND`, `WGPU_DX12_COMPILER`,
/// ...) as [`run`]'s does.
///
/// Teardown follows [`run`]'s order, each stage logged at `info` alike: the app, then the
/// queue, the device and the adapter.
pub fn run_headless<A: App>(mut app: A, config: HeadlessConfig) -> Result<(), ShellError> {
    let desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    // Names the flags `WGPU_VALIDATION`, `WGPU_GPU_BASED_VALIDATION` and the build left on, so
    // a debug-layer run shows the request reached wgpu.
    log::info!("headless: instance flags {:?}", desc.flags);
    let instance = wgpu::Instance::new(desc);
    let named = match config.adapter.as_deref() {
        None => None,
        Some(want) => {
            let all = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
            let names: Vec<String> = all.iter().map(|a| a.get_info().name).collect();
            let i = pick_adapter(&names, want).map_err(ShellError::Setup)?;
            Some(all[i].clone())
        }
    };
    let adapter = match named {
        Some(a) => a,
        None => pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: config.power_preference,
            ..Default::default()
        }))
        .map_err(|e| ShellError::Setup(format!("no adapter: {e}")))?,
    };
    let info = adapter.get_info();
    log::info!(
        "headless: adapter {} ({}), driver {:?} {:?}, max storage binding {} B, max buffer {} B, timestamps {}, shader_f16 {}",
        info.name,
        backend_label(info.backend),
        info.driver,
        info.driver_info,
        adapter.limits().max_storage_buffer_binding_size,
        adapter.limits().max_buffer_size,
        adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY),
        adapter.features().contains(wgpu::Features::SHADER_F16),
    );
    let (mut required_features, required_limits) = app.device_request(&adapter);
    required_features |= adapter.features() & wgpu::Features::SHADER_F16;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features,
        required_limits,
        ..Default::default()
    }))
    .map_err(|e| ShellError::Setup(format!("no device: {e}")))?;
    let health = ShellDeviceHealth::register(&device);
    let gpu = Gpu {
        adapter,
        device,
        queue,
        surface_format: config.format,
        surface_color_space: None,
        size: config.size,
    };
    app.init(&gpu);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless surface"),
        size: wgpu::Extent3d {
            width: config.size[0],
            height: config.size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: config.format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut input = Input::default();
    let mut last = now();
    let mut present_ms = 0.0;
    let mut lost_err: Option<ShellError> = None;
    loop {
        if let Some(reason) = health.lost_reason() {
            lost_err = Some(ShellError::Setup(format!("device lost: {reason}")));
            break;
        }
        let t = now();
        let dt = (t - last).as_secs_f32();
        last = t;
        app.poll(&mut input);
        app.shell_times(ShellTimes {
            acquire_ms: 0.0,
            present_ms,
        });
        if app.frame(&gpu, &input, dt, &view) == Flow::Exit {
            log::info!("teardown: the app asked to exit");
            break;
        }
        // Keep the queue from running ahead of the GPU, as presenting would.
        let tp = now();
        if let Err(e) = gpu.device.poll(wgpu::PollType::wait_indefinitely()) {
            log::error!("headless: device poll failed: {e}");
            lost_err = Some(ShellError::Setup(format!("device poll failed: {e}")));
            break;
        }
        present_ms = ms_since(tp);
    }
    drop(view);
    drop(target);
    stage("app", || drop(app));
    let Gpu {
        adapter,
        device,
        queue,
        ..
    } = gpu;
    stage("queue", || drop(queue));
    stage("device", || drop(device));
    stage("adapter", || drop(adapter));
    lost_err.map_or(Ok(()), Err)
}

/// The surface format the window configures, from `offered` in the surface's order of
/// preference; `None` when nothing is offered. The present pass writes display-encoded values
/// (`fs_main`) to a non-sRGB format and decodes them first (`fs_srgb`) for an sRGB one, which
/// only a fixed-point format with the `Srgb` colour space shows as written. So the order is:
///
/// 1. `Bgra8Unorm` or `Rgba8Unorm` (their `Srgb` forms with `prefer_srgb`), the first offered;
/// 2. the other encoding's 8-bit pair, the first offered;
/// 3. any other format that is not floating point, encoding as preferred first (a 10-bit
///    `Rgb10a2Unorm` shows display-encoded values as an 8-bit one does);
/// 4. the first offered.
///
/// A floating-point format comes last because `wgpu` configures `Rgba16Float` with `Auto`
/// as scRGB, whose values are linear: display-encoded values written there would show too
/// bright (0.5 shows as 0.73 encoded).
pub fn pick_surface_format(
    offered: &[wgpu::TextureFormat],
    prefer_srgb: bool,
) -> Option<wgpu::TextureFormat> {
    use wgpu::TextureFormat as F;
    let eight_bit = |srgb: bool| {
        if srgb {
            [F::Bgra8UnormSrgb, F::Rgba8UnormSrgb]
        } else {
            [F::Bgra8Unorm, F::Rgba8Unorm]
        }
    };
    let fixed = |f: &F| !is_float_format(*f);
    let first = |want: &dyn Fn(&F) -> bool| offered.iter().copied().find(|f| want(f));
    first(&|f| eight_bit(prefer_srgb).contains(f))
        .or_else(|| first(&|f| eight_bit(!prefer_srgb).contains(f)))
        .or_else(|| first(&|f| fixed(f) && f.is_srgb() == prefer_srgb))
        .or_else(|| first(&|f| fixed(f)))
        .or_else(|| offered.first().copied())
}

/// Whether `f` stores floating-point channels (`Rgba16Float`, `Rg11b10Ufloat`, ...).
fn is_float_format(f: wgpu::TextureFormat) -> bool {
    use wgpu::TextureFormat as F;
    matches!(
        f,
        F::R16Float
            | F::Rg16Float
            | F::Rgba16Float
            | F::R32Float
            | F::Rg32Float
            | F::Rgba32Float
            | F::Rg11b10Ufloat
            | F::Rgb9e5Ufloat
    )
}

/// The colour space the window configures for a format whose surface offers `spaces`: `Srgb`
/// when offered, so a non-sRGB format's values are read as sRGB-encoded and an sRGB format's
/// as encoded on write; else `Auto`, the backend's choice.
pub fn surface_color_space(spaces: wgpu::SurfaceColorSpaces) -> wgpu::SurfaceColorSpace {
    if spaces.contains(wgpu::SurfaceColorSpaces::SRGB) {
        wgpu::SurfaceColorSpace::Srgb
    } else {
        wgpu::SurfaceColorSpace::Auto
    }
}

/// The short names `--adapter` takes beside a substring, as `SVET_TEST_ADAPTER` does: each
/// stands for the substrings of the software adapter's name on each platform (lavapipe's
/// `llvmpipe`, WARP's `Microsoft Basic Render Driver`).
const ADAPTER_ALIASES: [(&str, &[&str]); 2] = [
    ("fallback", &["llvmpipe", "basic render driver"]),
    ("lavapipe", &["llvmpipe"]),
];

/// The index of the first of `names` that contains `want`, ignoring case, as `--adapter`
/// picks in a window and headless; `fallback` and `lavapipe` stand for the software adapter
/// (`rtx`, `radeon` and any other short name are plain substrings). `Err` when none matches:
/// the words name `want` and every adapter, so the caller refuses rather than taking another.
pub fn pick_adapter(names: &[String], want: &str) -> Result<usize, String> {
    let want_lower = want.to_lowercase();
    let needles: Vec<String> = ADAPTER_ALIASES
        .iter()
        .find(|(alias, _)| *alias == want_lower)
        .map_or_else(
            || vec![want_lower.clone()],
            |(_, subs)| subs.iter().map(|s| (*s).to_owned()).collect(),
        );
    names
        .iter()
        .position(|n| {
            let n = n.to_lowercase();
            needles.iter().any(|w| n.contains(w.as_str()))
        })
        .ok_or_else(|| format!("adapter {want:?} matches none of the adapters {names:?}"))
}

/// Runs one teardown stage between two log lines, so the last line before a hang is the
/// stage that hangs.
fn stage(what: &str, f: impl FnOnce()) {
    log::info!("teardown: dropping the {what}");
    let t = now();
    f();
    log::info!(
        "teardown: {what} dropped in {:.1} ms",
        (now() - t).as_secs_f64() * 1e3
    );
}

struct State {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    health: Arc<ShellDeviceHealth>,
    validation: ValidationEpisode,
}

/// Focus and surface-size gate for window events, cursor re-grab and minimized-window skips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WindowGate {
    focused: bool,
    size: [u32; 2],
}

impl WindowGate {
    pub(crate) fn new(size: [u32; 2]) -> Self {
        Self {
            focused: true,
            size,
        }
    }

    /// Whether the window currently has OS focus.
    pub(crate) fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether either physical surface dimension is zero (minimized / iconified).
    pub(crate) fn is_minimized(&self) -> bool {
        self.size[0] == 0 || self.size[1] == 0
    }

    /// Updates focus state: losing focus releases held inputs; regaining focus requests a
    /// cursor re-grab when `lock_cursor` is enabled and the app wants [`Cursor::Grabbed`].
    pub(crate) fn on_focus(
        &mut self,
        focused: bool,
        input: &mut Input,
        lock_cursor: bool,
        cursor: Cursor,
    ) -> Option<Cursor> {
        self.focused = focused;
        if !focused {
            input.release_all();
            return None;
        }
        (lock_cursor && cursor == Cursor::Grabbed).then_some(Cursor::Grabbed)
    }

    /// Whether raw `DeviceEvent::MouseMotion` should reach [`Input`].
    pub(crate) fn accept_mouse_motion(&self, cursor: Cursor) -> bool {
        self.focused && cursor == Cursor::Grabbed
    }

    /// Records a resize event; returns `true` when the new size is non-zero and configurable.
    pub(crate) fn on_resize(&mut self, size: [u32; 2]) -> bool {
        self.size = size;
        !self.is_minimized()
    }

    /// Whether a surface `Outdated`/`Lost` error should reconfigure the swapchain given the
    /// window's current physical `live_size`. Zero-sized / minimized windows skip reconfigure.
    pub(crate) fn should_reconfigure(&mut self, live_size: [u32; 2]) -> bool {
        if live_size[0] == 0 || live_size[1] == 0 {
            self.size = live_size;
            return false;
        }
        !self.is_minimized()
    }
}

struct Shell<A> {
    /// What the `start-up:` lines are timed from ([`ShellConfig::start`]).
    started: Instant,
    /// Whether a frame was presented yet: the first present logs its time.
    presented: bool,
    config: ShellConfig,
    app: A,
    state: Option<State>,
    input: Input,
    last_frame: Option<Instant>,
    /// Next frame start deadline for [`Pacing::Cap`], advanced in phase without wake-up drift.
    next_deadline: Option<Instant>,
    /// The spans the next [`App::shell_times`] hands over: the acquires since the last frame
    /// and the last present.
    times: ShellTimes,
    /// The pointer's hold the shell last applied ([`App::cursor`]).
    cursor: CursorState,
    /// Window focus and minimized/size gate.
    gate: WindowGate,
    /// Input or window-state change arrived since the last drawn frame; wakes an idle sleep.
    wake_now: bool,
    error: Option<ShellError>,
}

/// A window event that feeds [`Input`]: what [`deliver`] reads off a `WindowEvent`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Raw {
    Key(crate::KeyCode, ElementState),
    Button(crate::MouseButton, ElementState),
    Scroll(f32),
    CursorMoved([f32; 2]),
    CursorLeft,
}

impl Raw {
    /// The input `event` carries, if any.
    fn of(event: &WindowEvent) -> Option<Self> {
        match event {
            WindowEvent::KeyboardInput { event, .. } => match event.physical_key {
                PhysicalKey::Code(code) => Some(Self::Key(code, event.state)),
                PhysicalKey::Unidentified(_) => None,
            },
            WindowEvent::MouseInput { state, button, .. } => Some(Self::Button(*button, *state)),
            WindowEvent::MouseWheel { delta, .. } => Some(Self::Scroll(match delta {
                MouseScrollDelta::LineDelta(_, y) => *y,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
            })),
            WindowEvent::CursorMoved { position, .. } => {
                Some(Self::CursorMoved([position.x as f32, position.y as f32]))
            }
            WindowEvent::CursorLeft { .. } => Some(Self::CursorLeft),
            _ => None,
        }
    }
}

/// Feeds `raw` into `input` unless the app's [`App::window_event`] `consumed` it. Key and
/// mouse-button releases and cursor position updates always reach `input` even when `consumed`
/// is `true`, so a held key or button never sticks and pointer coordinates stay current.
pub(crate) fn deliver(input: &mut Input, raw: Raw, consumed: bool) {
    match raw {
        Raw::Key(code, ElementState::Released) => input.key_up(code),
        Raw::Button(button, ElementState::Released) => input.button_up(button),
        Raw::CursorMoved(pos) => input.set_cursor_pos(Some(pos)),
        Raw::CursorLeft => input.set_cursor_pos(None),
        _ if consumed => {}
        Raw::Key(code, ElementState::Pressed) => input.key_down(code),
        Raw::Button(button, ElementState::Pressed) => input.button_down(button),
        Raw::Scroll(lines) => input.add_scroll(lines),
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "frame pacing: the shell measures the time between frames for the app's dt"
)]
fn now() -> Instant {
    Instant::now()
}

/// Milliseconds from `t` to now.
fn ms_since(t: Instant) -> f64 {
    (now() - t).as_secs_f64() * 1e3
}

impl<A: App> Shell<A> {
    /// Logs `start-up: <what> at <ms> ms` at info, timed from [`ShellConfig::start`].
    fn mark(&self, what: &str) {
        log::info!(
            "start-up: {what} at {:.0} ms",
            (now() - self.started).as_secs_f64() * 1e3
        );
    }

    /// Drops the app, then the window state in the order [`run`] documents; returns the
    /// setup error, if any.
    fn teardown(self) -> Option<ShellError> {
        let Shell {
            app, state, error, ..
        } = self;
        stage("app", || drop(app));
        if let Some(State {
            window,
            surface,
            gpu,
            ..
        }) = state
        {
            let Gpu {
                adapter,
                device,
                queue,
                ..
            } = gpu;
            stage("surface", || drop(surface));
            stage("queue", || drop(queue));
            stage("device", || drop(device));
            stage("adapter", || drop(adapter));
            stage("window", || drop(window));
        }
        error
    }

    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<State, String> {
        let attrs = Window::default_attributes()
            .with_title(self.config.title.clone())
            .with_inner_size(winit::dpi::PhysicalSize::new(
                self.config.size[0],
                self.config.size[1],
            ));
        let window = Arc::new(event_loop.create_window(attrs).map_err(|e| e.to_string())?);
        self.mark("window created");
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
                Box::new(event_loop.owned_display_handle()),
            ));
        self.mark("instance created");
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        self.mark("surface created");
        let named = match self.config.adapter.as_deref() {
            None => None,
            Some(want) => {
                let all: Vec<wgpu::Adapter> =
                    pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()))
                        .into_iter()
                        .filter(|a| a.is_surface_supported(&surface))
                        .collect();
                let names: Vec<String> = all.iter().map(|a| a.get_info().name).collect();
                // Only the adapters that present to the window are listed.
                let i = pick_adapter(&names, want)
                    .map_err(|e| format!("{e} (those that present to the window)"))?;
                Some(all[i].clone())
            }
        };
        let adapter = match named {
            Some(a) => a,
            None => pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: self.config.power_preference,
                compatible_surface: Some(&surface),
                ..Default::default()
            }))
            .map_err(|e| e.to_string())?,
        };
        self.mark("adapter ready");
        let (mut required_features, required_limits) = self.app.device_request(&adapter);
        required_features |= adapter.features() & wgpu::Features::SHADER_F16;
        self.mark("device requested");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features,
            required_limits,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let health = ShellDeviceHealth::register(&device);
        self.mark("device created");

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("the surface does not support this adapter")?;
        let caps = surface.get_capabilities(&adapter);
        if let Some(f) = pick_surface_format(&caps.formats, self.config.prefer_srgb) {
            config.format = f;
        }
        config.color_space = surface_color_space(caps.color_spaces(config.format));
        config.present_mode = self.config.present_mode;
        surface.configure(&device, &config);
        self.mark("surface configured");
        log::info!(
            "surface: format {:?}, colour space {:?}, alpha {:?}; offered formats {:?}, colour spaces {:?}, alpha modes {:?}",
            config.format,
            config.color_space,
            config.alpha_mode,
            caps.formats,
            caps.format_capabilities
                .iter()
                .map(|c| (c.format, c.color_spaces))
                .collect::<Vec<_>>(),
            caps.alpha_modes
        );
        log::info!(
            "present mode: requested {:?}, granted {}, offered {:?}",
            self.config.present_mode,
            granted_present_mode(self.config.present_mode, &caps.present_modes)
                .map_or_else(|| "none".to_owned(), |m| format!("{m:?}")),
            caps.present_modes
        );

        let (cursor, apply) = CursorState::initial(self.config.lock_cursor, &self.app);
        self.cursor = cursor;
        if let Some(mode) = apply {
            grab(&window, mode);
        }

        let info = adapter.get_info();
        log::info!("adapter: {} ({})", info.name, backend_label(info.backend));
        let gpu = Gpu {
            adapter,
            device,
            queue,
            surface_format: config.format,
            surface_color_space: Some(config.color_space),
            size: [config.width, config.height],
        };
        Ok(State {
            window,
            surface,
            config,
            gpu,
            health,
            validation: ValidationEpisode::default(),
        })
    }

    /// The app's [`App::splash`] frame, presented when the app drew one; skipped when the
    /// surface gives no texture.
    fn splash(&mut self, state: &State) {
        let texture = match state.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            _ => return,
        };
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        if !self.app.splash(&state.gpu, &view) {
            return;
        }
        // Skip `pre_present_notify` on the one-shot splash frame so switching workspaces during
        // `App::init` never leaves the first world redraw waiting on a Wayland frame callback.
        state.gpu.queue.present(texture);
        self.presented = true;
        self.mark("first frame presented (the splash)");
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if let Some(reason) = state.health.lost_reason() {
            self.error = Some(ShellError::Setup(format!("device lost: {reason}")));
            event_loop.exit();
            return;
        }
        let live = state.window.inner_size();
        if !self.gate.should_reconfigure([live.width, live.height]) {
            return;
        }
        let ta = now();
        let acquired = state.surface.get_current_texture();
        self.times.acquire_ms += ms_since(ta);
        let texture = match acquired {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                state.validation.on_acquired();
                t
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return,
            wgpu::CurrentSurfaceTexture::Validation => {
                let lost = state.health.lost_reason().is_some();
                let detail = state
                    .health
                    .fault_summary()
                    .unwrap_or_else(|| "surface validation failure".to_owned());
                match state.validation.on_validation(lost) {
                    ValidationAction::LogAndReconfigure => {
                        log::error!(
                            "surface acquire returned Validation ({detail}); reconfiguring once"
                        );
                        let live = state.window.inner_size();
                        if self.gate.should_reconfigure([live.width, live.height]) {
                            state.surface.configure(&state.gpu.device, &state.config);
                        }
                    }
                    ValidationAction::LogAndExit => {
                        log::error!("surface acquire returned Validation ({detail}); exiting");
                        self.error = Some(ShellError::Setup(format!("surface acquire: {detail}")));
                        event_loop.exit();
                    }
                    ValidationAction::ExitQuietly => {
                        self.error = Some(ShellError::Setup(format!(
                            "surface acquire did not recover after Validation ({detail})"
                        )));
                        event_loop.exit();
                    }
                }
                return;
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                let live = state.window.inner_size();
                if self.gate.should_reconfigure([live.width, live.height]) {
                    state.surface.configure(&state.gpu.device, &state.config);
                }
                return;
            }
        };
        let t = now();
        let dt = self.last_frame.map_or(0.0, |last| (t - last).as_secs_f32());
        self.last_frame = Some(t);
        self.wake_now = false;
        self.next_deadline = self.config.pacing.advance_deadline(self.next_deadline, t);
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        if let Some(mode) = self.cursor.sync(&self.app) {
            grab(&state.window, mode);
        }
        self.app.poll(&mut self.input);
        self.app.shell_times(std::mem::take(&mut self.times));
        let flow = self.app.frame(&state.gpu, &self.input, dt, &view);
        self.input.end_frame();
        let tp = now();
        let idle = self.app.idle_redraw_interval();
        if should_request_frame_callback(self.config.pacing, self.gate.is_focused(), idle) {
            state.window.pre_present_notify();
        }
        state.gpu.queue.present(texture);
        self.times.present_ms = ms_since(tp);
        if !self.presented {
            self.presented = true;
            self.mark("first frame presented");
        }
        if flow == Flow::Exit {
            log::info!("teardown: the app asked to exit");
            event_loop.exit();
        }
    }
}

impl<A: App> ApplicationHandler for Shell<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match self.create(event_loop) {
            Ok(state) => {
                self.gate = WindowGate::new(state.gpu.size);
                self.app
                    .set_scale_factor(state.window.scale_factor() as f32);
                self.splash(&state);
                self.app.init(&state.gpu);
                self.mark("app initialised");
                state.window.request_redraw();
                self.state = Some(state);
            }
            Err(e) => {
                self.error = Some(ShellError::Setup(e));
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if !matches!(
            event,
            WindowEvent::RedrawRequested | WindowEvent::CloseRequested
        ) {
            self.wake_now = true;
        }
        let consumed = match self.state.as_ref() {
            Some(state) => {
                let consumed = self.app.window_event(&state.window, &event);
                if let Some(mode) = self.cursor.sync(&self.app) {
                    grab(&state.window, mode);
                }
                consumed
            }
            None => false,
        };
        if let Some(raw) = Raw::of(&event) {
            deliver(&mut self.input, raw, consumed);
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                log::info!("teardown: close requested");
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                let was_minimized = self.gate.is_minimized();
                if self.gate.on_resize([size.width, size.height]) {
                    if let Some(state) = self.state.as_mut() {
                        state.config.width = size.width;
                        state.config.height = size.height;
                        state.surface.configure(&state.gpu.device, &state.config);
                        state.gpu.size = [size.width, size.height];
                        self.app.resized(&state.gpu);
                        if was_minimized {
                            self.next_deadline = None;
                            event_loop.set_control_flow(self.config.pacing.control_flow());
                            state.window.request_redraw();
                        }
                    }
                } else {
                    event_loop.set_control_flow(ControlFlow::Wait);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.app.set_scale_factor(scale_factor as f32);
            }
            WindowEvent::Focused(focused) => {
                if let Some(cursor) = self.gate.on_focus(
                    focused,
                    &mut self.input,
                    self.config.lock_cursor,
                    self.cursor.current(),
                ) && let Some(state) = self.state.as_ref()
                {
                    grab(&state.window, cursor);
                }
            }
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && self.gate.accept_mouse_motion(self.cursor.current())
        {
            self.input.add_mouse_delta(delta.0, delta.1);
            self.wake_now = true;
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        log::info!("teardown: event loop exiting");
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = &self.state else {
            return;
        };
        if self.gate.is_minimized() {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        let plan = plan_redraw_for_focus(
            now(),
            self.last_frame,
            self.next_deadline,
            self.config.pacing,
            self.app.idle_redraw_interval(),
            self.wake_now,
            self.gate.is_focused(),
        );
        match plan {
            RedrawPlan::WaitUntil(at) => event_loop.set_control_flow(ControlFlow::WaitUntil(at)),
            RedrawPlan::RedrawNow(flow) => {
                self.wake_now = false;
                event_loop.set_control_flow(flow);
                state.window.request_redraw();
            }
        }
    }
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod tests;
