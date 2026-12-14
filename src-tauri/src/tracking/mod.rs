//! Desktop playtime tracking loop joining [`crate::platform::probe`] to [`vn_core::tracker`].
//!
//! Uses a fixed poll interval rather than a global `SetWinEventHook` so tracking cannot
//! destabilise the game process while staying accurate to the configured AFK threshold.

pub mod android;
pub mod auto_route;
pub mod chapter;
pub mod manual;
pub mod mapping;
pub mod mode;
pub mod title_config;

use std::sync::Arc;

use self::mode::TrackingMode;
use serde::Serialize;
use sqlx::SqlitePool;
use tokio::sync::{Mutex, RwLock};
use vn_core::afk::AfkConfig;
use vn_core::clock::Timestamp;
use vn_core::ids::{DeviceId, EntityId};
use vn_core::tracker::{Event, Phase, Segment, TrackTarget, Tracker, TrackerConfig};

use crate::db::DbError;
use crate::platform::probe::{self, ProbeError, RunningProcess, SystemProbe};

/// How often the loop polls the OS.
///
/// Two seconds is a compromise: fine enough that a chapter change or a blur is
/// attributed to the right second, coarse enough to be invisible in CPU usage.
pub const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

/// Failed probe reads in a row before polling pauses.
///
/// Five polls at the 2 s interval is 10 s of a broken probe: long enough that
/// a transient hiccup (one or two failed reads) never trips the breaker, short
/// enough that a dead probe stops logging quickly.
pub const PROBE_BREAKER_THRESHOLD: u32 = 5;

/// How long polling stays paused after the breaker trips before one probe
/// read is retried. Thirty seconds is fifteen skipped ticks: negligible load
/// on a broken probe, and recovery is noticed within half a minute.
pub const PROBE_BREAKER_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(30);

/// Circuit breaker for the platform probe.
///
/// The poll loop logs every failure, so a probe that stays broken (a dead X
/// connection, an unreadable `/proc`) would log "playtime poll failed" every
/// 2 s forever. After [`PROBE_BREAKER_THRESHOLD`] consecutive failed probe
/// reads the breaker trips: polls are skipped entirely until one probe read
/// per cooldown succeeds again, which closes the breaker and resumes
/// tracking in the same tick.
///
/// Only real probe errors count. A failed focus read is already "nothing
/// focused", not an error, so it never reaches the breaker; a database error
/// later in the poll never reaches the probe read, so a transient DB lock
/// cannot trip it either.
#[derive(Debug, Default)]
struct ProbeBreaker {
    /// Failed probe reads in a row since the last success.
    consecutive_failures: u32,
    /// Wall-clock millis after which one probe read may be retried, when tripped.
    retry_after_ms: Option<i64>,
}

impl ProbeBreaker {
    /// Whether the breaker has tripped, regardless of the cooldown.
    fn tripped(&self) -> bool {
        self.retry_after_ms.is_some()
    }

    /// Whether polls are still paused at `now_ms`.
    fn open(&self, now_ms: i64) -> bool {
        self.retry_after_ms.is_some_and(|retry| now_ms < retry)
    }

    /// Record a successful probe read. Returns `true` when the breaker was
    /// tripped, so the caller can report the resume exactly once.
    fn record_success(&mut self) -> bool {
        let was_tripped = self.retry_after_ms.take().is_some();
        self.consecutive_failures = 0;
        was_tripped
    }

    /// Record a failed probe read. Returns `true` only when this failure
    /// trips the breaker for the first time, so the trip is logged once.
    fn record_failure(&mut self, now_ms: i64) -> bool {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        if self.consecutive_failures < PROBE_BREAKER_THRESHOLD {
            return false;
        }
        let newly_tripped = self.retry_after_ms.is_none();
        self.retry_after_ms =
            Some(now_ms.saturating_add(
                i64::try_from(PROBE_BREAKER_COOLDOWN.as_millis()).unwrap_or(30_000),
            ));
        newly_tripped
    }
}

/// What the UI shows while tracking.
#[derive(Debug, Clone, Serialize)]
pub struct TrackingStatus {
    /// Whether tracking is available on this platform at all.
    pub available: bool,
    /// Why it is unavailable, when it is.
    pub unavailable_reason: Option<String>,
    /// Current phase.
    pub phase: String,
    /// Tracked game, when a run is open.
    pub game_id: Option<String>,
    /// Tracked executable.
    pub exe_path: Option<String>,
    /// Process id of the tracked run, when one is open.
    ///
    /// Exposed so the UI can inspect the running engine without guessing a pid.
    pub pid: Option<u32>,
    /// Active milliseconds in the open run.
    pub active_ms: i64,
    /// Idle (away-from-keyboard) milliseconds in the open run.
    pub afk_ms: i64,
    /// Unfocused milliseconds in the open run: the span the run has covered
    /// minus active and idle time. The Away figure is `afk_ms + unfocused_ms`,
    /// matching what a saved session shows. Zero while a manual timer owns
    /// the game; the manual timer files its own away time in `afk_ms`.
    pub unfocused_ms: i64,
    /// Chapter, when the adapter knows one.
    pub chapter_id: Option<String>,
    /// Session the open run will be saved as: the manual timer's when it owns the game,
    /// otherwise the detected run's. Lets the journal link notes before the session ends.
    pub session_id: Option<String>,
    /// Running processes that match a known executable but are not tracked yet.
    pub candidates: Vec<ProcessCandidate>,
    /// Whether the probe circuit breaker has tripped and polling is paused
    /// until the probe recovers.
    pub probe_paused: bool,
}

/// A running executable that is mapped to a game and could be tracked.
#[derive(Debug, Clone, Serialize)]
pub struct ProcessCandidate {
    /// Process id.
    pub pid: u32,
    /// Executable name.
    pub exe_name: String,
    /// Game it is mapped to.
    pub game_id: String,
    /// Whether it is focused right now.
    pub focused: bool,
}

/// Errors from the tracking service.
#[derive(Debug, thiserror::Error)]
pub enum TrackingError {
    /// The platform has no probe.
    #[error("playtime tracking is not supported on this platform yet")]
    Unsupported,
    /// The OS refused.
    #[error("the operating system refused the request: {0}")]
    Denied(String),
    /// A probe call failed.
    #[error("could not read process state: {0}")]
    Probe(String),
    /// Persistence failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<ProbeError> for TrackingError {
    fn from(err: ProbeError) -> Self {
        match err {
            ProbeError::Unsupported => Self::Unsupported,
            ProbeError::Denied(message) => Self::Denied(message),
            // A missing display is not a bug and not a permission problem: the
            // platform has a tracker, the session just cannot feed it. It reads
            // as a probe failure with a reason, which is what the UI shows.
            ProbeError::NoDisplay(message) | ProbeError::Failed(message) => Self::Probe(message),
        }
    }
}

impl TrackingError {
    /// Whether this came from the platform probe (as opposed to the database):
    /// only probe errors count toward the circuit breaker.
    #[must_use]
    pub const fn is_probe_error(&self) -> bool {
        matches!(self, Self::Probe(_) | Self::Denied(_))
    }
}

/// Shared tracking service.
///
/// Owns the state machine behind a lock so a command can read status while the
/// loop is mid-tick, and owns the probe so tests can substitute one.
#[derive(Debug)]
pub struct TrackingService {
    tracker: Mutex<Tracker>,
    probe: Arc<dyn SystemProbe>,
    available: bool,
    unavailable_reason: Option<String>,
    /// Last observed run totals, so status reads do not need to lock the machine.
    snapshot: RwLock<RunSnapshot>,
    /// Whether automatic tracking is enabled by the user.
    enabled: RwLock<bool>,
    /// How detected time is measured: focus-aware, or every second the game
    /// process runs. See `tracking::mode`.
    mode: RwLock<TrackingMode>,
    /// Whether opening a game automatically restarts its last manual route/chapter timer.
    auto_resume_route: RwLock<bool>,
    /// A chapter the user is timing by hand, when there is one.
    ///
    /// Held here rather than in the tracker because it is driven by the user, not
    /// by the OS, and because it must be readable for status without locking the
    /// tracker itself.
    manual: RwLock<Option<manual::ManualRun>>,
    /// Whether the current pause was caused by a manual timer taking over.
    manual_paused: RwLock<bool>,
    /// Circuit breaker for the platform probe: after repeated failed probe
    /// reads, polling pauses until the probe recovers. See `ProbeBreaker`.
    probe_breaker: std::sync::Mutex<ProbeBreaker>,
    /// Explicit per-game launch binding on desktop: when the user clicks Play on
    /// a game in VN Asyik, the spawned PID/executable is bound to that `game_id`
    /// for its lifetime so shared emulators (`Vita3K`, RPCS3, PCSX2, Eden, Citron,
    /// shadPS4, PPSSPP, etc.) credit the launched game immediately even before or
    /// without a distinct window title.
    launched: RwLock<Option<LaunchedBinding>>,
}

/// Explicit per-game launch binding created when the user starts a game from VN Asyik.
#[derive(Debug, Clone)]
struct LaunchedBinding {
    game_id: EntityId,
    pid: u32,
    exe_path: String,
}

/// A copy of the open run's totals for the UI.
#[derive(Debug, Clone)]
struct RunSnapshot {
    game_id: Option<EntityId>,
    exe_path: Option<String>,
    pid: Option<u32>,
    active_ms: i64,
    afk_ms: i64,
    unfocused_ms: i64,
    chapter_id: Option<EntityId>,
    /// Session id of the open automatic run, which `play_sessions` only gets on close.
    session_id: Option<EntityId>,
    phase: Phase,
}

impl Default for RunSnapshot {
    fn default() -> Self {
        Self {
            game_id: None,
            exe_path: None,
            pid: None,
            active_ms: 0,
            afk_ms: 0,
            unfocused_ms: 0,
            chapter_id: None,
            session_id: None,
            phase: Phase::Idle,
        }
    }
}

impl TrackingService {
    /// The platform probe, so a caller can ask the OS a question directly.
    ///
    /// Used by the title-pattern tester, which needs the focused caption without
    /// starting a tracking loop.
    #[must_use]
    pub fn probe(&self) -> &dyn SystemProbe {
        self.probe.as_ref()
    }

    /// Cheap metadata snapshot of the active tracked game and PID. Reading it
    /// does not enumerate processes, take over the tracker, or change counted time.
    pub async fn tracked_target(&self) -> Option<(String, u32)> {
        let snapshot = self.snapshot.read().await;
        Some((snapshot.game_id?.to_string(), snapshot.pid?))
    }

    /// Build the service, creating the probe for this platform.
    #[must_use]
    pub fn new(now: Timestamp) -> Self {
        let (probe, available, reason): (Arc<dyn SystemProbe>, bool, Option<String>) =
            match probe::probe() {
                Ok(probe) => (Arc::from(probe), true, None),
                Err(err) => (
                    Arc::new(probe::UnsupportedProbe),
                    false,
                    Some(err.to_string()),
                ),
            };
        Self {
            tracker: Mutex::new(Tracker::new(TrackerConfig::default(), now)),
            probe,
            available,
            unavailable_reason: reason,
            snapshot: RwLock::new(RunSnapshot::default()),
            enabled: RwLock::new(true),
            mode: RwLock::new(TrackingMode::Auto),
            auto_resume_route: RwLock::new(true),
            manual: RwLock::new(None),
            manual_paused: RwLock::new(false),
            probe_breaker: std::sync::Mutex::new(ProbeBreaker::default()),
            launched: RwLock::new(None),
        }
    }

    /// Build the service around an explicit probe. Used by tests.
    #[must_use]
    pub fn with_probe(probe: Arc<dyn SystemProbe>, now: Timestamp) -> Self {
        Self {
            tracker: Mutex::new(Tracker::new(TrackerConfig::default(), now)),
            probe,
            available: true,
            unavailable_reason: None,
            snapshot: RwLock::new(RunSnapshot::default()),
            enabled: RwLock::new(true),
            mode: RwLock::new(TrackingMode::Auto),
            auto_resume_route: RwLock::new(true),
            manual: RwLock::new(None),
            manual_paused: RwLock::new(false),
            probe_breaker: std::sync::Mutex::new(ProbeBreaker::default()),
            launched: RwLock::new(None),
        }
    }

    /// Bind a freshly spawned desktop game or emulator process to `game_id`.
    ///
    /// When the user launches a game via VN Asyik's Play button, the spawned PID
    /// (or child matching `exe_path`) is attributed directly to `game_id` so shared
    /// emulators (`Vita3K`, RPCS3, PCSX2, Eden, Citron, shadPS4, PPSSPP) track per-game
    /// playtime from launch without requiring window-caption heuristics first.
    pub async fn bind_launched_game(&self, game_id: EntityId, pid: u32, exe_path: String) {
        *self.launched.write().await = Some(LaunchedBinding {
            game_id,
            pid,
            exe_path,
        });
    }

    /// Clear the launch binding only when it belongs to the run that just
    /// ended. A launch that happened while another run was open keeps its
    /// attribution: wiping it because the older run was stopped would leave
    /// the newer game untracked even though its process is still running.
    async fn release_launched_binding(&self, game_id: EntityId, pid: u32) {
        let mut launched = self.launched.write().await;
        if launched
            .as_ref()
            .is_some_and(|binding| binding.game_id == game_id || binding.pid == pid)
        {
            *launched = None;
        }
    }

    /// Snapshot of the manual timer, for status reads.
    pub async fn manual_state(&self) -> Option<manual::ManualRun> {
        self.manual.read().await.clone()
    }

    /// Start timing a chapter by hand.
    ///
    /// A manual run overrides detection for this game: two sources writing
    /// segments for the same stretch of time would double-count it.
    ///
    /// # Errors
    /// Fails when a timer is already running; the caller should stop it first
    /// rather than have the app silently discard the running total.
    pub async fn manual_start(
        &self,
        chapter_id: EntityId,
        game_id: EntityId,
        now: Timestamp,
    ) -> Result<manual::ManualRun, manual::ManualError> {
        let mut slot = self.manual.write().await;
        if slot.is_some() {
            return Err(manual::ManualError::AlreadyRunning);
        }
        let run = manual::ManualRun::start(chapter_id, game_id, now);
        *slot = Some(run.clone());
        Ok(run)
    }

    /// Start timing a route rather than a chapter.
    ///
    /// The same single slot, for the same reason: two writers for one stretch of time
    /// double-count it.
    ///
    /// # Errors
    /// Fails when a timer is already running.
    pub async fn manual_start_route(
        &self,
        route_id: EntityId,
        game_id: EntityId,
        now: Timestamp,
    ) -> Result<manual::ManualRun, manual::ManualError> {
        let mut slot = self.manual.write().await;
        if slot.is_some() {
            return Err(manual::ManualError::AlreadyRunning);
        }
        let run = manual::ManualRun::start_route(route_id, game_id, now);
        *slot = Some(run.clone());
        Ok(run)
    }

    /// Pause the manual timer.
    ///
    /// # Errors
    /// Fails when nothing is running, or it is already paused.
    pub async fn manual_pause(&self, now: Timestamp) -> Result<(), manual::ManualError> {
        let mut slot = self.manual.write().await;
        let Some(run) = slot.as_mut() else {
            return Err(manual::ManualError::NotRunning);
        };
        run.pause(now)
    }

    /// Resume the manual timer.
    ///
    /// # Errors
    /// Fails when nothing is running, or it is already running.
    pub async fn manual_resume(&self, now: Timestamp) -> Result<(), manual::ManualError> {
        let mut slot = self.manual.write().await;
        let Some(run) = slot.as_mut() else {
            return Err(manual::ManualError::NotRunning);
        };
        run.resume(now)
    }

    /// Stop the manual timer, returning the finished run so its time can be saved.
    ///
    /// # Errors
    /// Fails when nothing is running.
    pub async fn manual_stop(&self) -> Result<manual::ManualRun, manual::ManualError> {
        let mut slot = self.manual.write().await;
        slot.take().ok_or(manual::ManualError::NotRunning)
    }

    /// Apply the user's AFK configuration.
    ///
    /// The config is swapped in place rather than by rebuilding the [`Tracker`]:
    /// a rebuild would discard the open run, and this is called from Settings
    /// while a game is being tracked. The next poll classifies with the new
    /// threshold.
    pub async fn set_afk_config(&self, afk: AfkConfig) {
        self.tracker.lock().await.set_afk_config(afk);
    }

    /// The AFK configuration in force, so a manual stop classifies its last window
    /// with the same rule detection uses.
    pub async fn afk_config(&self) -> AfkConfig {
        self.tracker.lock().await.afk_config()
    }

    /// Apply the user's count-unfocused choice. Like the AFK config, it is
    /// swapped in place: a gap already in progress is credited in full at the
    /// next focus regain or stop.
    pub async fn set_count_unfocused(&self, value: bool) {
        self.tracker.lock().await.set_count_unfocused(value);
    }

    /// Whether unfocused time currently counts as playtime.
    pub async fn count_unfocused(&self) -> bool {
        self.tracker.lock().await.count_unfocused()
    }

    /// Turn automatic tracking on or off.
    pub async fn set_enabled(&self, enabled: bool) {
        *self.enabled.write().await = enabled;
    }

    /// Whether automatic tracking is enabled.
    pub async fn is_enabled(&self) -> bool {
        *self.enabled.read().await
    }

    /// Choose how time is measured.
    pub async fn set_mode(&self, mode: TrackingMode) {
        *self.mode.write().await = mode;
    }

    /// The measurement in force.
    pub async fn mode(&self) -> TrackingMode {
        *self.mode.read().await
    }

    /// Enable or disable auto-resuming the last manual route/chapter timer when a game opens.
    pub async fn set_auto_resume_route(&self, enabled: bool) {
        *self.auto_resume_route.write().await = enabled;
    }

    /// Whether auto-resuming the last manual route/chapter timer is enabled.
    pub async fn auto_resume_route(&self) -> bool {
        *self.auto_resume_route.read().await
    }

    /// Drop an open manual timer for `game_id` without saving a session or clearing auto-resume.
    pub async fn discard_manual_for(&self, game_id: EntityId) {
        let mut slot = self.manual.write().await;
        if slot.as_ref().is_some_and(|run| run.game_id == game_id) {
            *slot = None;
            *self.manual_paused.write().await = false;
        }
    }

    async fn start_or_handoff_on_launch(
        &self,
        pool: &SqlitePool,
        game_id: EntityId,
        now: Timestamp,
    ) -> Event {
        if self.auto_resume_route().await
            && self.manual.read().await.is_none()
            && let Some(target) = auto_route::resolve_for_game(pool, game_id).await
        {
            let mut slot = self.manual.write().await;
            if slot.is_none() {
                *slot = Some(match target {
                    auto_route::ResolvedAutoTarget::Route { route_id } => {
                        manual::ManualRun::start_route(route_id, game_id, now)
                    }
                    auto_route::ResolvedAutoTarget::Chapter { chapter_id } => {
                        manual::ManualRun::start(chapter_id, game_id, now)
                    }
                });
            }
        }
        let manual_owns = self
            .manual
            .read()
            .await
            .as_ref()
            .is_some_and(|run| run.game_id == game_id);
        if manual_owns {
            *self.manual_paused.write().await = true;
            Event::HandoffToManual
        } else {
            Event::FocusGained
        }
    }

    /// Platform availability without enumerating processes or querying `SQLite`.
    #[must_use]
    pub fn capability(&self) -> (bool, Option<String>) {
        (self.available, self.unavailable_reason.clone())
    }

    /// Lightweight status snapshot without scanning OS processes or resolving candidates.
    pub async fn snapshot_status(&self) -> TrackingStatus {
        let snapshot = self.snapshot.read().await.clone();
        let probe_paused = self.probe_breaker_tripped();
        let manual = self
            .manual_state()
            .await
            .filter(|run| snapshot.game_id == Some(run.game_id));
        TrackingStatus {
            available: self.available,
            unavailable_reason: self.unavailable_reason.clone(),
            phase: phase_name(
                manual
                    .as_ref()
                    .map_or(snapshot.phase, manual::ManualRun::phase),
            )
            .to_owned(),
            game_id: snapshot.game_id.map(|id| id.to_string()),
            exe_path: snapshot.exe_path.clone(),
            pid: snapshot.pid,
            active_ms: manual
                .as_ref()
                .map_or(snapshot.active_ms, |run| run.active_ms),
            afk_ms: manual.as_ref().map_or(snapshot.afk_ms, |run| run.afk_ms),
            unfocused_ms: if manual.is_some() {
                0
            } else {
                snapshot.unfocused_ms
            },
            chapter_id: manual
                .as_ref()
                .map_or(snapshot.chapter_id, |run| run.chapter_id)
                .map(|id| id.to_string()),
            session_id: manual
                .as_ref()
                .map(|run| run.session_id)
                .or(snapshot.session_id)
                .map(|id| id.to_string()),
            candidates: Vec::new(),
            probe_paused,
        }
    }

    /// Current status for the UI.
    pub async fn status(&self, pool: &SqlitePool) -> TrackingStatus {
        let mut status = self.snapshot_status().await;
        // A failing probe must not make the status call itself fail: the UI still
        // needs to show the phase and any run in progress.
        status.candidates = self.candidates(pool).await.unwrap_or_default();
        status
    }

    /// The session `game_id` is currently being saved as, when a run is open for it.
    pub async fn live_session_id(&self, game_id: EntityId) -> Option<EntityId> {
        if let Some(run) = self
            .manual_state()
            .await
            .filter(|run| run.game_id == game_id)
        {
            return Some(run.session_id);
        }
        let snapshot = self.snapshot.read().await;
        if snapshot.game_id == Some(game_id) {
            snapshot.session_id
        } else {
            None
        }
    }

    /// Running processes that are already mapped to a game.
    ///
    /// This is what makes "Start tracking" possible without the user hunting for
    /// a pid: the app already knows which executables belong to which game.
    pub async fn candidates(
        &self,
        pool: &SqlitePool,
    ) -> Result<Vec<ProcessCandidate>, TrackingError> {
        if !self.available {
            return Ok(Vec::new());
        }
        let probe = Arc::clone(&self.probe);
        // Use `join!` rather than `try_join!` so a failing OS probe does not
        // cancel the in-flight SQLite read and discard an in-memory connection.
        let (matcher_res, probe_res) = tokio::join!(
            mapping::ExecutableMatcher::load(pool),
            tokio::task::spawn_blocking(move || {
                let processes = probe.list_processes()?;
                let focused_win = probe.focused_window().ok().flatten();
                Ok::<_, TrackingError>((processes, focused_win))
            }),
        );
        let matcher = matcher_res?;
        let (processes, focused_win) =
            probe_res.map_err(|err| TrackingError::Probe(err.to_string()))??;
        let self_pid = std::process::id();
        let mut out = Vec::new();
        for process in processes {
            if process.pid == self_pid {
                continue;
            }
            let win_title = focused_win
                .as_ref()
                .filter(|w| w.pid == process.pid)
                .map(|w| w.title.as_str());
            if let Some(mapped) =
                matcher.match_process(process.exe_path.as_deref(), &process.exe_name, win_title)
            {
                out.push(ProcessCandidate {
                    pid: process.pid,
                    exe_name: process.exe_name,
                    game_id: mapped.game_id,
                    focused: process.focused,
                });
            }
        }
        Ok(out)
    }

    /// Whether the probe circuit breaker has tripped; the cooldown may or
    /// may not still be running.
    fn probe_breaker_tripped(&self) -> bool {
        self.probe_breaker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .tripped()
    }

    /// Check the probe circuit breaker for this poll.
    ///
    /// Returns `Some(was_tripped)` when the poll may run — `was_tripped` is
    /// whether the breaker tripped before this poll, so a failed half-open
    /// retry can stay silent — and `None` while the breaker is still cooling
    /// down and the poll must be skipped.
    fn probe_breaker_gate(&self, now: Timestamp) -> Option<bool> {
        let breaker = self
            .probe_breaker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if breaker.open(now.as_millis()) {
            None
        } else {
            Some(breaker.tripped())
        }
    }

    /// Read the process list, counted toward the probe circuit breaker.
    ///
    /// A success closes a tripped breaker and is reported once; a failure
    /// counts toward the trip threshold and is reported once when it trips.
    /// Only the probe read is counted here, so a database error elsewhere in
    /// the poll cannot trip the breaker.
    async fn list_processes_tracked_async(
        &self,
        now: Timestamp,
    ) -> Result<Vec<RunningProcess>, TrackingError> {
        let probe = Arc::clone(&self.probe);
        let result = tokio::task::spawn_blocking(move || probe.list_processes())
            .await
            .map_err(|err| probe::ProbeError::Failed(err.to_string()));
        match result {
            Ok(Ok(processes)) => {
                let resumed = self
                    .probe_breaker
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .record_success();
                if resumed {
                    eprintln!("playtime probe recovered; tracking resumed");
                }
                Ok(processes)
            }
            Ok(Err(err)) | Err(err) => {
                let tripped = self
                    .probe_breaker
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .record_failure(now.as_millis());
                if tripped {
                    eprintln!(
                        "playtime probe failed {PROBE_BREAKER_THRESHOLD} times in a row; \
                         pausing tracking polls for {}s until the probe recovers",
                        PROBE_BREAKER_COOLDOWN.as_secs()
                    );
                }
                Err(TrackingError::from(err))
            }
        }
    }

    /// Feed one poll into the state machine.
    ///
    /// Returns the segments that must be persisted, so the caller owns the
    /// database write and this stays testable.
    ///
    /// When the probe circuit breaker has tripped, the poll returns no
    /// segments without touching the probe until the cooldown elapses; see
    /// `ProbeBreaker`.
    pub async fn poll(
        &self,
        pool: &SqlitePool,
        device: &DeviceId,
        now: Timestamp,
    ) -> Result<Vec<Segment>, TrackingError> {
        if !self.available || !self.is_enabled().await {
            return Ok(Vec::new());
        }

        // Circuit breaker: while the probe is cooling down, skip the poll
        // instead of logging a failure every 2 s. Past the cooldown the poll
        // below runs normally; its process-list read is the half-open retry.
        let Some(was_tripped) = self.probe_breaker_gate(now) else {
            return Ok(Vec::new());
        };

        let mut tracker = self.tracker.lock().await;
        let mut events: Vec<(Event, Timestamp)> = Vec::new();
        let mut exited_game: Option<EntityId> = None;

        // Is the tracked process still alive?
        if let Some(target) = tracker.target().cloned() {
            let alive = self.probe.is_running(target.pid).unwrap_or(false);
            if !alive {
                exited_game = Some(target.game_id);
                events.push((Event::ProcessExited, now));
                self.release_launched_binding(target.game_id, target.pid)
                    .await;
            }
        }

        if tracker.target().is_none() {
            // Automatic mode starts when a mapped game takes the foreground.
            // Wall-clock mode starts when a mapped game starts running, because
            // playing it behind another window is the case it exists for.
            let next = match self.mode().await {
                TrackingMode::Auto => self.focused_mapped_process(pool, now).await,
                TrackingMode::Always => self.running_mapped_process(pool, now).await,
            };
            let next = match next {
                Ok(next) => next,
                // The half-open retry after a trip failed again: stay paused
                // without failing the poll, so the loop logs nothing more
                // until the probe recovers.
                Err(err) if was_tripped && err.is_probe_error() => return Ok(Vec::new()),
                Err(err) => return Err(err),
            };
            if let Some(process) = next {
                let game_id = EntityId::parse(&process.1)?;
                tracker.start(
                    TrackTarget {
                        game_id,
                        pid: process.0,
                        exe_path: process.2,
                    },
                    now,
                );
                let initial = self.start_or_handoff_on_launch(pool, game_id, now).await;
                events.push((initial, now));
            }
        } else if let Some(target) = tracker.target().cloned()
            && let Some(event) = self.focus_event(&tracker, &target).await
        {
            events.push((event, now));
        }

        // Which chapter this time belongs to. The user's manual timer wins over
        // detection: they stated it explicitly, and running both would write two
        // segments for the same stretch of time.
        if matches!(tracker.phase(), Phase::Tracking)
            && let Some(target) = tracker.target().cloned()
        {
            let manual = self.manual.read().await.clone();
            let chapter_id = match manual::manual_override(manual.as_ref(), target.game_id) {
                Some(chapter_id) => Some(chapter_id),
                None => match self
                    .poll_chapter(pool, target.pid, target.game_id, device, now)
                    .await
                {
                    Ok(detected) => detected,
                    Err(err) => {
                        // Falling back to game-level attribution is correct. Reporting
                        // it is not optional: a failing chapter write otherwise looks
                        // identical to "this engine has no verified profile".
                        eprintln!("chapter detection failed: {err}");
                        None
                    }
                },
            };
            if let Some(chapter_id) = chapter_id {
                events.push((Event::ChapterChanged(Some(chapter_id)), now));
            }
        }

        let mut segments = Vec::new();
        for (event, at) in events {
            segments.extend(tracker.apply(event, at));
        }

        // The manual timer consumes the same samples as detection, so a hand-
        // timed chapter and a detected session split an idle stretch identically.
        self.tick_manual(pool, &tracker, now).await;
        // A timer for a game that just closed ends with it. Leaving it running
        // would bill wall-clock minutes to a chapter nobody is reading, and the
        // user asked for a run that stops when the window does.
        if let Some(game_id) = exited_game {
            self.finish_manual_for(pool, device, game_id, now, tracker.afk_config(), true)
                .await?;
        }

        self.publish_snapshot(&tracker, now).await;

        // Persist checkpoints as pending rows so a crash loses at most one interval.
        for segment in &segments {
            if segment.checkpoint {
                mapping::write_pending_session(pool, segment, device, now).await?;
            } else {
                mapping::promote_pending_session(pool, segment, device, now).await?;
            }
        }

        // Record which run is open so `recover` has something to tell a clean close
        // from a crash. A run that ended has no marker: sending Stop/Shutdown clears it.
        self.persist_open_run(pool, &tracker, now).await?;

        Ok(segments)
    }

    /// Resolve the chapter playing in `pid`, creating its row on first sight.
    ///
    /// Returns `None` on menus/unprofiled engines; `game_id` is passed in because `poll` holds the tracker lock.
    async fn poll_chapter(
        &self,
        pool: &SqlitePool,
        pid: u32,
        game_id: EntityId,
        device: &DeviceId,
        now: Timestamp,
    ) -> Result<Option<EntityId>, TrackingError> {
        // Source precedence comes from `vn_core::adapter::source_order`; only `WindowTitle` is active without a process hook.
        let engine: Option<String> = None;
        let order = vn_core::adapter::source_order(
            engine.as_deref(),
            vn_core::adapter::Platform::current(),
        );

        for source in order {
            let detected = match source {
                vn_core::adapter::ChapterSource::WindowTitle => {
                    self.chapter_from_title(pool, pid, game_id).await
                }
                // `MemoryScene` stays listed in `source_order` for honest capability reporting; process-memory reads were removed with the hook.
                vn_core::adapter::ChapterSource::MemoryScene => None,
            };

            if let Some(detected) = detected {
                return Ok(Some(
                    mapping::upsert_chapter(pool, game_id, &detected, device, now).await?,
                ));
            }
        }

        // No chapter this poll. That is a normal state (title screen, a menu, an
        // engine with no profile), so it is not an error.
        Ok(None)
    }

    /// Chapter from the focused window's caption.
    ///
    /// Preferred over memory: it needs no injection, so it keeps working when a
    /// game updates and cannot destabilise the game process.
    async fn chapter_from_title(
        &self,
        pool: &SqlitePool,
        pid: u32,
        game_id: EntityId,
    ) -> Option<mapping::DetectedChapter> {
        let window = self.probe.focused_window().ok().flatten()?;
        // The caption belongs to whichever window has focus; if that is not the
        // game we are tracking, it says nothing about this game's chapter.
        if window.pid != pid {
            return None;
        }

        let game_title = mapping::game_title(pool, game_id).await.ok().flatten()?;
        // Which format to read is the user's choice, so the verified Siglus
        // parser is one option rather than the only behaviour.
        let settings = crate::tracking::title_config::load(pool).await;
        let parsed = vn_core::title_settings::parse_with(&settings, &window.title, &game_title)?;

        let name = match &parsed.route {
            Some(route) => format!("{route} {}", parsed.position),
            None => parsed.position.clone(),
        };
        Some(mapping::DetectedChapter {
            // The caption is the identity: re-reading it next poll must match
            // this row rather than create a new chapter.
            raw_name: format!("title:{}", window.title.trim()),
            name,
            order: None,
            route_key: parsed
                .route
                .as_deref()
                .map(|route| format!("route:{route}")),
            route_name: parsed.route,
            // Kept so the UI can show exactly what the engine reported.
            position: Some(parsed.position),
        })
    }

    // Find a focused process whose executable is mapped to a game.
    async fn focused_mapped_process(
        &self,
        pool: &SqlitePool,
        now: Timestamp,
    ) -> Result<Option<(u32, String, String)>, TrackingError> {
        // A focus read that fails is "nothing focused", not a poll error:
        // every other focus consumer (focus_event, candidates, chapter
        // detection) already treats it that way, and a window can vanish
        // between the focus query and the property read.
        let Some(focused_pid) = self.probe.focused_pid().unwrap_or(None) else {
            return Ok(None);
        };
        let processes = self.list_processes_tracked_async(now).await?;
        let Some(process) = processes.iter().find(|p| p.pid == focused_pid) else {
            return Ok(None);
        };
        // Never track ourselves.
        if process.pid == std::process::id() {
            return Ok(None);
        }
        let title = self
            .probe
            .focused_window()
            .ok()
            .flatten()
            .filter(|w| w.pid == process.pid)
            .map(|w| w.title);

        if let Some(mapped) = mapping::game_for_executable_with_title(
            pool,
            process.exe_path.as_deref(),
            &process.exe_name,
            title.as_deref(),
        )
        .await?
        {
            return Ok(Some((
                process.pid,
                mapped.game_id,
                process.exe_path.clone().unwrap_or_default(),
            )));
        }

        // If the user explicitly launched this game/emulator from VN Asyik, honour
        // the per-game launch binding while that process (or its child at the same
        // executable path) is still running.
        // Only the exact pid qualifies. Matching on the executable path alone would
        // credit a later run of the same shared emulator host, including its own GUI
        // sitting idle, to whichever game was launched most recently.
        let launched = self.launched.read().await.clone();
        if let Some(binding) = launched
            && process.pid == binding.pid
        {
            return Ok(Some((
                process.pid,
                binding.game_id.to_string(),
                process
                    .exe_path
                    .clone()
                    .unwrap_or_else(|| binding.exe_path.clone()),
            )));
        }

        Ok(None)
    }

    /// Emit at most one focus/tick event per poll (never both, or time advances twice).
    ///
    /// Manual timers own accrual during overlap; wall-clock (`Always`) ignores window focus.
    async fn focus_event(&self, tracker: &Tracker, target: &TrackTarget) -> Option<Event> {
        let mode = self.mode().await;
        let manual_owns = {
            let manual = self.manual.read().await;
            manual
                .as_ref()
                .is_some_and(|run| run.game_id == target.game_id)
        };
        if manual_owns {
            if tracker.phase() != Phase::Paused {
                *self.manual_paused.write().await = true;
                return Some(Event::HandoffToManual);
            }
            return None;
        }
        if *self.manual_paused.read().await {
            *self.manual_paused.write().await = false;
            return Some(Event::Resume);
        }

        if mode == TrackingMode::Auto {
            let is_focused = self.probe.focused_pid().unwrap_or(None) == Some(target.pid);
            if !is_focused {
                return matches!(tracker.phase(), Phase::Tracking).then_some(Event::FocusLost);
            }
        }

        Some(match tracker.phase() {
            Phase::Tracking => Event::Tick {
                idle_for_ms: if mode == TrackingMode::Always {
                    // Every second counts, so nothing is reported as idle.
                    0
                } else {
                    self.probe
                        .presence()
                        .map_or(0, |presence| presence.idle_for_ms)
                },
            },
            _ => Event::FocusGained,
        })
    }

    /// Sample immediately after Start/Resume so their replies use current focus.
    pub async fn sample_manual(&self, pool: &SqlitePool, now: Timestamp) {
        let tracker = self.tracker.lock().await;
        self.tick_manual(pool, &tracker, now).await;
    }

    /// Feed one sample into the manual timer, using the same rule as playtime.
    async fn tick_manual(&self, pool: &SqlitePool, tracker: &Tracker, now: Timestamp) {
        let Some(manual_game) = self.manual.read().await.as_ref().map(|run| run.game_id) else {
            return;
        };
        let mode = self.mode().await;
        let afk = tracker.afk_config();
        let target = tracker.target().cloned();
        let focused = self.probe.focused_pid().unwrap_or(None);
        let idle = self
            .probe
            .presence()
            .map_or(0, |presence| presence.idle_for_ms);
        // Resolve the running process for `manual_game`, whether automatic
        // tracking has already latched onto it or it is still a candidate.
        let running_pid = match &target {
            Some(t)
                if t.game_id == manual_game && self.probe.is_running(t.pid).unwrap_or(false) =>
            {
                Some(t.pid)
            }
            _ => {
                let candidate_pid = self
                    .candidates(pool)
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .find(|candidate| candidate.game_id == manual_game.to_string())
                    .map(|candidate| candidate.pid);
                match candidate_pid {
                    Some(pid) => Some(pid),
                    None => self
                        .launched
                        .read()
                        .await
                        .as_ref()
                        .filter(|bound| {
                            bound.game_id == manual_game
                                && self.probe.is_running(bound.pid).unwrap_or(false)
                        })
                        .map(|bound| bound.pid),
                }
            }
        };

        let mut slot = self.manual.write().await;
        let Some(run) = slot.as_mut() else {
            return;
        };
        if !run.is_running() {
            return;
        }

        let sample = if !self.available {
            // A platform with no process probe has no window to watch, so the OS
            // idle reading is the only honest sample.
            manual::ManualSample::Count {
                idle_for_ms: idle,
                all_active: false,
                threshold_ms: afk.threshold_ms,
            }
        } else if let Some(pid) = running_pid {
            if mode == TrackingMode::Always {
                // Wall clock while the game process is running: nothing is away.
                manual::ManualSample::Count {
                    idle_for_ms: 0,
                    all_active: true,
                    threshold_ms: afk.threshold_ms,
                }
            } else if focused != Some(pid) {
                // Another window is in front. Automatic playtime pauses here, so
                // the manual timer pauses with it instead of billing minutes
                // nobody read.
                manual::ManualSample::Skip
            } else {
                manual::ManualSample::Count {
                    idle_for_ms: idle,
                    all_active: false,
                    threshold_ms: afk.threshold_ms,
                }
            }
        } else {
            // The game is not open at all: never bill time to a closed game.
            manual::ManualSample::Skip
        };
        run.tick(now, sample);
    }

    /// End a manual timer when the game it times stops running.
    ///
    /// `afk` is passed in because `poll` already holds the tracker lock; taking
    /// it again here would deadlock the loop.
    async fn finish_manual_for(
        &self,
        pool: &SqlitePool,
        device: &DeviceId,
        game_id: EntityId,
        now: Timestamp,
        afk: AfkConfig,
        remember: bool,
    ) -> Result<(), TrackingError> {
        let finished = {
            let mut slot = self.manual.write().await;
            match slot.as_ref() {
                Some(run) if run.game_id == game_id => slot.take(),
                _ => None,
            }
        };
        let Some(mut run) = finished else {
            return Ok(());
        };
        *self.manual_paused.write().await = false;
        if remember {
            if let Some(target) = auto_route::target_from_manual(&run) {
                auto_route::remember(pool, run.game_id, &target).await;
            }
        } else {
            auto_route::clear(pool, run.game_id).await;
        }
        let (active, away) = run.finish(now, afk);
        if active + away <= 0 {
            return Ok(());
        }
        let segment = vn_core::tracker::Segment {
            session_id: run.session_id,
            game_id: run.game_id,
            chapter_id: run.chapter_id,
            route_id: run.route_id,
            started_at: run.started_at,
            ended_at: now,
            active_ms: active,
            afk_ms: away,
            checkpoint: false,
        };
        mapping::promote_pending_session(pool, &segment, device, now).await?;
        Ok(())
    }

    /// A running process mapped to a game, whether or not it owns the foreground.
    ///
    /// Wall-clock mode counts a game that is open behind another window, so the
    /// focus requirement that starts an automatic run would leave it uncounted
    /// until the user looked at it. The focused game wins when there is one, then
    /// the process launched from the app, then the first mapped process.
    async fn running_mapped_process(
        &self,
        pool: &SqlitePool,
        now: Timestamp,
    ) -> Result<Option<(u32, String, String)>, TrackingError> {
        // As in focused_mapped_process: a failed focus read is "nothing
        // focused", not a poll error.
        let focused_pid = self.probe.focused_pid().unwrap_or(None);
        let focused_win = self.probe.focused_window().ok().flatten();
        let binding = self.launched.read().await.clone();
        let (processes, matcher) =
            tokio::try_join!(self.list_processes_tracked_async(now), async {
                mapping::ExecutableMatcher::load(pool)
                    .await
                    .map_err(TrackingError::from)
            })?;
        let mut fallback: Option<(u32, String, String)> = None;
        for process in processes {
            if process.pid == std::process::id() {
                continue;
            }
            let win_title = focused_win
                .as_ref()
                .filter(|window| window.pid == process.pid)
                .map(|window| window.title.as_str());
            let game_id = match matcher.match_process(
                process.exe_path.as_deref(),
                &process.exe_name,
                win_title,
            ) {
                Some(mapped) => mapped.game_id,
                // The launch binding is the only thing that can attribute an
                // executable no game claims, and only for that exact process.
                None => match &binding {
                    Some(bound) if bound.pid == process.pid => bound.game_id.to_string(),
                    _ => continue,
                },
            };
            let entry = (
                process.pid,
                game_id,
                process.exe_path.clone().unwrap_or_default(),
            );
            if focused_pid == Some(process.pid) {
                return Ok(Some(entry));
            }
            if fallback.is_none() {
                fallback = Some(entry);
            }
        }
        Ok(fallback)
    }

    /// Send an explicit event to the machine, e.g. from a Pause button.
    pub async fn send(
        &self,
        pool: &SqlitePool,
        device: &DeviceId,
        event: Event,
        now: Timestamp,
    ) -> Result<Vec<Segment>, TrackingError> {
        let mut tracker = self.tracker.lock().await;
        let manual_game = self
            .manual_state()
            .await
            .filter(|run| {
                tracker
                    .target()
                    .is_some_and(|target| target.game_id == run.game_id)
            })
            .map(|run| run.game_id);
        let manual_control = manual_game.is_some() && matches!(event, Event::Pause | Event::Resume);
        if let Some(game_id) = manual_game {
            match event {
                Event::Pause => {
                    let mut slot = self.manual.write().await;
                    if let Some(run) = slot.as_mut().filter(|run| run.is_running()) {
                        let _ = run.pause(now);
                    }
                }
                Event::Resume => {
                    {
                        let mut slot = self.manual.write().await;
                        if let Some(run) = slot.as_mut().filter(|run| !run.is_running()) {
                            let _ = run.resume(now);
                        }
                    }
                    self.tick_manual(pool, &tracker, now).await;
                }
                Event::Stop => {
                    self.finish_manual_for(pool, device, game_id, now, tracker.afk_config(), false)
                        .await?;
                }
                Event::Shutdown | Event::ProcessExited => {
                    self.finish_manual_for(pool, device, game_id, now, tracker.afk_config(), true)
                        .await?;
                }
                _ => {}
            }
        }
        let releases = matches!(event, Event::Stop | Event::Shutdown | Event::ProcessExited);
        // The run being released, captured before applying the event clears
        // it: the launch binding is only released for this run, not for a
        // newer game launched while it was still open.
        let released_target = tracker.target().cloned();
        let segments = if manual_control {
            Vec::new()
        } else {
            tracker.apply(event, now)
        };
        for segment in &segments {
            mapping::promote_pending_session(pool, segment, device, now).await?;
        }
        if releases {
            // A binding that outlived its run would attribute a later process to a
            // game the user already stopped.
            if let Some(target) = released_target {
                self.release_launched_binding(target.game_id, target.pid)
                    .await;
            }
            *self.manual_paused.write().await = false;
        }
        let mut snapshot = self.snapshot.write().await;
        snapshot.phase = tracker.phase();
        if tracker.target().is_none() {
            snapshot.game_id = None;
            snapshot.exe_path = None;
            snapshot.pid = None;
            snapshot.active_ms = 0;
            snapshot.afk_ms = 0;
            snapshot.unfocused_ms = 0;
            snapshot.chapter_id = None;
            snapshot.session_id = None;
        }
        Ok(segments)
    }

    /// Publish a snapshot of the open run for status reads.
    async fn publish_snapshot(&self, tracker: &Tracker, now: Timestamp) {
        let mut snapshot = self.snapshot.write().await;
        snapshot.phase = tracker.phase();
        snapshot.game_id = tracker.target().map(|target| target.game_id);
        snapshot.exe_path = tracker.target().map(|target| target.exe_path.clone());
        snapshot.pid = tracker.target().map(|target| target.pid);
        let open = tracker.peek(now);
        snapshot.session_id = open.as_ref().map(|open| open.session_id);
        if let Some(open) = open {
            snapshot.active_ms = open.active_ms;
            snapshot.afk_ms = open.afk_ms;
            snapshot.unfocused_ms = (open.ended_at.as_millis()
                - open.started_at.as_millis()
                - open.active_ms
                - open.afk_ms)
                .max(0);
            snapshot.chapter_id = open.chapter_id;
        }
    }

    /// Write or clear the open-run marker to match the machine's current state.
    async fn persist_open_run(
        &self,
        pool: &SqlitePool,
        tracker: &Tracker,
        now: Timestamp,
    ) -> Result<(), TrackingError> {
        let (Some(target), Some(open)) = (tracker.target(), tracker.peek(now)) else {
            mapping::clear_open_run(pool).await?;
            return Ok(());
        };
        let state = mapping::OpenRunState {
            game_id: target.game_id.to_string(),
            session_id: open.session_id.to_string(),
            chapter_id: open.chapter_id.map(|id| id.to_string()),
            started_at: open.started_at.as_millis(),
            active_ms: open.active_ms,
            afk_ms: open.afk_ms,
            exe_path: target.exe_path.clone(),
            checkpoint_at: now.as_millis(),
        };
        mapping::save_open_run(pool, &state).await?;
        Ok(())
    }

    /// Make sure a clean shutdown flushes the open run.
    pub async fn shutdown(
        &self,
        pool: &SqlitePool,
        device: &DeviceId,
        now: Timestamp,
    ) -> Result<Vec<Segment>, TrackingError> {
        let segments = self.send(pool, device, Event::Shutdown, now).await?;
        mapping::clear_open_run(pool).await?;
        Ok(segments)
    }
}

impl From<vn_core::model::ModelError> for TrackingError {
    fn from(err: vn_core::model::ModelError) -> Self {
        Self::Db(DbError::Corrupt(err.to_string()))
    }
}

pub(crate) fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Idle => "idle",
        Phase::Tracking => "tracking",
        Phase::Paused => "paused",
        Phase::Unfocused => "unfocused",
    }
}

/// Recover after an unclean shutdown.
///
/// Pending checkpoint rows are promoted into real sessions and the stale open-run
/// row is cleared. Nothing is discarded: a crash costs at most one poll interval,
/// which is what AGENTS.md §7 asks for.
pub async fn recover(
    pool: &SqlitePool,
    device: &DeviceId,
    now: Timestamp,
) -> Result<usize, DbError> {
    let pending = mapping::list_pending_sessions(pool).await?;
    let mut recovered = 0;
    for segment in pending {
        mapping::promote_pending_session(pool, &segment, device, now).await?;
        recovered += 1;
    }
    mapping::clear_open_run(pool).await?;
    Ok(recovered)
}

#[cfg(test)]
mod tests;
