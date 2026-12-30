use crate::overlay::ScreenRect;

/// Authoritative vertical band of the augment card selection body inside the centered 16:9 safe box.
/// Strictly excludes the bottom Reroll button strip (`ny > 0.73`).
pub const AUGMENT_CARD_BODY_Y_MIN: f64 = 0.20;
pub const AUGMENT_CARD_BODY_Y_MAX: f64 = 0.73;
const REROLL_BUTTON_Y_MAX: f64 = 0.86;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardClickEvent {
    /// A reroll invalidates this slot before a later pick can be attributed.
    Reroll { slot: usize },
    /// Left click observed inside a concrete augment card body slot (`0.20..=0.73`).
    OnSlot { slot: usize, is_realtime_down: bool },
    /// Latched (`0x0001`) edge click observed after cursor already flicked outside the card body
    /// (and NOT inside the bottom Reroll button strip). Safe to pair with a recent hover slot.
    FlickedAway,
}

/// Read-only check for whether the Tab scoreboard key is currently held down.
#[cfg(windows)]
pub fn is_scoreboard_tab_held() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_TAB};
    unsafe { (GetAsyncKeyState(VK_TAB as i32) as u16 & 0x8000) != 0 }
}

#[cfg(not(windows))]
pub fn is_scoreboard_tab_held() -> bool {
    false
}

fn map_nx_to_card_slot(nx: f64, card_count: usize) -> Option<usize> {
    if card_count == 4 {
        if (0.12..0.31).contains(&nx) {
            Some(0)
        } else if (0.31..0.50).contains(&nx) {
            Some(1)
        } else if (0.50..0.69).contains(&nx) {
            Some(2)
        } else if (0.69..=0.88).contains(&nx) {
            Some(3)
        } else {
            None
        }
    } else if (0.18..0.40).contains(&nx) {
        Some(0)
    } else if (0.40..0.60).contains(&nx) {
        Some(1)
    } else if (0.60..=0.82).contains(&nx) {
        Some(2)
    } else {
        None
    }
}

pub fn classify_card_click_point(
    game_rect: ScreenRect,
    card_count: usize,
    px: i32,
    py: i32,
    is_realtime_down: bool,
) -> Option<CardClickEvent> {
    let safe = game_rect.centered_16_9_safe_box();
    if safe.width <= 0 || safe.height <= 0 {
        return None;
    }
    let nx = (px - safe.x) as f64 / (safe.width as f64);
    let ny = (py - safe.y) as f64 / (safe.height as f64);
    if (AUGMENT_CARD_BODY_Y_MIN..=AUGMENT_CARD_BODY_Y_MAX).contains(&ny) {
        if let Some(slot) = map_nx_to_card_slot(nx, card_count) {
            return Some(CardClickEvent::OnSlot {
                slot,
                is_realtime_down,
            });
        }
    }
    // Exclude the bottom Reroll button strip right below the cards so clicking Reroll is never
    // misclassified as a card-pick flick.
    if ny > AUGMENT_CARD_BODY_Y_MAX && ny <= REROLL_BUTTON_Y_MAX {
        if let Some(slot) = map_nx_to_card_slot(nx, card_count) {
            return Some(CardClickEvent::Reroll { slot });
        }
    }
    if !is_realtime_down {
        return Some(CardClickEvent::FlickedAway);
    }
    None
}

/// Read-only check for whether the left mouse button is currently pressed inside one of the
/// 3 or 4 augment card selection zones (excluding the bottom Reroll button strip at ny > 0.73).
/// Clear any stale Win32 `VK_LBUTTON` edge-latch bit before starting a new augment watch session.
#[cfg(windows)]
pub fn reset_mouse_click_latch() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    unsafe {
        let _ = GetAsyncKeyState(VK_LBUTTON as i32);
    }
}

#[cfg(not(windows))]
pub fn reset_mouse_click_latch() {}

#[cfg(windows)]
pub fn is_riot_game_foreground() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return false;
        }
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len <= 0 {
            return false;
        }
        String::from_utf16_lossy(&buf[..len as usize]) == "RiotWindowClass"
    }
}

#[cfg(not(windows))]
pub fn is_riot_game_foreground() -> bool {
    false
}

/// A continuous drag from the reroll strip onto a card (or vice versa)
/// is one press. Also accept a new edge between polls, including a complete
/// click that started and ended while the inference worker was running.
#[cfg(any(windows, test))]
fn new_press(held: &mut bool, state: u16) -> bool {
    let was_down = std::mem::replace(held, state & 0x8000 != 0);
    state & 1 != 0 || (*held && !was_down)
}

pub fn detect_card_click_event(game_rect: ScreenRect, card_count: usize) -> Option<CardClickEvent> {
    poll_card_press(game_rect, card_count, &mut false)
}

#[cfg(windows)]
pub(crate) fn poll_card_press(
    game_rect: ScreenRect,
    card_count: usize,
    held: &mut bool,
) -> Option<CardClickEvent> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let state = unsafe { GetAsyncKeyState(VK_LBUTTON as i32) as u16 };
    if !new_press(held, state) {
        return None;
    }
    if !is_riot_game_foreground() {
        return None;
    }
    let is_realtime_down = (state & 0x8000) != 0;
    let mut pt = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        return None;
    }
    classify_card_click_point(game_rect, card_count, pt.x, pt.y, is_realtime_down)
}

#[cfg(not(windows))]
pub(crate) fn poll_card_press(
    _game_rect: ScreenRect,
    _card_count: usize,
    _held: &mut bool,
) -> Option<CardClickEvent> {
    None
}

pub fn detect_card_body_click_detail(
    game_rect: ScreenRect,
    card_count: usize,
) -> Option<(usize, bool)> {
    match detect_card_click_event(game_rect, card_count) {
        Some(CardClickEvent::OnSlot {
            slot,
            is_realtime_down,
        }) => Some((slot, is_realtime_down)),
        _ => None,
    }
}

/// Read-only Win32 cursor position mapped to augment card column inside the centered 16:9 safe box.
#[cfg(windows)]
pub fn detect_cursor_card_slot_n(game_rect: ScreenRect, card_count: usize) -> Option<usize> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut pt = POINT { x: 0, y: 0 };
    let ok = unsafe { GetCursorPos(&mut pt) };
    if ok == 0 {
        return None;
    }
    let safe = game_rect.centered_16_9_safe_box();
    if safe.width <= 0 || safe.height <= 0 {
        return None;
    }
    let nx = (pt.x - safe.x) as f64 / (safe.width as f64);
    let ny = (pt.y - safe.y) as f64 / (safe.height as f64);
    if !(AUGMENT_CARD_BODY_Y_MIN..=AUGMENT_CARD_BODY_Y_MAX).contains(&ny) {
        return None;
    }
    map_nx_to_card_slot(nx, card_count)
}

#[cfg(not(windows))]
pub fn detect_cursor_card_slot_n(_game_rect: ScreenRect, _card_count: usize) -> Option<usize> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_is_one_press_but_a_second_edge_survives_a_busy_scan() {
        let mut held = false;
        assert!(new_press(&mut held, 0x8001));
        assert!(!new_press(&mut held, 0x8000));
        assert!(new_press(&mut held, 0x8001));
        assert!(!new_press(&mut held, 0));
        assert!(new_press(&mut held, 1));
        assert!(new_press(&mut held, 0x8000));
    }

    #[test]
    fn card_click_excludes_reroll_strip_and_detects_flick_away() {
        let rect = ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        // Center card body click (nx=0.50, ny=0.50)
        assert_eq!(
            classify_card_click_point(rect, 3, 960, 540, true),
            Some(CardClickEvent::OnSlot {
                slot: 1,
                is_realtime_down: true
            })
        );
        // Reroll events must never be reported as a pick, including latched clicks.
        for down in [true, false] {
            assert_eq!(
                classify_card_click_point(rect, 3, 960, 842, down),
                Some(CardClickEvent::Reroll { slot: 1 })
            );
            assert_eq!(
                classify_card_click_point(rect, 4, 1440, 842, down),
                Some(CardClickEvent::Reroll { slot: 3 })
            );
        }
        // Fast flick to bottom-right / outside card strip with latched click (0x0001)
        assert_eq!(
            classify_card_click_point(rect, 3, 1800, 950, false),
            Some(CardClickEvent::FlickedAway)
        );
        // Realtime click outside cards is ignored
        assert_eq!(classify_card_click_point(rect, 3, 1800, 950, true), None);
    }
}
