use std::time::Duration;

use super::*;

/// Consumed presses and scroll stay out of `Input`, while key and mouse-button releases always
/// reach `Input` even when consumed so overlays cannot leave held keys or buttons stuck.
#[test]
fn consumed_presses_stay_out_while_releases_always_reach_input() {
    let press = Raw::Key(crate::KeyCode::KeyW, ElementState::Pressed);
    let release = Raw::Key(crate::KeyCode::KeyW, ElementState::Released);
    let mut input = Input::default();
    deliver(&mut input, press, true);
    assert!(!input.held(crate::KeyCode::KeyW));
    assert!(!input.pressed(crate::KeyCode::KeyW));
    deliver(&mut input, press, false);
    assert!(input.held(crate::KeyCode::KeyW));
    assert!(input.pressed(crate::KeyCode::KeyW));
    deliver(&mut input, release, true);
    assert!(
        !input.held(crate::KeyCode::KeyW),
        "consumed key release must clear held key"
    );

    let mut input = Input::default();
    let btn_down = Raw::Button(crate::MouseButton::Left, ElementState::Pressed);
    let btn_up = Raw::Button(crate::MouseButton::Left, ElementState::Released);
    deliver(&mut input, btn_down, true);
    deliver(&mut input, Raw::Scroll(2.0), true);
    assert!(!input.clicked(crate::MouseButton::Left));
    assert!(!input.button_held(crate::MouseButton::Left));
    assert_eq!(input.scroll(), 0.0);
    deliver(&mut input, btn_down, false);
    deliver(&mut input, Raw::Scroll(2.0), false);
    assert!(input.clicked(crate::MouseButton::Left));
    assert!(input.button_held(crate::MouseButton::Left));
    assert_eq!(input.scroll(), 2.0);
    deliver(&mut input, btn_up, true);
    assert!(
        !input.button_held(crate::MouseButton::Left),
        "consumed mouse button release must clear held button"
    );
}

/// Plan 0198 Phase 1: `CursorMoved` and `CursorLeft` update `Input::cursor_pos()` cleanly
/// (even if an overlay consumes the window event) and never add `mouse_delta` under
/// `Cursor::Free`.
#[test]
fn cursor_moved_and_left_update_cursor_pos_without_mouse_delta_under_free_cursor() {
    let gate = WindowGate::new([1280, 720]);
    assert!(
        !gate.accept_mouse_motion(Cursor::Free),
        "raw DeviceEvent::MouseMotion stays out of Input under Cursor::Free"
    );
    let mut input = Input::default();
    assert_eq!(input.cursor_pos(), None);
    deliver(&mut input, Raw::CursorMoved([412.0, 298.5]), false);
    assert_eq!(input.cursor_pos(), Some([412.0, 298.5]));
    assert_eq!(input.mouse_delta(), [0.0, 0.0]);
    deliver(&mut input, Raw::CursorMoved([500.0, 310.0]), true);
    assert_eq!(input.cursor_pos(), Some([500.0, 310.0]));
    assert_eq!(input.mouse_delta(), [0.0, 0.0]);
    input.end_frame();
    assert_eq!(input.cursor_pos(), Some([500.0, 310.0]));
    deliver(&mut input, Raw::CursorLeft, false);
    assert_eq!(input.cursor_pos(), None);
    assert_eq!(input.mouse_delta(), [0.0, 0.0]);
}

/// Losing focus releases held input and ignores raw mouse motion until focus returns, at which
/// point cursor grab is re-requested when `lock_cursor` and `Cursor::Grabbed` are active.
#[test]
fn focus_loss_blocks_mouse_motion_and_focus_gain_reapplies_grab() {
    let mut gate = WindowGate::new([1280, 720]);
    let mut input = Input::default();
    input.key_down(crate::KeyCode::KeyW);
    input.button_down(crate::MouseButton::Left);
    assert!(gate.accept_mouse_motion(Cursor::Grabbed));
    assert!(!gate.accept_mouse_motion(Cursor::Free));

    assert_eq!(
        gate.on_focus(false, &mut input, true, Cursor::Grabbed),
        None
    );
    assert!(!input.held(crate::KeyCode::KeyW));
    assert!(!input.button_held(crate::MouseButton::Left));
    assert!(!gate.accept_mouse_motion(Cursor::Grabbed));

    assert_eq!(
        gate.on_focus(true, &mut input, true, Cursor::Free),
        None,
        "free cursor does not grab on focus gain"
    );
    assert!(!gate.accept_mouse_motion(Cursor::Free));
    assert!(gate.accept_mouse_motion(Cursor::Grabbed));

    assert_eq!(
        gate.on_focus(false, &mut input, true, Cursor::Grabbed),
        None
    );
    assert_eq!(
        gate.on_focus(true, &mut input, true, Cursor::Grabbed),
        Some(Cursor::Grabbed),
        "focus gain re-applies grab after Alt-Tab"
    );
    assert_eq!(
        gate.on_focus(true, &mut input, false, Cursor::Grabbed),
        None,
        "unlocked cursor config does not grab on focus gain"
    );
}

/// Zero-sized / minimized windows skip swapchain reconfigures on Outdated/Lost without spinning
/// and resume cleanly once resized back to non-zero dimensions.
#[test]
fn minimized_window_skips_reconfigure_until_restored() {
    let mut gate = WindowGate::new([1280, 720]);
    assert!(!gate.is_minimized());
    assert!(gate.should_reconfigure([1280, 720]));

    assert!(!gate.on_resize([0, 0]));
    assert!(gate.is_minimized());
    assert!(!gate.should_reconfigure([0, 0]));
    assert!(!gate.should_reconfigure([1280, 720]));

    assert!(gate.on_resize([1280, 720]));
    assert!(!gate.is_minimized());
    assert!(gate.should_reconfigure([1280, 720]));
    assert!(
        !gate.should_reconfigure([0, 720]),
        "live zero width during Outdated/Lost skips reconfigure and marks minimized"
    );
    assert!(gate.is_minimized());
}

/// `Pacing::Cap { hz: 60 }` advances deadlines in 1/60 s phase steps without cumulative
/// post-frame wake-up drift, and skips ahead cleanly without catch-up bursts after a stall.
#[test]
fn a_60_hz_cap_advances_in_phase_without_cumulative_drift() {
    let pacing = Pacing::Cap { hz: 60 };
    let period = Duration::from_nanos(1_000_000_000 / 60);
    let t0 = now();
    let mut deadline = pacing.advance_deadline(None, t0);
    assert_eq!(deadline, Some(t0 + period));

    // 60 frames each waking 2 ms late after their target deadline must stay phase-locked to
    // t0 + (k + 1) * period instead of drifting by +120 ms.
    for k in 1..=60u32 {
        let prev = deadline.unwrap();
        let wake = prev + Duration::from_millis(2);
        deadline = pacing.advance_deadline(Some(prev), wake);
        assert_eq!(
            deadline,
            Some(t0 + period * (k + 1)),
            "frame {k} drifted off phase"
        );
    }

    // A 100 ms stall skips missed frames cleanly to the next phase-aligned future deadline.
    let prev = deadline.unwrap();
    let after_stall = prev + Duration::from_millis(100);
    let resumed = pacing.advance_deadline(Some(prev), after_stall).unwrap();
    assert!(resumed > after_stall);
    assert!(resumed - after_stall <= period);

    assert_eq!(Pacing::Unthrottled.advance_deadline(None, t0), None);
    assert_eq!(Pacing::Compositor.advance_deadline(None, t0), None);
}

#[test]
fn the_default_config_presents_unthrottled_without_vsync() {
    let c = ShellConfig::default();
    assert_eq!(c.present_mode, wgpu::PresentMode::AutoNoVsync);
    assert_eq!(c.power_preference, wgpu::PowerPreference::HighPerformance);
    assert!(!c.prefer_srgb);
    assert_eq!(c.pacing, Pacing::Unthrottled);
}

/// `--adapter`'s pick on a fixture list: a substring in any case, the short names
/// `SVET_TEST_ADAPTER` takes (`rtx`, `radeon`, `fallback`, `lavapipe`), the first match
/// winning; a name nothing matches is refused with words naming it and every adapter.
#[test]
fn an_adapter_that_matches_nothing_is_refused() {
    let names = [
        "NVIDIA GeForce RTX 3080 Laptop GPU",
        "AMD Radeon Graphics (RADV RENOIR)",
        "llvmpipe (LLVM 19.1.7, 256 bits)",
        "AMD Radeon Graphics (RADV RENOIR) copy",
    ]
    .map(str::to_owned);
    assert_eq!(pick_adapter(&names, "Radeon"), Ok(1));
    assert_eq!(pick_adapter(&names, "radeon"), Ok(1));
    assert_eq!(pick_adapter(&names, "RADV"), Ok(1));
    assert_eq!(pick_adapter(&names, "rtx"), Ok(0));
    assert_eq!(pick_adapter(&names, "NVIDIA"), Ok(0));
    assert_eq!(pick_adapter(&names, "llvmpipe"), Ok(2));
    assert_eq!(pick_adapter(&names, "lavapipe"), Ok(2));
    assert_eq!(pick_adapter(&names, "Fallback"), Ok(2));
    let warp = ["Microsoft Basic Render Driver".to_owned()];
    assert_eq!(pick_adapter(&warp, "fallback"), Ok(0));
    assert!(pick_adapter(&warp, "lavapipe").is_err());
    let refused = pick_adapter(&names, "Intel").unwrap_err();
    assert!(refused.contains("\"Intel\""), "{refused}");
    for n in &names {
        assert!(refused.contains(n.as_str()), "{refused}");
    }
    assert!(pick_adapter(&[], "rtx").is_err());
}

#[test]
fn a_60_hz_cap_waits_16_666_us_after_the_last_frame_start() {
    let start = now();
    let next = Pacing::Cap { hz: 60 }.next_deadline(start);
    assert_eq!(next, Some(start + Duration::from_micros(16_666)));
    assert_eq!(Pacing::Unthrottled.next_deadline(start), None);
    assert_eq!(Pacing::Compositor.next_deadline(start), None);
}

/// `free` requests no frame callback; `compositor`, the shell's earlier behaviour, does,
/// and so does a cap. The words round-trip; anything else is refused.
#[test]
fn free_pacing_requests_no_frame_callback() {
    assert!(!Pacing::Unthrottled.frame_callback());
    assert!(Pacing::Compositor.frame_callback());
    assert!(Pacing::Cap { hz: 60 }.frame_callback());
    assert_eq!(Pacing::from_word("free"), Some(Pacing::Unthrottled));
    assert_eq!(Pacing::from_word("compositor"), Some(Pacing::Compositor));
    assert_eq!(Pacing::from_word("vsync"), None);
    assert_eq!(Pacing::from_word("Free"), None);
    for p in [Pacing::Unthrottled, Pacing::Compositor] {
        assert_eq!(Pacing::from_word(p.word()), Some(p));
    }
    assert_eq!(Pacing::Cap { hz: 60 }.word(), "cap");
}

/// The granted mode follows wgpu-core's fallback: no vsync prefers `Immediate`, then
/// `Mailbox`, then `Fifo`; vsync prefers `FifoRelaxed`, then `Fifo`; a concrete mode is
/// granted only when offered.
#[test]
fn the_granted_present_mode_follows_wgpu_s_fallback() {
    use wgpu::PresentMode as P;
    let all = [P::Fifo, P::FifoRelaxed, P::Immediate, P::Mailbox];
    assert_eq!(
        granted_present_mode(P::AutoNoVsync, &all),
        Some(P::Immediate)
    );
    assert_eq!(
        granted_present_mode(P::AutoNoVsync, &[P::Fifo, P::Mailbox]),
        Some(P::Mailbox)
    );
    assert_eq!(
        granted_present_mode(P::AutoNoVsync, &[P::Fifo]),
        Some(P::Fifo)
    );
    assert_eq!(
        granted_present_mode(P::AutoVsync, &all),
        Some(P::FifoRelaxed)
    );
    assert_eq!(
        granted_present_mode(P::AutoVsync, &[P::Fifo]),
        Some(P::Fifo)
    );
    assert_eq!(granted_present_mode(P::Mailbox, &[P::Fifo]), None);
    assert_eq!(granted_present_mode(P::Fifo, &[P::Fifo]), Some(P::Fifo));
}

/// An 8-bit UNORM format of the preferred encoding wins wherever it is offered, ahead of
/// a 10-bit or a half-float format listed first; without one, the other encoding's 8-bit
/// pair, then a fixed-point format, and a float format only when nothing else is offered.
#[test]
fn the_surface_format_prefers_8_bit_unorm_of_the_preferred_encoding() {
    use wgpu::TextureFormat as F;
    let windows_like = [
        F::Rgba16Float,
        F::Rgb10a2Unorm,
        F::Bgra8UnormSrgb,
        F::Bgra8Unorm,
    ];
    assert_eq!(
        pick_surface_format(&windows_like, false),
        Some(F::Bgra8Unorm)
    );
    assert_eq!(
        pick_surface_format(&windows_like, true),
        Some(F::Bgra8UnormSrgb)
    );
    let linux_like = [F::Bgra8UnormSrgb, F::Bgra8Unorm, F::Rgba8Unorm];
    assert_eq!(pick_surface_format(&linux_like, false), Some(F::Bgra8Unorm));
    assert_eq!(
        pick_surface_format(&[F::Rgba8Unorm], false),
        Some(F::Rgba8Unorm)
    );
    assert_eq!(
        pick_surface_format(&[F::Rgba16Float, F::Rgba8UnormSrgb], false),
        Some(F::Rgba8UnormSrgb)
    );
    assert_eq!(
        pick_surface_format(&[F::Rgba16Float, F::Rgb10a2Unorm], false),
        Some(F::Rgb10a2Unorm)
    );
    assert_eq!(
        pick_surface_format(&[F::Rgba16Float, F::Rgb10a2Unorm], true),
        Some(F::Rgb10a2Unorm)
    );
    assert_eq!(
        pick_surface_format(&[F::Rgba16Float], false),
        Some(F::Rgba16Float)
    );
    assert_eq!(pick_surface_format(&[], false), None);
}

/// `Srgb` is asked for whenever the format offers it; otherwise the backend picks.
#[test]
fn the_color_space_is_srgb_when_offered() {
    use wgpu::SurfaceColorSpaces as S;
    assert_eq!(
        surface_color_space(S::SRGB | S::EXTENDED_SRGB_LINEAR),
        wgpu::SurfaceColorSpace::Srgb
    );
    assert_eq!(
        surface_color_space(S::EXTENDED_SRGB_LINEAR),
        wgpu::SurfaceColorSpace::Auto
    );
    assert_eq!(
        surface_color_space(S::empty()),
        wgpu::SurfaceColorSpace::Auto
    );
}

/// Idle redraw throttling sleeps via `WaitUntil(last_frame + interval)`, fires a 1 Hz heartbeat
/// once the interval elapses, wakes immediately on input (`wake_now`), and returns to continuous
/// pacing when `idle_interval` is `None`.
#[test]
fn idle_redraw_plan_sleeps_until_heartbeat_and_wakes_on_input() {
    let t0 = now();
    let hz1 = Duration::from_secs(1);

    // First frame before any `last_frame` redraws immediately.
    assert_eq!(
        plan_redraw(t0, None, None, Pacing::Compositor, Some(hz1), false),
        RedrawPlan::RedrawNow(ControlFlow::Wait)
    );
    // Mid-interval with no input sleeps until `t0 + 1s`.
    assert_eq!(
        plan_redraw(
            t0 + Duration::from_millis(200),
            Some(t0),
            None,
            Pacing::Compositor,
            Some(hz1),
            false
        ),
        RedrawPlan::WaitUntil(t0 + hz1)
    );
    // Input (`wake_now = true`) wakes immediately and restores the pacing's control flow.
    assert_eq!(
        plan_redraw(
            t0 + Duration::from_millis(200),
            Some(t0),
            None,
            Pacing::Compositor,
            Some(hz1),
            true
        ),
        RedrawPlan::RedrawNow(ControlFlow::Poll)
    );
    // Heartbeat fires once `t0 + 1s` is reached.
    assert_eq!(
        plan_redraw(
            t0 + hz1,
            Some(t0),
            None,
            Pacing::Compositor,
            Some(hz1),
            false
        ),
        RedrawPlan::RedrawNow(ControlFlow::Wait)
    );
    // Active app (`idle_interval = None`) follows normal pacing and cap deadlines.
    let cap_at = t0 + Duration::from_millis(16);
    assert_eq!(
        plan_redraw(
            t0 + Duration::from_millis(5),
            Some(t0),
            Some(cap_at),
            Pacing::Cap { hz: 60 },
            None,
            false
        ),
        RedrawPlan::WaitUntil(cap_at)
    );
    assert_eq!(
        plan_redraw(
            t0 + Duration::from_millis(20),
            Some(t0),
            Some(cap_at),
            Pacing::Cap { hz: 60 },
            None,
            false
        ),
        RedrawPlan::RedrawNow(ControlFlow::Wait)
    );
}

/// Plan 0220 Phase 2: `CurrentSurfaceTexture::Validation` logs once per episode, attempts one
/// reconfigure when the device is alive, resets if the next acquire recovers, and exits quietly
/// (no duplicate log spin) if `Validation` persists or immediately if the device is already lost.
#[test]
fn surface_validation_episode_logs_once_and_recovers_or_exits_without_spin() {
    let mut ep = ValidationEpisode::default();
    assert_eq!(ep.on_validation(false), ValidationAction::LogAndReconfigure);
    // If reconfigure recovered and the next acquire succeeded, a later episode logs once again.
    ep.on_acquired();
    assert_eq!(ep.on_validation(false), ValidationAction::LogAndReconfigure);
    // Consecutive Validation without recovery exits quietly without logging a second time.
    assert_eq!(ep.on_validation(false), ValidationAction::ExitQuietly);

    let mut lost_ep = ValidationEpisode::default();
    assert_eq!(lost_ep.on_validation(true), ValidationAction::LogAndExit);
    assert_eq!(lost_ep.on_validation(true), ValidationAction::ExitQuietly);
}
