import { useEffect, useMemo, useState } from "react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Card, CardHeader } from "@/components/Card";
import { Chip } from "@/components/Chip";
import { Icon } from "@/components/Icon";
import { api, IpcError } from "@/lib/ipc/client";
import type { ScreenshotCard } from "@/lib/ipc/types";
import { ScreenshotButton } from "@/features/game/ScreenshotButton";
import { invalidateJournalMedia } from "@/features/game/JournalPhoto";
import {
  ScreenshotLightbox,
  isVideoShot,
} from "@/features/screenshots/ScreenshotLightbox";

type MediaFilter = "all" | "photos" | "videos";

const IMPORT_EXTENSIONS = [
  "png",
  "jpg",
  "jpeg",
  "webp",
  "mp4",
  "webm",
  "mov",
  "mkv",
  "m4v",
];

/**
 * Reader's local game captures and imported media (photos and videos), distinct
 * from the disposable VNDB gallery cache.
 */
export function ScreenshotLibrary({ gameId }: { gameId: string }) {
  const { t, locale } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const os = useAppStore((state) => state.platform?.os);
  // Key state by `gameId` so navigating between games never flashes stale captures.
  const [listed, setListed] = useState<{
    gameId: string;
    shots: ScreenshotCard[];
  } | null>(null);
  const [openId, setOpenId] = useState<string | null>(null);
  const [filter, setFilter] = useState<MediaFilter>("all");
  const [importing, setImporting] = useState(false);

  const shots = useMemo(
    () => (listed?.gameId === gameId ? listed.shots : []),
    [listed, gameId],
  );
  const loaded = listed?.gameId === gameId;

  // Trigger counter keeps list fetches inside the effect rather than driving them from event handlers.
  const [token, setToken] = useState(0);

  useEffect(() => {
    let active = true;
    void api
      .screenshotList(gameId)
      .then((next) => {
        if (active) setListed({ gameId, shots: next });
      })
      .catch(() => {
        // Leave the strip empty rather than blocking capture/import controls on list read failure.
        if (active) setListed({ gameId, shots: [] });
      });
    return () => {
      active = false;
    };
  }, [gameId, token]);

  const hasPhotos = useMemo(() => shots.some((shot) => !isVideoShot(shot)), [shots]);
  const hasVideos = useMemo(() => shots.some((shot) => isVideoShot(shot)), [shots]);
  const showFilters = hasPhotos && hasVideos;

  const filteredShots = useMemo(() => {
    if (!showFilters || filter === "all") return shots;
    return shots.filter((shot) =>
      filter === "videos" ? isVideoShot(shot) : !isVideoShot(shot),
    );
  }, [shots, filter, showFilters]);

  const openShot = useMemo(
    () => (openId ? (filteredShots.find((shot) => shot.id === openId) ?? null) : null),
    [filteredShots, openId],
  );

  const importMedia = async (): Promise<void> => {
    setImporting(true);
    try {
      const chosen = await openFileDialog({
        multiple: true,
        directory: false,
        title: t("screenshot.importPickTitle"),
        filters: [
          {
            name: t("screenshot.importFilter"),
            extensions: IMPORT_EXTENSIONS,
          },
        ],
      });
      if (!chosen) return;
      const paths = Array.isArray(chosen) ? chosen : [chosen];
      if (paths.length === 0) return;
      const added = await api.screenshotImport(gameId, paths);
      if (added.length > 0) {
        pushToast("success", t("screenshot.imported", { count: added.length }));
        setToken((current) => current + 1);
      }
    } catch (caught) {
      pushToast("error", caught instanceof IpcError ? caught.message : t("common.error"));
    } finally {
      setImporting(false);
    }
  };

  const toolbar = (
    <div className="shots__toolbar">
      <ScreenshotButton
        gameId={gameId}
        onCaptured={() => setToken((current) => current + 1)}
      />
      <Button variant="secondary" onClick={() => void importMedia()} disabled={importing}>
        <Icon name="image" size={16} />
        {importing ? t("screenshot.importing") : t("screenshot.import")}
      </Button>
    </div>
  );

  if (loaded && shots.length === 0) {
    return (
      <Card>
        <CardHeader
          title={
            <span className="shots__heading">
              <Icon name="camera" size={18} />
              {t("screenshot.title")}
            </span>
          }
        />
        <p className="body">
          {t(os === "linux" ? "screenshot.emptyLinux" : "screenshot.empty")}
        </p>
        {toolbar}
      </Card>
    );
  }

  return (
    <>
      <Card>
        <CardHeader
          title={
            <span className="shots__heading">
              <Icon name="camera" size={18} />
              {t("screenshot.title")}
            </span>
          }
          aside={
            <span className="caption">
              {t("screenshot.count", { count: shots.length })}
            </span>
          }
        />
        {toolbar}
        {showFilters ? (
          <div className="shots__filters" role="group" aria-label={t("screenshot.title")}>
            <Chip selected={filter === "all"} onClick={() => setFilter("all")}>
              {t("screenshot.filterAll")}
            </Chip>
            <Chip selected={filter === "photos"} onClick={() => setFilter("photos")}>
              {t("screenshot.filterPhotos")}
            </Chip>
            <Chip selected={filter === "videos"} onClick={() => setFilter("videos")}>
              {t("screenshot.filterVideos")}
            </Chip>
          </div>
        ) : null}
        <ul className="shots">
          {filteredShots.map((shot) => {
            const video = isVideoShot(shot);
            return (
              <li key={shot.id}>
                <button
                  type="button"
                  className="shots__tile"
                  onClick={() => setOpenId(shot.id)}
                  aria-label={t("screenshot.open", {
                    date: new Date(shot.capturedAt).toLocaleDateString(locale),
                  })}
                >
                  <Thumbnail id={shot.id} video={video} alt="" />
                  {video ? (
                    <span className="shots__video-badge" aria-hidden="true">
                      <Icon name="play" size={12} />
                      {t("screenshot.videoBadge")}
                    </span>
                  ) : null}
                  {shot.caption ? (
                    <span className="shots__caption-badge">{shot.caption}</span>
                  ) : null}
                </button>
              </li>
            );
          })}
        </ul>
      </Card>

      <ScreenshotLightbox
        shot={openShot}
        shots={filteredShots}
        onSelect={(next) => setOpenId(next.id)}
        onClose={() => setOpenId(null)}
        onDeleted={() => {
          if (openShot) invalidateJournalMedia(openShot.id);
          setToken((current) => current + 1);
        }}
        onUpdated={() => {
          if (openShot) invalidateJournalMedia(openShot.id);
          setToken((current) => current + 1);
        }}
      />
    </>
  );
}

/**
 * One tile's media preview, fetched on mount and cached by the browser afterwards.
 */
function Thumbnail({ id, video, alt }: { id: string; video: boolean; alt: string }) {
  const [src, setSrc] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    void api
      .screenshotImage(id)
      .then((next) => {
        if (active) setSrc(next);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [id]);

  if (!src) return <span className="shots__placeholder" aria-hidden="true" />;
  if (video) {
    return (
      <video
        className="shots__img"
        src={src}
        muted
        playsInline
        preload="metadata"
        aria-hidden="true"
      />
    );
  }
  return (
    <img
      className="shots__img"
      src={src}
      alt={alt}
      loading="lazy"
      data-screenshot-filename={`screenshot-${id}.png`}
    />
  );
}
