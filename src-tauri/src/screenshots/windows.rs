//! One-shot game-window capture via `Windows.Graphics.Capture` and D3D11.
//!
//! Uses single-window capture by default, with a foreground-verified monitor
//! fallback for Exclusive Fullscreen DirectX/OpenGL games whose swapchain
//! bypasses DWM window composition. No process-memory API is used, and all COM
//! objects stay on the calling capture thread and release before `RoUninitialize`.
#![allow(unsafe_code)]

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{CloseHandle, FILETIME, HMODULE, HWND, LPARAM, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
                D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
                ID3D11Texture2D,
            },
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
            Gdi::{
                GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow,
            },
        },
        System::{
            Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
            WinRT::{
                Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
                Graphics::Capture::IGraphicsCaptureItemInterop,
                RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
            },
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GetDesktopWindow, GetForegroundWindow, GetShellWindow,
            GetWindowDisplayAffinity, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
            IsIconic, IsWindow, IsWindowVisible,
        },
    },
    core::{BOOL, Interface},
};

use super::{Captured, ScreenshotError};

/// Physical position and size of the tracked game's top-level window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameWindowGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// True when the game window currently owns OS foreground focus.
    pub foreground: bool,
}

/// Resolve the tracked PID's visible top-level window rectangle for the overlay.
///
/// Selecting the same target metadata-only path as capture means the overlay
/// never chases a helper window or trusts a caption.
#[must_use]
pub fn game_window_geometry(pid: u32) -> Option<GameWindowGeometry> {
    let target = pick_target(pid).ok()?;
    let hwnd = HWND(target.handle as *mut _);
    unsafe {
        let mut rect = RECT::default();
        // Use visible frame bounds, excluding invisible resize margins.
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            u32::try_from(size_of::<RECT>()).ok()?,
        )
        .is_err()
        {
            GetWindowRect(hwnd, &raw mut rect).ok()?;
        }
        let width = u32::try_from(rect.right - rect.left).ok()?;
        let height = u32::try_from(rect.bottom - rect.top).ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        Some(GameWindowGeometry {
            x: rect.left,
            y: rect.top,
            width,
            height,
            foreground: GetForegroundWindow() == hwnd,
        })
    }
}

const MAX_PIXELS: u64 = 16_777_216;
const ONCE_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(1500);
const MIN_UNTITLED_AREA: i64 = 200 * 200;

/// Capture the top-level window owned by `pid`, falling back to foreground-verified
/// monitor capture for Exclusive Fullscreen games when window capture times out or
/// yields a blank frame.
///
/// # Errors
/// `WindowUnavailable` when the process has no capturable window (closed,
/// minimised, or replaced), `Protected` when the window excludes capture,
/// `Timeout` when no frame arrives, and `Unsupported` on missing WGC.
pub fn capture_game_window(pid: u32) -> Result<Captured, ScreenshotError> {
    let target = pick_target(pid)?;
    let hwnd = HWND(target.handle as *mut _);
    let window_attempt = capture_once(target.clone(), CaptureMode::Window);
    match window_attempt {
        Ok(pixels) if !is_blank(&pixels.rgba) => Ok(Captured {
            width: pixels.width,
            height: pixels.height,
            rgba: pixels.rgba,
            source: "windows_window",
        }),
        Err(ScreenshotError::Protected) => Err(ScreenshotError::Protected),
        other => {
            // Exclusive Fullscreen (DX9/DX11/OpenGL) often bypasses DWM window composition,
            // causing CreateForWindow to time out or return a solid black frame. Fall back
            // to monitor capture only when the game window itself owns the full monitor.
            if let Some(monitor) = is_fullscreen_foreground(hwnd)
                && let Ok(pixels) = capture_once(target, CaptureMode::Monitor(monitor))
                && !is_blank(&pixels.rgba)
            {
                return Ok(Captured {
                    width: pixels.width,
                    height: pixels.height,
                    rgba: pixels.rgba,
                    source: "windows_fullscreen",
                });
            }
            match other {
                Ok(pixels) => Ok(Captured {
                    width: pixels.width,
                    height: pixels.height,
                    rgba: pixels.rgba,
                    source: "windows_window",
                }),
                Err(err) => Err(err),
            }
        }
    }
}

/// Capture strictly the selected game's top-level window without falling back to
/// monitor capture, used by Auto Mode so unrelated windows are never captured.
pub fn capture_game_window_only(pid: u32) -> Result<Captured, ScreenshotError> {
    let target = pick_target(pid)?;
    let pixels = capture_once(target, CaptureMode::Window)?;
    Ok(Captured {
        width: pixels.width,
        height: pixels.height,
        rgba: pixels.rgba,
        source: "windows_window",
    })
}

/// Poll the tracked game's window for Auto Mode using a persistent WGC session
/// on a dedicated worker thread, reusing the last frame when no new frame was
/// presented and falling back to foreground-verified monitor capture only when
/// the window frame is blank or unavailable in exclusive fullscreen.
pub fn poll_game_window_auto(pid: u32) -> Result<Captured, ScreenshotError> {
    auto_worker::poll(pid)
}

/// Release any persistent Auto Mode WGC capture session immediately so the
/// capture border closes when Auto Mode is paused, stopped, or unfocused.
pub fn stop_game_window_auto() {
    auto_worker::stop();
}

fn capture_once(target: Target, mode: CaptureMode) -> Result<Pixels, ScreenshotError> {
    let mut capture = Capture::start(target, mode)?;
    let deadline = std::time::Instant::now() + ONCE_TIMEOUT;
    loop {
        match capture.next()? {
            Some(pixels) => return Ok(pixels),
            None if std::time::Instant::now() >= deadline => return Err(ScreenshotError::Timeout),
            None => std::thread::sleep(std::time::Duration::from_millis(16)),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum CaptureMode {
    Window,
    Monitor(HMONITOR),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    handle: usize,
    pid: u32,
    created: u64,
    title: String,
    area: i64,
}

impl Target {
    fn inspect(handle: usize) -> Result<Self, ScreenshotError> {
        let hwnd = HWND(handle as *mut _);
        // OS metadata only. Process creation time prevents PID reuse.
        unsafe {
            if hwnd == GetDesktopWindow()
                || hwnd == GetShellWindow()
                || !IsWindow(Some(hwnd)).as_bool()
                || !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
            {
                return Err(ScreenshotError::WindowUnavailable);
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                .map_err(|_| ScreenshotError::WindowUnavailable)?;
            let (mut created, mut exit, mut kernel, mut user) = (
                FILETIME::default(),
                FILETIME::default(),
                FILETIME::default(),
                FILETIME::default(),
            );
            let times = GetProcessTimes(
                process,
                &raw mut created,
                &raw mut exit,
                &raw mut kernel,
                &raw mut user,
            );
            let _ = CloseHandle(process);
            times.map_err(|_| ScreenshotError::WindowUnavailable)?;
            let mut affinity = 0;
            // Inaccessible affinity is not permission to capture.
            GetWindowDisplayAffinity(hwnd, &raw mut affinity)
                .map_err(|_| ScreenshotError::WindowUnavailable)?;
            if affinity != 0 {
                return Err(ScreenshotError::Protected);
            }
            let mut rect = RECT::default();
            let area = if GetWindowRect(hwnd, &raw mut rect).is_ok() {
                let w = i64::from((rect.right - rect.left).max(0));
                let h = i64::from((rect.bottom - rect.top).max(0));
                w.saturating_mul(h)
            } else {
                0
            };
            let mut title = [0u16; 512];
            let len = GetWindowTextW(hwnd, &mut title);
            Ok(Self {
                handle,
                pid,
                created: (u64::from(created.dwHighDateTime) << 32)
                    | u64::from(created.dwLowDateTime),
                title: String::from_utf16_lossy(&title[..usize::try_from(len).unwrap_or(0)]),
                area,
            })
        }
    }

    fn validate(&self) -> Result<(), ScreenshotError> {
        let actual = Self::inspect(self.handle)?;
        if actual.pid != self.pid || actual.created != self.created {
            return Err(ScreenshotError::WindowUnavailable);
        }
        Ok(())
    }
}

/// Prefer the foreground window if it belongs to `pid`; otherwise select the largest
/// visible window owned by `pid` so fullscreen/borderless windows win over tiny helpers.
fn pick_target(pid: u32) -> Result<Target, ScreenshotError> {
    let fg = unsafe { GetForegroundWindow() };
    if !fg.is_invalid()
        && let Ok(target) = Target::inspect(fg.0 as usize)
        && target.pid == pid
        && target.pid != std::process::id()
        && target.area > 0
    {
        return Ok(target);
    }
    list_for_pid(pid)?
        .into_iter()
        .max_by_key(|candidate| candidate.area)
        .ok_or(ScreenshotError::WindowUnavailable)
}

fn list_for_pid(pid: u32) -> Result<Vec<Target>, ScreenshotError> {
    struct State {
        pid: u32,
        targets: Vec<Target>,
    }
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // EnumWindows calls synchronously with this live State pointer.
        let state = unsafe { &mut *(data.0 as *mut State) };
        if state.targets.len() < 100
            && let Ok(target) = Target::inspect(hwnd.0 as usize)
            && target.pid == state.pid
            && target.pid != std::process::id()
            && (!target.title.trim().is_empty() || target.area >= MIN_UNTITLED_AREA)
        {
            state.targets.push(target);
        }
        BOOL(1)
    }
    let mut state = State {
        pid,
        targets: Vec::new(),
    };
    unsafe { EnumWindows(Some(collect), LPARAM((&raw mut state) as isize)) }
        .map_err(|_| ScreenshotError::Unsupported)?;
    Ok(state.targets)
}

fn is_fullscreen_foreground(hwnd: HWND) -> Option<HMONITOR> {
    unsafe {
        if GetForegroundWindow() != hwnd {
            return None;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        if monitor.is_invalid() {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: u32::try_from(std::mem::size_of::<MONITORINFO>()).ok()?,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &raw mut info).as_bool() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &raw mut rect).ok()?;
        let mon = info.rcMonitor;
        // Allow a 2px tolerance for borderless fullscreen windows with DPI rounding.
        if rect.left <= mon.left + 2
            && rect.top <= mon.top + 2
            && rect.right >= mon.right - 2
            && rect.bottom >= mon.bottom - 2
        {
            Some(monitor)
        } else {
            None
        }
    }
}

fn is_blank(rgba: &[u8]) -> bool {
    // Sample every 16th pixel for fast blank-frame detection on 4K buffers.
    !rgba
        .as_chunks::<4>()
        .0
        .iter()
        .step_by(16)
        .any(|px| px[0] > 8 || px[1] > 8 || px[2] > 8)
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            RoUninitialize();
        }
    }
}

#[derive(Clone)]
struct Pixels {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

mod auto_worker {
    use std::sync::{OnceLock, mpsc};

    use super::{
        Capture, CaptureMode, Captured, HWND, ONCE_TIMEOUT, Pixels, ScreenshotError, Target,
        capture_once, is_blank, is_fullscreen_foreground, pick_target,
    };

    enum Cmd {
        Poll {
            pid: u32,
            reply: mpsc::Sender<Result<Captured, ScreenshotError>>,
        },
        Stop,
    }

    struct Active {
        target: Target,
        capture: Capture,
        last_frame: Pixels,
    }

    fn worker_tx() -> &'static mpsc::Sender<Cmd> {
        static TX: OnceLock<mpsc::Sender<Cmd>> = OnceLock::new();
        TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<Cmd>();
            let _ = std::thread::Builder::new()
                .name("vn-auto-capture".into())
                .spawn(move || {
                    let mut active: Option<Active> = None;
                    for cmd in rx {
                        match cmd {
                            Cmd::Stop => {
                                active = None;
                            }
                            Cmd::Poll { pid, reply } => {
                                let res = handle_poll(&mut active, pid);
                                let _ = reply.send(res);
                            }
                        }
                    }
                });
            tx
        })
    }

    fn wait_first_frame(capture: &mut Capture) -> Result<Pixels, ScreenshotError> {
        let deadline = std::time::Instant::now() + ONCE_TIMEOUT;
        loop {
            match capture.next()? {
                Some(pixels) => return Ok(pixels),
                None if std::time::Instant::now() >= deadline => {
                    return Err(ScreenshotError::Timeout);
                }
                None => std::thread::sleep(std::time::Duration::from_millis(16)),
            }
        }
    }

    fn to_captured(pixels: Pixels, source: &'static str) -> Captured {
        Captured {
            width: pixels.width,
            height: pixels.height,
            rgba: pixels.rgba,
            source,
        }
    }

    fn try_fullscreen_fallback(target: &Target) -> Option<Captured> {
        let hwnd = HWND(target.handle as *mut _);
        let monitor = is_fullscreen_foreground(hwnd)?;
        let pixels = capture_once(target.clone(), CaptureMode::Monitor(monitor)).ok()?;
        if is_blank(&pixels.rgba) {
            return None;
        }
        Some(to_captured(pixels, "windows_fullscreen"))
    }

    fn handle_poll(active: &mut Option<Active>, pid: u32) -> Result<Captured, ScreenshotError> {
        let target = match pick_target(pid) {
            Ok(target) => target,
            Err(err) => {
                *active = None;
                return Err(err);
            }
        };

        let same_target = active.as_ref().is_some_and(|session| {
            session.target.handle == target.handle
                && session.target.pid == target.pid
                && session.target.created == target.created
        });
        if !same_target {
            *active = None;
        }

        if let Some(session) = active.as_mut() {
            match session.capture.next() {
                Ok(Some(pixels)) if !is_blank(&pixels.rgba) => {
                    session.last_frame = pixels.clone();
                    return Ok(to_captured(pixels, "windows_window"));
                }
                Ok(None) if !is_blank(&session.last_frame.rgba) => {
                    return Ok(to_captured(session.last_frame.clone(), "windows_window"));
                }
                Ok(_) | Err(_) => {
                    *active = None;
                }
            }
        }

        match Capture::start(target.clone(), CaptureMode::Window) {
            Ok(mut capture) => match wait_first_frame(&mut capture) {
                Ok(pixels) if !is_blank(&pixels.rgba) => {
                    *active = Some(Active {
                        target,
                        capture,
                        last_frame: pixels.clone(),
                    });
                    Ok(to_captured(pixels, "windows_window"))
                }
                other => {
                    drop(capture);
                    if let Some(fallback) = try_fullscreen_fallback(&target) {
                        return Ok(fallback);
                    }
                    match other {
                        Ok(pixels) => Ok(to_captured(pixels, "windows_window")),
                        Err(err) => Err(err),
                    }
                }
            },
            Err(ScreenshotError::Protected) => Err(ScreenshotError::Protected),
            Err(err) => {
                if let Some(fallback) = try_fullscreen_fallback(&target) {
                    return Ok(fallback);
                }
                Err(err)
            }
        }
    }

    pub(super) fn poll(pid: u32) -> Result<Captured, ScreenshotError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        if worker_tx()
            .send(Cmd::Poll {
                pid,
                reply: reply_tx,
            })
            .is_err()
        {
            return Err(ScreenshotError::Unsupported);
        }
        reply_rx.recv().unwrap_or(Err(ScreenshotError::Unsupported))
    }

    pub(super) fn stop() {
        let _ = worker_tx().send(Cmd::Stop);
    }
}

struct Capture {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    item: GraphicsCaptureItem,
    closed_token: i64,
    closed: Arc<AtomicBool>,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    direct: IDirect3DDevice,
    size: SizeInt32,
    target: Target,
    mode: CaptureMode,
    last_time: i64,
    // Last field: COM objects release before the apartment is uninitialized.
    _apartment: Apartment,
}

impl Capture {
    fn start(target: Target, mode: CaptureMode) -> Result<Self, ScreenshotError> {
        Self::confirm_binding(&target)?;
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| ScreenshotError::Unsupported)?;
        let apartment = Apartment;
        Self::create(target, mode, apartment).map_err(|_| ScreenshotError::Unsupported)
    }

    fn confirm_binding(target: &Target) -> Result<(), ScreenshotError> {
        let actual = Target::inspect(target.handle)?;
        if actual.pid != target.pid || actual.created != target.created {
            return Err(ScreenshotError::WindowUnavailable);
        }
        Ok(())
    }

    fn create(
        target: Target,
        mode: CaptureMode,
        apartment: Apartment,
    ) -> windows::core::Result<Self> {
        if !GraphicsCaptureSession::IsSupported()? {
            return Err(windows::core::Error::empty());
        }
        let hwnd = HWND(target.handle as *mut _);
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = match mode {
            CaptureMode::Window => unsafe { interop.CreateForWindow(hwnd)? },
            CaptureMode::Monitor(monitor) => unsafe { interop.CreateForMonitor(monitor)? },
        };
        let size = item.Size()?;
        if !valid_size(size) {
            return Err(windows::core::Error::empty());
        }
        let mut device = None;
        let mut context = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )?;
        }
        let device = device.ok_or_else(windows::core::Error::empty)?;
        let context = context.ok_or_else(windows::core::Error::empty)?;
        let dxgi: IDXGIDevice = device.cast()?;
        let direct: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &direct,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        let closed = Arc::new(AtomicBool::new(false));
        let flag = closed.clone();
        let closed_token = item.Closed(&TypedEventHandler::new(move |_, _| {
            flag.store(true, Ordering::Release);
            Ok(())
        }))?;
        // Border remains enabled: never request borderless capture access.
        session.StartCapture()?;
        Ok(Self {
            session,
            pool,
            item,
            closed_token,
            closed,
            device,
            context,
            direct,
            size,
            target,
            mode,
            last_time: -1,
            _apartment: apartment,
        })
    }

    fn next(&mut self) -> Result<Option<Pixels>, ScreenshotError> {
        self.target.validate()?;
        if matches!(self.mode, CaptureMode::Monitor(_)) {
            let hwnd = HWND(self.target.handle as *mut _);
            if unsafe { GetForegroundWindow() } != hwnd {
                return Err(ScreenshotError::WindowUnavailable);
            }
        }
        unsafe { self.device.GetDeviceRemovedReason() }
            .map_err(|_| ScreenshotError::Unsupported)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(ScreenshotError::WindowUnavailable);
        }
        let mut newest = None;
        for _ in 0..2 {
            if let Ok(frame) = self.pool.TryGetNextFrame()
                && let Some(old) = newest.replace(frame)
            {
                let _ = old.Close();
            }
        }
        let Some(frame) = newest else {
            return Ok(None);
        };
        let result = (|| {
            let size = frame
                .ContentSize()
                .map_err(|_| ScreenshotError::Unsupported)?;
            if !valid_size(size) {
                return Err(ScreenshotError::WindowUnavailable);
            }
            if size != self.size {
                self.size = size;
                let _ = self.pool.Recreate(
                    &self.direct,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    2,
                    size,
                );
            }
            let time = frame
                .SystemRelativeTime()
                .map_err(|_| ScreenshotError::Unsupported)?
                .Duration;
            if time <= self.last_time {
                return Ok(None);
            }
            self.last_time = time;
            let surface = frame.Surface().map_err(|_| ScreenshotError::Unsupported)?;
            let access: IDirect3DDxgiInterfaceAccess =
                surface.cast().map_err(|_| ScreenshotError::Unsupported)?;
            let texture: ID3D11Texture2D =
                unsafe { access.GetInterface() }.map_err(|_| ScreenshotError::Unsupported)?;
            self.copy(&texture, size)
                .map(Some)
                .map_err(|_| ScreenshotError::Unsupported)
        })();
        let _ = frame.Close();
        result
    }

    fn copy(&self, texture: &ID3D11Texture2D, size: SizeInt32) -> windows::core::Result<Pixels> {
        let width = u32::try_from(size.Width).map_err(|_| windows::core::Error::empty())?;
        let height = u32::try_from(size.Height).map_err(|_| windows::core::Error::empty())?;
        let mut source = D3D11_TEXTURE2D_DESC::default();
        unsafe {
            texture.GetDesc(&raw mut source);
        }
        if source.Width < width
            || source.Height < height
            || source.Format != DXGI_FORMAT_B8G8R8A8_UNORM
        {
            return Err(windows::core::Error::empty());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: source.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut staging = None;
        unsafe {
            self.device
                .CreateTexture2D(&raw const desc, None, Some(&raw mut staging))?;
        }
        let staging = staging.ok_or_else(windows::core::Error::empty)?;
        let region = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: width,
            bottom: height,
            back: 1,
        };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context.CopySubresourceRegion(
                &staging,
                0,
                0,
                0,
                0,
                texture,
                0,
                Some(&raw const region),
            );
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
        }
        let row_bytes = width as usize * 4;
        let valid = !mapped.pData.is_null() && mapped.RowPitch as usize >= row_bytes;
        let mut rgba = Vec::new();
        if valid {
            rgba.reserve(row_bytes * height as usize);
            for y in 0..height as usize {
                // Staging texture owns height rows; RowPitch is the documented row stride.
                let row = unsafe {
                    std::slice::from_raw_parts(
                        mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize),
                        row_bytes,
                    )
                };
                for pixel in row.as_chunks::<4>().0 {
                    rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
                }
            }
        }
        unsafe {
            self.context.Unmap(&staging, 0);
        }
        if !valid {
            return Err(windows::core::Error::empty());
        }
        Ok(Pixels {
            width,
            height,
            rgba,
        })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
        let _ = self.item.RemoveClosed(self.closed_token);
    }
}

fn valid_size(size: SizeInt32) -> bool {
    size.Width > 0
        && size.Height > 0
        && size.Width <= 8192
        && size.Height <= 8192
        && u64::try_from(size.Width)
            .unwrap_or(u64::MAX)
            .saturating_mul(u64::try_from(size.Height).unwrap_or(u64::MAX))
            <= MAX_PIXELS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a live Windows desktop shell"]
    fn desktop_shell_is_never_a_capture_target() {
        unsafe {
            assert!(matches!(
                Target::inspect(GetDesktopWindow().0 as usize),
                Err(ScreenshotError::WindowUnavailable)
            ));
            let shell = GetShellWindow();
            assert!(!shell.is_invalid(), "run with an active desktop shell");
            assert!(matches!(
                Target::inspect(shell.0 as usize),
                Err(ScreenshotError::WindowUnavailable)
            ));
        }
    }

    /// Live capture smoke test (ignored by default; needs a desktop GUI session).
    /// Run with `cargo test --lib capture -- --ignored --nocapture`.
    #[test]
    #[ignore = "opens a window and needs a live desktop session"]
    fn a_real_window_produces_a_non_blank_frame() {
        let mut child = std::process::Command::new("notepad.exe")
            .spawn()
            .expect("notepad should start");
        // Give the window time to be created and painted.
        std::thread::sleep(std::time::Duration::from_millis(1200));

        let captured = capture_game_window(child.id());
        let _ = child.kill();
        let _ = child.wait();

        let frame = captured.expect("a visible window must produce a frame");
        assert!(frame.width > 0 && frame.height > 0);
        assert_eq!(
            frame.rgba.len(),
            (frame.width as usize) * (frame.height as usize) * 4
        );
        // A black frame is what a protected or failed capture looks like, so it
        // must not pass as a successful one.
        let lit = frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 8 || px[1] > 8 || px[2] > 8);
        assert!(lit, "the captured frame is blank");
    }
}
