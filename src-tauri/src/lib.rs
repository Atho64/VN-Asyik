//! VN Asyik application core.
//!
//! Layout follows AGENTS.md §3. Everything user-visible goes through the
//! `commands` module; the frontend has no direct database or filesystem access.

pub mod commands;
pub mod db;
pub mod platform;
pub mod presence;
pub mod screen_translate;
pub mod screenshots;
pub mod secrets;
pub mod startup;
pub mod state;
pub mod storage;
pub mod sync;
pub mod tracking;
pub mod tray;
pub mod vndb;
pub mod walkthrough;
pub mod window_launch;

use tauri::Manager;

fn android_screenshot_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    #[cfg(target_os = "android")]
    {
        screenshots::android::init()
    }
    #[cfg(not(target_os = "android"))]
    {
        tauri::plugin::Builder::<tauri::Wry, ()>::new("android-screenshots").build()
    }
}

/// The Android usage-stats plugin, or an inert plugin elsewhere.
///
/// Tauri plugins are typed by runtime and cannot be conditionally absent from a
/// builder chain, so the non-Android arm registers a pass-through plugin under the
/// same name instead of `#[cfg]`-ing the call site.
fn android_usage_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    #[cfg(target_os = "android")]
    {
        platform::android::init()
    }
    #[cfg(not(target_os = "android"))]
    {
        tauri::plugin::Builder::<tauri::Wry, ()>::new("usage-stats").build()
    }
}

/// Every command the frontend may call, registered in one place.
#[allow(
    clippy::too_many_lines,
    reason = "generate_handler! requires every command in one macro invocation"
)]
fn handlers() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        commands::library::list_games,
        commands::library::get_game,
        commands::library::create_game,
        commands::library::update_game,
        commands::library::delete_game,
        commands::library::list_chapters,
        commands::library::list_sessions,
        commands::library::list_game_sessions,
        commands::home::home_summary,
        commands::collections::collections_list,
        commands::collections::collection_create,
        commands::collections::collection_update,
        commands::collections::collection_delete,
        commands::collections::collection_add_game,
        commands::collections::collection_remove_game,
        commands::collections::collection_reorder,
        commands::collections::collection_reorder_items,
        commands::journey::timeline_page,
        commands::journey::year_review,
        commands::journey::finished_by_day,
        commands::journey::started_by_day,
        commands::journey::library_wrapped,
        commands::journey::save_share_card,
        commands::journey::share_share_card,
        commands::journey::on_this_day,
        commands::reading::reading_context,
        commands::reading::reading_session_context,
        commands::reading::reading_save,
        commands::reading::reading_delete,
        commands::reading::global_notes_list,
        commands::reading::global_note_save,
        commands::reading::global_note_set_pinned,
        commands::reading::global_note_delete,
        commands::reading::journal_export_file,
        commands::reading::journal_search,
        commands::library::list_endings,
        commands::library::game_routes,
        commands::library::create_route,
        commands::library::rename_route,
        commands::library::merge_routes,
        commands::library::delete_route,
        commands::library::delete_chapter,
        commands::library::set_chapter_route,
        commands::library::set_ending_route,
        commands::library::create_ending,
        commands::library::update_ending,
        commands::library::delete_ending,
        commands::library::add_manual_session,
        commands::library::status_breakdown,
        commands::library::playtime_totals,
        commands::library::playtime_by_day,
        commands::library::get_afk_config,
        commands::library::set_afk_config,
        commands::library::get_count_unfocused,
        commands::library::set_count_unfocused,
        commands::library::set_game_accent,
        commands::library::game_custom_art,
        commands::library::set_game_custom_cover,
        commands::library::clear_game_custom_cover,
        commands::prefs::get_prefs,
        commands::prefs::set_theme,
        commands::prefs::set_language,
        commands::prefs::set_nsfw_mode,
        commands::prefs::set_reduce_effects,
        commands::backup::export_backup,
        commands::backup::import_backup,
        commands::backup::export_backup_file,
        commands::backup::import_backup_file,
        commands::data::data_open_file,
        commands::data::data_export_file,
        commands::data::data_share_file,
        commands::data::data_apply_import,
        commands::data::data_cancel_import,
        commands::data::share_backup_file,
        commands::system::platform_info,
        commands::system::open_external,
        commands::system::hide_window,
        commands::system::minimize_window,
        commands::system::show_window,
        commands::system::toggle_window,
        commands::system::quit_app,
        commands::system::tray_set_labels,
        commands::vndb::vndb_search,
        commands::for_you::for_you_profile,
        commands::for_you::for_you_search,
        commands::goals::reading_goals_list,
        commands::goals::reading_goal_save,
        commands::goals::reading_goal_set_pinned,
        commands::goals::reading_goal_set_progress,
        commands::goals::reading_goal_delete,
        commands::achievements::achievements_list,
        commands::achievements::achievements_evaluate,
        commands::achievements::achievements_note_discover_import,
        commands::vndb::vndb_preview,
        commands::vndb::vndb_import,
        commands::vndb::vndb_import_many,
        commands::vndb::vndb_detail,
        commands::vndb::vndb_screenshots,
        commands::vndb::vndb_screenshot_fetch,
        commands::vndb::vndb_screenshot_tile,
        commands::vndb::vndb_refresh_detail,
        commands::vndb::vndb_refresh_all,
        commands::vndb::vndb_local_art,
        commands::vndb_sync::vndb_status,
        commands::vndb_sync::vndb_connect,
        commands::vndb_sync::vndb_disconnect,
        commands::vndb_sync::vndb_token_hint,
        commands::vndb_sync::vndb_sync_settings,
        commands::vndb_sync::vndb_save_sync_settings,
        commands::vndb_sync::vndb_pull,
        commands::vndb_sync::vndb_apply_sync,
        commands::vndb_sync::vndb_push_pending,
        commands::vndb_sync::vndb_queue,
        commands::vndb_sync::vndb_log,
        commands::vndb_sync::vndb_labels,
        commands::tracking::tracking_capability,
        commands::tracking::tracking_status,
        commands::tracking::tracking_set_enabled,
        commands::tracking::tracking_set_mode,
        commands::tracking::tracking_map_executable,
        commands::tracking::tracking_executable_windows,
        commands::tracking::tracking_map_window,
        commands::tracking::tracking_map_runner_target,
        commands::tracking::tracking_list_executables,
        commands::tracking::tracking_list_chapters,
        commands::tracking::tracking_chapter_capability,
        commands::tracking::tracking_usage_access,
        commands::tracking::tracking_open_usage_settings,
        commands::tracking::tracking_android_apps,
        commands::tracking::tracking_android_status,
        commands::tracking::tracking_android_session,
        commands::tracking::tracking_android_stop,
        commands::sync::sync_status,
        commands::sync::sync_run,
        commands::sync::sync_conflicts,
        commands::sync::sync_export_file,
        commands::sync::sync_import_file,
        commands::sync::sync_share_file,
        commands::for_you::taste_profile,
        commands::appearance::appearance_get,
        commands::appearance::appearance_set,
        commands::appearance::theme_export_file,
        commands::appearance::theme_import_file,
        commands::screenshots::screenshot_status,
        commands::screenshots::screenshot_capture,
        commands::screenshots::screenshot_import,
        commands::screenshots::screenshot_update_caption,
        commands::screenshots::screenshot_open_file,
        commands::screenshots::screenshot_list,
        commands::screenshots::screenshot_list_all,
        commands::screenshots::screenshot_image,
        commands::screenshots::screenshot_media,
        commands::screenshots::screenshot_delete,
        commands::screenshots::screenshot_copy,
        commands::screenshots::screenshot_save,
        commands::update::update_check,
        commands::update::update_install,
        commands::launch::launch_capability,
        commands::launch::launch_save_settings,
        commands::launch::launch_game,
        commands::tracking::stats_derived,
        commands::tracking::tracking_title_config,
        commands::tracking::tracking_save_title_config,
        commands::tracking::tracking_test_title_pattern,
        commands::tracking::tracking_rename_chapter,
        commands::tracking::tracking_manual_status,
        commands::tracking::tracking_manual_start,
        commands::tracking::tracking_manual_start_route,
        commands::tracking::tracking_manual_pause,
        commands::tracking::tracking_manual_resume,
        commands::tracking::tracking_manual_stop,
        commands::tracking::tracking_set_auto_resume_route,
        commands::tracking::tracking_auto_route_status,
        commands::tracking::tracking_clear_auto_route,
        commands::tracking::tracking_create_chapter,
        commands::tracking::tracking_remove_executable,
        commands::tracking::tracking_pause,
        commands::tracking::tracking_resume,
        commands::tracking::tracking_stop,
        commands::tracking::tracking_list_scan_folders,
        commands::tracking::tracking_add_scan_folder,
        commands::tracking::tracking_remove_scan_folder,
        commands::tracking::tracking_scan_folder,
        commands::presence::presence_status,
        commands::presence::presence_get_settings,
        commands::presence::presence_save_settings,
        commands::presence::presence_effective_settings,
        commands::presence::presence_reset_game_settings,
        commands::presence::presence_set_enabled,
        commands::presence::presence_clear,
        commands::presence::presence_preview,
        commands::presence::presence_has_token,
        commands::presence::presence_save_token,
        commands::presence::presence_clear_token,
        commands::presence::presence_token_preview,
        commands::presence::presence_image_key_save,
        commands::presence::presence_image_key_clear,
        commands::presence::presence_image_key_preview,
        commands::walkthrough::walkthrough_get,
        commands::walkthrough::walkthrough_search_candidate,
        commands::walkthrough::walkthrough_search,
        commands::walkthrough::walkthrough_fetch,
        commands::walkthrough::walkthrough_translate,
        commands::walkthrough::walkthrough_save_manual,
        commands::walkthrough::walkthrough_toggle_item,
        commands::walkthrough::walkthrough_clear_progress,
        commands::screen_translate::screen_translate_snapshot,
        commands::screen_translate::screen_translate_save_settings,
        commands::screen_translate::screen_translate_set_enabled,
        commands::screen_translate::screen_translate_save_api_key,
        commands::screen_translate::screen_translate_clear_api_key,
        commands::screen_translate::screen_translate_save_display,
        commands::screen_translate::screen_translate_test_provider,
        commands::screen_translate::screen_translate_list_provider_models,
        commands::screen_translate::screen_translate_download_models,
        commands::screen_translate::screen_translate_download_local_data,
        commands::screen_translate::screen_translate_set_auto_paused,
        commands::screen_translate::screen_translate_speak,
        commands::screen_translate::screen_translate_anki_status,
        commands::screen_translate::screen_translate_anki_add,
        commands::screen_translate::screen_translate_analyze,
        commands::screen_translate::screen_translate_capture_preview,
        commands::screen_translate::screen_translate_set_game_crop,
        commands::screen_translate::screen_translate_clear_game_crop,
        commands::screen_translate::screen_translate_set_hit_regions,
        commands::screen_translate::screen_translate_android_start,
        commands::screen_translate::screen_translate_android_stop,
        commands::screen_translate::screen_translate_get_glossary,
        commands::screen_translate::screen_translate_save_glossary,
        commands::screen_translate::screen_translate_import_vndb_glossary,
        commands::ui::ui_prefs_get,
        commands::ui::ui_prefs_set,
        commands::ui::window_launch_get,
        commands::ui::window_launch_set,
        commands::ui::window_launch_capture,
        commands::ui::startup_prefs_get,
        commands::ui::startup_prefs_set,
        commands::ui::window_set_fullscreen,
        commands::storage::storage_usage_summary,
        commands::storage::storage_clear_vndb_cache,
        commands::storage::storage_clear_screen_translate,
        commands::storage::storage_clear_legacy_ai,
        commands::storage::storage_vacuum_database,
        commands::storage::storage_clear_temp_cache,
    ]
}

/// Desktop screenshot hotkey; Android uses the notification action instead.
///
/// Registered in Rust so it fires while a game has focus; capture is spawned
/// onto the async runtime so the plugin thread never blocks on COM.
#[cfg(not(any(windows, target_os = "android")))]
fn screenshot_shortcut_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri::Emitter;
    use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut, ShortcutState};

    let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyS);
    tauri_plugin_global_shortcut::Builder::new()
        .with_shortcut(shortcut)
        .expect("the screenshot shortcut is a valid combination")
        .with_handler(|app, _shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let outcome = commands::screenshots::screenshot_capture(
                    app.state::<crate::state::AppState>(),
                    None,
                )
                .await;
                let payload = match outcome {
                    Ok(card) => serde_json::json!({ "ok": true, "id": card.id }),
                    Err(error) => serde_json::json!({ "ok": false, "code": error.code }),
                };
                let _ = app.emit("vn:screenshot-captured", payload);
            });
        })
        .build()
}

/// Build and run the Tauri application.
///
/// # Panics
/// Panics only if Tauri itself fails to start, which is unrecoverable.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init());
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_clipboard_manager::init());
    #[cfg(not(any(windows, target_os = "android")))]
    let builder = builder.plugin(screenshot_shortcut_plugin());
    #[cfg(windows)]
    let builder = builder.plugin(screen_translate::overlay::shortcut_plugin());
    builder
        .plugin(android_usage_plugin())
        .plugin(platform::storage::init())
        .plugin(platform::android_presence::init())
        .plugin(android_screenshot_plugin())
        .plugin(screen_translate::android::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let state = tauri::async_runtime::block_on(state::AppState::boot(&handle))?;
            app.manage(state);
            app.manage(window_launch::WindowLaunchTracker::default());
            #[cfg(desktop)]
            {
                let launch_prefs =
                    tauri::async_runtime::block_on(crate::db::queries::load_window_launch_prefs(
                        handle.state::<state::AppState>().db().pool(),
                    ))
                    .unwrap_or_default();
                let tracker = handle.state::<window_launch::WindowLaunchTracker>();
                window_launch::apply_startup_position(&handle, &launch_prefs, &tracker);
                // Register before any command invokes `autolaunch()`.
                startup::register_autostart(&handle)?;
            }
            // Window visibility at boot comes from `startup_prefs`; autostart stays OS state (Run key), never a stored flag.
            #[cfg(desktop)]
            {
                let startup_prefs =
                    tauri::async_runtime::block_on(crate::db::queries::load_startup_prefs(
                        handle.state::<state::AppState>().db().pool(),
                    ))
                    .unwrap_or_default();
                handle.manage(startup::CloseBehavior(std::sync::RwLock::new(
                    startup_prefs.close_to_tray,
                )));
                startup::apply_startup_mode(&handle, &startup_prefs);
            }
            commands::tracking::spawn_loop(handle.clone());
            #[cfg(windows)]
            screenshots::shortcut::spawn(handle.clone());
            {
                let enabled = handle
                    .state::<state::AppState>()
                    .screen_translate()
                    .enabled();
                screen_translate::overlay::sync_hotkey(&handle, enabled);
            }
            screen_translate::overlay::spawn_loop(handle.clone());
            screen_translate::ScreenTranslateService::spawn_auto_loop(handle.clone());
            screen_translate::android::spawn_trigger_loop(handle.clone());
            tray::setup_tray(&handle)?;
            // Suppress Chromium's default right-click menu on WebView2; the UI draws its own.
            #[cfg(windows)]
            platform::context_menu::disable_default_context_menu(&handle);
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(not(desktop))]
            let _ = (window, event);
            #[cfg(desktop)]
            match event {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    // Synchronous handler: consult the in-memory mirror rather than querying SQLite.
                    let hides = window
                        .app_handle()
                        .try_state::<startup::CloseBehavior>()
                        .is_none_or(|behavior| behavior.hides_to_tray());
                    if hides {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
                tauri::WindowEvent::Moved(pos) => {
                    window_launch::handle_window_moved(window, pos);
                }
                _ => {}
            }
        })
        .invoke_handler(handlers())
        .run(tauri::generate_context!())
        .expect("error while running VN Asyik");
}
