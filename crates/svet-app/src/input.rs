//! Per-frame input state: keys held, keys and buttons pressed since the last frame, relative
//! mouse motion and scroll, and a gamepad's analog axes and buttons. The shell feeds the keys
//! and mouse from `winit` events and clears the per-frame parts after each frame; the axes and
//! pad buttons name no gamepad library, and an app feeds them from its own in
//! [`App::poll`](crate::App::poll) (ADR-0019). Tests drive all of it through the same methods.

use std::collections::HashSet;

pub use winit::event::MouseButton;
pub use winit::keyboard::KeyCode;

/// A gamepad's analog axes. Sticks read `[-1, 1]` with x positive right and y positive up
/// (forward on the move stick); triggers read `[0, 1]`, 1 fully pulled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    /// The move stick's x, positive right.
    MoveX,
    /// The move stick's y, positive up (forward).
    MoveY,
    /// The look stick's x, positive right.
    LookX,
    /// The look stick's y, positive up.
    LookY,
    /// The left trigger, `[0, 1]`.
    TriggerL,
    /// The right trigger, `[0, 1]`.
    TriggerR,
}

impl Axis {
    /// Every axis, in declaration order.
    pub const ALL: [Axis; 6] = [
        Axis::MoveX,
        Axis::MoveY,
        Axis::LookX,
        Axis::LookY,
        Axis::TriggerL,
        Axis::TriggerR,
    ];
}

/// A gamepad's digital buttons, by position: `South` is the bottom face button (Cross on a
/// DualSense, A on an Xbox pad), `L3`/`R3` the stick clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PadButton {
    /// The bottom face button.
    South,
    /// The right face button.
    East,
    /// The left face button.
    West,
    /// The top face button.
    North,
    /// The left shoulder button.
    L1,
    /// The right shoulder button.
    R1,
    /// The left stick click.
    L3,
    /// The right stick click.
    R3,
    /// The d-pad's up.
    DpadUp,
    /// The d-pad's down.
    DpadDown,
    /// The d-pad's left.
    DpadLeft,
    /// The d-pad's right.
    DpadRight,
    /// The right centre button (Options on a DualSense, Menu on an Xbox pad).
    Start,
    /// The left centre button (Create on a DualSense, View on an Xbox pad).
    Select,
}

impl PadButton {
    /// Every button, in declaration order.
    pub const ALL: [PadButton; 14] = [
        PadButton::South,
        PadButton::East,
        PadButton::West,
        PadButton::North,
        PadButton::L1,
        PadButton::R1,
        PadButton::L3,
        PadButton::R3,
        PadButton::DpadUp,
        PadButton::DpadDown,
        PadButton::DpadLeft,
        PadButton::DpadRight,
        PadButton::Start,
        PadButton::Select,
    ];

    fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// The input one frame sees; see the module docs.
#[derive(Debug, Default)]
pub struct Input {
    held: HashSet<KeyCode>,
    buttons_held: HashSet<MouseButton>,
    pressed: Vec<KeyCode>,
    clicked: Vec<MouseButton>,
    mouse_delta: [f64; 2],
    /// Physical window pixel coordinates of the pointer (`CursorMoved`), `None` before the
    /// first move or after `CursorLeft` (Plan 0198 Phase 1). Persists across frames.
    cursor_pos: Option<[f32; 2]>,
    scroll: f32,
    /// Indexed by `Axis as usize`; persists across frames like a held key.
    axes: [f32; 6],
    /// Bit sets over `PadButton::bit`.
    pad_held: u16,
    pad_pressed: u16,
}

impl Input {
    /// `key` is down now.
    pub fn held(&self, key: KeyCode) -> bool {
        self.held.contains(&key)
    }

    /// `key` went down since the last frame (key repeat does not count).
    pub fn pressed(&self, key: KeyCode) -> bool {
        self.pressed.contains(&key)
    }

    /// `button` went down since the last frame.
    pub fn clicked(&self, button: MouseButton) -> bool {
        self.clicked.contains(&button)
    }

    /// `button` is down now.
    pub fn button_held(&self, button: MouseButton) -> bool {
        self.buttons_held.contains(&button)
    }

    /// Relative mouse motion since the last frame, in device units (x right, y down).
    pub fn mouse_delta(&self) -> [f64; 2] {
        self.mouse_delta
    }

    /// Physical window pixel coordinates of the pointer (`x` right, `y` down), or `None` when
    /// the cursor is outside the window or has not moved yet. Persists across [`end_frame`](Self::end_frame).
    pub fn cursor_pos(&self) -> Option<[f32; 2]> {
        self.cursor_pos
    }

    /// Updates the pointer's physical window pixel position (`None` on `CursorLeft`).
    pub fn set_cursor_pos(&mut self, pos: Option<[f32; 2]>) {
        self.cursor_pos = pos;
    }

    /// Scroll since the last frame, in lines; positive away from the user.
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// The axis's last value: `[-1, 1]` for a stick, `[0, 1]` for a trigger, 0 until set.
    /// It persists across frames until the next [`set_axis`](Self::set_axis).
    pub fn axis(&self, axis: Axis) -> f32 {
        self.axes[axis as usize]
    }

    /// `button` is down now.
    pub fn pad_held(&self, button: PadButton) -> bool {
        self.pad_held & button.bit() != 0
    }

    /// `button` went down since the last frame.
    pub fn pad_pressed(&self, button: PadButton) -> bool {
        self.pad_pressed & button.bit() != 0
    }

    /// Sets the axis, clamped to its range (`[-1, 1]`, or `[0, 1]` for a trigger); NaN reads
    /// as 0.
    pub fn set_axis(&mut self, axis: Axis, value: f32) {
        let lo = match axis {
            Axis::TriggerL | Axis::TriggerR => 0.0,
            _ => -1.0,
        };
        self.axes[axis as usize] = if value.is_nan() {
            0.0
        } else {
            value.clamp(lo, 1.0)
        };
    }

    /// `button` went down; a button already held does not press again.
    pub fn pad_down(&mut self, button: PadButton) {
        if !self.pad_held(button) {
            self.pad_held |= button.bit();
            self.pad_pressed |= button.bit();
        }
    }

    /// `button` went up.
    pub fn pad_up(&mut self, button: PadButton) {
        self.pad_held &= !button.bit();
    }

    /// Zeroes every axis and releases every pad button, for when the pad goes away.
    pub fn release_pad(&mut self) {
        self.axes = [0.0; 6];
        self.pad_held = 0;
    }

    /// `key` went down; a key already held does not press again.
    pub fn key_down(&mut self, key: KeyCode) {
        if self.held.insert(key) {
            self.pressed.push(key);
        }
    }

    /// `key` went up.
    pub fn key_up(&mut self, key: KeyCode) {
        self.held.remove(&key);
    }

    /// `button` went down this frame.
    pub fn button_down(&mut self, button: MouseButton) {
        self.buttons_held.insert(button);
        self.clicked.push(button);
    }

    /// `button` went up.
    pub fn button_up(&mut self, button: MouseButton) {
        self.buttons_held.remove(&button);
    }

    /// Adds relative mouse motion, in device units (x right, y down).
    pub fn add_mouse_delta(&mut self, dx: f64, dy: f64) {
        self.mouse_delta[0] += dx;
        self.mouse_delta[1] += dy;
    }

    /// Adds scroll, in lines; positive away from the user.
    pub fn add_scroll(&mut self, lines: f32) {
        self.scroll += lines;
    }

    /// Releases every held key and mouse button, for when the window loses focus and release
    /// events stop. The pad's state is the app's to keep, since its events do not depend on focus.
    pub fn release_all(&mut self) {
        self.held.clear();
        self.buttons_held.clear();
    }

    /// Clears what happened during the frame; held keys and pad buttons stay held and the
    /// axes keep their values.
    pub fn end_frame(&mut self) {
        self.pressed.clear();
        self.pad_pressed = 0;
        self.clicked.clear();
        self.mouse_delta = [0.0; 2];
        self.scroll = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_lasts_one_frame_and_a_hold_until_release() {
        let mut i = Input::default();
        i.key_down(KeyCode::KeyW);
        assert!(i.pressed(KeyCode::KeyW) && i.held(KeyCode::KeyW));
        i.end_frame();
        i.key_down(KeyCode::KeyW); // key repeat
        assert!(!i.pressed(KeyCode::KeyW) && i.held(KeyCode::KeyW));
        i.key_up(KeyCode::KeyW);
        assert!(!i.held(KeyCode::KeyW));
    }

    #[test]
    fn motion_scroll_and_clicks_accumulate_within_a_frame_only() {
        let mut i = Input::default();
        i.add_mouse_delta(3.0, -1.0);
        i.add_mouse_delta(2.0, 4.0);
        i.add_scroll(1.0);
        i.add_scroll(1.0);
        i.button_down(MouseButton::Left);
        assert_eq!(i.mouse_delta(), [5.0, 3.0]);
        assert_eq!(i.scroll(), 2.0);
        assert!(i.clicked(MouseButton::Left) && !i.clicked(MouseButton::Right));
        i.end_frame();
        assert_eq!(i.mouse_delta(), [0.0, 0.0]);
        assert_eq!(i.scroll(), 0.0);
        assert!(!i.clicked(MouseButton::Left));
    }

    #[test]
    fn axes_persist_across_frames_and_pad_presses_last_one() {
        let mut i = Input::default();
        i.set_axis(Axis::MoveY, 0.5);
        i.set_axis(Axis::LookX, -3.0);
        i.set_axis(Axis::TriggerR, -0.5);
        i.pad_down(PadButton::South);
        assert_eq!(i.axis(Axis::MoveY), 0.5);
        assert_eq!(i.axis(Axis::LookX), -1.0, "clamped to the stick's range");
        assert_eq!(
            i.axis(Axis::TriggerR),
            0.0,
            "clamped to the trigger's range"
        );
        assert_eq!(i.axis(Axis::MoveX), 0.0);
        assert!(i.pad_pressed(PadButton::South) && i.pad_held(PadButton::South));
        assert!(!i.pad_held(PadButton::East));
        i.end_frame();
        assert_eq!(i.axis(Axis::MoveY), 0.5);
        assert!(!i.pad_pressed(PadButton::South) && i.pad_held(PadButton::South));
        i.pad_down(PadButton::South);
        assert!(
            !i.pad_pressed(PadButton::South),
            "a held button does not press again"
        );
        i.pad_up(PadButton::South);
        assert!(!i.pad_held(PadButton::South));
        i.release_all();
        assert_eq!(i.axis(Axis::MoveY), 0.5, "focus loss leaves the pad alone");
        i.pad_down(PadButton::R3);
        i.release_pad();
        assert_eq!(i.axis(Axis::MoveY), 0.0);
        assert!(!i.pad_held(PadButton::R3));
    }

    #[test]
    fn cursor_pos_persists_across_frames_and_clears_on_none() {
        let mut i = Input::default();
        assert_eq!(i.cursor_pos(), None);
        i.set_cursor_pos(Some([320.5, 180.25]));
        assert_eq!(i.cursor_pos(), Some([320.5, 180.25]));
        assert_eq!(i.mouse_delta(), [0.0, 0.0]);
        i.end_frame();
        assert_eq!(
            i.cursor_pos(),
            Some([320.5, 180.25]),
            "cursor_pos persists across end_frame"
        );
        i.set_cursor_pos(None);
        assert_eq!(i.cursor_pos(), None);
    }

    #[test]
    fn every_pad_button_has_its_own_bit() {
        let mut i = Input::default();
        for (k, b) in PadButton::ALL.into_iter().enumerate() {
            i.pad_down(b);
            assert_eq!(i.pad_held.count_ones() as usize, k + 1, "{b:?}");
        }
    }
}
