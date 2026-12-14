import { useEffect, useState } from "react";
import { Link } from "react-router";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Icon } from "@/components/Icon";
import { ScreenshotButton } from "@/features/game/ScreenshotButton";
import { onForegroundReturn } from "@/lib/foreground";
import { api, IpcError } from "@/lib/ipc/client";
import type { AndroidSessionView, TrackingStatus } from "@/lib/ipc/types";
import { formatDuration } from "@/lib/time";

const ACTIVE_POLL_MS = 1_000;
const IDLE_POLL_MS = 5_000;

function sameAndroidSession(
  a: AndroidSessionView | null,
  b: AndroidSessionView,
): boolean {
  if (!a) return false;
  return (
    a.active === b.active &&
    a.gameId === b.gameId &&
    a.gameTitle === b.gameTitle &&
    a.targetName === b.targetName &&
    a.countedMs === b.countedMs &&
    a.elapsedMs === b.elapsedMs
  );
}

function sameTrackingStatus(a: TrackingStatus | null, b: TrackingStatus): boolean {
  if (!a) return false;
  return (
    a.available === b.available &&
    a.phase === b.phase &&
    a.game_id === b.game_id &&
    a.active_ms === b.active_ms &&
    a.afk_ms === b.afk_ms &&
    a.unfocused_ms === b.unfocused_ms &&
    a.probe_paused === b.probe_paused &&
    a.candidates.length === b.candidates.length &&
    a.candidates[0]?.exe_name === b.candidates[0]?.exe_name
  );
}

/**
 * Live playtime bar.
 *
 * Rendered when a desktop run is open, a mapped game is detected, or an Android
 * per-game session is active. Shows active and away time as separate figures.
 */
export function NowPlayingBar() {
  const { t, locale } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const setCards = useAppStore((state) => state.setCards);
  const isAndroid = useAppStore((state) => state.platform?.os === "android");
  // The platform is only known after boot. Polling before that would ask the
  // desktop command on Android (or the reverse) for as long as the bar is mounted.
  const ready = useAppStore((state) => state.platform !== null);
  const [status, setStatus] = useState<TrackingStatus | null>(null);
  const [androidSession, setAndroidSession] = useState<AndroidSessionView | null>(null);
  const [busy, setBusy] = useState(false);
  const [dismissed, setDismissed] = useState(false);

  const activeGameId = isAndroid
    ? (androidSession?.gameId ?? null)
    : (status?.game_id ?? null);
  const activeGameTitle = useAppStore((state) =>
    activeGameId
      ? (state.cards.find((card) => card.game.meta.id === activeGameId)?.game.title ??
        null)
      : null,
  );

  useEffect(() => {
    if (!ready || dismissed) return undefined;
    let cancelled = false;
    let timer = 0;

    const read = async (): Promise<number> => {
      try {
        if (isAndroid) {
          const next = await api.trackingAndroidStatus();
          if (!cancelled) {
            setAndroidSession((prev) => (sameAndroidSession(prev, next) ? prev : next));
          }
          return next.active ? ACTIVE_POLL_MS : IDLE_POLL_MS;
        }
        const next = await api.trackingStatus();
        if (!cancelled) {
          setStatus((prev) => (sameTrackingStatus(prev, next) ? prev : next));
        }
        const active =
          (next.phase !== "idle" && next.game_id !== null) ||
          next.candidates.length > 0 ||
          next.probe_paused;
        return active ? ACTIVE_POLL_MS : IDLE_POLL_MS;
      } catch {
        return IDLE_POLL_MS;
      }
    };

    const schedule = async (): Promise<void> => {
      if (cancelled || document.visibilityState === "hidden") return;
      const delay = await read();
      if (!cancelled) {
        timer = window.setTimeout(() => void schedule(), delay);
      }
    };

    const reconcileOnReturn = async (): Promise<void> => {
      window.clearTimeout(timer);
      if (!isAndroid) {
        void schedule();
        return;
      }
      try {
        const next = await api.trackingAndroidSession();
        if (!cancelled) {
          setAndroidSession((prev) => (sameAndroidSession(prev, next) ? prev : next));
          if (!next.active && next.countedMs > 0) {
            setCards(await api.listGames());
          }
        }
      } catch {
        // Best-effort foreground reconcile; next focus or poll will retry.
      } finally {
        if (!cancelled && document.visibilityState !== "hidden") {
          timer = window.setTimeout(() => void schedule(), IDLE_POLL_MS);
        }
      }
    };

    void schedule();
    const stopReturn = onForegroundReturn(() => {
      void reconcileOnReturn();
    });
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      stopReturn();
    };
  }, [isAndroid, ready, dismissed, setCards]);

  if (dismissed) return null;

  if (isAndroid) {
    if (!androidSession?.active || !androidSession.gameId) return null;
    const title = activeGameTitle ?? androidSession.gameTitle ?? androidSession.gameId;
    const activeMs = androidSession.elapsedMs ?? androidSession.countedMs;

    const stopAndroid = async (): Promise<void> => {
      setBusy(true);
      try {
        const next = await api.trackingAndroidStop();
        setAndroidSession(next);
        setCards(await api.listGames());
      } catch (caught) {
        pushToast(
          "error",
          caught instanceof IpcError ? caught.message : t("common.error"),
        );
      } finally {
        setBusy(false);
      }
    };

    return (
      <div className="glass nowplaying" role="status" aria-live="polite">
        <span
          aria-hidden="true"
          style={{
            width: 8,
            height: 8,
            borderRadius: "50%",
            background: "var(--success)",
          }}
        />
        <div style={{ minWidth: 0, flex: 1 }}>
          <div
            className="row__title"
            style={{ overflow: "hidden", textOverflow: "ellipsis" }}
          >
            {title}
          </div>
          <div className="caption tnum">
            {androidSession.targetName
              ? `${androidSession.targetName} · ${t("tracking.tracking")} · ${t("tracking.active")} ${formatDuration(activeMs, locale)}`
              : `${t("tracking.tracking")} · ${t("tracking.active")} ${formatDuration(activeMs, locale)}`}
          </div>
        </div>
        <div style={{ display: "flex", gap: "var(--space-2)" }}>
          <Button
            variant="ghost"
            onClick={() => void stopAndroid()}
            disabled={busy}
          >
            {t("tracking.stop")}
          </Button>
        </div>
      </div>
    );
  }

  if (!status || !status.available) return null;

  const running = status.phase !== "idle" && status.game_id !== null;
  const detected = !running && status.candidates.length > 0;
  // A tripped probe breaker keeps the bar up on its own: with polling paused
  // nothing will be detected or recorded, and silence would look like the
  // game simply is not running.
  if (!running && !detected && !status.probe_paused) return null;

  const title = activeGameTitle ?? (detected ? status.candidates[0]?.exe_name : null);
  if (!title && !status.probe_paused) return null;
  const awayMs = status.afk_ms + status.unfocused_ms;

  const act = async (action: () => Promise<void>): Promise<void> => {
    setBusy(true);
    try {
      await action();
      setStatus(await api.trackingStatus());
    } catch (caught) {
      pushToast(
        "error",
        caught instanceof IpcError ? caught.message : t("common.error"),
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="glass nowplaying"
      role="status"
      aria-live="polite"
    >
      <span
        aria-hidden="true"
        style={{
          width: 8,
          height: 8,
          borderRadius: "50%",
          background: status.probe_paused
            ? "var(--warning)"
            : status.phase === "tracking"
              ? "var(--success)"
              : status.phase === "paused"
                ? "var(--warning)"
                : "var(--text-faint)",
        }}
      />

      <div style={{ minWidth: 0, flex: 1 }}>
        <div className="row__title" style={{ overflow: "hidden", textOverflow: "ellipsis" }}>
          {detected
            ? `${t("tracking.detected")}: ${title}`
            : (title ?? t("tracking.probePaused"))}
        </div>
        <div className="caption tnum">
          {detected
            ? t("tracking.startHint")
            : running
              ? `${t(`tracking.${status.phase}`)} · ${t("tracking.active")} ${formatDuration(
                  status.active_ms,
                )}${
                  awayMs > 0
                    ? ` · ${t("tracking.away")} ${formatDuration(awayMs, locale)}`
                    : ""
                }${status.probe_paused ? ` · ${t("tracking.probePaused")}` : ""}`
              : t("tracking.probePausedHint")}
        </div>
      </div>

      {running ? (
        <div style={{ display: "flex", gap: "var(--space-2)" }}>
          {/* Capture sits next to Pause/Stop because it is only meaningful while
           * a game is actually running. */}
          <ScreenshotButton variant="ghost" />
          {status.phase === "paused" ? (
            <Button
              variant="secondary"
              onClick={() => void act(() => api.trackingResume())}
              disabled={busy}
            >
              {t("tracking.resume")}
            </Button>
          ) : (
            <Button
              variant="secondary"
              onClick={() => void act(() => api.trackingPause())}
              disabled={busy}
            >
              {t("tracking.pause")}
            </Button>
          )}
          <Button
            variant="ghost"
            onClick={() => void act(() => api.trackingStop())}
            disabled={busy}
          >
            {t("tracking.stop")}
          </Button>
        </div>
      ) : (
        <Link className="btn btn--secondary" to="/tracking">
          {t("nav.tracking")}
        </Link>
      )}

      <button
        type="button"
        aria-label={t("common.dismiss")}
        onClick={() => setDismissed(true)}
        style={{
          color: "var(--text-muted)",
          display: "grid",
          placeItems: "center",
          minWidth: "var(--touch-target)",
          minHeight: "var(--touch-target)",
        }}
      >
        <Icon name="close" size={14} />
      </button>
    </div>
  );
}
