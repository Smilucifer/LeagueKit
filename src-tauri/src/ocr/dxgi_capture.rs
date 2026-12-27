//! Hardware-accelerated DXGI Desktop Duplication capture for Windows.
//!
//! Captures tiny screen sub-rects directly from the DWM desktop texture via GPU-to-GPU
//! `CopyResource` + sub-rect `CopySubresourceRegion` into a reusable `D3D11_USAGE_STAGING`
//! texture, avoiding GDI `GetDC(NULL) + BitBlt` full-desktop DWM readback stalls during
//! borderless DirectX gameplay.
//!
//! Any unsupported state (multi-monitor spanning rect, exclusive fullscreen, UAC/sleep,
//! session disconnect, RDP) returns `Err(...)` so the caller seamlessly falls back to GDI.

use super::BgraImage;
use crate::overlay::ScreenRect;

#[cfg(windows)]
mod imp {
    use super::{BgraImage, ScreenRect};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX,
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
        D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
        D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED,
        DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
        DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_INVALID_CALL, DXGI_ERROR_NOT_FOUND,
        DXGI_ERROR_SESSION_DISCONNECTED, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    };

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct DesktopBounds {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    impl DesktopBounds {
        fn contains(&self, r: ScreenRect) -> bool {
            let rx2 = r.x.saturating_add(r.width.max(1));
            let ry2 = r.y.saturating_add(r.height.max(1));
            r.x >= self.left && r.y >= self.top && rx2 <= self.right && ry2 <= self.bottom
        }

        fn width(&self) -> u32 {
            (self.right - self.left).max(1) as u32
        }

        fn height(&self) -> u32 {
            (self.bottom - self.top).max(1) as u32
        }
    }

    struct DxgiSession {
        bounds: DesktopBounds,
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        dupl: IDXGIOutputDuplication,
        /// Persistent GPU copy of the latest acquired desktop frame so `DXGI_ERROR_WAIT_TIMEOUT`
        /// (desktop unchanged) can crop any sub-rect in ~0.05ms with zero BitBlt fallback.
        cached_frame: ID3D11Texture2D,
        has_cached_frame: bool,
        /// Reusable staging texture sized to at least the requested sub-rect.
        staging: Option<(u32, u32, ID3D11Texture2D)>,
    }

    // D3D11 device/context/duplication are protected by an outer Mutex; access is strictly serialized.
    unsafe impl Send for DxgiSession {}

    impl DxgiSession {
        fn create_for_rect(rect: ScreenRect) -> Result<Self, String> {
            unsafe {
                let factory: IDXGIFactory1 =
                    CreateDXGIFactory1().map_err(|e| format!("CreateDXGIFactory1 failed: {e}"))?;

                let mut adapter_idx = 0u32;
                loop {
                    let adapter: IDXGIAdapter1 = match factory.EnumAdapters1(adapter_idx) {
                        Ok(a) => a,
                        Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                        Err(e) => return Err(format!("EnumAdapters1 failed: {e}")),
                    };
                    adapter_idx += 1;

                    let mut output_idx = 0u32;
                    loop {
                        let output = match adapter.EnumOutputs(output_idx) {
                            Ok(o) => o,
                            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                            Err(_) => {
                                output_idx += 1;
                                continue;
                            }
                        };
                        output_idx += 1;

                        let Ok(desc) = output.GetDesc() else {
                            continue;
                        };
                        if !desc.AttachedToDesktop.as_bool() {
                            continue;
                        }
                        // Skip 90/180/270-degree rotated outputs where DesktopCoordinates dimensions
                        // diverge from unrotated DuplicateOutput textures; caller falls back to GDI.
                        if desc.Rotation != DXGI_MODE_ROTATION_IDENTITY
                            && desc.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED
                        {
                            continue;
                        }
                        let bounds = DesktopBounds {
                            left: desc.DesktopCoordinates.left,
                            top: desc.DesktopCoordinates.top,
                            right: desc.DesktopCoordinates.right,
                            bottom: desc.DesktopCoordinates.bottom,
                        };
                        if !bounds.contains(rect) {
                            continue;
                        }

                        let output1: IDXGIOutput1 = output
                            .cast()
                            .map_err(|e| format!("cast IDXGIOutput1 failed: {e}"))?;

                        let mut device: Option<ID3D11Device> = None;
                        let mut context: Option<ID3D11DeviceContext> = None;
                        D3D11CreateDevice(
                            &adapter,
                            D3D_DRIVER_TYPE_UNKNOWN,
                            windows::Win32::Foundation::HMODULE::default(),
                            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                            None,
                            D3D11_SDK_VERSION,
                            Some(&mut device),
                            None,
                            Some(&mut context),
                        )
                        .map_err(|e| format!("D3D11CreateDevice failed: {e}"))?;

                        let device = device.ok_or_else(|| "D3D11Device null".to_string())?;
                        let context =
                            context.ok_or_else(|| "D3D11DeviceContext null".to_string())?;

                        let dupl = output1
                            .DuplicateOutput(&device)
                            .map_err(|e| format!("DuplicateOutput failed: {e}"))?;

                        let tex_desc = D3D11_TEXTURE2D_DESC {
                            Width: bounds.width(),
                            Height: bounds.height(),
                            MipLevels: 1,
                            ArraySize: 1,
                            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            SampleDesc: DXGI_SAMPLE_DESC {
                                Count: 1,
                                Quality: 0,
                            },
                            Usage: D3D11_USAGE_DEFAULT,
                            BindFlags: 0,
                            CPUAccessFlags: 0,
                            MiscFlags: 0,
                        };
                        let mut cached_frame: Option<ID3D11Texture2D> = None;
                        device
                            .CreateTexture2D(&tex_desc, None, Some(&mut cached_frame))
                            .map_err(|e| format!("CreateTexture2D(cached) failed: {e}"))?;
                        let cached_frame =
                            cached_frame.ok_or_else(|| "cached_frame null".to_string())?;

                        return Ok(Self {
                            bounds,
                            device,
                            context,
                            dupl,
                            cached_frame,
                            has_cached_frame: false,
                            staging: None,
                        });
                    }
                }
                Err("No single DXGI output contains target rect".to_string())
            }
        }

        fn ensure_staging(&mut self, w: u32, h: u32) -> Result<ID3D11Texture2D, String> {
            let (prev_w, prev_h) = match self.staging {
                Some((sw, sh, ref tex)) if sw >= w && sh >= h => return Ok(tex.clone()),
                Some((sw, sh, _)) => (sw, sh),
                None => (0, 0),
            };
            // Grow monotonically across width & height so alternating wide title-strip captures
            // and taller icon/bonus captures never thrash D3D11 staging allocations.
            let alloc_w = w.max(prev_w).max(64);
            let alloc_h = h.max(prev_h).max(64);
            let desc = D3D11_TEXTURE2D_DESC {
                Width: alloc_w,
                Height: alloc_h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut staging: Option<ID3D11Texture2D> = None;
            unsafe {
                self.device
                    .CreateTexture2D(&desc, None, Some(&mut staging))
                    .map_err(|e| format!("CreateTexture2D(staging) failed: {e}"))?;
            }
            let staging = staging.ok_or_else(|| "staging texture null".to_string())?;
            self.staging = Some((alloc_w, alloc_h, staging.clone()));
            Ok(staging)
        }

        /// Acquire the latest desktop frame (if any) into `cached_frame`, then read back ONLY `rect`.
        /// Returns `Err((needs_reset, msg))`.
        fn capture_subrect(&mut self, rect: ScreenRect) -> Result<BgraImage, (bool, String)> {
            if !self.bounds.contains(rect) {
                return Err((true, "rect moved outside duplicated output".to_string()));
            }
            unsafe {
                // Drain up to 6 queued desktop frames so we always read the freshest desktop image.
                // On a freshly created duplication session (`!has_cached_frame`), the first packet is
                // often a pointer/metadata-only frame (`LastPresentTime == 0`); allow up to 3 brief
                // VSync waits (16ms each) until the first real desktop frame arrives instead of
                // timing out immediately at 0ms and falling back to a full-desktop GDI BitBlt stall.
                let mut initial_waits = 0u32;
                for _ in 0..6u32 {
                    let timeout_ms = if !self.has_cached_frame && initial_waits < 3 {
                        initial_waits += 1;
                        16
                    } else {
                        0
                    };
                    let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
                    let mut desktop_res = None;
                    match self
                        .dupl
                        .AcquireNextFrame(timeout_ms, &mut frame_info, &mut desktop_res)
                    {
                        Ok(()) => {
                            let copy_res = if frame_info.LastPresentTime != 0 {
                                if let Some(res) = desktop_res.take() {
                                    match res.cast::<ID3D11Texture2D>() {
                                        Ok(src_tex) => {
                                            let mut src_desc = D3D11_TEXTURE2D_DESC::default();
                                            src_tex.GetDesc(&mut src_desc);
                                            if src_desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
                                                || src_desc.Width != self.bounds.width()
                                                || src_desc.Height != self.bounds.height()
                                            {
                                                // D3D11 CopyResource is a silent no-op on format/dimension mismatch
                                                // (e.g. HDR/10-bit surface or mode switch); force GDI fallback instead
                                                // of returning all-black zero pixels.
                                                Err((
                                                    true,
                                                    format!(
                                                        "DXGI desktop texture mismatch ({:?} {}x{} vs BGRA8 {}x{})",
                                                        src_desc.Format,
                                                        src_desc.Width,
                                                        src_desc.Height,
                                                        self.bounds.width(),
                                                        self.bounds.height()
                                                    ),
                                                ))
                                            } else {
                                                self.context.CopyResource(&self.cached_frame, &src_tex);
                                                self.has_cached_frame = true;
                                                Ok(())
                                            }
                                        }
                                        Err(e) => {
                                            Err((false, format!("cast ID3D11Texture2D failed: {e}")))
                                        }
                                    }
                                } else {
                                    Err((false, "AcquireNextFrame returned empty resource".to_string()))
                                }
                            } else {
                                // Pointer-only / metadata frame with no new desktop image; drop resource and continue draining
                                drop(desktop_res);
                                Ok(())
                            };
                            if let Err(e) = self.dupl.ReleaseFrame() {
                                if e.code() == DXGI_ERROR_ACCESS_LOST
                                    || e.code() == DXGI_ERROR_SESSION_DISCONNECTED
                                    || e.code() == DXGI_ERROR_INVALID_CALL
                                {
                                    return Err((true, format!("DXGI ReleaseFrame access lost: {e}")));
                                }
                            }
                            copy_res?;
                        }
                        Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                            if self.has_cached_frame || initial_waits >= 3 {
                                break;
                            }
                            continue;
                        }
                        Err(e)
                            if e.code() == DXGI_ERROR_ACCESS_LOST
                                || e.code() == DXGI_ERROR_SESSION_DISCONNECTED
                                || e.code() == DXGI_ERROR_INVALID_CALL =>
                        {
                            return Err((true, format!("DXGI access lost: {e}")));
                        }
                        Err(e) => {
                            return Err((true, format!("AcquireNextFrame failed: {e}")));
                        }
                    }
                }
                if !self.has_cached_frame {
                    return Err((
                        false,
                        "DXGI initial frame has no desktop present yet".to_string(),
                    ));
                }

                let rel_x = (rect.x - self.bounds.left).max(0) as u32;
                let rel_y = (rect.y - self.bounds.top).max(0) as u32;
                let w = rect.width.max(1) as u32;
                let h = rect.height.max(1) as u32;

                let staging = self
                    .ensure_staging(w, h)
                    .map_err(|msg| (true, msg))?;

                let src_box = D3D11_BOX {
                    left: rel_x,
                    top: rel_y,
                    front: 0,
                    right: rel_x + w,
                    bottom: rel_y + h,
                    back: 1,
                };
                self.context.CopySubresourceRegion(
                    &staging,
                    0,
                    0,
                    0,
                    0,
                    &self.cached_frame,
                    0,
                    Some(&src_box),
                );

                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.context
                    .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .map_err(|e| (true, format!("D3D11 Map(staging) failed: {e}")))?;

                let wu = w as usize;
                let hu = h as usize;
                let row_bytes = wu * 4;
                let pitch = mapped.RowPitch as usize;
                if mapped.pData.is_null() || pitch < row_bytes {
                    self.context.Unmap(&staging, 0);
                    return Err((
                        true,
                        format!("D3D11 Map(staging) returned invalid pitch ({pitch} < {row_bytes})"),
                    ));
                }

                let mut out = vec![0u8; row_bytes * hu];
                let src_base = mapped.pData as *const u8;
                for row in 0..hu {
                    let src_slice =
                        std::slice::from_raw_parts(src_base.add(row * pitch), row_bytes);
                    let dst_start = row * row_bytes;
                    out[dst_start..dst_start + row_bytes].copy_from_slice(src_slice);
                }
                self.context.Unmap(&staging, 0);

                Ok(BgraImage {
                    width: wu,
                    height: hu,
                    data: out,
                })
            }
        }
    }

    static DXGI_STATE: OnceLock<Mutex<Option<DxgiSession>>> = OnceLock::new();
    static DXGI_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static DXGI_BACKOFF_UNTIL: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();

    pub fn has_active_session() -> bool {
        DXGI_ACTIVE.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn release_session() {
        if !DXGI_ACTIVE.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        if let Some(mutex) = DXGI_STATE.get() {
            if let Ok(mut guard) = mutex.lock() {
                *guard = None;
                DXGI_ACTIVE.store(false, std::sync::atomic::Ordering::Release);
            }
        }
    }

    fn is_in_backoff() -> bool {
        DXGI_BACKOFF_UNTIL
            .get_or_init(|| Mutex::new(None))
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|until| Instant::now() < until)
    }

    fn enter_backoff(dur: Duration) {
        if let Ok(mut g) = DXGI_BACKOFF_UNTIL.get_or_init(|| Mutex::new(None)).lock() {
            *g = Some(Instant::now() + dur);
        }
    }

    pub fn capture_rect(rect: ScreenRect) -> Result<BgraImage, String> {
        if is_in_backoff() {
            return Err("DXGI temporarily backed off to GDI".to_string());
        }
        let mutex = DXGI_STATE.get_or_init(|| Mutex::new(None));
        let mut guard = mutex
            .lock()
            .map_err(|_| "DXGI state mutex poisoned".to_string())?;

        // Fast path: reuse existing duplication session if it covers `rect`
        if let Some(session) = guard.as_mut() {
            match session.capture_subrect(rect) {
                Ok(img) => return Ok(img),
                Err((false, msg)) => return Err(msg),
                Err((true, msg)) => {
                    *guard = None;
                    DXGI_ACTIVE.store(false, std::sync::atomic::Ordering::Release);
                    if msg.contains("texture mismatch") {
                        enter_backoff(Duration::from_secs(15));
                        return Err(msg);
                    }
                }
            }
        }

        // Initialize or recreate session once
        let mut session = match DxgiSession::create_for_rect(rect) {
            Ok(s) => s,
            Err(msg) => {
                enter_backoff(Duration::from_secs(8));
                return Err(msg);
            }
        };
        match session.capture_subrect(rect) {
            Ok(img) => {
                *guard = Some(session);
                DXGI_ACTIVE.store(true, std::sync::atomic::Ordering::Release);
                Ok(img)
            }
            Err((false, msg)) => {
                // Keep freshly created session for subsequent calls even if initial vsync timed out
                *guard = Some(session);
                DXGI_ACTIVE.store(true, std::sync::atomic::Ordering::Release);
                Err(msg)
            }
            Err((true, msg)) => {
                let dur = if msg.contains("texture mismatch") {
                    Duration::from_secs(15)
                } else {
                    Duration::from_secs(10)
                };
                enter_backoff(dur);
                Err(msg)
            }
        }
    }
}

#[cfg(windows)]
pub fn capture_rect(rect: ScreenRect) -> Result<BgraImage, String> {
    imp::capture_rect(rect)
}

#[cfg(windows)]
pub fn has_active_session() -> bool {
    imp::has_active_session()
}

#[cfg(windows)]
pub fn release_session() {
    imp::release_session();
}

#[cfg(not(windows))]
pub fn capture_rect(_rect: ScreenRect) -> Result<BgraImage, String> {
    Err("DXGI Desktop Duplication 仅支持 Windows 平台".to_string())
}

#[cfg(not(windows))]
pub fn has_active_session() -> bool {
    false
}

#[cfg(not(windows))]
pub fn release_session() {}
