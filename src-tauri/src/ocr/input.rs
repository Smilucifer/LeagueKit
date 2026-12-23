use crate::overlay::ScreenRect;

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

/// Detect left mouse clicks on an augment card body or confirm button (supports both 3-card & 4-card layouts).
/// Returns `(slot_idx, is_realtime_down)` only when the Riot game window is foreground:
/// - `is_realtime_down == true` (`0x8000`): cursor position is sampled live during the press, safe to attribute picked slot.
/// - `is_realtime_down == false` (`0x0001` latch only): click happened during OCR inference; safe to accelerate overlay dismissal,
///   but caller should avoid blindly attributing moved cursor position to `picked_augments`.
#[cfg(windows)]
pub fn detect_card_body_click_detail(game_rect: ScreenRect, card_count: usize) -> Option<(usize, bool)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let state = unsafe { GetAsyncKeyState(VK_LBUTTON as i32) as u16 };
    if (state & 0x8001) == 0 {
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
    let safe = game_rect.centered_16_9_safe_box();
    if safe.width <= 0 || safe.height <= 0 {
        return None;
    }
    let nx = (pt.x - safe.x) as f64 / (safe.width as f64);
    let ny = (pt.y - safe.y) as f64 / (safe.height as f64);
    if !(0.20..=0.80).contains(&ny) {
        return None;
    }
    map_nx_to_card_slot(nx, card_count).map(|slot| (slot, is_realtime_down))
}

#[cfg(not(windows))]
pub fn detect_card_body_click_detail(_game_rect: ScreenRect, _card_count: usize) -> Option<(usize, bool)> {
    None
}

pub fn detect_card_body_click_n(game_rect: ScreenRect, card_count: usize) -> Option<usize> {
    detect_card_body_click_detail(game_rect, card_count).map(|(slot, _)| slot)
}

pub fn detect_card_body_click(game_rect: ScreenRect) -> Option<usize> {
    detect_card_body_click_n(game_rect, 3)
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
    if !(0.22..=0.84).contains(&ny) {
        return None;
    }
    map_nx_to_card_slot(nx, card_count)
}

#[cfg(not(windows))]
pub fn detect_cursor_card_slot_n(_game_rect: ScreenRect, _card_count: usize) -> Option<usize> {
    None
}

pub fn detect_cursor_card_slot(game_rect: ScreenRect) -> Option<usize> {
    detect_cursor_card_slot_n(game_rect, 3)
}
