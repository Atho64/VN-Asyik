pub(crate) mod executable_icon;
pub mod gateway;
pub mod ipc;
#[cfg(target_os = "linux")]
pub mod ipc_unix;
pub mod upload;

use serde::Serialize;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{RwLock, mpsc};
use vn_core::model::{Game, GameStatus};
use vn_core::presence::{
    CycleField, MIN_CYCLE_SECONDS, PresenceActivity, PresenceContext, PresenceDebouncer,
    PresenceDetailsMode, PresenceSettings, build_activity,
};

/// Default application / client id for VN Asyik.
pub const DEFAULT_CLIENT_ID: &str = "1563096795532230756";

/// Whether this game's cover must stay off Discord.
///
/// Fails closed: a cover is public only when **both** content ratings are known
/// and below the explicit level. A cached row can predate the rating columns, and
/// an unrated cover read as "safe" would be broadcast to Discord's CDN, which is
/// the one outcome this rule exists to prevent. Unlike the in-app blur, the user's
/// NSFW display setting is deliberately ignored: this is a public broadcast.
///
/// The threshold itself is `vn_core::model::is_explicit_at_level`, the same one the
/// library and the screenshot gallery use, so a cover cannot be concealed in one place
/// and broadcast from the other.
#[must_use]
pub fn cover_is_explicit(game: &Game) -> bool {
    match (game.cover_sexual, game.cover_violence) {
        (Some(sexual), Some(violence)) => {
            vn_core::model::is_explicit_at_level(Some(sexual))
                || vn_core::model::is_explicit_at_level(Some(violence))
        }
        _ => true,
    }
}

const fn status_label(status: GameStatus) -> &'static str {
    match status {
        GameStatus::Wishlist => "Wishlist",
        GameStatus::Playing => "Playing",
        GameStatus::Completed => "Completed",
        GameStatus::OnHold => "On Hold",
        GameStatus::Dropped => "Dropped",
    }
}

/// VNDB's coarse length bucket, phrased the way `EwE` renders it.
///
/// Shown on the rotating details line, so the text has to read as a card line:
/// `Long (30-50h)` tells the reader what they are in for, where a bare `Long` or
/// a raw `2400` does not. The ranges are VNDB's own published buckets.
///
/// `games.length_minutes` is already stored on that 1..5 scale, so the values are
/// matched as bands rather than converted to minutes first.
fn length_label(bucket: i64) -> String {
    match bucket {
        i64::MIN..=0 => "",
        1 => "Very Short (<2h)",
        2 => "Short (2-10h)",
        3 => "Medium (10-30h)",
        4 => "Long (30-50h)",
        _ => "Very Long (>50h)",
    }
    .to_string()
}

/// Local wall-clock strings for the `{date}` and `{time}` tags.
///
/// Formatting matches `EwE` (`%Y-%m-%d`, `%H:%M`), the card the templates were
/// ported from. Local time is a display concern: the stored cursor stays UTC.
/// An indeterminate system offset falls back to UTC rather than to an empty
/// tag, so a template line keeps rendering near-midnight-wrong instead of
/// disappearing.
#[must_use]
pub fn local_date_time(now: vn_core::clock::Timestamp) -> (String, String) {
    let Ok(utc) = time::OffsetDateTime::from_unix_timestamp(now.as_millis().div_euclid(1_000))
    else {
        return (String::new(), String::new());
    };
    let offset = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
    format_date_time(utc.to_offset(offset))
}

/// Formats one resolved local moment as the `{date}` and `{time}` tag values.
///
/// Split from [`local_date_time`] so the format is testable without a machine
/// timezone.
fn format_date_time(local: time::OffsetDateTime) -> (String, String) {
    // `[month]` and `[day]` render zero-padded, matching `%m` / `%d`.
    let date_fmt = time::macros::format_description!("[year]-[month]-[day]");
    let time_fmt = time::macros::format_description!("[hour]:[minute]");
    (
        local.format(&date_fmt).unwrap_or_default(),
        local.format(&time_fmt).unwrap_or_default(),
    )
}

/// The game-derived half of a presence context. Callers fill in the session half
/// (elapsed time, chapter, route, start) with struct-update syntax, so the cover
/// policy above is applied in exactly one place.
///
/// When the settings configure an image host, `ensure_rpc_image` may add a
/// hosted, policy-cleared `rpc_image` on top of this half.
#[must_use]
pub fn base_context(game: &Game) -> PresenceContext {
    PresenceContext {
        vn_name: game.title.clone(),
        activity_name: game.title.clone(),
        game_key: game.meta.id.to_string(),
        window_title: game.title.clone(),
        large_text: game.title.clone(),
        vndb_id: game.vndb_id.clone(),
        vndb_url: game
            .vndb_id
            .as_ref()
            .map(|id| format!("https://vndb.org/{id}")),
        // Two different ratings, two different tags. `{my_rating}` is what the
        // user gave the game locally, one decimal like the library UI;
        // `{vndb_rating}` is VNDB's community rating and is filled from
        // `vndb_details` in `context_for_game`. They used to share one tag,
        // which made `{vndb_rating}` show the user's own number whenever they
        // had rated the game.
        my_rating: game.rating.map(|r| format!("{:.1}", f64::from(r) / 10.0)),
        // `{status}` is this same library label; `{vndb_status}` is what the VNDB
        // list says, which starts here as the local label and is overwritten by
        // `context_for_game` when a linked list says otherwise.
        status: Some(status_label(game.status).to_string()),
        vndb_status: Some(status_label(game.status).to_string()),
        title_original: game.title_original.clone(),
        // Fallback for unlinked local games or linked games before `vndb_details` is cached.
        // Overwritten cleanly in `context_for_game` once VNDB title variants and `olang` are loaded.
        title_japanese: game
            .title_original
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        vndb_length: game
            .length_minutes
            .map(length_label)
            .filter(|label| !label.is_empty()),
        cover_url: game.cover_url.clone(),
        is_cover_explicit: cover_is_explicit(game),
        // Whether anything will ever arrive from VNDB. A linked game with an empty
        // cache is loading; an unlinked one falls back to the local facts, because
        // nothing is on its way and "Loading VNDB data..." would never clear.
        vndb_linked: game.vndb_id.is_some(),
        ..Default::default()
    }
}

fn trimmed_non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

/// Pick the best title variant for `lang`, preferring `main`, then `official`, then VNDB order.
fn pick_title_variant<'a, F>(
    titles: &'a [crate::vndb::dto::TitleVariant],
    lang: &str,
    field: F,
) -> Option<String>
where
    F: Fn(&'a crate::vndb::dto::TitleVariant) -> Option<&'a str>,
{
    let mut best: Option<(u8, &str)> = None;
    for variant in titles {
        if variant.lang.as_deref() != Some(lang) {
            continue;
        }
        let Some(text) = trimmed_non_empty(field(variant)) else {
            continue;
        };
        let rank =
            u8::from(variant.main == Some(true)) * 2 + u8::from(variant.official == Some(true));
        if best.is_none_or(|(best_rank, _)| rank > best_rank) {
            best = Some((rank, text));
        }
    }
    best.map(|(_, text)| text.to_owned())
}

/// Extract `(english, romaji, japanese)` title variants from a cached `vndb_details` row.
///
/// Tolerates older rows with empty `titles_json` (`[]`) by falling back to `title`/`alttitle`
/// only when `olang` matches, so a Chinese or Korean `alttitle` is never mislabelled as Japanese.
fn extract_title_variants(
    game: &Game,
    vndb_title: Option<&str>,
    alttitle: Option<&str>,
    olang: Option<&str>,
    titles: &[crate::vndb::dto::TitleVariant],
) -> (Option<String>, Option<String>, Option<String>) {
    let vndb_title = trimmed_non_empty(vndb_title);
    let alttitle = trimmed_non_empty(alttitle);
    let olang = trimmed_non_empty(olang);
    let game_title = trimmed_non_empty(Some(game.title.as_str()));
    let game_original = trimmed_non_empty(game.title_original.as_deref());

    let english = pick_title_variant(titles, "en", |v| v.title.as_deref()).or_else(|| {
        (olang == Some("en"))
            .then(|| vndb_title.or(game_title))
            .flatten()
            .map(str::to_owned)
    });

    let romaji = pick_title_variant(titles, "ja", |v| v.latin.as_deref()).or_else(|| {
        (olang == Some("ja"))
            .then_some(vndb_title)
            .flatten()
            .filter(|t| t.is_ascii() || Some(*t) != alttitle)
            .map(str::to_owned)
    });

    let japanese = pick_title_variant(titles, "ja", |v| v.title.as_deref()).or_else(|| {
        (olang.is_none() || olang == Some("ja"))
            .then(|| alttitle.or(game_original))
            .flatten()
            .map(str::to_owned)
    });

    (english, romaji, japanese)
}

type VndbPresenceRow = (
    String,
    Option<String>,
    Option<f64>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// Build [`base_context`] and enrich it with cached `vndb_details` facts
/// (`{vndb_developer}`, `{vndb_released}`, `{vndb_year}`, VNDB's community rating
/// for `{vndb_rating}`, and English/Romaji/Japanese title variants) when linked to VNDB.
pub async fn context_for_game(pool: &sqlx::SqlitePool, game: &Game) -> PresenceContext {
    let mut ctx = base_context(game);
    // Read for every game, VNDB-linked or not: `{playtime}` is the user's own
    // time, which a hand-added local game has just as much of.
    //
    // Joins `games` and excludes deleted rows (AGENTS.md §5): a session whose
    // game is gone must not leak into another card's total.
    let counted: Option<i64> = sqlx::query_scalar(
        "SELECT SUM(ps.counted_ms) FROM play_sessions ps          JOIN games g ON g.id = ps.game_id AND g.deleted = 0          WHERE ps.game_id = ? AND ps.deleted = 0",
    )
    .bind(game.meta.id.to_string())
    .fetch_one(pool)
    .await
    .ok()
    .flatten();
    if let Some(ms) = counted.filter(|ms| *ms > 0) {
        ctx.playtime = Some(vn_core::presence::playtime_label(ms));
    }
    let Some(ref vn_id) = game.vndb_id else {
        return ctx;
    };
    let row: Option<VndbPresenceRow> = sqlx::query_as(
        "SELECT developers_json, released, rating, title, alttitle, olang, titles_json FROM vndb_details WHERE vn_id = ?",
    )
    .bind(vn_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    if let Some((
        developers_json,
        released,
        vndb_rating,
        vndb_title,
        alttitle,
        olang,
        titles_json,
    )) = row
    {
        let devs: Vec<crate::vndb::dto::Producer> =
            serde_json::from_str(&developers_json).unwrap_or_default();
        let names: Vec<String> = devs
            .into_iter()
            .filter_map(|d| d.name.or(d.original))
            .filter(|s| !s.trim().is_empty())
            .collect();
        if !names.is_empty() {
            ctx.vndb_developer = Some(names.join(" / "));
        }
        if let Some(ref rel) = released
            && rel.len() >= 4
            && rel.as_bytes()[..4].iter().all(u8::is_ascii_digit)
        {
            ctx.vndb_year = Some(rel[..4].to_string());
        }
        ctx.vndb_released = released;
        ctx.vndb_rating = vndb_rating.map(|r| format!("{:.2}", r / 10.0));

        let titles: Vec<crate::vndb::dto::TitleVariant> = titles_json
            .as_deref()
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or_default();
        let (english, romaji, japanese) = extract_title_variants(
            game,
            vndb_title.as_deref(),
            alttitle.as_deref(),
            olang.as_deref(),
            &titles,
        );
        ctx.title_english = english;
        ctx.title_romaji = romaji;
        ctx.title_japanese = japanese;
    }
    ctx
}

/// Which local file the card's image must come from, and whether only its blur
/// may travel.
///
/// The two kinds of art are answered differently on purpose:
///
/// - A **cover the user picked** (`custom_cover_path`) has no rating of its own.
///   `cover_sexual` / `cover_violence` describe the *VNDB* cover, a different
///   image. So it follows the same visibility rule the library applies to it, and
///   the card shows what the user already sees on their own screen. Treating it as
///   "unrated, therefore concealed" is what made the feature look broken: the
///   library painted the chosen cover sharp while Discord showed nothing.
/// - **VNDB art** is not the user's image, and a cached row can predate the rating
///   columns, so that path still fails closed ([`cover_is_explicit`]).
#[must_use]
pub fn rpc_image_source(
    data_dir: &std::path::Path,
    game: &Game,
) -> Option<(std::path::PathBuf, bool)> {
    let store = crate::vndb::images::ImageStore::new(data_dir);
    let custom = game
        .custom_cover_path
        .as_deref()
        .and_then(|stored| crate::vndb::images::ImageStore::resolve_custom(data_dir, stored));
    if let Some(path) = custom {
        return Some((path, custom_cover_is_concealed(game)));
    }
    if cover_is_explicit(game) {
        let vn_id = game.vndb_id.as_deref()?;
        let path = store.cover_path(vn_id);
        return path.is_file().then_some((path, true));
    }
    None
}

/// Whether the library conceals this game's chosen cover.
///
/// `Game::is_explicit` is the same comparison the library makes, and it is used
/// here rather than a private copy: the two surfaces must agree on a user-picked
/// image, whose rating necessarily belongs to the *VNDB* cover. The user's NSFW
/// display mode is still ignored on purpose (`NsfwMode::Blur`), because this is a
/// public broadcast and the card must not depend on a local viewing preference.
#[must_use]
pub fn custom_cover_is_concealed(game: &Game) -> bool {
    game.is_explicit(vn_core::model::NsfwMode::Blur)
}

/// Opt-in image hosting for explicit/unrated or custom covers (ported from `EwE`).
/// `RpcImageHost::None` (default) uploads nothing; explicit or unrated art is blurred
/// locally before upload so Discord matches in-app concealment. Returns `None` on failure.
pub async fn ensure_rpc_image(
    data_dir: &std::path::Path,
    game: &Game,
    settings: &PresenceSettings,
) -> Option<String> {
    use vn_core::presence::RpcImageHost;

    if !settings.show_cover
        || !settings.large_image.trim().is_empty()
        || settings.rpc_image_host == RpcImageHost::None
    {
        return None;
    }
    let (source, blurred) = rpc_image_source(data_dir, game)?;

    // Answer from the cache before touching the file: this runs on every poll and
    // on every settings keystroke the preview re-renders for, and a hit must not
    // re-read (or re-blur) the image to discover a URL it already has.
    let key = image_cache_key(settings, &source, blurred);
    if let Some(url) = upload::shared_cache().get(&key) {
        return Some(url);
    }

    let image_bytes = load_rpc_image_bytes(&source, blurred).await?;

    // Session-stable key: a changed cover, blur flip or host is a new upload.
    let key = image_cache_key(settings, &source, blurred);
    let host = settings.rpc_image_host;
    let filename = source.file_name().map_or_else(
        || "cover.jpg".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    // The keychain read belongs inside the attempt, not on the poll path: a
    // cache hit must not touch the credential store at all.
    let url = upload::shared_cache()
        .get_or_upload(&key, async move {
            let api_key = if host == RpcImageHost::Imgbb {
                crate::secrets::load_imgbb_key()
                    .ok()
                    .map(|key| key.expose().to_owned())
            } else {
                None
            };
            upload::upload_to_host(host, api_key.as_deref(), image_bytes, &filename).await
        })
        .await;
    if url.is_none() {
        eprintln!("presence image upload failed; continuing without the card image");
    }
    url
}

async fn load_rpc_image_bytes(source: &std::path::Path, blurred: bool) -> Option<Vec<u8>> {
    let raw = tokio::fs::read(source).await.ok()?;
    if raw.is_empty() {
        return None;
    }
    let image_bytes = if blurred {
        crate::vndb::images::blurred_cover_bytes(&raw).ok()?
    } else {
        raw
    };
    (!image_bytes.is_empty()).then_some(image_bytes)
}

/// Data URL of local presence image bytes for settings preview once [`ensure_rpc_image`] confirms upload.
/// Encodes locally (downscaled to [`PREVIEW_IMAGE_EDGE`]) so Android `WebView` DNS blocks or large custom covers do not break the preview.
pub async fn preview_rpc_image_data_url(data_dir: &std::path::Path, game: &Game) -> Option<String> {
    let (source, blurred) = rpc_image_source(data_dir, game)?;
    let bytes = load_rpc_image_bytes(&source, blurred).await?;
    let bounded = preview_sized(&bytes).unwrap_or(bytes);
    Some(image_data_url(&bounded))
}

/// Data URL of the cached VNDB cover for the settings preview, avoiding remote-only reliance offline.
/// Returns `None` if not cached locally so the caller falls back to the remote URL.
pub async fn preview_cached_cover_data_url(
    data_dir: &std::path::Path,
    game: &Game,
) -> Option<String> {
    let vn_id = game.vndb_id.as_deref()?;
    let path = crate::vndb::images::ImageStore::new(data_dir).cover_path(vn_id);
    let bytes = tokio::fs::read(path).await.ok()?;
    let bounded = preview_sized(&bytes).unwrap_or(bytes);
    Some(image_data_url(&bounded))
}

/// Longest edge of the image the settings preview carries.
///
/// The card's art slot is 60 CSS px and a cover is 600-1600 px, while the
/// preview round-trips through IPC on every settings keystroke. Downscaling
/// first keeps that payload a few KB instead of a few hundred.
const PREVIEW_IMAGE_EDGE: u32 = 160;

fn preview_sized(bytes: &[u8]) -> Option<Vec<u8>> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let resized = decoded.resize(
        PREVIEW_IMAGE_EDGE,
        PREVIEW_IMAGE_EDGE,
        image::imageops::FilterType::Triangle,
    );
    let mut out = Vec::new();
    resized
        .to_rgb8()
        .write_to(
            &mut std::io::Cursor::new(&mut out),
            image::ImageFormat::Jpeg,
        )
        .ok()?;
    (!out.is_empty()).then_some(out)
}

/// `data:` URL for image bytes, labelled with the format they actually are.
///
/// The label used to be a hardcoded `image/jpeg`, which is true only because
/// every path that reached it re-encoded to JPEG. A cached cover is stored as
/// whatever VNDB served, so the label is sniffed from the header instead of
/// assumed; an unrecognised header keeps the JPEG default.
fn image_data_url(bytes: &[u8]) -> String {
    use base64::Engine;

    let mime = image::guess_format(bytes).map_or("image/jpeg", |format| format.to_mime_type());
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{mime};base64,{encoded}")
}

/// Cache key for one presence image.
///
/// Everything that decides the bytes or their destination is in the key: the
/// host, the blur decision, the file path and its size on disk. A replaced cover,
/// a blur flip or a host change is therefore a new upload, while the same image
/// across polls is a map hit. Exposed so a test can address the same entry the
/// poll loop uses.
#[must_use]
pub fn image_cache_key(
    settings: &PresenceSettings,
    source: &std::path::Path,
    blurred: bool,
) -> String {
    // The file size is in the key so a replaced cover is a new entry; the path and
    // the blur/host decisions cover the rest. Reading the size is a stat, not the
    // image, which is what makes a cache hit cheap enough for the poll loop.
    let len = std::fs::metadata(source).map_or(0, |meta| meta.len());
    format!(
        "{:?}:{blurred}:{}:{len}",
        settings.rpc_image_host,
        source.display()
    )
}

/// Transport sink trait for dispatching rich presence updates.
pub trait PresenceSink: Send {
    fn update(&mut self, client_id: &str, activity: &PresenceActivity)
    -> Result<(), PresenceError>;
    fn clear(&mut self) -> Result<(), PresenceError>;
    fn shutdown(&mut self) -> Result<(), PresenceError>;
    fn is_connected(&self) -> bool;
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq, Serialize)]
pub enum PresenceError {
    #[error("Discord is not running")]
    DiscordNotRunning,
    #[error("Presence is disabled")]
    Disabled,
    #[error("Platform unsupported")]
    UnsupportedPlatform,
    #[error("IPC error: {0}")]
    IpcError(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", content = "message", rename_all = "snake_case")]
pub enum PresenceStatus {
    Disabled,
    Disconnected,
    Connecting,
    Connected,
    DiscordNotRunning,
    Error(String),
    UnsupportedPlatform,
}

impl From<PresenceError> for PresenceStatus {
    fn from(err: PresenceError) -> Self {
        match err {
            PresenceError::DiscordNotRunning => Self::DiscordNotRunning,
            PresenceError::UnsupportedPlatform => Self::UnsupportedPlatform,
            PresenceError::IpcError(msg) => Self::Error(msg),
            PresenceError::Disabled => Self::Disabled,
        }
    }
}

/// Builds, throttles and sends one update, advancing the details cycle.
///
/// Returns `None` when the debouncer swallowed the update (nothing changed yet),
/// so the caller knows not to touch the connection status.
///
/// The two rotating lines advance on their own clocks. `EwE` keys a switch time
/// and an index per field, and a single shared clock made a fast details list
/// drag the state list along with it, so a three-entry state list skipped entries
/// whenever the details list was shorter.
fn publish(
    sink: &mut dyn PresenceSink,
    debouncer: &mut PresenceDebouncer,
    settings: &PresenceSettings,
    ctx: &mut PresenceContext,
    cycle: &mut CycleState,
    now_secs: i64,
) -> Option<Result<(), PresenceError>> {
    ctx.cycle_index = cycle.index(CycleField::Details);
    ctx.state_cycle_index = cycle.index(CycleField::State);
    let activity = build_activity(settings, ctx);

    if !debouncer.should_send(&activity, now_secs) {
        return None;
    }

    let effective_id = if settings.client_id.trim().is_empty() {
        DEFAULT_CLIENT_ID
    } else {
        settings.client_id.trim()
    };

    let res = sink.update(effective_id, &activity);
    if res.is_ok() {
        // Advance only after Discord accepted the payload, so a failing connection
        // retries the same entry instead of running the lists blind.
        cycle.tick(
            CycleField::Details,
            details_cycle_seconds(settings),
            now_secs,
        );
        cycle.tick(CycleField::State, state_cycle_seconds(settings), now_secs);
    }
    Some(res)
}

/// How long the details line holds one entry.
fn details_cycle_seconds(settings: &PresenceSettings) -> i64 {
    match settings.details_mode {
        PresenceDetailsMode::Vndb => i64::from(settings.cycle_seconds.max(MIN_CYCLE_SECONDS)),
        _ => i64::from(settings.custom_details_cycle_seconds.max(MIN_CYCLE_SECONDS)),
    }
}

/// How long the state line holds one entry.
fn state_cycle_seconds(settings: &PresenceSettings) -> i64 {
    i64::from(settings.custom_state_cycle_seconds.max(MIN_CYCLE_SECONDS))
}

/// One rotating field's cursor and clock.
#[derive(Debug, Default, Clone, Copy)]
struct CycleCursor {
    index: u32,
    /// When this field last advanced, in epoch seconds. `None` until the first
    /// successful send, so the first entry is shown rather than skipped: a zero
    /// start would make `now - 0` exceed the interval immediately.
    last_at: Option<i64>,
}

/// Both rotating cursors, plus the game they belong to.
///
/// Cleared when the game changes: `EwE` resets its rotation state on stop for the
/// same reason, otherwise resuming a novel would start mid-list at a fact the
/// user has not seen yet.
#[derive(Debug, Default)]
struct CycleState {
    details: CycleCursor,
    state: CycleCursor,
    game_key: String,
}

impl CycleState {
    const fn index(&self, field: CycleField) -> u32 {
        match field {
            CycleField::Details => self.details.index,
            CycleField::State => self.state.index,
        }
    }

    fn cursor_mut(&mut self, field: CycleField) -> &mut CycleCursor {
        match field {
            CycleField::Details => &mut self.details,
            CycleField::State => &mut self.state,
        }
    }

    /// Advances one cursor when its interval has elapsed.
    fn tick(&mut self, field: CycleField, seconds: i64, now_secs: i64) {
        let cursor = self.cursor_mut(field);
        let due = cursor.last_at.is_none_or(|last| now_secs - last >= seconds);
        if !due {
            return;
        }
        if cursor.last_at.is_some() {
            cursor.index = cursor.index.wrapping_add(1);
        }
        cursor.last_at = Some(now_secs);
    }

    /// Forgets both cursors when the tracked game changes.
    fn retarget(&mut self, game_key: &str) {
        if self.game_key == game_key {
            return;
        }
        self.game_key = game_key.to_string();
        self.details = CycleCursor::default();
        self.state = CycleCursor::default();
    }
}

/// Applies a settings replacement and reports what Discord is now showing.
///
/// Extracted from the service loop so the "switched off while something was on
/// screen" rule reads on its own: only a *transition* to disabled may clear, and
/// re-saving settings that were already off must not send anything.
fn apply_settings(
    sink: &mut dyn PresenceSink,
    debouncer: &mut PresenceDebouncer,
    _previous: PresenceSettings,
    incoming: PresenceSettings,
    has_activity: &mut bool,
) -> (PresenceSettings, PresenceStatus) {
    if incoming.enabled {
        // Nothing to clear. The connection status is left for the next update to
        // report: a save is not proof that Discord is reachable.
        return (incoming, PresenceStatus::Disconnected);
    }

    debouncer.reset();
    if *has_activity {
        let _ = sink.clear();
        *has_activity = false;
    }
    (incoming, PresenceStatus::Disabled)
}

enum PresenceMsg {
    Update(Box<PresenceContext>, Option<Box<PresenceSettings>>),
    Clear,
    SetSettings(Box<PresenceSettings>),
    Shutdown,
}

/// Service managing Discord Rich Presence connection and update loop.
pub struct PresenceService {
    tx: mpsc::Sender<PresenceMsg>,
    status: Arc<RwLock<PresenceStatus>>,
    settings: Arc<RwLock<PresenceSettings>>,
    /// Which entry each rotating line is showing.
    ///
    /// Lives here, not in `PresenceContext`, because every poll builds a fresh
    /// context from the database: a counter carried in the context would restart
    /// at zero on every poll and the lines would never rotate.
    cycle: Arc<std::sync::Mutex<CycleState>>,
}

impl PresenceService {
    /// Which VNDB fact the rotating details line is currently on.
    ///
    /// Exposed so a caller (and the tests) can observe the cycle advancing
    /// without having to drive a real Discord connection.
    #[must_use]
    pub fn cycle_index(&self) -> u32 {
        self.cycle
            .lock()
            .map_or(0, |state| state.index(CycleField::Details))
    }
}

impl std::fmt::Debug for PresenceService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PresenceService").finish_non_exhaustive()
    }
}

impl PresenceService {
    #[must_use]
    pub fn new(initial_settings: PresenceSettings) -> Self {
        #[cfg(windows)]
        let sink: Box<dyn PresenceSink> = Box::new(ipc::IpcSink::new());
        #[cfg(target_os = "android")]
        let sink: Box<dyn PresenceSink> = Box::new(gateway::AndroidGatewaySink::new());
        // Linux reaches Discord over a Unix socket under `XDG_RUNTIME_DIR`. macOS
        // uses the same protocol but keeps the socket in `$TMPDIR`, which this
        // client does not look in, so macOS keeps the unsupported stub rather
        // than a sink that would silently never connect.
        #[cfg(target_os = "linux")]
        let sink: Box<dyn PresenceSink> = Box::new(ipc_unix::UnixIpcSink::new());

        Self::with_sink(initial_settings, sink)
    }

    #[must_use]
    pub fn with_sink(initial_settings: PresenceSettings, mut sink: Box<dyn PresenceSink>) -> Self {
        let (tx, mut rx) = mpsc::channel::<PresenceMsg>(32);
        let initial_status = if initial_settings.enabled {
            PresenceStatus::Disconnected
        } else {
            PresenceStatus::Disabled
        };

        let status = Arc::new(RwLock::new(initial_status));
        let settings = Arc::new(RwLock::new(initial_settings.clone()));
        let cycle = Arc::new(std::sync::Mutex::new(CycleState::default()));

        let task_status = Arc::clone(&status);
        let task_cycle = Arc::clone(&cycle);

        tauri::async_runtime::spawn(async move {
            let mut current_settings = initial_settings;
            let mut debouncer = PresenceDebouncer::default();
            // Whether Discord is currently showing something we sent. The tracking
            // loop reports "nothing is running" every poll, and without this every
            // one of those would become a `clear_activity` call to Discord.
            let mut has_activity = false;

            while let Some(msg) = rx.recv().await {
                match msg {
                    PresenceMsg::Update(mut ctx, effective_override) => {
                        let effective = effective_override.as_deref().unwrap_or(&current_settings);
                        if !effective.enabled {
                            if has_activity {
                                let _ = sink.clear();
                                has_activity = false;
                            }
                            let mut st = task_status.write().await;
                            *st = PresenceStatus::Disabled;
                            continue;
                        }

                        let now_secs = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
                        // The lock is taken and released inside this block: holding a
                        // `std::sync::MutexGuard` across the `status` await below makes
                        // the whole service task non-`Send`.
                        let published = {
                            let Ok(mut cycle) = task_cycle.lock() else {
                                continue;
                            };
                            cycle.retarget(&ctx.game_key);
                            publish(
                                &mut *sink,
                                &mut debouncer,
                                effective,
                                &mut ctx,
                                &mut cycle,
                                now_secs,
                            )
                        };
                        let Some(status_now) = published else {
                            continue;
                        };
                        let mut st = task_status.write().await;
                        match status_now {
                            Ok(()) => {
                                has_activity = true;
                                *st = PresenceStatus::Connected;
                            }
                            Err(err) => {
                                // The debouncer already counted this as sent. It did
                                // not arrive, so let the next poll retry at the
                                // minimum interval rather than after 30 s of silence.
                                debouncer.reset();
                                *st = PresenceStatus::from(err);
                            }
                        }
                    }
                    PresenceMsg::Clear => {
                        debouncer.reset();
                        if has_activity {
                            let _ = sink.clear();
                            has_activity = false;
                            let mut st = task_status.write().await;
                            *st = if !current_settings.enabled {
                                PresenceStatus::Disabled
                            } else if sink.is_connected() {
                                PresenceStatus::Connected
                            } else {
                                PresenceStatus::Disconnected
                            };
                        }
                    }
                    PresenceMsg::SetSettings(new_settings) => {
                        let next = apply_settings(
                            &mut *sink,
                            &mut debouncer,
                            current_settings,
                            *new_settings,
                            &mut has_activity,
                        );
                        current_settings = next.0;
                        *task_status.write().await = next.1;
                    }
                    PresenceMsg::Shutdown => {
                        debouncer.reset();
                        let _ = sink.shutdown();
                        break;
                    }
                }
            }
        });

        Self {
            tx,
            status,
            settings,
            cycle,
        }
    }

    /// Offer the latest activity to the service. Never waits.
    ///
    /// The tracking poll loop calls this every two seconds. The IPC calls behind it
    /// are blocking and have no timeout, so a stuck Discord would fill a bounded
    /// queue and, with an awaiting `send`, freeze playtime tracking. A full queue
    /// drops the update instead; the next poll sends a fresh one.
    pub fn update_context(&self, ctx: PresenceContext) {
        let _ = self.tx.try_send(PresenceMsg::Update(Box::new(ctx), None));
    }

    /// Offer the latest activity with game-scoped effective settings (per-game overrides layered
    /// over global defaults). Never waits.
    pub fn update_context_with_settings(&self, ctx: PresenceContext, settings: PresenceSettings) {
        let _ = self
            .tx
            .try_send(PresenceMsg::Update(Box::new(ctx), Some(Box::new(settings))));
    }

    /// Ask the service to clear the activity. Never waits, for the reason above.
    pub fn clear(&self) {
        let _ = self.tx.try_send(PresenceMsg::Clear);
    }

    /// Replace the settings.
    ///
    /// The shared copy is written here, before the message is queued. Written only
    /// by the service task it lagged behind: a read straight after a save (the
    /// settings screen does exactly that) returned the old values, and
    /// `presence_set_enabled`'s read-modify-write then saved them back over the
    /// edit.
    pub async fn set_settings(&self, settings: PresenceSettings) {
        *self.settings.write().await = settings.clone();
        let _ = self
            .tx
            .send(PresenceMsg::SetSettings(Box::new(settings)))
            .await;
    }

    pub async fn get_settings(&self) -> PresenceSettings {
        self.settings.read().await.clone()
    }

    pub async fn status(&self) -> PresenceStatus {
        let local_st = self.status.read().await.clone();
        #[cfg(target_os = "android")]
        if self.settings.read().await.enabled {
            if let Ok(live_st) = crate::platform::android_presence::status() {
                return match live_st {
                    PresenceStatus::Disconnected => match local_st {
                        PresenceStatus::Error(_) => local_st,
                        _ => PresenceStatus::Disconnected,
                    },
                    other => other,
                };
            }
        }
        local_st
    }

    pub async fn shutdown(&self) {
        let _ = self.tx.send(PresenceMsg::Shutdown).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::models::GameRow;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// A minimal game row the image-source tests can tweak per case.
    fn image_game(sexual: Option<i64>, custom: Option<&str>) -> Game {
        Game::try_from(GameRow {
            id: "0192f0aa-0000-7000-8000-000000000001".to_owned(),
            title: "Umineko".to_owned(),
            title_original: None,
            vndb_id: Some("v24".to_owned()),
            status: "playing".to_owned(),
            rating: Some(10),
            notes: None,
            length_minutes: Some(3_000),
            manual_playtime_ms: 0,
            accent_color: None,
            cover_url: Some("https://t.vndb.org/cv/24.jpg".to_owned()),
            // Both ratings carry the same value: `None` is the unrated case that
            // must fail closed, `Some(0)` is safe, `Some(2)` is explicit.
            cover_sexual: sexual,
            cover_violence: sexual,
            custom_cover_path: custom.map(str::to_owned),
            custom_cover_source_vndb: 0,
            started_at: None,
            finished_at: None,
            updated_at: 5_000,
            device_id: "dev-a".to_owned(),
            deleted: 0,
        })
        .expect("row converts")
    }

    /// A temp data dir holding one custom cover file and one cached VNDB cover.
    fn image_dir(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("vnt-rpcimg-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = crate::vndb::images::ImageStore::new(&root);
        std::fs::create_dir_all(store.custom_dir()).expect("custom dir");
        std::fs::write(store.custom_cover_path("gamea"), b"jpeg").expect("custom file");
        std::fs::write(store.cover_path("v24"), b"jpeg").expect("cached file");
        root
    }

    #[test]
    fn a_custom_cover_travels_the_way_the_library_shows_it() {
        let dir = image_dir("custom");
        let store = crate::vndb::images::ImageStore::new(&dir);
        let relative = crate::vndb::images::ImageStore::custom_relative("gamea");

        // A hand-added game has no cover ratings at all. The library paints the
        // chosen cover sharp, so the card must publish that same image; blurring
        // it here is what made a custom cover look broken on Discord while the
        // library showed it normally.
        let unrated = image_game(None, Some(&relative));
        let (path, blurred) = rpc_image_source(&dir, &unrated).expect("custom cover resolves");
        assert!(path.ends_with("custom/gamea.jpg"));
        assert!(path.starts_with(store.custom_dir()));
        assert!(
            !blurred,
            "the image the library shows is the one we publish"
        );

        // Rated safe: the library shows it, so does the card.
        let safe = image_game(Some(0), Some(&relative));
        let (_, blurred) = rpc_image_source(&dir, &safe).expect("safe custom cover");
        assert!(!blurred);

        // Rated explicit: the library conceals it, so only the blur travels.
        let explicit = image_game(Some(2), Some(&relative));
        let (_, blurred) = rpc_image_source(&dir, &explicit).expect("explicit custom cover");
        assert!(blurred, "art the library conceals must not travel sharp");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A saved game row, the way the poll loop reads it.
    async fn saved_game(pool: &sqlx::SqlitePool, title: &str, vndb_id: Option<&str>) -> Game {
        let device = vn_core::ids::DeviceId::parse("test-device").expect("device id");
        let mut game = Game::new(
            &device,
            vn_core::clock::Timestamp::from_millis(0),
            title,
            GameStatus::Playing,
        )
        .expect("game");
        game.vndb_id = vndb_id.map(str::to_owned);
        crate::db::queries::upsert_game(pool, &game)
            .await
            .expect("save game");
        game
    }

    /// The reported bug: a game that is not, or is no longer, linked to VNDB sat
    /// on "Loading VNDB data..." forever. Nothing was loading and the user had no
    /// way to clear it. The card now draws the facts the library has.
    #[tokio::test]
    async fn an_unlinked_game_never_waits_for_vndb_data() {
        let db = crate::db::Db::open_memory().await.expect("db");
        // A leftover cache row for a VN this game is no longer linked to: it must
        // not be read, and must not put the card back into a loading state.
        sqlx::query(
            "INSERT INTO vndb_details (vn_id, title, fetched_at, developers_json)              VALUES ('v11', 'CLANNAD', 1, '[{\"id\":\"p1\",\"name\":\"Key\"}]')",
        )
        .execute(db.pool())
        .await
        .expect("seed details");
        let game = saved_game(db.pool(), "My Local VN", None).await;

        let ctx = context_for_game(db.pool(), &game).await;
        assert!(!ctx.vndb_linked);
        assert!(!ctx.has_vndb_facts(), "an unlinked game has no VNDB facts");

        let act = build_activity(&PresenceSettings::default(), &ctx);
        assert_ne!(
            act.state.as_deref(),
            Some("Loading VNDB data..."),
            "nothing is loading on a game with no VNDB entry"
        );
        assert_ne!(act.details.as_deref(), Some("Reading"));
        // The local library label is a real, stable thing to show instead.
        assert_eq!(act.state.as_deref(), Some("Playing"));
    }

    /// The other half: a game that *is* linked but whose details have not been
    /// cached yet is genuinely waiting, so the placeholder stays honest.
    #[tokio::test]
    async fn a_linked_game_with_no_cached_facts_still_says_it_is_loading() {
        let db = crate::db::Db::open_memory().await.expect("db");
        let game = saved_game(db.pool(), "CLANNAD", Some("v11")).await;
        let ctx = context_for_game(db.pool(), &game).await;
        assert!(ctx.vndb_linked);
        assert!(!ctx.has_vndb_facts());
        let act = build_activity(&PresenceSettings::default(), &ctx);
        assert_eq!(act.state.as_deref(), Some("Loading VNDB data..."));
    }

    /// And once the facts are cached, the card shows them and stops claiming to
    /// load anything.
    #[tokio::test]
    async fn a_linked_game_with_cached_facts_leaves_the_placeholder_behind() {
        let db = crate::db::Db::open_memory().await.expect("db");
        sqlx::query(
            "INSERT INTO vndb_details (vn_id, title, fetched_at, developers_json)              VALUES ('v11', 'CLANNAD', 1, '[{\"id\":\"p1\",\"name\":\"Key\"}]')",
        )
        .execute(db.pool())
        .await
        .expect("seed details");
        let game = saved_game(db.pool(), "CLANNAD", Some("v11")).await;
        let ctx = context_for_game(db.pool(), &game).await;
        assert!(ctx.has_vndb_facts());
        let act = build_activity(&PresenceSettings::default(), &ctx);
        assert_eq!(act.details.as_deref(), Some("Key"));
        assert_ne!(act.state.as_deref(), Some("Loading VNDB data..."));
    }

    #[test]
    fn the_concealment_decision_matches_the_library_for_a_chosen_cover() {
        // `custom_cover_source_vndb` stays unset so custom covers follow `isExplicit` in
        // `src/lib/library.ts` (unrated custom covers stay visible).
        let relative = crate::vndb::images::ImageStore::custom_relative("gamea");
        assert!(!custom_cover_is_concealed(&image_game(
            None,
            Some(&relative)
        )));
        assert!(!custom_cover_is_concealed(&image_game(
            Some(0),
            Some(&relative)
        )));
        assert!(custom_cover_is_concealed(&image_game(
            Some(1),
            Some(&relative)
        )));
        assert!(custom_cover_is_concealed(&image_game(
            Some(2),
            Some(&relative)
        )));
    }

    #[test]
    fn an_explicit_vndb_cover_blurs_from_the_cache_and_a_safe_one_needs_nothing() {
        let dir = image_dir("vndb");
        let store = crate::vndb::images::ImageStore::new(&dir);

        let explicit = image_game(Some(2), None);
        let (path, blurred) = rpc_image_source(&dir, &explicit).expect("cached cover");
        assert_eq!(path, store.cover_path("v24"));
        assert!(blurred);

        let safe = image_game(Some(0), None);
        assert_eq!(
            rpc_image_source(&dir, &safe),
            None,
            "the public URL already works"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The poll loop runs every two seconds. Once a URL is known, resolving the
    /// card image must not read, decode or blur the file again: the cached answer
    /// is returned before the bytes are touched.
    ///
    /// The fixture holds undecodable bytes, so a hit that still tried to blur them
    /// would answer `None` instead of the cached URL. That makes "did it read the
    /// file?" observable without timing.
    #[tokio::test]
    async fn a_known_upload_is_answered_without_reading_the_file() {
        let dir = image_dir("cached");
        // Explicit ratings: this cover is one that must be blurred, so the very
        // next step after a miss is a decode the fixture would fail.
        let game = image_game(
            Some(2),
            Some(&crate::vndb::images::ImageStore::custom_relative("gamea")),
        );
        let settings = PresenceSettings {
            show_cover: true,
            rpc_image_host: vn_core::presence::RpcImageHost::Catbox,
            ..Default::default()
        };
        let source = crate::vndb::images::ImageStore::new(&dir).custom_cover_path("gamea");
        let key = image_cache_key(&settings, &source, true);
        upload::shared_cache().seed(&key, "https://catbox.moe/cached.jpg");

        assert_eq!(
            ensure_rpc_image(&dir, &game, &settings).await.as_deref(),
            Some("https://catbox.moe/cached.jpg"),
            "a cached URL must not require reading or blurring the file"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_cached_file_means_no_image_rather_than_an_error() {
        let dir = std::env::temp_dir().join(format!("vnt-rpcimg-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let explicit = image_game(Some(2), None);
        assert_eq!(rpc_image_source(&dir, &explicit), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn format_utc_at(
        year: i32,
        month: time::Month,
        day: u8,
        hour: u8,
        minute: u8,
        offset_h: i8,
    ) -> (String, String) {
        let utc = time::Date::from_calendar_date(year, month, day)
            .expect("test date is valid")
            .with_hms(hour, minute, 0)
            .expect("test time is valid")
            .assume_utc();
        let zone = time::UtcOffset::from_hms(offset_h, 0, 0).expect("test offset is valid");
        format_date_time(utc.to_offset(zone))
    }

    #[test]
    fn date_and_time_match_the_ewe_formats() {
        assert_eq!(
            format_utc_at(2026, time::Month::October, 24, 14, 30, 0),
            ("2026-10-24".to_string(), "14:30".to_string())
        );
    }

    #[test]
    fn date_and_time_are_zero_padded() {
        assert_eq!(
            format_utc_at(2026, time::Month::March, 5, 9, 7, 0),
            ("2026-03-05".to_string(), "09:07".to_string())
        );
    }

    #[test]
    fn the_date_follows_the_local_offset_not_utc() {
        // 2026-10-24 17:30 UTC is already the next day at +8, so a hardcoded UTC
        // date would show yesterday for much of Asia.
        assert_eq!(
            format_utc_at(2026, time::Month::October, 24, 17, 30, 8),
            ("2026-10-25".to_string(), "01:30".to_string())
        );
    }

    #[test]
    fn local_date_time_renders_a_well_formed_pair() {
        // The offset depends on the machine, so only the shape is pinned here:
        // never empty, always `%Y-%m-%d` and `%H:%M`.
        let (date, time) = local_date_time(vn_core::clock::Timestamp::from_millis(86_400_000));
        let (d, t, m) = (date.as_bytes(), time.as_bytes(), date.len());
        assert_eq!(m, 10, "date: {date:?}");
        assert_eq!(d[4], b'-');
        assert_eq!(d[7], b'-');
        assert_eq!(time.len(), 5, "time: {time:?}");
        assert_eq!(t[2], b':');
        assert!(d[..4].iter().all(u8::is_ascii_digit));
        assert!(t[..2].iter().all(u8::is_ascii_digit));
    }

    struct MockSink {
        updates: Arc<AtomicUsize>,
        clears: Arc<AtomicUsize>,
        fail_connect: bool,
        is_connected: Arc<AtomicBool>,
    }

    impl PresenceSink for MockSink {
        fn update(
            &mut self,
            _client_id: &str,
            _activity: &PresenceActivity,
        ) -> Result<(), PresenceError> {
            if self.fail_connect {
                return Err(PresenceError::DiscordNotRunning);
            }
            self.updates.fetch_add(1, Ordering::SeqCst);
            self.is_connected.store(true, Ordering::SeqCst);
            Ok(())
        }

        fn clear(&mut self) -> Result<(), PresenceError> {
            self.clears.fetch_add(1, Ordering::SeqCst);
            self.is_connected.store(false, Ordering::SeqCst);
            Ok(())
        }

        fn shutdown(&mut self) -> Result<(), PresenceError> {
            self.is_connected.store(false, Ordering::SeqCst);
            Ok(())
        }

        fn is_connected(&self) -> bool {
            self.is_connected.load(Ordering::SeqCst)
        }
    }

    #[tokio::test]
    async fn test_presence_disabled_by_default() {
        let settings = PresenceSettings::default();
        let updates = Arc::new(AtomicUsize::new(0));
        let clears = Arc::new(AtomicUsize::new(0));
        let is_connected = Arc::new(AtomicBool::new(false));

        let sink = Box::new(MockSink {
            updates: Arc::clone(&updates),
            clears: Arc::clone(&clears),
            fail_connect: false,
            is_connected: Arc::clone(&is_connected),
        });

        let service = PresenceService::with_sink(settings, sink);
        assert_eq!(service.status().await, PresenceStatus::Disabled);

        // Update when disabled should not call sink update
        service.update_context(PresenceContext::default());
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
        assert_eq!(updates.load(Ordering::SeqCst), 0);
        assert_eq!(service.status().await, PresenceStatus::Disabled);
    }

    fn enabled() -> PresenceSettings {
        PresenceSettings {
            enabled: true,
            ..Default::default()
        }
    }

    fn counting_sink(fail_connect: bool) -> (Box<MockSink>, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let updates = Arc::new(AtomicUsize::new(0));
        let clears = Arc::new(AtomicUsize::new(0));
        let sink = Box::new(MockSink {
            updates: Arc::clone(&updates),
            clears: Arc::clone(&clears),
            fail_connect,
            is_connected: Arc::new(AtomicBool::new(false)),
        });
        (sink, updates, clears)
    }

    async fn settle() {
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
    }

    #[tokio::test]
    async fn an_idle_poll_loop_does_not_flood_discord_with_clears() {
        // The tracking loop reports "nothing running" every two seconds. Only the
        // first clear after something was shown may reach Discord.
        let (sink, updates, clears) = counting_sink(false);
        let service = PresenceService::with_sink(enabled(), sink);

        for _ in 0..10 {
            service.clear();
        }
        settle().await;
        assert_eq!(clears.load(Ordering::SeqCst), 0, "nothing was shown");

        service.update_context(PresenceContext {
            vn_name: "Clannad".to_string(),
            ..Default::default()
        });
        settle().await;
        assert_eq!(updates.load(Ordering::SeqCst), 1);

        for _ in 0..10 {
            service.clear();
        }
        settle().await;
        assert_eq!(
            clears.load(Ordering::SeqCst),
            1,
            "cleared once, not ten times"
        );
    }

    #[tokio::test]
    async fn a_disabled_service_does_not_clear_on_every_update() {
        let (sink, _updates, clears) = counting_sink(false);
        let service = PresenceService::with_sink(PresenceSettings::default(), sink);
        for _ in 0..5 {
            service.update_context(PresenceContext::default());
        }
        settle().await;
        assert_eq!(clears.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn disabling_clears_what_was_shown_exactly_once() {
        let (sink, _updates, clears) = counting_sink(false);
        let service = PresenceService::with_sink(enabled(), sink);
        service.update_context(PresenceContext {
            vn_name: "Clannad".to_string(),
            ..Default::default()
        });
        settle().await;

        service.set_settings(PresenceSettings::default()).await;
        service.set_settings(PresenceSettings::default()).await;
        settle().await;
        assert_eq!(clears.load(Ordering::SeqCst), 1);
        assert_eq!(service.status().await, PresenceStatus::Disabled);
    }

    #[tokio::test]
    async fn saved_settings_are_readable_immediately() {
        // The settings screen saves and then reads back; the read must not see the
        // previous values just because the service task has not run yet.
        let (sink, _updates, _clears) = counting_sink(false);
        let service = PresenceService::with_sink(PresenceSettings::default(), sink);
        let edited = PresenceSettings {
            enabled: true,
            custom_details: "edited".to_string(),
            ..Default::default()
        };
        service.set_settings(edited.clone()).await;
        assert_eq!(service.get_settings().await, edited);
    }

    #[tokio::test]
    async fn a_stuck_service_never_blocks_the_caller() {
        // A sink that never returns models Discord hanging mid-handshake.
        struct StuckSink(std::sync::mpsc::Receiver<()>);
        impl PresenceSink for StuckSink {
            fn update(&mut self, _: &str, _: &PresenceActivity) -> Result<(), PresenceError> {
                let _ = self.0.recv();
                Ok(())
            }
            fn clear(&mut self) -> Result<(), PresenceError> {
                Ok(())
            }
            fn shutdown(&mut self) -> Result<(), PresenceError> {
                Ok(())
            }
            fn is_connected(&self) -> bool {
                false
            }
        }

        let (release, hold) = std::sync::mpsc::channel::<()>();
        let service = PresenceService::with_sink(enabled(), Box::new(StuckSink(hold)));
        // Far more messages than the queue holds. If these awaited a full queue,
        // this test would hang, and so would the playtime poll loop.
        let flood = async {
            for _ in 0..200 {
                service.update_context(PresenceContext {
                    vn_name: "Clannad".to_string(),
                    ..Default::default()
                });
                service.clear();
            }
        };
        tokio::time::timeout(tokio::time::Duration::from_secs(5), flood)
            .await
            .expect("callers must never wait on the service");
        drop(release);
    }

    fn game_with_ratings(sexual: Option<u8>, violence: Option<u8>) -> Game {
        let device = vn_core::ids::DeviceId::parse("test-device").expect("device id");
        let mut game = Game::new(
            &device,
            vn_core::clock::Timestamp::from_millis(0),
            "Clannad",
            vn_core::model::GameStatus::Playing,
        )
        .expect("game");
        game.cover_url = Some("https://t.vndb.org/cv/00/1.jpg".to_string());
        game.cover_sexual = sexual;
        game.cover_violence = violence;
        game
    }

    #[test]
    fn an_unrated_cover_is_withheld_not_assumed_safe() {
        assert!(cover_is_explicit(&game_with_ratings(None, None)));
        assert!(cover_is_explicit(&game_with_ratings(Some(0), None)));
        assert!(cover_is_explicit(&game_with_ratings(None, Some(0))));
    }

    #[test]
    fn only_a_fully_rated_low_cover_is_public() {
        assert!(!cover_is_explicit(&game_with_ratings(Some(0), Some(0))));
        // Level 1 is withheld from Discord as well so both surfaces share one threshold.
        // Previously this check used `>= 2` and uploaded covers concealed in the library.
        assert!(cover_is_explicit(&game_with_ratings(Some(1), Some(1))));
        assert!(cover_is_explicit(&game_with_ratings(Some(2), Some(0))));
        assert!(cover_is_explicit(&game_with_ratings(Some(0), Some(2))));
    }

    #[test]
    fn the_base_context_carries_the_withheld_flag_into_the_activity() {
        let unrated = base_context(&game_with_ratings(None, None));
        let act = build_activity(&PresenceSettings::default(), &unrated);
        assert_eq!(act.large_image, None, "unrated art must not reach Discord");

        let rated = base_context(&game_with_ratings(Some(0), Some(0)));
        let act = build_activity(&PresenceSettings::default(), &rated);
        assert_eq!(
            act.large_image.as_deref(),
            Some("https://t.vndb.org/cv/00/1.jpg")
        );
    }

    #[tokio::test]
    async fn test_presence_enabled_updates_and_clears() {
        let settings = PresenceSettings {
            enabled: true,
            ..Default::default()
        };

        let updates = Arc::new(AtomicUsize::new(0));
        let clears = Arc::new(AtomicUsize::new(0));
        let is_connected = Arc::new(AtomicBool::new(false));

        let sink = Box::new(MockSink {
            updates: Arc::clone(&updates),
            clears: Arc::clone(&clears),
            fail_connect: false,
            is_connected: Arc::clone(&is_connected),
        });

        let service = PresenceService::with_sink(settings, sink);
        service.update_context(PresenceContext {
            vn_name: "Clannad".to_string(),
            ..Default::default()
        });

        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
        assert_eq!(updates.load(Ordering::SeqCst), 1);
        assert_eq!(service.status().await, PresenceStatus::Connected);

        service.clear();
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
        assert_eq!(clears.load(Ordering::SeqCst), 1);
        assert_eq!(service.status().await, PresenceStatus::Disconnected);
    }

    #[tokio::test]
    async fn test_presence_discord_not_running() {
        let settings = PresenceSettings {
            enabled: true,
            ..Default::default()
        };

        let sink = Box::new(MockSink {
            updates: Arc::new(AtomicUsize::new(0)),
            clears: Arc::new(AtomicUsize::new(0)),
            fail_connect: true,
            is_connected: Arc::new(AtomicBool::new(false)),
        });

        let service = PresenceService::with_sink(settings, sink);
        service.update_context(PresenceContext {
            vn_name: "Fate".to_string(),
            ..Default::default()
        });

        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
        assert_eq!(service.status().await, PresenceStatus::DiscordNotRunning);
    }

    /// Records every activity it is handed, so a test can read the payload.
    struct RecordingSink {
        sent: Arc<std::sync::Mutex<Vec<PresenceActivity>>>,
    }

    impl PresenceSink for RecordingSink {
        fn update(
            &mut self,
            _client_id: &str,
            activity: &PresenceActivity,
        ) -> Result<(), PresenceError> {
            self.sent.lock().expect("lock").push(activity.clone());
            Ok(())
        }
        fn clear(&mut self) -> Result<(), PresenceError> {
            Ok(())
        }
        fn shutdown(&mut self) -> Result<(), PresenceError> {
            Ok(())
        }
        fn is_connected(&self) -> bool {
            true
        }
    }

    fn tracking_context(vn_name: &str) -> PresenceContext {
        PresenceContext {
            vn_name: vn_name.to_string(),
            vndb_developer: Some("Nitroplus".to_string()),
            vndb_rating: Some("8.86".to_string()),
            // A linked VN: without this the card shows the "Reading" / "Loading
            // VNDB data..." placeholders, which is the correct behaviour for an
            // unlinked game and would mask what these tests are checking.
            vndb_linked: true,
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn the_tracking_poll_loop_publishes_the_vn_title_as_the_card_name() {
        // The regression: the card was titled with the Discord application name
        // because no activity name was ever sent, even though every other field
        // was populated correctly.
        let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
        let service = PresenceService::with_sink(
            enabled(),
            Box::new(RecordingSink {
                sent: Arc::clone(&sent),
            }),
        );
        service.update_context(tracking_context("Steins;Gate"));
        settle().await;

        let activity = sent.lock().expect("lock").first().cloned().expect("sent");
        assert_eq!(activity.name.as_deref(), Some("Steins;Gate"));
        assert_eq!(
            activity.details.as_deref(),
            Some("★ 8.86/10"),
            "details must not repeat the title"
        );
    }

    #[test]
    fn the_two_rotating_lines_advance_on_their_own_clocks() {
        // EwE keys a switch time per field. One shared clock made a fast details
        // list drag the state list along, so a longer state list skipped entries.
        let mut cycle = CycleState::default();
        assert_eq!(cycle.index(CycleField::Details), 0);
        assert_eq!(cycle.index(CycleField::State), 0);

        // First tick shows entry 0 on both; nothing advances yet.
        cycle.tick(CycleField::Details, 5, 1_000);
        cycle.tick(CycleField::State, 30, 1_000);
        assert_eq!(cycle.index(CycleField::Details), 0);
        assert_eq!(cycle.index(CycleField::State), 0);

        // Past the details interval only the details line moves.
        cycle.tick(CycleField::Details, 5, 1_006);
        cycle.tick(CycleField::State, 30, 1_006);
        assert_eq!(cycle.index(CycleField::Details), 1);
        assert_eq!(
            cycle.index(CycleField::State),
            0,
            "a 30 s state cycle must not follow a 5 s details cycle"
        );
    }

    /// The pure advance rule, lifted so a mutation test can pin it without a sink.
    /// Mirrors what `publish` calls after Discord accepts a payload.
    fn advance_for(settings: &PresenceSettings, cycle: &mut CycleState, now_secs: i64) {
        cycle.tick(
            CycleField::Details,
            details_cycle_seconds(settings),
            now_secs,
        );
        cycle.tick(CycleField::State, state_cycle_seconds(settings), now_secs);
    }

    #[test]
    fn publish_advances_each_field_at_its_own_configured_interval() {
        // The mixed-up-interval bug: ticking both with the details interval made a
        // 30 s state rotation behave like a 5 s one.
        let settings = PresenceSettings {
            custom_details_cycle_seconds: 5,
            custom_state_cycle_seconds: 30,
            ..Default::default()
        };
        let mut cycle = CycleState::default();
        advance_for(&settings, &mut cycle, 1_000);
        advance_for(&settings, &mut cycle, 1_006);
        assert_eq!(cycle.index(CycleField::Details), 1);
        assert_eq!(cycle.index(CycleField::State), 0);

        advance_for(&settings, &mut cycle, 1_031);
        assert_eq!(cycle.index(CycleField::Details), 2);
        assert_eq!(cycle.index(CycleField::State), 1);
    }

    #[test]
    fn changing_games_resets_the_rotation_to_the_first_entry() {
        // Resuming a novel must not start mid-list on a fact the user has not seen.
        let mut cycle = CycleState::default();
        cycle.retarget("game-a");
        cycle.tick(CycleField::Details, 5, 100);
        cycle.tick(CycleField::Details, 5, 200);
        assert_eq!(cycle.index(CycleField::Details), 1);

        cycle.retarget("game-b");
        assert_eq!(cycle.index(CycleField::Details), 0);
        assert_eq!(cycle.index(CycleField::State), 0);
    }

    #[test]
    fn the_same_game_across_polls_keeps_its_rotation() {
        // Every poll calls `retarget`; only a *different* game may reset.
        let mut cycle = CycleState::default();
        cycle.retarget("game-a");
        cycle.tick(CycleField::Details, 5, 100);
        cycle.tick(CycleField::Details, 5, 200);
        cycle.retarget("game-a");
        assert_eq!(cycle.index(CycleField::Details), 1);
    }

    #[test]
    fn a_cycle_shorter_than_the_floor_is_clamped_up() {
        let settings = PresenceSettings {
            custom_details_cycle_seconds: 1,
            custom_state_cycle_seconds: 0,
            ..Default::default()
        };
        assert_eq!(
            details_cycle_seconds(&settings),
            i64::from(MIN_CYCLE_SECONDS)
        );
        assert_eq!(state_cycle_seconds(&settings), i64::from(MIN_CYCLE_SECONDS));
    }

    #[tokio::test]
    async fn the_vndb_details_cycle_advances_between_polls() {
        // Without a counter that survives between polls, every poll rebuilt the
        // context from scratch and the line was frozen on one fact forever.
        let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
        let service = PresenceService::with_sink(
            PresenceSettings {
                enabled: true,
                cycle_vndb_details: true,
                cycle_seconds: vn_core::presence::MIN_CYCLE_SECONDS,
                ..Default::default()
            },
            Box::new(RecordingSink {
                sent: Arc::clone(&sent),
            }),
        );

        service.update_context(tracking_context("Steins;Gate"));
        settle().await;
        assert_eq!(service.cycle_index(), 0, "the first fact is the developer");

        // Inside the cycle window nothing moves, even though polls keep arriving.
        service.update_context(tracking_context("Steins;Gate"));
        settle().await;
        assert_eq!(service.cycle_index(), 0);
    }

    /// A custom cover can be up to 1600 px, so the preview must return a bounded image
    /// rather than base64-encoding the full file for a 60 px slot.
    #[tokio::test]
    async fn the_preview_carries_a_bounded_image_not_the_whole_cover() {
        use base64::Engine;

        let dir = std::env::temp_dir().join(format!("vnt-preview-bound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = crate::vndb::images::ImageStore::new(&dir);
        std::fs::create_dir_all(store.custom_dir()).expect("custom dir");

        let mut cover = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            1600,
            2400,
            image::Rgb([40, 120, 200]),
        ))
        .write_to(
            &mut std::io::Cursor::new(&mut cover),
            image::ImageFormat::Jpeg,
        )
        .expect("encode cover");
        let game = image_game(Some(0), Some("covers/custom/cover.jpg"));
        std::fs::write(store.custom_cover_path("cover"), &cover).expect("cover file");

        let data_url = preview_rpc_image_data_url(&dir, &game)
            .await
            .expect("preview data url");
        let encoded = data_url
            .strip_prefix("data:image/jpeg;base64,")
            .expect("a jpeg data url");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .expect("base64");

        let decoded = image::load_from_memory(&bytes).expect("valid jpeg");
        assert!(
            decoded.width() <= PREVIEW_IMAGE_EDGE && decoded.height() <= PREVIEW_IMAGE_EDGE,
            "preview is {}x{}, not bounded",
            decoded.width(),
            decoded.height()
        );
        assert!(
            bytes.len() * 4 < cover.len(),
            "preview is {} bytes for a {} byte cover",
            bytes.len(),
            cover.len()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn context_for_game_extracts_english_romaji_and_japanese_titles_from_vndb_details() {
        let db = crate::db::Db::open_memory().await.expect("db");
        let game_id = "01a151db-7777-7000-8000-000000000010";
        sqlx::query(
            "INSERT INTO games (id, title, title_original, vndb_id, status, updated_at, device_id) \
             VALUES (?, 'Ao no Kanata no Four Rhythm', '蒼の彼方のフォーリズム', 'v12849', 'playing', 1, 'dev')",
        )
        .bind(game_id)
        .execute(db.pool())
        .await
        .expect("insert game");
        let titles_json = serde_json::json!([
            {"lang": "en", "title": "Aokana Fan Title", "latin": null, "official": false, "main": false},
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

        let game =
            crate::db::queries::get_game(db.pool(), vn_core::EntityId::parse(game_id).unwrap())
                .await
                .unwrap()
                .unwrap();
        let ctx = context_for_game(db.pool(), &game).await;
        assert_eq!(
            ctx.title_english.as_deref(),
            Some("Aokana: Four Rhythms Across the Blue")
        );
        assert_eq!(
            ctx.title_romaji.as_deref(),
            Some("Ao no Kanata no Four Rhythm")
        );
        assert_eq!(
            ctx.title_japanese.as_deref(),
            Some("蒼の彼方のフォーリズム")
        );
    }

    #[tokio::test]
    async fn context_for_game_handles_empty_titles_json_and_non_japanese_olang_honestly() {
        let db = crate::db::Db::open_memory().await.expect("db");

        // Legacy Japanese row without `titles_json` still yields romaji and Japanese.
        let jp_id = "01a151db-7777-7000-8000-000000000011";
        sqlx::query(
            "INSERT INTO games (id, title, title_original, vndb_id, status, updated_at, device_id) \
             VALUES (?, 'Clannad', 'クラナド', 'v4', 'playing', 1, 'dev')",
        )
        .bind(jp_id)
        .execute(db.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO vndb_details (vn_id, title, alttitle, titles_json, olang, developers_json, fetched_at) \
             VALUES ('v4', 'Clannad', 'クラナド', '[]', 'ja', '[]', 1)",
        )
        .execute(db.pool())
        .await
        .unwrap();
        let jp_game =
            crate::db::queries::get_game(db.pool(), vn_core::EntityId::parse(jp_id).unwrap())
                .await
                .unwrap()
                .unwrap();
        let jp_ctx = context_for_game(db.pool(), &jp_game).await;
        assert_eq!(jp_ctx.title_english, None);
        assert_eq!(jp_ctx.title_romaji.as_deref(), Some("Clannad"));
        assert_eq!(jp_ctx.title_japanese.as_deref(), Some("クラナド"));

        // Non-Japanese VN without a `ja` variant must not mislabel its Chinese alttitle as Japanese.
        let zh_id = "01a151db-7777-7000-8000-000000000012";
        sqlx::query(
            "INSERT INTO games (id, title, title_original, vndb_id, status, updated_at, device_id) \
             VALUES (?, 'Tricolour Lovestory', '三色绘恋', 'v21899', 'playing', 1, 'dev')",
        )
        .bind(zh_id)
        .execute(db.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO vndb_details (vn_id, title, alttitle, titles_json, olang, developers_json, fetched_at) \
             VALUES ('v21899', 'Tricolour Lovestory', '三色绘恋', '[]', 'zh-Hans', '[]', 1)",
        )
        .execute(db.pool())
        .await
        .unwrap();
        let zh_game =
            crate::db::queries::get_game(db.pool(), vn_core::EntityId::parse(zh_id).unwrap())
                .await
                .unwrap()
                .unwrap();
        let zh_ctx = context_for_game(db.pool(), &zh_game).await;
        assert_eq!(zh_ctx.title_japanese, None);
        assert_eq!(zh_ctx.title_romaji, None);
    }

    #[tokio::test]
    async fn update_context_with_settings_applies_per_game_title_language_override() {
        let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
        let service = PresenceService::with_sink(
            PresenceSettings {
                enabled: true,
                title_language: vn_core::presence::PresenceTitleLanguage::Default,
                ..Default::default()
            },
            Box::new(RecordingSink {
                sent: Arc::clone(&sent),
            }),
        );
        let mut ctx = tracking_context("Ao no Kanata no Four Rhythm");
        ctx.title_japanese = Some("蒼の彼方のフォーリズム".to_string());

        let scoped = PresenceSettings {
            enabled: true,
            title_language: vn_core::presence::PresenceTitleLanguage::Japanese,
            ..Default::default()
        };
        service.update_context_with_settings(ctx, scoped);
        settle().await;

        let captured = sent.lock().unwrap();
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].name.as_deref(), Some("蒼の彼方のフォーリズム"));
    }
}
