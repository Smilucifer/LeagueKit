//! Hardware DXGI Desktop Duplication / Win32 GDI screen capture and background thread priority guard.

use super::dxgi_capture;
use super::geometry::{augment_crop_rects, augment_crop_rects_4};
use super::preprocess::{compute_strip_sample_hash, crop_bgra_subimage, BgraImage};
use crate::overlay::ScreenRect;

/// Capture BOTH 3-choice and 4-choice augment title crops in a SINGLE GPU/GDI capture
/// (both layouts share the exact same 44px horizontal strip at y=418..462/1080),
/// returning `(raw_3, raw_4)` so signatures are computed strictly over inner card pixels
/// (excluding the 40.5% live 3D game background gaps outside the 3 cards).
pub(super) fn capture_augment_title_strip(
    game_rect: ScreenRect,
) -> Result<(Vec<BgraImage>, Vec<BgraImage>), String> {
    let crops_3 = augment_crop_rects(game_rect);
    let crops_4 = augment_crop_rects_4(game_rect);
    let mut all = Vec::with_capacity(7);
    all.extend_from_slice(&crops_3);
    all.extend_from_slice(&crops_4);
    let (mut imgs, _) = capture_bgra_rects_batched_with_sig(&all)?;
    let raw_4 = imgs.split_off(3);
    Ok((imgs, raw_4))
}

/// Capture raw 1x BGRA pixels via hardware DXGI Desktop Duplication (zero DWM readback stalls),
/// automatically falling back to Win32 GDI `BitBlt` on unsupported states (multi-monitor span, UAC, RDP).
#[cfg(windows)]
pub(super) fn capture_bgra_rect_raw(rect: ScreenRect) -> Result<BgraImage, String> {
    if let Ok(img) = dxgi_capture::capture_rect(rect) {
        return Ok(img);
    }
    capture_bgra_rect_raw_gdi(rect)
}

/// Fallback Win32 GDI `BitBlt` capture (zero temp files, zero memory reading).
#[cfg(windows)]
fn capture_bgra_rect_raw_gdi(rect: ScreenRect) -> Result<BgraImage, String> {
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
    };

    let w = rect.width.max(1);
    let h = rect.height.max(1);

    unsafe {
        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return Err("GetDC(0) 失败".to_string());
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err("CreateCompatibleDC 失败".to_string());
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // top-down DIB
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(
            mem_dc,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            std::ptr::null_mut(),
            0,
        );
        if hbm.is_null() || bits_ptr.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err("CreateDIBSection 失败".to_string());
        }

        let old_obj = SelectObject(mem_dc, hbm as _);
        let blt_ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, rect.x, rect.y, SRCCOPY);
        let byte_len = (w as usize) * (h as usize) * 4;
        let mut src = vec![0u8; byte_len];
        if blt_ok != 0 {
            std::ptr::copy_nonoverlapping(bits_ptr as *const u8, src.as_mut_ptr(), byte_len);
        }

        SelectObject(mem_dc, old_obj);
        DeleteObject(hbm as _);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);

        if blt_ok == 0 {
            return Err("BitBlt 截屏失败".to_string());
        }

        Ok(BgraImage {
            width: w as usize,
            height: h as usize,
            data: src,
        })
    }
}

#[cfg(not(windows))]
pub(super) fn capture_bgra_rect_raw(_rect: ScreenRect) -> Result<BgraImage, String> {
    Err("GDI 截屏仅支持 Windows 平台".to_string())
}

/// Temporarily lower the current worker thread priority to `BELOW_NORMAL` **without** enabling
/// Windows 11 EcoQoS, so short interactive OCR bursts never preempt the LoL game thread while
/// still being eligible for full-clock P-Core execution on hybrid CPUs (e.g. i7-12700K).
#[cfg(windows)]
pub struct OcrThreadPriorityGuard {
    prev_priority: i32,
    changed: bool,
}

#[cfg(windows)]
impl OcrThreadPriorityGuard {
    pub fn enter() -> Self {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, SetThreadInformation, SetThreadPriority,
            ThreadPowerThrottling, THREAD_POWER_THROTTLING_CURRENT_VERSION,
            THREAD_POWER_THROTTLING_STATE, THREAD_PRIORITY_BELOW_NORMAL,
        };
        const THREAD_PRIORITY_ERROR_RETURN: i32 = i32::MAX;
        unsafe {
            let thread = GetCurrentThread();
            let prev = GetThreadPriority(thread);
            let changed =
                if prev != THREAD_PRIORITY_ERROR_RETURN && prev > THREAD_PRIORITY_BELOW_NORMAL {
                    SetThreadPriority(thread, THREAD_PRIORITY_BELOW_NORMAL) != 0
                } else {
                    false
                };
            let state = THREAD_POWER_THROTTLING_STATE {
                Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: 0,
                StateMask: 0,
            };
            let _ = SetThreadInformation(
                thread,
                ThreadPowerThrottling,
                (&state as *const THREAD_POWER_THROTTLING_STATE).cast(),
                std::mem::size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
            );
            Self {
                prev_priority: prev,
                changed,
            }
        }
    }
}

#[cfg(windows)]
impl Drop for OcrThreadPriorityGuard {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
        if self.changed {
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), self.prev_priority);
            }
        }
    }
}

#[cfg(not(windows))]
pub struct OcrThreadPriorityGuard;
#[cfg(not(windows))]
impl OcrThreadPriorityGuard {
    pub fn enter() -> Self {
        Self
    }
}

/// Temporarily lower the current worker thread priority to `BELOW_NORMAL` AND enable Windows 11
/// EcoQoS (`THREAD_POWER_THROTTLING_EXECUTION_SPEED`) so background OCR / ONNX / SQLite work is
/// scheduled onto E-Cores (on hybrid CPUs like i7-12700K) and never preempts the LoL game thread.
#[cfg(windows)]
pub struct BgThreadPriorityGuard {
    prev_priority: i32,
    changed: bool,
    eco_qos_set: bool,
}

#[cfg(windows)]
impl BgThreadPriorityGuard {
    pub fn enter() -> Self {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, SetThreadInformation, SetThreadPriority,
            ThreadPowerThrottling, THREAD_POWER_THROTTLING_CURRENT_VERSION,
            THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE,
            THREAD_PRIORITY_BELOW_NORMAL,
        };
        const THREAD_PRIORITY_ERROR_RETURN: i32 = i32::MAX;
        unsafe {
            let thread = GetCurrentThread();
            let prev = GetThreadPriority(thread);
            let changed = if prev != THREAD_PRIORITY_ERROR_RETURN && prev > THREAD_PRIORITY_BELOW_NORMAL {
                SetThreadPriority(thread, THREAD_PRIORITY_BELOW_NORMAL) != 0
            } else {
                false
            };
            let state = THREAD_POWER_THROTTLING_STATE {
                Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            };
            let eco_qos_set = SetThreadInformation(
                thread,
                ThreadPowerThrottling,
                (&state as *const THREAD_POWER_THROTTLING_STATE).cast(),
                std::mem::size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
            ) != 0;
            Self {
                prev_priority: prev,
                changed,
                eco_qos_set,
            }
        }
    }
}

#[cfg(windows)]
impl Drop for BgThreadPriorityGuard {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadInformation, SetThreadPriority, ThreadPowerThrottling,
            THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_STATE,
        };
        unsafe {
            let thread = GetCurrentThread();
            if self.eco_qos_set {
                let state = THREAD_POWER_THROTTLING_STATE {
                    Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
                    ControlMask: 0,
                    StateMask: 0,
                };
                let _ = SetThreadInformation(
                    thread,
                    ThreadPowerThrottling,
                    (&state as *const THREAD_POWER_THROTTLING_STATE).cast(),
                    std::mem::size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
                );
            }
            if self.changed {
                let _ = SetThreadPriority(thread, self.prev_priority);
            }
        }
    }
}

#[cfg(not(windows))]
pub struct BgThreadPriorityGuard;
#[cfg(not(windows))]
impl BgThreadPriorityGuard {
    pub fn enter() -> Self {
        Self
    }
}

/// For independent crops, limit the amount of unused space read back for sparse layouts.
pub(super) fn capture_bgra_rects_batched_with_sig(rects: &[ScreenRect]) -> Result<(Vec<BgraImage>, u64), String> {
    capture_rects(rects, false, capture_bgra_rect_raw)
}

/// Titles and their corresponding bodies must come from the same desktop frame,
/// even if a single missing body makes the union unusually sparse.
pub(super) fn capture_bgra_rects_same_frame(rects: &[ScreenRect]) -> Result<Vec<BgraImage>, String> {
    capture_rects(rects, true, capture_bgra_rect_raw).map(|(imgs, _)| imgs)
}

fn capture_rects(
    rects: &[ScreenRect],
    same_frame: bool,
    mut capture: impl FnMut(ScreenRect) -> Result<BgraImage, String>,
) -> Result<(Vec<BgraImage>, u64), String> {
    if rects.is_empty() {
        return Ok((Vec::new(), 1));
    }
    if rects.len() == 1 {
        let img = capture(rects[0])?;
        let sig = compute_strip_sample_hash(&img);
        return Ok((vec![img], sig));
    }
    let min_x = rects.iter().map(|r| r.x).min().unwrap_or(0);
    let min_y = rects.iter().map(|r| r.y).min().unwrap_or(0);
    let max_x = rects.iter().map(|r| r.x + r.width.max(1)).max().unwrap_or(min_x + 1);
    let max_y = rects.iter().map(|r| r.y + r.height.max(1)).max().unwrap_or(min_y + 1);
    let union_w = (max_x - min_x).max(1);
    let union_h = (max_y - min_y).max(1);
    let sum_area: i64 = rects
        .iter()
        .map(|r| (r.width.max(1) as i64) * (r.height.max(1) as i64))
        .sum();
    let union_area = (union_w as i64) * (union_h as i64);

    // Horizontal card strips have union_area <= ~2.5x sum_area -> single BitBlt wins decisively
    if same_frame || union_area <= sum_area.saturating_mul(4) {
        let union_rect = ScreenRect {
            x: min_x,
            y: min_y,
            width: union_w,
            height: union_h,
        };
        let strip = capture(union_rect)?;
        let sig = compute_strip_sample_hash(&strip);
        let subs = rects
            .iter()
            .map(|r| {
                crop_bgra_subimage(
                    &strip,
                    (r.x - min_x).max(0) as usize,
                    (r.y - min_y).max(0) as usize,
                    r.width.max(1) as usize,
                    r.height.max(1) as usize,
                )
            })
            .collect();
        return Ok((subs, sig));
    }

    let mut imgs = Vec::with_capacity(rects.len());
    let mut combined_sig: u64 = 0xcbf29ce484222325;
    for &r in rects {
        let img = capture(r)?;
        combined_sig ^= compute_strip_sample_hash(&img);
        combined_sig = combined_sig.wrapping_mul(0x100000001b3);
        imgs.push(img);
    }
    Ok((imgs, if combined_sig == 0 { 1 } else { combined_sig }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::geometry::augment_bonus_crop_rects;

    #[test]
    fn sparse_four_card_titles_and_one_body_use_a_single_frame() {
        for (width, height) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160), (3440, 1440)] {
            let rect = ScreenRect { x: -40, y: 10, width, height };
            let mut regions = augment_crop_rects_4(rect).to_vec();
            regions.push(augment_bonus_crop_rects(rect, 4)[1]);
            let mut captures = 0;
            let (imgs, _) = capture_rects(&regions, true, |r| {
                captures += 1;
                let (width, height) = (r.width as usize, r.height as usize);
                Ok(BgraImage { width, height, data: vec![captures; width * height * 4] })
            }).unwrap();
            assert_eq!(captures, 1);
            assert_eq!(imgs.len(), regions.len());
            for (img, region) in imgs.iter().zip(&regions) {
                assert_eq!((img.width, img.height), (region.width as usize, region.height as usize));
                assert!(img.data.iter().all(|&v| v == 1));
            }
        }
    }
}
