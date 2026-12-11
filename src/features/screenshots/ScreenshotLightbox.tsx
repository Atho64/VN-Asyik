import { useEffect, useState } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Icon } from "@/components/Icon";
import { Sheet } from "@/components/Sheet";
import { api, IpcError } from "@/lib/ipc/client";
import type { ScreenshotCard } from "@/lib/ipc/types";

export function isVideoShot(shot: ScreenshotCard | null | undefined): boolean {
  return shot?.source === "imported_video";
}

/** Convert a base64 data URL into a Blob URL so Chromium/WebView2 can seek and buffer videos reliably. */
export function dataUrlToBlobUrl(dataUrl: string): string | null {
  if (!dataUrl.startsWith("data:") || typeof URL.createObjectURL !== "function") {
    return null;
  }
  const comma = dataUrl.indexOf(",");
  if (comma === -1) return null;
  const header = dataUrl.slice(5, comma);
  const mime = header.split(";")[0] || "application/octet-stream";
  const base64 = dataUrl.slice(comma + 1);
  try {
    const binary = atob(base64);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    return URL.createObjectURL(new Blob([bytes], { type: mime }));
  } catch {
    return null;
  }
}

/** Shared capture lightbox supporting images, imported videos, prev/next browsing, captions, copy/save, and delete. */
export function ScreenshotLightbox({
  shot,
  shots,
  initialMedia,
  onSelect,
  onClose,
  onDeleted,
  onUpdated,
}: {
  shot: ScreenshotCard | null;
  shots?: ScreenshotCard[];
  initialMedia?: { id: string; dataUrl: string } | null;
  onSelect?: (next: ScreenshotCard) => void;
  onClose: () => void;
  onDeleted?: () => void;
  onUpdated?: () => void;
}) {
  const { t, locale } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const os = useAppStore((state) => state.platform?.os);
  const [preview, setPreview] = useState<{ id: string; src: string } | null>(null);
  const [captionState, setCaptionState] = useState<{ id: string; text: string } | null>(
    null,
  );
  const [codecIssueId, setCodecIssueId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [savingCaption, setSavingCaption] = useState(false);

  // Keyed by id so switching shots never flashes the previous item's media or caption.
  const media = shot && preview?.id === shot.id ? preview.src : null;
  const captionDraft =
    shot && captionState?.id === shot.id ? captionState.text : (shot?.caption ?? "");
  const isVideo = isVideoShot(shot);
  const hasCodecIssue = Boolean(shot && codecIssueId === shot.id);

  const index = shot && shots ? shots.findIndex((item) => item.id === shot.id) : -1;
  const prevShot = index > 0 && shots ? (shots[index - 1] ?? null) : null;
  const nextShot =
    index >= 0 && shots && index + 1 < shots.length ? (shots[index + 1] ?? null) : null;

  useEffect(() => {
    if (!shot) return undefined;
    let active = true;
    let createdBlobUrl: string | null = null;
    const apply = (next: string): void => {
      if (!active) return;
      if (isVideoShot(shot)) {
        const blobUrl = dataUrlToBlobUrl(next);
        if (blobUrl) {
          createdBlobUrl = blobUrl;
          setPreview({ id: shot.id, src: blobUrl });
          return;
        }
      }
      setPreview({ id: shot.id, src: next });
    };

    if (initialMedia && initialMedia.id === shot.id) {
      apply(initialMedia.dataUrl);
    } else {
      void api
        .screenshotImage(shot.id)
        .then(apply)
        .catch(() => undefined);
    }
    return () => {
      active = false;
      if (createdBlobUrl) URL.revokeObjectURL(createdBlobUrl);
    };
  }, [shot, initialMedia]);

  useEffect(() => {
    if (!shot || !onSelect || (!prevShot && !nextShot)) return undefined;
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey)
        return;
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest("input, textarea, select, [contenteditable=true]")) return;
      if (event.key === "ArrowLeft" && prevShot) {
        event.preventDefault();
        onSelect(prevShot);
      } else if (event.key === "ArrowRight" && nextShot) {
        event.preventDefault();
        onSelect(nextShot);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [shot, onSelect, prevShot, nextShot]);

  const remove = async (target: ScreenshotCard): Promise<void> => {
    setBusy(true);
    try {
      await api.screenshotDelete(target.id);
      onClose();
      onDeleted?.();
    } catch (caught) {
      pushToast("error", caught instanceof IpcError ? caught.message : t("common.error"));
    } finally {
      setBusy(false);
    }
  };

  const copyImage = async (): Promise<void> => {
    if (!media || isVideo) return;
    setBusy(true);
    try {
      await api.screenshotCopy(media);
      pushToast("success", t("screenshot.copied"));
    } catch (caught) {
      pushToast(
        "error",
        caught instanceof IpcError ? caught.message : t("screenshot.copyFailed"),
      );
    } finally {
      setBusy(false);
    }
  };

  const saveImage = async (): Promise<void> => {
    if (!media || !shot || isVideo) return;
    setBusy(true);
    try {
      const saved = await api.screenshotSave(media, `screenshot-${shot.id}.png`);
      if (saved) pushToast("success", t("screenshot.saved"));
    } catch (caught) {
      pushToast(
        "error",
        caught instanceof IpcError ? caught.message : t("screenshot.saveFailed"),
      );
    } finally {
      setBusy(false);
    }
  };

  const saveCaption = async (event: React.FormEvent): Promise<void> => {
    event.preventDefault();
    if (!shot) return;
    setSavingCaption(true);
    try {
      await api.screenshotUpdateCaption(shot.id, captionDraft);
      pushToast("success", t("screenshot.captionSaved"));
      onUpdated?.();
    } catch (caught) {
      pushToast("error", caught instanceof IpcError ? caught.message : t("common.error"));
    } finally {
      setSavingCaption(false);
    }
  };

  const openExternalFile = async (): Promise<void> => {
    if (!shot) return;
    setBusy(true);
    try {
      await api.screenshotOpenFile(shot.id);
    } catch (caught) {
      pushToast("error", caught instanceof IpcError ? caught.message : t("common.error"));
    } finally {
      setBusy(false);
    }
  };

  const sourceKey = shot ? `screenshot.source.${shot.source}` : "";
  const sourceLabel = shot
    ? t(sourceKey) === sourceKey
      ? shot.source
      : t(sourceKey)
    : "";

  return (
    <Sheet
      open={shot !== null}
      title={
        shots && index >= 0
          ? `${t("screenshot.title")} (${index + 1}/${shots.length})`
          : t("screenshot.title")
      }
      onClose={onClose}
      wide
      footer={
        shot ? (
          <div className="lightbox__footer">
            <div className="lightbox__footer-group">
              {isVideo ? (
                <Button
                  variant="secondary"
                  onClick={() => void openExternalFile()}
                  disabled={busy}
                >
                  <Icon name="external" size={16} />
                  {t("screenshot.openExternal")}
                </Button>
              ) : null}
              {!isVideo && media && os !== "android" ? (
                <Button
                  variant="secondary"
                  onClick={() => void copyImage()}
                  disabled={busy}
                >
                  {t("screenshot.copy")}
                </Button>
              ) : null}
              {!isVideo && media ? (
                <Button
                  variant="secondary"
                  onClick={() => void saveImage()}
                  disabled={busy}
                >
                  <Icon name="image" size={16} />
                  {t("screenshot.save")}
                </Button>
              ) : null}
            </div>
            <Button variant="danger" onClick={() => void remove(shot)} disabled={busy}>
              <Icon name="trash" size={16} />
              {t("screenshot.delete")}
            </Button>
          </div>
        ) : null
      }
    >
      <figure className="lightbox">
        <div className="lightbox__stage">
          {onSelect && prevShot ? (
            <Button
              variant="secondary"
              size="icon"
              className="lightbox__nav lightbox__nav--prev"
              aria-label={t("screenshot.previous")}
              onClick={() => onSelect(prevShot)}
            >
              <Icon name="chevronLeft" size={18} />
            </Button>
          ) : null}

          {media ? (
            isVideo ? (
              <video
                key={shot?.id}
                className="lightbox__video"
                src={media}
                controls
                playsInline
                preload="auto"
                onLoadedMetadata={(event) => {
                  if (shot && event.currentTarget.videoWidth === 0) {
                    setCodecIssueId(shot.id);
                  }
                }}
                onError={() => {
                  if (shot) setCodecIssueId(shot.id);
                }}
              />
            ) : (
              <img
                className="lightbox__img"
                src={media}
                data-screenshot-filename={`screenshot-${shot?.id}.png`}
                tabIndex={0}
                alt={t("screenshot.alt", {
                  date: shot ? new Date(shot.capturedAt).toLocaleDateString(locale) : "",
                })}
                width={shot?.width}
                height={shot?.height}
              />
            )
          ) : (
            <div className="lightbox__loading" aria-busy="true">
              <span className="caption">{t("common.loading")}</span>
            </div>
          )}

          {onSelect && nextShot ? (
            <Button
              variant="secondary"
              size="icon"
              className="lightbox__nav lightbox__nav--next"
              aria-label={t("screenshot.next")}
              onClick={() => onSelect(nextShot)}
            >
              <Icon name="chevronLeft" size={18} className="lightbox__nav-next-icon" />
            </Button>
          ) : null}
        </div>

        {shot ? (
          <>
            {hasCodecIssue ? (
              <p className="caption lightbox__codec-hint" role="status">
                {t("screenshot.videoCodecHint")}
              </p>
            ) : null}
            <figcaption className="caption lightbox__caption">
              {t("screenshot.capturedAt", {
                date: new Date(shot.capturedAt).toLocaleString(locale),
              })}
              {" · "}
              {sourceLabel}
            </figcaption>
            <form
              className="lightbox__caption-form"
              onSubmit={(event) => void saveCaption(event)}
            >
              <input
                type="text"
                className="input"
                value={captionDraft}
                maxLength={300}
                placeholder={t("screenshot.captionPlaceholder")}
                aria-label={t("screenshot.captionPlaceholder")}
                onChange={(event) =>
                  setCaptionState({ id: shot.id, text: event.target.value })
                }
              />
              <Button
                type="submit"
                variant="secondary"
                disabled={savingCaption || captionDraft.trim() === shot.caption.trim()}
              >
                {t("screenshot.captionSave")}
              </Button>
            </form>
          </>
        ) : null}
      </figure>
    </Sheet>
  );
}
