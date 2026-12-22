import { useCallback, useEffect, useState } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { api, IpcError } from "@/lib/ipc/client";
import type { StorageCleanupResult, StorageUsageSummary } from "@/lib/ipc/types";

type CleanupAction = "vndb" | "vacuum" | "temp" | "translate" | "legacy";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kib = bytes / 1024;
  if (kib < 1024) return `${kib.toFixed(1)} KB`;
  const mib = kib / 1024;
  if (mib < 1024) return `${mib.toFixed(1)} MB`;
  return `${(mib / 1024).toFixed(2)} GB`;
}

export function StoragePanel() {
  const { t } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const [summary, setSummary] = useState<StorageUsageSummary | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyAction, setBusyAction] = useState<CleanupAction | null>(null);
  const [confirming, setConfirming] = useState<CleanupAction | null>(null);

  useEffect(() => {
    let cancelled = false;
    void api
      .storageUsageSummary()
      .then((data) => {
        if (!cancelled) setSummary(data);
      })
      .catch((caught: unknown) => {
        if (!cancelled) {
          pushToast(
            "error",
            caught instanceof IpcError ? caught.message : t("common.error"),
          );
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [pushToast, t]);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      setSummary(await api.storageUsageSummary());
    } catch (caught) {
      pushToast("error", caught instanceof IpcError ? caught.message : t("common.error"));
    } finally {
      setLoading(false);
    }
  }, [pushToast, t]);

  const runAction = async (action: CleanupAction): Promise<void> => {
    setBusyAction(action);
    setConfirming(null);
    try {
      let result: StorageCleanupResult;
      switch (action) {
        case "vndb":
          result = await api.storageClearVndbCache();
          break;
        case "vacuum":
          result = await api.storageVacuumDatabase();
          break;
        case "temp":
          result = await api.storageClearTempCache();
          break;
        case "translate":
          result = await api.storageClearScreenTranslate();
          break;
        case "legacy":
          result = await api.storageClearLegacyAi();
          break;
      }
      setSummary(result.summary);
      pushToast(
        "success",
        result.freedBytes > 0
          ? t("storage.freed", { size: formatBytes(result.freedBytes) })
          : t("storage.alreadyClean"),
      );
    } catch (caught) {
      pushToast("error", caught instanceof IpcError ? caught.message : t("common.error"));
    } finally {
      setBusyAction(null);
    }
  };

  const renderAction = (
    action: CleanupAction,
    label: string,
    disabled: boolean,
  ) => {
    if (confirming === action) {
      return (
        <div className="settings__control">
          <Button
            variant="danger"
            disabled={busyAction !== null}
            onClick={() => void runAction(action)}
          >
            {t("storage.confirmAction")}
          </Button>
          <Button
            variant="ghost"
            disabled={busyAction !== null}
            onClick={() => setConfirming(null)}
          >
            {t("storage.cancelAction")}
          </Button>
        </div>
      );
    }
    return (
      <div className="settings__control">
        <Button
          variant="secondary"
          disabled={disabled || busyAction !== null}
          onClick={() => setConfirming(action)}
        >
          {label}
        </Button>
      </div>
    );
  };

  const total = summary?.totalBytes ?? 0;
  const pct = (value: number): string =>
    total > 0 ? `${Math.max(value > 0 ? 2 : 0, Math.round((value / total) * 100))}%` : "0%";

  return (
    <section className="settings__group storage-panel" aria-label={t("storage.title")}>
      <div className="storage-panel__head">
        <div>
          <h2 className="settings__group-title">{t("storage.title")}</h2>
          <p className="settings__hint">{t("storage.subtitle")}</p>
        </div>
        <Button
          variant="ghost"
          disabled={loading || busyAction !== null}
          onClick={() => void refresh()}
        >
          {t("storage.refresh")}
        </Button>
      </div>

      {loading && !summary ? (
        <p className="settings__hint" role="status">
          {t("storage.loading")}
        </p>
      ) : summary ? (
        <>
          <div className="storage-panel__total">
            <span className="settings__label">{t("storage.total")}</span>
            <strong className="storage-panel__bytes">{formatBytes(summary.totalBytes)}</strong>
          </div>

          <div className="storage-bar" aria-hidden="true">
            <span
              className="storage-bar__seg storage-bar__seg--db"
              style={{ width: pct(summary.databaseBytes) }}
            />
            <span
              className="storage-bar__seg storage-bar__seg--vndb"
              style={{ width: pct(summary.vndbCacheImagesBytes) }}
            />
            <span
              className="storage-bar__seg storage-bar__seg--media"
              style={{ width: pct(summary.userMediaBytes) }}
            />
            <span
              className="storage-bar__seg storage-bar__seg--translate"
              style={{ width: pct(summary.screenTranslateBytes) }}
            />
            <span
              className="storage-bar__seg storage-bar__seg--temp"
              style={{ width: pct(summary.tempCacheBytes) }}
            />
            {summary.legacyAiPresent ? (
              <span
                className="storage-bar__seg storage-bar__seg--legacy"
                style={{ width: pct(summary.legacyAiBytes) }}
              />
            ) : null}
          </div>

          <div className="settings__row">
            <span className="settings__label">
              {t("storage.database")} · {formatBytes(summary.databaseBytes)}
              <span className="settings__hint">{t("storage.databaseHint")}</span>
            </span>
            {renderAction("vacuum", t("storage.vacuum"), summary.databaseBytes === 0)}
          </div>

          <div className="settings__row">
            <span className="settings__label">
              {t("storage.vndbCache")} · {formatBytes(summary.vndbCacheImagesBytes)}
              <span className="settings__hint">
                {t("storage.vndbCacheHint", {
                  files: String(summary.vndbCacheImageFiles),
                })}
              </span>
            </span>
            {renderAction(
              "vndb",
              t("storage.clearVndb"),
              summary.vndbCacheImagesBytes === 0 && summary.expiredVndbCacheRows === 0,
            )}
          </div>

          <div className="settings__row">
            <span className="settings__label">
              {t("storage.userMedia")} · {formatBytes(summary.userMediaBytes)}
              <span className="settings__hint">
                {t("storage.userMediaHint", {
                  files: String(summary.userMediaFiles),
                })}
              </span>
            </span>
            <span className="storage-panel__badge">{t("storage.protected")}</span>
          </div>

          <div className="settings__row">
            <span className="settings__label">
              {t("storage.screenTranslate")} · {formatBytes(summary.screenTranslateBytes)}
              <span className="settings__hint">{t("storage.screenTranslateHint")}</span>
            </span>
            {renderAction(
              "translate",
              t("storage.clearTranslate"),
              summary.screenTranslateBytes === 0,
            )}
          </div>

          <div className="settings__row">
            <span className="settings__label">
              {t("storage.tempCache")} · {formatBytes(summary.tempCacheBytes)}
              <span className="settings__hint">{t("storage.tempCacheHint")}</span>
            </span>
            {renderAction("temp", t("storage.clearTemp"), false)}
          </div>

          {summary.legacyAiPresent ? (
            <div className="settings__row">
              <span className="settings__label">
                {t("storage.legacyAi")} · {formatBytes(summary.legacyAiBytes)}
                <span className="settings__hint">{t("storage.legacyAiHint")}</span>
              </span>
              {renderAction("legacy", t("storage.clearLegacy"), false)}
            </div>
          ) : null}
        </>
      ) : null}
    </section>
  );
}
