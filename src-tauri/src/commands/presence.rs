use tauri::State;
use vn_core::presence::{PresenceActivity, PresenceContext, PresenceSettings, build_activity};

use super::{CommandError, CommandResult};
use crate::db::queries;
use crate::presence;
use crate::state::AppState;

/// Get current Discord Rich Presence connection and status.
#[tauri::command]
pub async fn presence_status(
    state: State<'_, AppState>,
) -> CommandResult<crate::presence::PresenceStatus> {
    Ok(state.presence().status().await)
}

/// Get current Discord Rich Presence configuration.
#[tauri::command]
pub async fn presence_get_settings(state: State<'_, AppState>) -> CommandResult<PresenceSettings> {
    Ok(state.presence().get_settings().await)
}

/// Save Discord Rich Presence configuration.
#[tauri::command]
pub async fn presence_save_settings(
    state: State<'_, AppState>,
    mut settings: PresenceSettings,
    game_id: Option<String>,
) -> CommandResult<()> {
    settings.client_id = validate_client_id(&settings.client_id)?;
    settings.my_vndb_link = validate_profile_link(&settings.my_vndb_link)?;
    validate_customization(&mut settings)?;
    let pool = state.db().pool();
    match game_id.as_deref() {
        None => {
            queries::save_presence_settings(pool, &settings).await?;
            // The in-memory copy feeds the poll loop and is the global fallback,
            // so it only ever holds the global row.
            state.presence().set_settings(settings).await;
        }
        Some(id) => {
            // What the UI sends for a game scope is the *effective* settings:
            // global already merged with whatever this game had. Storing the
            // difference keeps every untouched field following future global
            // changes.
            let global = queries::load_presence_settings(pool).await?;
            let overrides = vn_core::presence::diff_settings(&global, &settings);
            queries::save_presence_overrides(pool, id, &overrides).await?;
        }
    }
    super::tracking::sync_presence_now(&state).await;
    Ok(())
}

/// The settings in force for one scope: global, or a game's with overrides
/// applied. The settings screen uses this to show what a scope really means.
#[tauri::command]
pub async fn presence_effective_settings(
    state: State<'_, AppState>,
    game_id: Option<String>,
) -> CommandResult<PresenceSettings> {
    Ok(queries::effective_presence_settings(state.db().pool(), game_id.as_deref()).await?)
}

/// Drop a game's overrides, putting it back on the global settings.
#[tauri::command]
pub async fn presence_reset_game_settings(
    state: State<'_, AppState>,
    game_id: String,
) -> CommandResult<PresenceSettings> {
    queries::save_presence_overrides(
        state.db().pool(),
        &game_id,
        &vn_core::presence::PresenceOverrides::default(),
    )
    .await?;
    super::tracking::sync_presence_now(&state).await;
    Ok(queries::effective_presence_settings(state.db().pool(), Some(&game_id)).await?)
}

/// A Discord application id is a numeric snowflake. Anything else can never
/// connect, and would surface as "Discord is not running", which sends the user
/// looking in the wrong place. Blank is allowed and means the default id.
fn validate_client_id(raw: &str) -> CommandResult<String> {
    let id = raw.trim();
    if id.is_empty() {
        return Ok(String::new());
    }
    let numeric = id.bytes().all(|b| b.is_ascii_digit());
    if numeric && (15..=25).contains(&id.len()) {
        Ok(id.to_string())
    } else {
        Err(CommandError::new(
            "invalid_client_id",
            "The Discord application ID must be 15 to 25 digits.",
        ))
    }
}

fn validate_customization(settings: &mut PresenceSettings) -> CommandResult<()> {
    let invalid = |message| CommandError::new("invalid_presence_customization", message);
    for asset in [&mut settings.large_image, &mut settings.small_image] {
        *asset = asset.trim().to_owned();
        if !asset.is_empty() && !vn_core::presence::valid_image_asset(asset) {
            return Err(invalid(
                "Images must be HTTP(S) URLs (up to 512 characters) or application asset keys.",
            ));
        }
        if asset.contains("://") {
            let parsed =
                url::Url::parse(asset).map_err(|_| invalid("The image URL is invalid."))?;
            if parsed.host_str().is_none() {
                return Err(invalid("The image URL needs a host."));
            }
        }
    }
    if settings.large_text.len() > 2048 || settings.small_text.len() > 2048 {
        return Err(invalid(
            "Image tooltip templates must be at most 2048 UTF-8 bytes.",
        ));
    }
    if settings.custom_buttons.len() > vn_core::presence::MAX_BUTTONS {
        return Err(invalid("Discord supports at most two buttons."));
    }
    if settings.use_custom_buttons {
        for button in &mut settings.custom_buttons {
            button.label = button.label.trim().to_owned();
            button.url = button.url.trim().to_owned();
            if button.label.is_empty() && button.url.is_empty() {
                continue;
            }
            if button.label.is_empty()
                || button.label.chars().count() > 128
                || button.label.chars().any(char::is_control)
            {
                return Err(invalid(
                    "Each button needs a label template of 1 to 128 characters.",
                ));
            }
            if button.url == "{vndb_url}" {
                continue;
            }
            if !vn_core::presence::valid_button_url(&button.url) {
                return Err(invalid(
                    "Button URLs must be HTTP(S), up to 512 characters, or {vndb_url}.",
                ));
            }
            let parsed =
                url::Url::parse(&button.url).map_err(|_| invalid("The button URL is invalid."))?;
            if parsed.host_str().is_none() {
                return Err(invalid("The button URL needs a host."));
            }
        }
    }
    Ok(())
}

/// Validate and normalize an `https://vndb.org/...` profile link for the Discord button (blank hides the button).
fn validate_profile_link(raw: &str) -> CommandResult<String> {
    let link = raw.trim();
    if link.is_empty() {
        return Ok(String::new());
    }
    // A bare `u123456` is what people paste from their profile page URL bar.
    if link.starts_with('u') && link[1..].bytes().all(|b| b.is_ascii_digit()) && link.len() > 1 {
        return Ok(format!("https://vndb.org/{link}"));
    }
    let Ok(parsed) = url::Url::parse(link) else {
        return Err(CommandError::new(
            "invalid_profile_link",
            "The VNDB profile link must be a full https://vndb.org/u... URL.",
        ));
    };
    let host_ok = parsed
        .host_str()
        .is_some_and(|h| h == "vndb.org" || h.ends_with(".vndb.org"));
    if parsed.scheme() != "https" || !host_ok {
        return Err(CommandError::new(
            "invalid_profile_link",
            "The VNDB profile link must be a full https://vndb.org/u... URL.",
        ));
    }
    Ok(parsed.to_string())
}

/// Set Discord Rich Presence enabled flag.
#[tauri::command]
pub async fn presence_set_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> CommandResult<PresenceSettings> {
    let mut settings = state.presence().get_settings().await;
    settings.enabled = enabled;
    queries::save_presence_settings(state.db().pool(), &settings).await?;
    state.presence().set_settings(settings.clone()).await;
    if enabled {
        super::tracking::sync_presence_now(&state).await;
    }
    Ok(settings)
}

/// Manually clear Discord Rich Presence.
#[tauri::command]
pub async fn presence_clear(state: State<'_, AppState>) -> CommandResult<()> {
    state.presence().clear();
    Ok(())
}

/// Check if a Discord user token is stored in secure storage.
#[tauri::command]
pub async fn presence_has_token() -> CommandResult<bool> {
    Ok(crate::secrets::load_discord_token().is_ok())
}

/// Save Discord user token into secure credential storage.
#[tauri::command]
pub async fn presence_save_token(state: State<'_, AppState>, token: String) -> CommandResult<()> {
    let parsed = crate::secrets::DiscordToken::parse(&token)
        .map_err(|e| CommandError::new("invalid_token", e))?;
    crate::secrets::store_discord_token(&parsed)
        .map_err(|e| CommandError::new("secret_error", e.to_string()))?;
    super::tracking::sync_presence_now(&state).await;
    Ok(())
}

/// Clear Discord user token from secure credential storage and stop active presence.
#[tauri::command]
pub async fn presence_clear_token(state: State<'_, AppState>) -> CommandResult<()> {
    state.presence().clear();
    let _ = crate::platform::android_presence::stop();
    crate::secrets::clear_discord_token()
        .map_err(|e| CommandError::new("secret_error", e.to_string()))?;
    Ok(())
}

/// Return masked preview of stored Discord token, or None.
#[tauri::command]
pub async fn presence_token_preview() -> CommandResult<Option<String>> {
    match crate::secrets::load_discord_token() {
        Ok(t) => Ok(Some(t.masked())),
        Err(_) => Ok(None),
    }
}

/// Save the imgbb API key for the presence image host into secure storage.
#[tauri::command]
pub async fn presence_image_key_save(key: String) -> CommandResult<()> {
    let parsed = crate::secrets::ImgbbApiKey::parse(&key)
        .map_err(|e| CommandError::new("invalid_api_key", e))?;
    crate::secrets::store_imgbb_key(&parsed)
        .map_err(|e| CommandError::new("secret_error", e.to_string()))?;
    crate::presence::upload::shared_cache().clear_failures();
    Ok(())
}

/// Remove the stored imgbb API key.
#[tauri::command]
pub async fn presence_image_key_clear() -> CommandResult<()> {
    // Clearing an absent key is fine: the UI treats both as "no key".
    let _ = crate::secrets::clear_imgbb_key();
    Ok(())
}

/// Return masked preview of the stored imgbb API key, or None.
#[tauri::command]
pub async fn presence_image_key_preview() -> CommandResult<Option<String>> {
    match crate::secrets::load_imgbb_key() {
        Ok(key) => Ok(Some(key.masked())),
        Err(_) => Ok(None),
    }
}

/// Live preview of an activity payload rendered with provided settings.
///
/// `cycle_index` / `state_cycle_index` let the settings screen step through a
/// rotation list without saving first, which is the only way a user can check
/// that a template list reads correctly on entry 3 and not just entry 1.
#[tauri::command]
pub async fn presence_preview(
    state: State<'_, AppState>,
    settings: PresenceSettings,
    game_id: Option<String>,
    cycle_index: Option<u32>,
    state_cycle_index: Option<u32>,
) -> CommandResult<PresenceActivity> {
    preview_card_activity(
        state.db().pool(),
        state.data_dir(),
        game_id.as_deref(),
        &settings,
        cycle_index,
        state_cycle_index,
    )
    .await
}

/// Build the activity payload for the in-app settings preview card.
/// Replaces hosted (`ctx.rpc_image`) and cached (`ctx.cover_url`) images with local `data:` URLs so the `WebView`
/// renders immediately even offline or when system DNS filters `files.catbox.moe`; uncached covers keep their remote URL.
async fn preview_card_activity(
    pool: &sqlx::SqlitePool,
    data_dir: &std::path::Path,
    game_id: Option<&str>,
    settings: &PresenceSettings,
    cycle_index: Option<u32>,
    state_cycle_index: Option<u32>,
) -> CommandResult<PresenceActivity> {
    let (mut ctx, loaded_game) =
        preview_context_with_game(pool, data_dir, game_id, settings).await?;
    ctx.cycle_index = cycle_index.unwrap_or(0);
    ctx.state_cycle_index = state_cycle_index.unwrap_or(0);
    let mut activity = build_activity(settings, &ctx);
    let Some(game) = loaded_game else {
        return Ok(activity);
    };

    if let Some(icon) =
        presence::executable_icon::for_game(pool, game.meta.id, None, settings).await
    {
        // Preview is local even with hosting off; only the live context uses a public URL.
        activity.small_image = Some(icon.data_url());
        let mut icon_context = ctx.clone();
        icon_context.exe_name = icon.exe_name;
        activity.small_text = vn_core::presence::small_icon_tooltip(settings, &icon_context);
    }

    if ctx.rpc_image.is_some()
        && activity.large_image == ctx.rpc_image
        && let Some(data_url) = presence::preview_rpc_image_data_url(data_dir, &game).await
    {
        activity.large_image = Some(data_url);
    } else if activity.large_image.is_some()
        && activity.large_image == ctx.cover_url
        && let Some(data_url) = presence::preview_cached_cover_data_url(data_dir, &game).await
    {
        // A safe cover is never uploaded, so the card carries the remote VNDB
        // URL. Paint the cached copy instead: same image, no network.
        activity.large_image = Some(data_url);
    }
    Ok(activity)
}

#[cfg(test)]
async fn preview_context(
    pool: &sqlx::SqlitePool,
    data_dir: &std::path::Path,
    game_id: Option<&str>,
    settings: &PresenceSettings,
) -> CommandResult<PresenceContext> {
    Ok(preview_context_with_game(pool, data_dir, game_id, settings)
        .await?
        .0)
}

/// Build the context a preview renders, including the card image.
///
/// Split from the command so the preview can be tested against the same image
/// resolution the poll loop uses. It used to be the one surface that never asked
/// for an image, which is why a custom cover could not be previewed at all and the
/// Image Host setting appeared to change nothing on the card. The upload cache is
/// shared, so previewing an image the live card already hosts costs no network.
async fn preview_context_with_game(
    pool: &sqlx::SqlitePool,
    data_dir: &std::path::Path,
    game_id: Option<&str>,
    settings: &PresenceSettings,
) -> CommandResult<(PresenceContext, Option<vn_core::model::Game>)> {
    // The session is made up, but the clock is real: a hardcoded date would sit
    // still forever and read as a broken tag.
    let (date, time) = match vn_core::clock::Timestamp::now() {
        Ok(now) => crate::presence::local_date_time(now),
        Err(_) => (String::new(), String::new()),
    };
    let mut loaded_game = None;
    let mut ctx = if let Some(gid) = game_id {
        let entity_id = vn_core::EntityId::parse(gid)
            .map_err(|e| CommandError::new("invalid_id", e.to_string()))?;
        match queries::get_game(pool, entity_id).await? {
            Some(game) => {
                // Reuse the same context resolution as the poll loop so unlinked games fall back to local facts.
                let mut base = presence::context_for_game(pool, &game).await;
                let chapter = if game.vndb_id.is_some() {
                    Some("Chapter 1".to_string())
                } else {
                    None
                };
                base.rpc_image = presence::ensure_rpc_image(data_dir, &game, settings).await;
                let resolved = PresenceContext {
                    exe_name: "game.exe".to_string(),
                    elapsed_time: "01:23".to_string(),
                    chapter,
                    route: Some("Common Route".to_string()),
                    session_start_epoch: Some(1_700_000_000),
                    ..base
                };
                loaded_game = Some(game);
                resolved
            }
            // A game row that vanished between the picker opening and the preview
            // is not an error worth a red banner; show the sample instead.
            None => sample_preview_context(),
        }
    } else {
        sample_preview_context()
    };
    ctx.date = date;
    ctx.time = time;
    Ok((ctx, loaded_game))
}

/// Synthetic preview session without cover URLs (avoids unrequested VNDB CDN loads on settings open; caller fills `date`/`time`).
fn sample_preview_context() -> PresenceContext {
    PresenceContext {
        vn_name: "Steins;Gate".to_string(),
        activity_name: "Steins;Gate".to_string(),
        exe_name: "Gate.exe".to_string(),
        game_key: "steins-gate".to_string(),
        window_title: "STEINS;GATE".to_string(),
        large_text: "Steins;Gate".to_string(),
        vndb_id: Some("v2002".to_string()),
        vndb_url: Some("https://vndb.org/v2002".to_string()),
        vndb_rating: Some("8.86".to_string()),
        my_rating: Some("9.5".to_string()),
        vndb_developer: Some("5pb. / Nitroplus".to_string()),
        vndb_status: Some("Reading".to_string()),
        vndb_length: Some("Very Long (>50h)".to_string()),
        vndb_year: Some("2009".to_string()),
        vndb_released: Some("2009-10-15".to_string()),
        title_original: Some("シュタインズ・ゲート".to_string()),
        title_english: Some("STEINS;GATE".to_string()),
        title_romaji: Some("Steins;Gate".to_string()),
        title_japanese: Some("シュタインズ・ゲート".to_string()),
        status: Some("Reading".to_string()),
        playtime: Some("42:17".to_string()),
        elapsed_time: "02:45".to_string(),
        date: String::new(),
        time: String::new(),
        chapter: Some("Chapter 3: Butterfly Effect's Divergence".to_string()),
        route: Some("Main Route".to_string()),
        cover_url: None,
        is_cover_explicit: false,
        rpc_image: None,
        exe_icon: None,
        session_start_epoch: Some(1_700_000_000),
        vndb_linked: true,
        is_unfocused: false,
        cycle_index: 0,
        state_cycle_index: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_client_id_means_the_default() {
        assert_eq!(validate_client_id("   ").expect("blank is allowed"), "");
    }

    #[test]
    fn customization_validates_assets_buttons_and_limits_before_saving() {
        let mut settings = PresenceSettings {
            small_image: " reading ".into(),
            use_custom_buttons: true,
            custom_buttons: vec![vn_core::presence::PresenceButton {
                label: " VNDB ".into(),
                url: "{vndb_url}".into(),
            }],
            ..Default::default()
        };
        validate_customization(&mut settings).expect("valid assets and token URL");
        assert_eq!(settings.small_image, "reading");
        assert_eq!(settings.custom_buttons[0].label, "VNDB");
        for bad in [
            "javascript:alert(1)",
            "https://example.com/\nother",
            "https:///",
            "file:///image.png",
        ] {
            let mut invalid = settings.clone();
            invalid.small_image = bad.into();
            assert!(validate_customization(&mut invalid).is_err(), "{bad}");
            invalid.small_image = "reading".into();
            invalid.custom_buttons[0].url = bad.into();
            assert!(validate_customization(&mut invalid).is_err(), "{bad}");
        }
        settings.custom_buttons = vec![
            vn_core::presence::PresenceButton {
                label: "Go".into(),
                url: "https://example.com".into()
            };
            3
        ];
        assert!(validate_customization(&mut settings).is_err());
    }

    #[test]
    fn a_numeric_snowflake_is_accepted_and_trimmed() {
        assert_eq!(
            validate_client_id(" 1563096795532230756 ").expect("valid"),
            "1563096795532230756"
        );
    }

    #[test]
    fn anything_that_cannot_connect_is_rejected_at_save() {
        for bad in [
            "abc",
            "12345",
            "1563096795532230756x",
            "1563 0967 9553 2230",
            "-1563096795532230756",
        ] {
            assert!(validate_client_id(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn a_blank_profile_link_is_allowed_and_means_no_button() {
        assert_eq!(validate_profile_link("   ").expect("blank"), "");
    }

    #[test]
    fn a_bare_user_id_is_expanded_to_the_profile_url() {
        assert_eq!(
            validate_profile_link("u123456").expect("bare id"),
            "https://vndb.org/u123456"
        );
    }

    #[test]
    fn a_vndb_profile_url_is_accepted() {
        assert_eq!(
            validate_profile_link("https://vndb.org/u123456").expect("valid"),
            "https://vndb.org/u123456"
        );
    }

    #[test]
    fn anything_that_is_not_an_https_vndb_link_is_rejected_at_save() {
        // The link becomes a Discord button URL. Saving something that can never
        // render leaves the user fiddling with the wrong switch.
        for bad in [
            "javascript:alert(1)",
            "http://vndb.org/u1",
            "https://example.com/u1",
            "https://vndb.org.evil.test/u1",
            "file:///C:/secrets.txt",
            "u12x456",
        ] {
            assert!(
                validate_profile_link(bad).is_err(),
                "{bad:?} must be rejected"
            );
        }
    }

    /// A database holding one hand-added game with a custom cover on disk.
    async fn custom_cover_fixture(tag: &str) -> (crate::db::Db, std::path::PathBuf, String) {
        let db = crate::db::Db::open_memory().await.expect("db");
        let root = std::env::temp_dir().join(format!("vnt-preview-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = crate::vndb::images::ImageStore::new(&root);
        std::fs::create_dir_all(store.custom_dir()).expect("custom dir");

        let id = "01a151db-7777-7000-8000-000000000001".to_string();
        std::fs::write(store.custom_cover_path(&id), b"jpeg-bytes").expect("cover file");
        sqlx::query(
            "INSERT INTO games (id, title, status, custom_cover_path, updated_at, device_id)              VALUES (?, 'Saku Saku', 'playing', ?, 1, 'dev')",
        )
        .bind(&id)
        .bind(crate::vndb::images::ImageStore::custom_relative(&id))
        .execute(db.pool())
        .await
        .expect("insert game");
        (db, root, id)
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn the_default_executable_icon_preview_stays_local_without_an_image_host() {
        let db = crate::db::Db::open_memory().await.unwrap();
        let game_id = "01a151db-7777-7000-8000-000000000099";
        sqlx::query("INSERT INTO games (id, title, status, updated_at, device_id) VALUES (?, 'Local VN', 'playing', 1, 'dev')")
            .bind(game_id).execute(db.pool()).await.unwrap();
        let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/icon.ico");
        crate::tracking::mapping::add_executable(
            db.pool(),
            &vn_core::DeviceId::parse("dev").unwrap(),
            vn_core::clock::Timestamp::from_millis(1),
            vn_core::EntityId::parse(game_id).unwrap(),
            &icon.to_string_lossy(),
        )
        .await
        .unwrap();
        let settings = PresenceSettings {
            show_cover: false,
            ..Default::default()
        };
        let activity = preview_card_activity(
            db.pool(),
            std::path::Path::new("."),
            Some(game_id),
            &settings,
            None,
            None,
        )
        .await
        .unwrap();
        let image = activity.small_image.expect("local executable icon");
        assert!(image.starts_with("data:image/png;base64,"));
        assert_eq!(activity.small_text.as_deref(), Some("icon.ico"));
        assert!(activity.large_image.is_none());
        let disabled = preview_card_activity(
            db.pool(),
            std::path::Path::new("."),
            Some(game_id),
            &PresenceSettings {
                use_exe_icon: false,
                ..settings
            },
            None,
            None,
        )
        .await
        .unwrap();
        assert!(disabled.small_image.is_none());
    }

    /// The bug this covers: the preview never asked for an image at all, so a game
    /// whose card shows a custom cover previewed as a blank placeholder and the
    /// Image Host setting looked like it did nothing.
    #[tokio::test]
    async fn the_preview_shows_the_hosted_custom_cover_the_live_card_publishes() {
        let (db, root, game_id) = custom_cover_fixture("parity").await;
        let settings = PresenceSettings {
            enabled: true,
            show_cover: true,
            rpc_image_host: vn_core::presence::RpcImageHost::Catbox,
            ..Default::default()
        };

        // Stand in for the upload the live poll would have made for this exact
        // image, so the preview is exercised without reaching catbox.
        let source = crate::vndb::images::ImageStore::new(&root).custom_cover_path(&game_id);
        let key = crate::presence::image_cache_key(&settings, &source, false);
        crate::presence::upload::shared_cache().seed(&key, "https://catbox.moe/custom.jpg");

        let ctx = preview_context(db.pool(), &root, Some(&game_id), &settings)
            .await
            .expect("preview context");
        assert_eq!(
            ctx.rpc_image.as_deref(),
            Some("https://catbox.moe/custom.jpg"),
            "the preview resolves the same hosted image the card uses"
        );
        // And it reaches the rendered card, which is what the panel paints.
        let activity = build_activity(&settings, &ctx);
        assert_eq!(
            activity.large_image.as_deref(),
            Some("https://catbox.moe/custom.jpg")
        );

        // Turning cover art off removes it, from the same context.
        let off = PresenceSettings {
            show_cover: false,
            ..settings
        };
        assert_eq!(build_activity(&off, &ctx).large_image, None);

        let _ = std::fs::remove_dir_all(&root);
    }

    /// With no image host configured nothing is uploaded and nothing is shown for
    /// a custom cover, which is exactly what the live card does: the preview must
    /// not invent an image Discord will never have.
    #[tokio::test]
    async fn a_preview_without_an_image_host_claims_no_cover_it_cannot_send() {
        let (db, root, game_id) = custom_cover_fixture("nohost").await;
        let settings = PresenceSettings {
            enabled: true,
            show_cover: true,
            rpc_image_host: vn_core::presence::RpcImageHost::None,
            ..Default::default()
        };
        let ctx = preview_context(db.pool(), &root, Some(&game_id), &settings)
            .await
            .expect("preview context");
        assert!(ctx.rpc_image.is_none());
        assert_eq!(build_activity(&settings, &ctx).large_image, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_preview_sample_never_points_at_a_remote_image() {
        let ctx = sample_preview_context();
        assert!(ctx.cover_url.is_none());
        let act = build_activity(&PresenceSettings::default(), &ctx);
        assert!(act.large_image.is_none());
    }

    #[tokio::test]
    async fn preview_card_activity_inlines_hosted_custom_cover_and_falls_back_to_vndb_when_host_is_disabled()
     {
        let (db, root, game_id) = custom_cover_fixture("webview-inline").await;
        sqlx::query(
            "UPDATE games SET vndb_id = 'v100', cover_url = 'https://t.vndb.org/cv/01/100.jpg', cover_sexual = 0, cover_violence = 0 WHERE id = ?",
        )
        .bind(&game_id)
        .execute(db.pool())
        .await
        .expect("update game vndb cover");

        // 1. When image host is None, custom cover is not used and safe VNDB cover is shown.
        let no_host = PresenceSettings {
            enabled: true,
            show_cover: true,
            rpc_image_host: vn_core::presence::RpcImageHost::None,
            ..Default::default()
        };
        let fallback_act =
            preview_card_activity(db.pool(), &root, Some(&game_id), &no_host, Some(0), Some(0))
                .await
                .expect("preview without host");
        assert_eq!(
            fallback_act.large_image.as_deref(),
            Some("https://t.vndb.org/cv/01/100.jpg")
        );

        // 2. When Catbox is enabled and the upload succeeds, the preview card inlines
        //    the local cover bytes as a data URL so Android WebView does not depend
        //    on OS DNS resolving files.catbox.moe.
        let catbox = PresenceSettings {
            enabled: true,
            show_cover: true,
            rpc_image_host: vn_core::presence::RpcImageHost::Catbox,
            ..Default::default()
        };
        let source = crate::vndb::images::ImageStore::new(&root).custom_cover_path(&game_id);
        let key = crate::presence::image_cache_key(&catbox, &source, false);
        crate::presence::upload::shared_cache().seed(&key, "https://files.catbox.moe/custom.jpg");

        let hosted_act =
            preview_card_activity(db.pool(), &root, Some(&game_id), &catbox, Some(0), Some(0))
                .await
                .expect("preview with catbox");
        assert_eq!(
            hosted_act.large_image.as_deref(),
            Some("data:image/jpeg;base64,anBlZy1ieXRlcw==")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn the_preview_paints_a_cached_vndb_cover_instead_of_its_remote_url() {
        let db = crate::db::Db::open_memory().await.expect("db");
        let root = std::env::temp_dir().join(format!("vnt-preview-cached-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = crate::vndb::images::ImageStore::new(&root);
        store.ensure().expect("image dir");

        let id = "01a151db-7777-7000-8000-000000000002".to_string();
        sqlx::query(
            "INSERT INTO games (id, title, status, vndb_id, cover_url, cover_sexual, cover_violence, updated_at, device_id)              VALUES (?, 'Saku Saku', 'playing', 'v100', 'https://t.vndb.org/cv/01/100.jpg', 0, 0, 1, 'dev')",
        )
        .bind(&id)
        .execute(db.pool())
        .await
        .expect("insert game");

        let settings = PresenceSettings {
            enabled: true,
            show_cover: true,
            rpc_image_host: vn_core::presence::RpcImageHost::None,
            ..Default::default()
        };

        // Nothing cached yet: Discord can still fetch the remote cover, so the
        // preview keeps that URL rather than showing nothing.
        let uncached =
            preview_card_activity(db.pool(), &root, Some(&id), &settings, Some(0), Some(0))
                .await
                .expect("preview without cache");
        assert_eq!(
            uncached.large_image.as_deref(),
            Some("https://t.vndb.org/cv/01/100.jpg")
        );

        // With the cover downloaded, the preview paints it from disk.
        let mut jpeg = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            40,
            60,
            image::Rgb([40, 120, 200]),
        ))
        .write_to(
            &mut std::io::Cursor::new(&mut jpeg),
            image::ImageFormat::Jpeg,
        )
        .expect("encode cover");
        std::fs::write(store.cover_path("v100"), &jpeg).expect("cache cover");

        let cached =
            preview_card_activity(db.pool(), &root, Some(&id), &settings, Some(0), Some(0))
                .await
                .expect("preview with cache");
        let data_url = cached.large_image.expect("cached cover is inlined");
        assert!(
            data_url.starts_with("data:image/jpeg;base64,"),
            "expected an inlined cover, got {data_url}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn preview_card_activity_respects_english_romaji_and_japanese_title_language() {
        let db = crate::db::Db::open_memory().await.expect("db");
        let id = "01a151db-7777-7000-8000-000000000003".to_string();
        sqlx::query(
            "INSERT INTO games (id, title, title_original, vndb_id, status, updated_at, device_id) \
             VALUES (?, 'Ao no Kanata no Four Rhythm', '蒼の彼方のフォーリズム', 'v12849', 'playing', 1, 'dev')",
        )
        .bind(&id)
        .execute(db.pool())
        .await
        .expect("insert game");
        let titles_json = serde_json::json!([
            {"lang": "en", "title": "Aokana: Four Rhythms Across the Blue", "latin": null, "official": true, "main": false},
            {"lang": "ja", "title": "蒼の彼方のフォーリズム", "latin": "Ao no Kanata no Four Rhythm", "official": true, "main": true}
        ])
        .to_string();
        sqlx::query(
            "INSERT INTO vndb_details (vn_id, title, alttitle, titles_json, olang, developers_json, fetched_at) \
             VALUES ('v12849', 'Ao no Kanata no Four Rhythm', '蒼の彼方のフォーリズム', ?, 'ja', '[]', 1)",
        )
        .bind(&titles_json)
        .execute(db.pool())
        .await
        .expect("insert vndb_details");

        for (lang, expected) in [
            (
                vn_core::presence::PresenceTitleLanguage::English,
                "Aokana: Four Rhythms Across the Blue",
            ),
            (
                vn_core::presence::PresenceTitleLanguage::Romaji,
                "Ao no Kanata no Four Rhythm",
            ),
            (
                vn_core::presence::PresenceTitleLanguage::Japanese,
                "蒼の彼方のフォーリズム",
            ),
        ] {
            let settings = PresenceSettings {
                enabled: true,
                title_language: lang,
                ..Default::default()
            };
            let act = preview_card_activity(
                db.pool(),
                std::path::Path::new("."),
                Some(&id),
                &settings,
                None,
                None,
            )
            .await
            .expect("preview");
            assert_eq!(act.name.as_deref(), Some(expected), "{lang:?}");
        }

        // Sample preview (no game selected) also fills all three variants.
        let sample_ja = preview_card_activity(
            db.pool(),
            std::path::Path::new("."),
            None,
            &PresenceSettings {
                enabled: true,
                title_language: vn_core::presence::PresenceTitleLanguage::Japanese,
                ..Default::default()
            },
            None,
            None,
        )
        .await
        .expect("sample preview");
        assert_eq!(sample_ja.name.as_deref(), Some("シュタインズ・ゲート"));
    }
}
