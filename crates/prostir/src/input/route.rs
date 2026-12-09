//! The input route: how a headset's input reaches the input thread.

/// The most of the wheel one `MouseScroll` turns, each way: 50 notches.
pub(crate) const SCROLL_MOST: i32 = 50 * prostir_proto::input::SCROLL_NOTCH;

/// The PC's button for the headset's.
pub(crate) fn mouse_button(b: prostir_proto::input::Button) -> crate::platform::MouseButton {
    use crate::platform::MouseButton;
    use prostir_proto::input::Button;
    match b {
        Button::Left => MouseButton::Left,
        Button::Right => MouseButton::Right,
        Button::Middle => MouseButton::Middle,
        Button::Back => MouseButton::Back,
        Button::Forward => MouseButton::Forward,
    }
}

pub(crate) fn touch_phase(p: prostir_proto::input::TouchPhase) -> crate::platform::TouchPhase {
    use crate::platform::TouchPhase;
    use prostir_proto::input::TouchPhase as Wire;
    match p {
        Wire::Down => TouchPhase::Down,
        Wire::Move => TouchPhase::Move,
        Wire::Up => TouchPhase::Up,
        Wire::Cancel => TouchPhase::Cancel,
    }
}
