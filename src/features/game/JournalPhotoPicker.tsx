import { useCallback, useEffect, useMemo, useState } from "react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Chip } from "@/components/Chip";
import { Icon } from "@/components/Icon";
import { ScreenshotButton } from "@/features/game/ScreenshotButton";
import { isVideoShot } from "@/features/screenshots/ScreenshotLightbox";
import { api, IpcError } from "@/lib/ipc/client";
import type { ScreenshotCard } from "@/lib/ipc/types";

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

interface JournalPhotoPickerProps {
  /** Game whose local screenshots and videos can be pinned. */
  gameId: string;
  title: string;
  /** Currently pinned local media id, so the chosen tile can be marked. */
  selected: string;
  onSelect: (shotId: string) => void;
}

/**
 * Pinned-media picker reading the reader's own captured screenshots and
 * imported photos/videos for this game (never VNDB gallery images).
 */
export function JournalPhotoPicker({
  gameId,
  title,
  selected,
  onSelect,
}: JournalPhotoPickerProps) {
  const { t } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const os = useAppStore((state) => state.platform?.os);
  const [state, setState] = useState<{
    status: "loading" | "ready" | "error";
    shots: ScreenshotCard[];
  }>({ status: "loading", shots: [] });
  const [filter, setFilter] = useState<MediaFilter>("all");
  const [importing, setImporting] = useState(false);
  const [token, setToken] = useState(0);

  const reload = useCallback(() => {
    setState((previous) => ({ status: "loading", shots: previous.shots }));
    setToken((current) => current + 1);
  }, []);

  useEffect(() => {
    let cancelled = false;
    void api
      .screenshotList(gameId)
      .then((shots) => {
        if (!cancelled) setState({ status: "ready", shots });
      })
      .catch(() => {
        if (!cancelled) setState({ status: "error", shots: [] });
      });
    return () => {
      cancelled = true;
    };
  }, [gameId, token]);

  const hasPhotos = useMemo(
    () => state.shots.some((shot) => !isVideoShot(shot)),
    [state.shots],
  );
  const hasVideos = useMemo(
    () => state.shots.some((shot) => isVideoShot(shot)),
    [state.shots],
  );
  const showFilters = hasPhotos && hasVideos;

  const filteredShots = useMemo(() => {
    if (!showFilters || filter === "all") return state.shots;
    return state.shots.filter((shot) =>
      filter === "videos" ? isVideoShot(shot) : !isVideoShot(shot),
    );
  }, [state.shots, filter, showFilters]);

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
        reload();
      }
    } catch (caught) {
      pushToast("error", caught instanceof IpcError ? caught.message : t("common.error"));
    } finally {
      setImporting(false);
    }
  };

  const toolbar = (
    <div className="reading__picker-toolbar">
      <ScreenshotButton gameId={gameId} onCaptured={reload} />
      <Button variant="secondary" onClick={() => void importMedia()} disabled={importing}>
        <Icon name="image" size={16} />
        {importing ? t("screenshot.importing") : t("screenshot.import")}
      </Button>
    </div>
  );

  if (state.status === "loading" && state.shots.length === 0) {
    return (
      <div aria-busy="true" aria-label={t("reading.photoPick")}>
        {toolbar}
        <div className="gallery gallery--picker">
          {Array.from({ length: 6 }, (_, index) => (
            <div key={index} className="gallery__tile skeleton" />
          ))}
        </div>
      </div>
    );
  }

  if (state.status === "error") {
    return (
      <div className="reading__picker-empty">
        {toolbar}
        <div className="reading__error" role="alert">
          <p>{t("reading.photoLoadError")}</p>
          <Button variant="secondary" onClick={reload}>
            {t("common.retry")}
          </Button>
        </div>
      </div>
    );
  }

  if (state.shots.length === 0) {
    return (
      <div className="reading__picker-empty">
        {toolbar}
        <p className="body">
          {t(os === "linux" ? "reading.photoEmptyLinux" : "reading.photoEmpty")}
        </p>
      </div>
    );
  }

  return (
    <div className="reading__picker">
      {toolbar}
      {showFilters ? (
        <div className="shots__filters" role="group" aria-label={t("reading.photoPick")}>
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
      <ul className="gallery gallery--picker">
        {filteredShots.map((shot) => {
          const isSelected = shot.id === selected;
          const video = isVideoShot(shot);
          const baseLabel = t(video ? "reading.videoChoose" : "reading.photoChoose", {
            title,
          });
          const label = shot.caption ? `${baseLabel}: ${shot.caption}` : baseLabel;
          return (
            <li key={shot.id} className="gallery__item">
              <button
                type="button"
                className={
                  isSelected ? "gallery__tile gallery__tile--selected" : "gallery__tile"
                }
                aria-pressed={isSelected}
                aria-label={label}
                onClick={() => onSelect(shot.id)}
              >
                <PickerThumbnail id={shot.id} video={video} />
                {video ? (
                  <span className="shots__video-badge" aria-hidden="true">
                    <Icon name="play" size={12} />
                    {t("screenshot.videoBadge")}
                  </span>
                ) : null}
                {shot.caption ? (
                  <span className="shots__caption-badge">{shot.caption}</span>
                ) : null}
                {isSelected ? (
                  <span className="gallery__selected-badge" aria-hidden="true">
                    <Icon name="check" size={14} />
                  </span>
                ) : null}
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** One picker tile's local media preview, fetched on mount. */
function PickerThumbnail({ id, video }: { id: string; video: boolean }) {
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
      alt=""
      aria-hidden="true"
      loading="lazy"
      decoding="async"
    />
  );
}
