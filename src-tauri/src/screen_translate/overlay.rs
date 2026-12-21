//! Desktop overlay window, click-through hit regions, and the global hotkey.
//!
//! Separate paint and region-clipped control windows follow the tracked game
//! window in physical pixels. It is created only on Windows; Linux and macOS
//! report the feature unsupported and never build a window.

use serde::{Deserialize, Serialize};

/// A rectangle in overlay physical pixels supplied by the frontend. Areas outside
/// every hit region pass mouse input through to the game.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl HitRegion {
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    fn valid(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0
            && self.x >= -10_000.0
            && self.y >= -10_000.0
            && self.width <= 20_000.0
            && self.height <= 20_000.0
    }
}

/// Only the controls webview may change its own native shape.
pub fn set_hit_regions(window: &tauri::WebviewWindow, regions: &[HitRegion]) {
    #[cfg(windows)]
    if window.label() == super::OVERLAY_LABEL
        && let Ok(hwnd) = window.hwnd()
    {
        windows_hit::update(hwnd, regions);
    }
    #[cfg(not(windows))]
    let _ = (window, regions);
}

/// Start the desktop follow loop. No-op on Android and unsupported desktops.
#[cfg_attr(not(windows), allow(clippy::needless_pass_by_value))]
pub fn spawn_loop(app: tauri::AppHandle) {
    #[cfg(windows)]
    windows_overlay::spawn_loop(app);
    #[cfg(not(windows))]
    {
        let _ = app;
    }
}

/// Register or drop the single desktop hotkey to match the enabled setting.
pub fn sync_hotkey(app: &tauri::AppHandle, enabled: bool) {
    #[cfg(windows)]
    windows_overlay::sync_hotkey(app, enabled);
    #[cfg(not(windows))]
    {
        let _ = (app, enabled);
    }
}

/// The global shortcut plugin for Windows. It has no pre-registered key; the
/// service registers [`super::HOTKEY`] only while the feature is enabled.
#[cfg(windows)]
pub fn shortcut_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new().build()
}

/// Run one analysis from the hotkey or another native trigger.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) async fn trigger_analysis(app: tauri::AppHandle) {
    use tauri::Manager as _;

    let Some(state) = app.try_state::<crate::state::AppState>() else {
        return;
    };
    let service = state.screen_translate().clone();
    if !service.enabled() {
        return;
    }
    if let Err(error) = service.analyze(app.clone(), &state).await {
        use tauri::Emitter as _;
        let _ = app.emit_to("main", super::EVENT_NOTICE, super::notice_payload(&error));
    }
}

#[cfg(windows)]
mod windows_hit {
    #![allow(unsafe_code)]
    use super::HitRegion;
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, RGN_OR, SetWindowRgn},
        UI::WindowsAndMessaging::{SW_HIDE, ShowWindow},
    };

    // HTTRANSPARENT only continues within the same thread. Cut actual holes
    // in the top-level window, including its entire WebView2 child tree.
    #[allow(clippy::cast_possible_truncation)]
    pub(super) fn shape(hwnd: HWND, regions: &[HitRegion]) -> bool {
        // SAFETY: only owned GDI handles are deleted. On success Windows
        // takes ownership of the final union, including the empty region.
        unsafe {
            let union = CreateRectRgn(0, 0, 0, 0);
            if union.is_invalid() {
                return false;
            }
            for rect in regions.iter().filter(|r| r.valid()).take(1000) {
                let part = CreateRectRgn(
                    rect.x.floor() as i32,
                    rect.y.floor() as i32,
                    (rect.x + rect.width).ceil() as i32,
                    (rect.y + rect.height).ceil() as i32,
                );
                if part.is_invalid() {
                    let _ = DeleteObject(union.into());
                    return false;
                }
                let combined = CombineRgn(Some(union), Some(union), Some(part), RGN_OR);
                let _ = DeleteObject(part.into());
                if combined.0 == 0 {
                    let _ = DeleteObject(union.into());
                    return false;
                }
            }
            if SetWindowRgn(hwnd, Some(union), true) == 0 {
                let _ = DeleteObject(union.into());
                return false;
            }
            true
        }
    }

    pub fn update(hwnd: HWND, regions: &[HitRegion]) {
        if !shape(hwnd, regions) && !shape(hwnd, &[]) {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

#[cfg(windows)]
mod windows_overlay {
    #![allow(unsafe_code)]
    #![allow(
        clippy::cast_possible_wrap,
        clippy::cast_lossless,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]

    use std::time::Duration;

    use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, LWA_ALPHA, SW_HIDE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
        SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    use super::windows_hit;
    use crate::screenshots::windows::{GameWindowGeometry, game_window_geometry};
    use crate::state::AppState;

    const LOOP_INTERVAL: Duration = Duration::from_millis(200);
    const PAINT: &str = "screen-translate-paint";
    const CONTROLS: &str = super::super::OVERLAY_LABEL;
    fn window_hwnd(window: &WebviewWindow) -> Option<HWND> {
        window.hwnd().ok().map(|handle| HWND(handle.0))
    }

    pub(super) fn apply_ex_styles(hwnd: HWND, passive: bool) -> bool {
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let required = WS_EX_NOACTIVATE.0
                | WS_EX_TOOLWINDOW.0
                | if passive {
                    WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0
                } else {
                    0
                };
            let next = style | required;
            if next != style {
                SetWindowLongPtrW(
                    hwnd,
                    GWL_EXSTYLE,
                    isize::try_from(next).unwrap_or(style as isize),
                );
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & required == required
                && (!passive
                    || SetLayeredWindowAttributes(hwnd, COLORREF::default(), 255, LWA_ALPHA)
                        .is_ok())
        }
    }

    fn place(hwnd: HWND, geometry: GameWindowGeometry) -> bool {
        let Ok(width) = i32::try_from(geometry.width) else {
            return false;
        };
        let Ok(height) = i32::try_from(geometry.height) else {
            return false;
        };
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                geometry.x,
                geometry.y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .is_ok()
        }
    }

    fn hide_window(window: &WebviewWindow, hwnd: Option<HWND>) {
        if let Some(hwnd) = hwnd {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        let _ = window.hide();
    }

    fn create_window(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
        let mut builder = WebviewWindowBuilder::new(
            app,
            label,
            WebviewUrl::App("screen-translate-overlay".into()),
        )
        .title("Terjemah Layar")
        .inner_size(800.0, 450.0)
        .focusable(false)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .disable_drag_drop_handler()
        .visible(false)
        .focused(false);
        if let Ok(Some(monitor)) = app.primary_monitor() {
            let area = monitor.work_area();
            builder = builder.position(
                f64::from(area.position.x + 24) / monitor.scale_factor(),
                f64::from(area.position.y + 24) / monitor.scale_factor(),
            );
        }
        let window = builder.build().map_err(|err| err.to_string())?;
        let initialized = window_hwnd(&window).is_some_and(|hwnd| {
            if label == PAINT {
                window.set_ignore_cursor_events(true).is_ok() && apply_ex_styles(hwnd, true)
            } else {
                windows_hit::shape(hwnd, &[]) && apply_ex_styles(hwnd, false)
            }
        });
        if !initialized {
            let _ = window.destroy();
            return Err("Overlay input configuration failed".into());
        }
        Ok(window)
    }

    pub fn spawn_loop(app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            let mut last_geometry = [None; 2];
            let mut last_game_id: Option<String> = None;
            loop {
                let target = {
                    match app.try_state::<AppState>() {
                        Some(state) => {
                            if state.screen_translate().enabled() {
                                state.tracker().tracked_target().await
                            } else {
                                None
                            }
                        }
                        None => None,
                    }
                };
                if let Some((game_id, _)) = target.as_ref() {
                    if last_game_id.as_deref() != Some(game_id.as_str()) {
                        last_game_id = Some(game_id.clone());
                        if let Some(state) = app.try_state::<AppState>() {
                            let _ = state
                                .screen_translate()
                                .clear_result_for_game_change(game_id);
                            state.screen_translate().emit_snapshot(&app).await;
                        }
                    }
                } else if last_game_id.take().is_some()
                    && let Some(state) = app.try_state::<AppState>()
                {
                    state.screen_translate().clear_result_for_game_change("");
                }
                let geometry = if let Some((_, pid)) = target {
                    tauri::async_runtime::spawn_blocking(move || game_window_geometry(pid))
                        .await
                        .ok()
                        .flatten()
                        .filter(|geometry| geometry.foreground)
                } else {
                    None
                };

                let mut refresh = false;
                for (label, last) in [PAINT, CONTROLS].into_iter().zip(&mut last_geometry) {
                    let existing = app.get_webview_window(label);
                    let Some(geometry) = geometry else {
                        if last.take().is_some()
                            && let Some(window) = existing
                        {
                            hide_window(&window, window_hwnd(&window));
                        }
                        continue;
                    };
                    let Some(window) = existing.or_else(|| create_window(&app, label).ok()) else {
                        continue;
                    };
                    let Some(hwnd) = window_hwnd(&window) else {
                        continue;
                    };
                    let visible = window.is_visible().unwrap_or(false);
                    if *last != Some(geometry) || !visible {
                        if !apply_ex_styles(hwnd, label == PAINT) || !place(hwnd, geometry) {
                            hide_window(&window, Some(hwnd));
                            *last = None;
                            continue;
                        }
                        *last = Some(geometry);
                        refresh |= !visible;
                    }
                }
                if refresh && let Some(state) = app.try_state::<AppState>() {
                    state.screen_translate().emit_snapshot(&app).await;
                }
                tokio::time::sleep(LOOP_INTERVAL).await;
            }
        });
    }

    pub fn sync_hotkey(app: &AppHandle, enabled: bool) {
        use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

        let shortcuts = app.global_shortcut();
        let registered = shortcuts.is_registered(super::super::HOTKEY);
        if enabled && !registered {
            let _ = shortcuts.on_shortcut(super::super::HOTKEY, |app, _shortcut, event| {
                if event.state() != ShortcutState::Pressed {
                    return;
                }
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    super::trigger_analysis(handle).await;
                });
            });
        } else if !enabled && registered {
            let _ = shortcuts.unregister(super::super::HOTKEY);
        }
    }
}

#[cfg(all(test, windows))]
#[path = "overlay_tests.rs"]
mod tests;
