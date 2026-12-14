import { Suspense, lazy, useCallback, useEffect, useMemo, useState } from "react";

import { useI18n } from "@/app/useI18n";
import { Icon } from "@/components/Icon";
import {
  dataUrlToBlobUrl,
  invalidateScreenshotImage,
  isVideoShot,
} from "@/features/screenshots/mediaCache";
import { api } from "@/lib/ipc/client";
import type { ScreenshotMedia } from "@/lib/ipc/types";

const ScreenshotLightbox = lazy(() =>
  import("@/features/screenshots/ScreenshotLightbox").then((m) => ({
    default: m.ScreenshotLightbox,
  })),
);

/**
 * Window-lifetime cache per local `shotId` avoiding redundant IPC round trips
 * across journal saves and focus changes.
 */
const mediaCache = new Map<string, Promise<ScreenshotMedia>>();
const listeners = new Set<() => void>();

function loadMedia(shotId: string): Promise<ScreenshotMedia> {
  const cached = mediaCache.get(shotId);
  if (cached) return cached;
  const pending = api.screenshotMedia(shotId);
  mediaCache.set(shotId, pending);
  // Evict rejected fetches so retries succeed once the media file is available.
  pending.catch(() => mediaCache.delete(shotId));
  return pending;
}

/** Drop cached journal media bytes/metadata when a capture is edited or deleted. */
export function invalidateJournalMedia(shotId?: string): void {
  if (shotId) {
    mediaCache.delete(shotId);
  } else {
    mediaCache.clear();
  }
  for (const listener of listeners) listener();
}

interface JournalPhotoProps {
  /** Local screenshot or video id (`game_screenshots.id`). */
  imageId: string;
  /** Game title, for accessible labels and alt text. */
  title: string;
}

export function JournalPhoto({ imageId, title }: JournalPhotoProps) {
  const { t } = useI18n();
  const [loaded, setLoaded] = useState<{
    key: string;
    revision: number;
    media: ScreenshotMedia | null;
  } | null>(null);
  const [revision, setRevision] = useState(0);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    const notify = (): void => setRevision((current) => current + 1);
    listeners.add(notify);
    return () => {
      listeners.delete(notify);
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    void loadMedia(imageId).then(
      (media) => {
        if (!cancelled) setLoaded({ key: imageId, revision, media });
      },
      () => {
        if (!cancelled) setLoaded({ key: imageId, revision, media: null });
      },
    );
    return () => {
      cancelled = true;
    };
  }, [imageId, revision]);

  const closeLightbox = useCallback(() => {
    setOpen(false);
  }, []);

  const current = loaded?.key === imageId && loaded.revision === revision ? loaded : null;
  const media = current?.media ?? null;

  const isVideo = isVideoShot(media?.shot);
  const videoBlobUrl = useMemo(() => {
    if (!media || !isVideo) return null;
    return dataUrlToBlobUrl(media.dataUrl);
  }, [media, isVideo]);

  useEffect(() => {
    if (!videoBlobUrl) return undefined;
    return () => {
      URL.revokeObjectURL(videoBlobUrl);
    };
  }, [videoBlobUrl]);

  if (!media) {
    // A pinned capture whose row or file is gone leaves a quiet message rather
    // than a broken media element.
    return (
      <p className="journal-photo journal-photo--gap">
        {current ? t("reading.photoMissing") : t("common.loading")}
      </p>
    );
  }

  const videoSrc = videoBlobUrl ?? media.dataUrl;

  return (
    <>
      <figure className="journal-photo">
        <button
          type="button"
          className="journal-photo__tile"
          aria-label={t(isVideo ? "reading.videoOpen" : "reading.photoOpen", {
            title,
          })}
          onClick={() => setOpen(true)}
        >
          {isVideo ? (
            <video
              className="journal-photo__img"
              src={videoSrc}
              muted
              playsInline
              preload="metadata"
              aria-hidden="true"
            />
          ) : (
            <img
              className="journal-photo__img"
              src={media.dataUrl}
              alt={t("reading.photoAlt", { title })}
              loading="lazy"
              decoding="async"
              width={media.shot.width}
              height={media.shot.height}
              data-screenshot-filename={`screenshot-${media.shot.id}.png`}
            />
          )}
          {isVideo ? (
            <span className="shots__video-badge" aria-hidden="true">
              <Icon name="play" size={12} />
              {t("screenshot.videoBadge")}
            </span>
          ) : null}
          {media.shot.caption ? (
            <span className="shots__caption-badge">{media.shot.caption}</span>
          ) : null}
        </button>
      </figure>

      {open ? (
        <Suspense fallback={null}>
          <ScreenshotLightbox
            shot={media.shot}
            initialMedia={{ id: media.shot.id, dataUrl: media.dataUrl }}
            onClose={closeLightbox}
            onDeleted={() => {
              invalidateScreenshotImage(media.shot.id);
              invalidateJournalMedia(media.shot.id);
            }}
            onUpdated={() => {
              invalidateScreenshotImage(media.shot.id);
              invalidateJournalMedia(media.shot.id);
            }}
          />
        </Suspense>
      ) : null}
    </>
  );
}
