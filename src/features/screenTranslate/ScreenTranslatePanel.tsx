import { useCallback, useEffect, useRef, useState } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Chip } from "@/components/Chip";
import { Icon } from "@/components/Icon";
import { aiProfileName } from "@/features/settings/AiProviderPanel";
import { api, IpcError } from "@/lib/ipc/client";
import type {
  AnkiStatus,
  FuriganaMode,
  ScreenTranslateSettings,
  ScreenTranslateSnapshot,
  TranslationPosition,
} from "@/lib/ipc/types";
import type { Translator } from "@/i18n";
import { screenTranslateErrorText } from "./errors";
import { DEFAULT_CROP } from "./geometry";
import { NameGlossarySection } from "./NameGlossarySection";
import { TextAreaCropEditor } from "./TextAreaCropEditor";

const MODEL_TOTAL_BYTES = 45_970_040;
const LOCAL_DATA_TOTAL_BYTES = 1_463_091 + 3_226_405;
const TARGET_LANGUAGES = ["en", "id"] as const;
const CUSTOM_TARGET_LANGUAGE = "custom";
const MAX_CUSTOM_TARGET_LANGUAGE_LENGTH = 48;
const FURIGANA_MODES: FuriganaMode[] = ["kana", "romaji"];
const TRANSLATION_POSITIONS: TranslationPosition[] = [
  "auto",
  "bottom",
  "top",
  "nearDialog",
];

function errorMessage(t: Translator, error: unknown): string {
  if (error instanceof IpcError) {
    return screenTranslateErrorText(t, error.code, error.message);
  }
  return t("common.error");
}

function megabytes(bytes: number): string {
  return (bytes / (1024 * 1024)).toFixed(1);
}

function isSupported(snapshot: ScreenTranslateSnapshot | null): boolean {
  return snapshot?.supported === true;
}

/** Settings panel for Terjemah Layar. All network calls are explicit user actions. */
export function ScreenTranslatePanel({
  onOpenAiSettings,
}: { onOpenAiSettings?: () => void } = {}) {
  const { t } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const [snapshot, setSnapshot] = useState<ScreenTranslateSnapshot | null>(null);
  const [draft, setDraft] = useState<ScreenTranslateSettings | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState(false);
  const [ankiStatus, setAnkiStatus] = useState<AnkiStatus | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const lastServer = useRef("");

  const refresh = useCallback(async () => {
    try {
      const next = await api.screenTranslateSnapshot();
      setSnapshot(next);
      setLoadError(false);
      const key = JSON.stringify(next.settings);
      if (key !== lastServer.current) {
        lastServer.current = key;
        setDraft(next.settings);
      }
    } catch {
      setLoadError(true);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    void api
      .screenTranslateSnapshot()
      .then(
        (next) => {
          if (cancelled) return;
          setSnapshot(next);
          setLoadError(false);
          const key = JSON.stringify(next.settings);
          lastServer.current = key;
          setDraft(next.settings);
        },
        () => {
          if (!cancelled) setLoadError(true);
        },
      )
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const onFocus = () => void refresh();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [refresh]);

  useEffect(() => {
    if (!snapshot?.modelDownloading && !snapshot?.localDataDownloading) {
      return undefined;
    }
    const timer = window.setTimeout(() => void refresh(), 1500);
    return () => window.clearTimeout(timer);
  }, [snapshot?.modelDownloading, snapshot?.localDataDownloading, refresh]);

  const run = async (name: string, action: () => Promise<void>): Promise<void> => {
    setBusy(name);
    try {
      await action();
    } catch (error) {
      pushToast("error", errorMessage(t, error));
    } finally {
      setBusy(null);
    }
  };

  const applySnapshot = (next: ScreenTranslateSnapshot) => {
    setSnapshot(next);
    const key = JSON.stringify(next.settings);
    lastServer.current = key;
    setDraft(next.settings);
  };

  const persistSettings = async (): Promise<ScreenTranslateSnapshot | null> => {
    if (!draft || !snapshot) return null;
    const saved = await api.screenTranslateSaveSettings(draft);
    applySnapshot(saved);
    return saved;
  };

  const toggleEnabled = (enabled: boolean) => {
    void run("enabled", async () => {
      const next = await api.screenTranslateSetEnabled(enabled);
      applySnapshot(next);
    });
  };

  const saveSettings = () => {
    void run("save", async () => {
      await persistSettings();
      pushToast("success", t("screenTranslate.saved"));
    });
  };

  const downloadModels = () => {
    void run("model", async () => {
      const next = await api.screenTranslateDownloadModels();
      applySnapshot(next);
    });
  };

  const downloadLocalData = () => {
    void run("localData", async () => {
      const next = await api.screenTranslateDownloadLocalData();
      applySnapshot(next);
      pushToast("success", t("screenTranslate.localDataReady"));
    });
  };

  const toggleAutoPaused = (paused: boolean) => {
    void run("autoPaused", async () => {
      const next = await api.screenTranslateSetAutoPaused(paused);
      applySnapshot(next);
    });
  };

  const checkAnki = () => {
    void run("anki", async () => {
      await persistSettings();
      const status = await api.screenTranslateAnkiStatus();
      setAnkiStatus(status);
      if (status.available) {
        pushToast("success", t("screenTranslate.ankiConnected"));
      } else {
        pushToast(
          "error",
          t(
            status.androidIntentOnly
              ? "screenTranslate.error.ankiAndroidMissing"
              : "screenTranslate.error.ankiUnreachable",
          ),
        );
      }
    });
  };

  const startAndroid = () => {
    void run("android", async () => {
      const next = await api.screenTranslateAndroidStart();
      applySnapshot(next);
    });
  };

  const stopAndroid = () => {
    void run("android", async () => {
      const next = await api.screenTranslateAndroidStop();
      applySnapshot(next);
    });
  };

  const saveDisplay = (
    showFurigana: boolean,
    showTranslation: boolean,
    showGrammar?: boolean,
  ) => {
    void run("display", async () => {
      const next = await api.screenTranslateSaveDisplay(
        showFurigana,
        showTranslation,
        showGrammar ?? snapshot?.settings.showGrammar ?? true,
      );
      applySnapshot(next);
    });
  };

  if (loading && !snapshot) {
    return (
      <section className="settings__group screen-translate-panel" role="status">
        <p className="settings__hint">{t("screenTranslate.loading")}</p>
      </section>
    );
  }

  if (loadError && !snapshot) {
    return (
      <section className="settings__group screen-translate-panel" role="alert">
        <p className="settings__hint">{t("screenTranslate.loadError")}</p>
        <div className="screen-translate-panel__actions">
          <Button onClick={() => void refresh()}>{t("screenTranslate.refresh")}</Button>
        </div>
      </section>
    );
  }

  if (!snapshot || !draft) return null;

  const activeProfileIndex = Math.max(
    0,
    draft.profiles.findIndex((profile) => profile.id === draft.activeProfileId),
  );
  const activeProfile = draft.profiles[activeProfileIndex];
  if (!activeProfile) return null;
  const activeProfileKey = snapshot.profileKeys.find(
    (status) => status.profileId === activeProfile.id,
  );
  const providerReady =
    Boolean(activeProfile.baseUrl.trim()) &&
    Boolean(activeProfile.model.trim()) &&
    Boolean(activeProfileKey?.hasKey);
  const customTargetLanguage =
    draft.targetLanguage !== "en" && draft.targetLanguage !== "id";

  const supported = isSupported(snapshot);
  const android = snapshot.android;
  const modelDone = Math.min(MODEL_TOTAL_BYTES, snapshot.modelBytes);
  const localDataDone = Math.min(LOCAL_DATA_TOTAL_BYTES, snapshot.localDataBytes);

  return (
    <div className="screen-translate-panel">
      <section className="settings__group">
        <h2 className="settings__group-title">{t("screenTranslate.title")}</h2>
        <p className="settings__hint">{t("screenTranslate.intro")}</p>

        {!supported ? (
          <div className="screen-translate-panel__notice" role="status">
            <strong>{t("screenTranslate.unsupportedTitle")}</strong>
            <span>{t("screenTranslate.unsupportedBody")}</span>
          </div>
        ) : (
          <div className="settings__row">
            <span className="settings__label">
              {t("screenTranslate.title")}
              <span className="settings__hint">{t("screenTranslate.enableHint")}</span>
            </span>
            <div className="settings__control">
              <Chip
                selected={snapshot.settings.enabled}
                disabled={busy === "enabled"}
                onClick={() => toggleEnabled(!snapshot.settings.enabled)}
              >
                {snapshot.settings.enabled ? t("common.enabled") : t("common.disabled")}
              </Chip>
            </div>
          </div>
        )}
      </section>

      {supported && snapshot.settings.enabled ? (
        <>
          {snapshot.platform === "windows" ? (
            <section className="settings__group">
              <h2 className="settings__group-title">{t("screenTranslate.hotkey")}</h2>
              <div className="settings__row">
                <span className="settings__label">
                  {snapshot.hotkey ?? "Ctrl+Shift+O"}
                  <span className="settings__hint">
                    {t("screenTranslate.hotkeyHint", {
                      hotkey: snapshot.hotkey ?? "Ctrl+Shift+O",
                    })}
                  </span>
                </span>
              </div>
            </section>
          ) : null}

          {snapshot.platform === "android" ? (
            <section className="settings__group">
              <h2 className="settings__group-title">
                {t("screenTranslate.androidTitle")}
              </h2>
              <p className="settings__hint">{t("screenTranslate.androidIntro")}</p>
              <div className="settings__row">
                <span className="settings__label">
                  {t("screenTranslate.androidOverlayPermission")}
                  <span className="settings__hint">
                    {android?.overlayPermission
                      ? t("screenTranslate.androidPermissionGranted")
                      : t("screenTranslate.androidPermissionMissing")}
                  </span>
                </span>
              </div>
              <div className="settings__row">
                <span className="settings__label">
                  {t("screenTranslate.androidNotifications")}
                  <span className="settings__hint">
                    {android?.notifications
                      ? t("screenTranslate.androidPermissionGranted")
                      : t("screenTranslate.androidPermissionMissing")}
                  </span>
                </span>
              </div>
              <div className="settings__row">
                <span className="settings__label">
                  {android?.running
                    ? t("screenTranslate.androidRunning")
                    : t("screenTranslate.androidStopped")}
                  <span className="settings__hint">
                    {t("screenTranslate.androidStartHint")}
                  </span>
                </span>
                <div className="settings__control screen-translate-panel__actions">
                  {android?.running ? (
                    <Button disabled={busy === "android"} onClick={stopAndroid}>
                      <Icon name="stop" size={14} />
                      {t("screenTranslate.androidStop")}
                    </Button>
                  ) : (
                    <Button
                      variant="primary"
                      disabled={busy === "android"}
                      onClick={startAndroid}
                    >
                      <Icon name="play" size={14} />
                      {t("screenTranslate.androidStart")}
                    </Button>
                  )}
                </div>
              </div>
            </section>
          ) : null}

          <section className="settings__group">
            <h2 className="settings__group-title">
              {t("screenTranslate.providerTitle")}
            </h2>
            <div className="settings__row">
              <span className="settings__label">
                {providerReady
                  ? t("settings.aiProviderReady", {
                      name: aiProfileName(activeProfile, activeProfileIndex, t),
                      model: activeProfile.model,
                    })
                  : t("settings.aiProviderMissing")}
                <span className="settings__hint">{t("settings.aiProviderIntro")}</span>
              </span>
              {onOpenAiSettings ? (
                <div className="settings__control">
                  <Button variant="secondary" onClick={onOpenAiSettings}>
                    <Icon name="spark" size={14} />
                    {t("settings.aiProviderManage")}
                  </Button>
                </div>
              ) : null}
            </div>

            <div className="settings__field">
              <label htmlFor="screen-translate-language" className="settings__label">
                {t("screenTranslate.targetLanguage")}
              </label>
              <select
                id="screen-translate-language"
                className="select"
                value={
                  customTargetLanguage ? CUSTOM_TARGET_LANGUAGE : draft.targetLanguage
                }
                onChange={(event) => {
                  const value = event.target.value;
                  setDraft({
                    ...draft,
                    targetLanguage: value === CUSTOM_TARGET_LANGUAGE ? "" : value,
                  });
                }}
              >
                {TARGET_LANGUAGES.map((code) => (
                  <option key={code} value={code}>
                    {t(`screenTranslate.language.${code}`)}
                  </option>
                ))}
                <option value={CUSTOM_TARGET_LANGUAGE}>
                  {t("screenTranslate.language.custom")}
                </option>
              </select>
            </div>

            {customTargetLanguage ? (
              <div className="settings__field">
                <label
                  htmlFor="screen-translate-custom-language"
                  className="settings__label"
                >
                  {t("screenTranslate.customLanguageLabel")}
                </label>
                <input
                  id="screen-translate-custom-language"
                  className="input"
                  autoComplete="off"
                  maxLength={MAX_CUSTOM_TARGET_LANGUAGE_LENGTH}
                  value={draft.targetLanguage}
                  placeholder={t("screenTranslate.customLanguagePlaceholder")}
                  onChange={(event) =>
                    setDraft({ ...draft, targetLanguage: event.target.value })
                  }
                />
                <span className="settings__hint">
                  {t("screenTranslate.customLanguageHint")}
                </span>
              </div>
            ) : null}

            <div className="settings__field">
              <label htmlFor="screen-translate-context-lines" className="settings__label">
                {t("screenTranslate.contextLines")}
              </label>
              <input
                id="screen-translate-context-lines"
                className="input"
                type="number"
                min={0}
                max={20}
                step={1}
                value={draft.contextLines}
                onChange={(event) => {
                  const parsed = Number.parseInt(event.target.value, 10);
                  const contextLines = Number.isNaN(parsed)
                    ? 0
                    : Math.max(0, Math.min(20, parsed));
                  setDraft({ ...draft, contextLines });
                }}
              />
              <span className="settings__hint">
                {t("screenTranslate.contextLinesHint")}
              </span>
            </div>

            <div className="screen-translate-panel__actions">
              <Button variant="primary" disabled={busy === "save"} onClick={saveSettings}>
                {t("screenTranslate.saveSettings")}
              </Button>
            </div>
          </section>

          <NameGlossarySection trackedGameId={snapshot.trackedGameId} />

          <section className="settings__group">
            <h2 className="settings__group-title">{t("screenTranslate.modelTitle")}</h2>
            <p className="settings__hint">{t("screenTranslate.modelHint")}</p>
            <div className="settings__row">
              <span className="settings__label">
                {snapshot.modelReady
                  ? t("screenTranslate.modelReady")
                  : snapshot.modelDownloading
                    ? t("screenTranslate.modelDownloading")
                    : t("screenTranslate.modelMissing")}
                <span className="settings__hint">
                  {t("screenTranslate.modelBytes", {
                    done: megabytes(modelDone),
                    total: megabytes(MODEL_TOTAL_BYTES),
                  })}
                </span>
              </span>
              <div className="settings__control">
                <Button
                  disabled={busy === "model" || snapshot.modelDownloading}
                  onClick={downloadModels}
                >
                  {t("screenTranslate.modelDownload")}
                </Button>
              </div>
            </div>
            {snapshot.modelError ? (
              <p className="screen-translate-panel__error" role="alert">
                {t("screenTranslate.error.modelDownloadFailed")}
              </p>
            ) : null}
          </section>

          <section className="settings__group">
            <h2 className="settings__group-title">
              {t("screenTranslate.localDataTitle")}
            </h2>
            <p className="settings__hint">{t("screenTranslate.localDataHint")}</p>
            <div className="settings__row">
              <span className="settings__label">
                {snapshot.localDataReady
                  ? t("screenTranslate.localDataReady")
                  : snapshot.localDataDownloading
                    ? t("screenTranslate.localDataDownloading")
                    : t("screenTranslate.localDataMissing")}
                <span className="settings__hint">
                  {t("screenTranslate.modelBytes", {
                    done: megabytes(localDataDone),
                    total: megabytes(LOCAL_DATA_TOTAL_BYTES),
                  })}
                </span>
              </span>
              <div className="settings__control">
                <Button
                  disabled={busy === "localData" || snapshot.localDataDownloading}
                  onClick={downloadLocalData}
                >
                  {t("screenTranslate.localDataDownload")}
                </Button>
              </div>
            </div>
            <p className="settings__hint">{t("screenTranslate.localDataAttribution")}</p>
            {snapshot.localDataError ? (
              <p className="screen-translate-panel__error" role="alert">
                {t("screenTranslate.error.localDataDownloadFailed")}
              </p>
            ) : null}
          </section>

          <section className="settings__group">
            <h2 className="settings__group-title">{t("screenTranslate.displayTitle")}</h2>
            <div className="settings__row">
              <span className="settings__label">{t("screenTranslate.showFurigana")}</span>
              <div className="settings__control">
                <Chip
                  selected={snapshot.settings.showFurigana}
                  disabled={busy === "display"}
                  onClick={() =>
                    saveDisplay(
                      !snapshot.settings.showFurigana,
                      snapshot.settings.showTranslation,
                    )
                  }
                >
                  {snapshot.settings.showFurigana
                    ? t("common.enabled")
                    : t("common.disabled")}
                </Chip>
              </div>
            </div>
            <div className="settings__field">
              <label htmlFor="screen-translate-furigana-mode" className="settings__label">
                {t("screenTranslate.furiganaMode")}
              </label>
              <select
                id="screen-translate-furigana-mode"
                className="select"
                value={draft.furiganaMode}
                onChange={(event) =>
                  setDraft({
                    ...draft,
                    furiganaMode: event.target.value as FuriganaMode,
                  })
                }
              >
                {FURIGANA_MODES.map((mode) => (
                  <option key={mode} value={mode}>
                    {t(`screenTranslate.furiganaMode.${mode}`)}
                  </option>
                ))}
              </select>
            </div>
            <div className="settings__row">
              <span className="settings__label">
                {t("screenTranslate.showTranslation")}
              </span>
              <div className="settings__control">
                <Chip
                  selected={snapshot.settings.showTranslation}
                  disabled={busy === "display"}
                  onClick={() =>
                    saveDisplay(
                      snapshot.settings.showFurigana,
                      !snapshot.settings.showTranslation,
                      snapshot.settings.showGrammar,
                    )
                  }
                >
                  {snapshot.settings.showTranslation
                    ? t("common.enabled")
                    : t("common.disabled")}
                </Chip>
              </div>
            </div>
            <div className="settings__row">
              <span className="settings__label">{t("screenTranslate.showGrammar")}</span>
              <div className="settings__control">
                <Chip
                  selected={snapshot.settings.showGrammar}
                  disabled={busy === "display"}
                  onClick={() =>
                    saveDisplay(
                      snapshot.settings.showFurigana,
                      snapshot.settings.showTranslation,
                      !snapshot.settings.showGrammar,
                    )
                  }
                >
                  {snapshot.settings.showGrammar
                    ? t("common.enabled")
                    : t("common.disabled")}
                </Chip>
              </div>
            </div>
            <div className="settings__field">
              <label
                htmlFor="screen-translate-translation-position"
                className="settings__label"
              >
                {t("screenTranslate.translationPosition")}
              </label>
              <select
                id="screen-translate-translation-position"
                className="select"
                value={draft.translationPosition}
                onChange={(event) =>
                  setDraft({
                    ...draft,
                    translationPosition: event.target.value as TranslationPosition,
                  })
                }
              >
                {TRANSLATION_POSITIONS.map((pos) => (
                  <option key={pos} value={pos}>
                    {t(`screenTranslate.translationPosition.${pos}`)}
                  </option>
                ))}
              </select>
            </div>
            <div className="screen-translate-panel__actions">
              <Button disabled={busy === "save"} onClick={saveSettings}>
                {t("screenTranslate.saveAllSettings")}
              </Button>
            </div>
          </section>

          <section className="settings__group">
            <h2 className="settings__group-title">{t("screenTranslate.autoTitle")}</h2>
            <p className="settings__hint">{t("screenTranslate.autoHint")}</p>
            <div className="settings__row">
              <span className="settings__label">{t("screenTranslate.autoEnable")}</span>
              <div className="settings__control screen-translate-panel__actions">
                <Chip
                  selected={draft.autoMode}
                  onClick={() => setDraft({ ...draft, autoMode: !draft.autoMode })}
                >
                  {draft.autoMode ? t("common.enabled") : t("common.disabled")}
                </Chip>
                {snapshot.settings.autoMode ? (
                  <Button
                    disabled={busy === "autoPaused"}
                    onClick={() => toggleAutoPaused(!snapshot.autoPaused)}
                  >
                    {snapshot.autoPaused
                      ? t("screenTranslate.overlay.autoResume")
                      : t("screenTranslate.overlay.autoPause")}
                  </Button>
                ) : null}
              </div>
            </div>
            {snapshot.autoBudgetReached ? (
              <p className="screen-translate-panel__error" role="status">
                {t("screenTranslate.autoBudgetReached")}
              </p>
            ) : null}
            <div className="screen-translate-crop">
              <label className="settings__field">
                <span className="settings__label">
                  {t("screenTranslate.autoInterval")}
                </span>
                <input
                  className="input"
                  type="number"
                  min={200}
                  max={5000}
                  step={50}
                  value={draft.autoIntervalMs}
                  onChange={(event) =>
                    setDraft({
                      ...draft,
                      autoIntervalMs: Number(event.target.value) || 400,
                    })
                  }
                />
              </label>
              <label className="settings__field">
                <span className="settings__label">{t("screenTranslate.autoSettle")}</span>
                <input
                  className="input"
                  type="number"
                  min={300}
                  max={5000}
                  step={50}
                  value={draft.autoSettleMs}
                  onChange={(event) =>
                    setDraft({
                      ...draft,
                      autoSettleMs: Number(event.target.value) || 700,
                    })
                  }
                />
              </label>
              <label className="settings__field">
                <span className="settings__label">
                  {t("screenTranslate.autoCooldown")}
                </span>
                <input
                  className="input"
                  type="number"
                  min={500}
                  max={30000}
                  step={100}
                  value={draft.autoMinCooldownMs}
                  onChange={(event) =>
                    setDraft({
                      ...draft,
                      autoMinCooldownMs: Number(event.target.value) || 2000,
                    })
                  }
                />
              </label>
              <label className="settings__field">
                <span className="settings__label">
                  {t("screenTranslate.autoMaxRequests")}
                </span>
                <input
                  className="input"
                  type="number"
                  min={0}
                  max={10000}
                  value={draft.autoMaxRequests}
                  onChange={(event) =>
                    setDraft({
                      ...draft,
                      autoMaxRequests: Math.max(0, Number(event.target.value) || 0),
                    })
                  }
                />
              </label>
              <label className="settings__field">
                <span className="settings__label">
                  {t("screenTranslate.autoMaxTokens")}
                </span>
                <input
                  className="input"
                  type="number"
                  min={0}
                  max={10000000}
                  step={1000}
                  value={draft.autoMaxTokens}
                  onChange={(event) =>
                    setDraft({
                      ...draft,
                      autoMaxTokens: Math.max(0, Number(event.target.value) || 0),
                    })
                  }
                />
              </label>
            </div>
            <div className="screen-translate-panel__actions">
              <Button disabled={busy === "save"} onClick={saveSettings}>
                {t("screenTranslate.saveAllSettings")}
              </Button>
            </div>
          </section>

          <section className="settings__group">
            <h2 className="settings__group-title">{t("screenTranslate.ankiTitle")}</h2>
            <p className="settings__hint">
              {snapshot.platform === "android"
                ? t("screenTranslate.ankiAndroidHint")
                : t("screenTranslate.ankiDesktopHint")}
            </p>
            <p className="settings__hint">
              {snapshot.platform === "android"
                ? t("screenTranslate.ankiSetupAndroid")
                : t("screenTranslate.ankiSetupDesktop")}
            </p>
            {snapshot.platform !== "android" ? (
              <>
                <div className="settings__field">
                  <label htmlFor="screen-translate-anki-url" className="settings__label">
                    {t("screenTranslate.ankiUrl")}
                  </label>
                  <input
                    id="screen-translate-anki-url"
                    className="input"
                    type="url"
                    spellCheck={false}
                    value={draft.anki.url}
                    onChange={(event) =>
                      setDraft({
                        ...draft,
                        anki: { ...draft.anki, url: event.target.value },
                      })
                    }
                  />
                </div>
                <div className="screen-translate-crop">
                  <label className="settings__field">
                    <span className="settings__label">
                      {t("screenTranslate.ankiDeck")}
                    </span>
                    <input
                      className="input"
                      value={draft.anki.deck}
                      onChange={(event) =>
                        setDraft({
                          ...draft,
                          anki: { ...draft.anki, deck: event.target.value },
                        })
                      }
                    />
                  </label>
                  <label className="settings__field">
                    <span className="settings__label">
                      {t("screenTranslate.ankiModel")}
                    </span>
                    <input
                      className="input"
                      value={draft.anki.model}
                      onChange={(event) =>
                        setDraft({
                          ...draft,
                          anki: { ...draft.anki, model: event.target.value },
                        })
                      }
                    />
                  </label>
                </div>
                <div className="screen-translate-crop">
                  {(
                    [
                      ["fieldExpression", "screenTranslate.ankiFieldExpression"],
                      ["fieldReading", "screenTranslate.ankiFieldReading"],
                      ["fieldMeaning", "screenTranslate.ankiFieldMeaning"],
                      ["fieldSentence", "screenTranslate.ankiFieldSentence"],
                      ["fieldTranslation", "screenTranslate.ankiFieldTranslation"],
                      ["fieldExplanation", "screenTranslate.ankiFieldExplanation"],
                    ] as const
                  ).map(([field, labelKey]) => (
                    <label key={field} className="settings__field">
                      <span className="settings__label">{t(labelKey)}</span>
                      <input
                        className="input"
                        value={draft.anki[field]}
                        onChange={(event) =>
                          setDraft({
                            ...draft,
                            anki: { ...draft.anki, [field]: event.target.value },
                          })
                        }
                      />
                    </label>
                  ))}
                </div>
              </>
            ) : null}
            <div className="screen-translate-panel__actions">
              {snapshot.platform !== "android" ? (
                <Button disabled={busy === "save"} onClick={saveSettings}>
                  {t("screenTranslate.saveAllSettings")}
                </Button>
              ) : null}
              <Button disabled={busy === "anki"} onClick={checkAnki}>
                {t("screenTranslate.ankiTest")}
              </Button>
            </div>
            {ankiStatus ? (
              <p className="settings__hint" role="status">
                {ankiStatus.available
                  ? t("screenTranslate.ankiStatusReady", {
                      decks: ankiStatus.decks.length,
                      models: ankiStatus.models.length,
                    })
                  : t(
                      ankiStatus.androidIntentOnly
                        ? "screenTranslate.error.ankiAndroidMissing"
                        : "screenTranslate.error.ankiUnreachable",
                    )}
              </p>
            ) : null}
          </section>

          <section className="settings__group">
            <h2 className="settings__group-title">{t("screenTranslate.cropTitle")}</h2>
            <p className="settings__hint">{t("screenTranslate.cropHint")}</p>
            <TextAreaCropEditor
              variant="panel"
              crop={draft.crop}
              onChange={(crop) =>
                setDraft((current) => (current ? { ...current, crop } : current))
              }
            />
            <div className="screen-translate-panel__actions">
              <Button variant="primary" disabled={busy === "save"} onClick={saveSettings}>
                {t("screenTranslate.cropSave")}
              </Button>
              <Button
                variant="ghost"
                disabled={busy === "save"}
                onClick={() =>
                  setDraft((current) =>
                    current ? { ...current, crop: DEFAULT_CROP } : current,
                  )
                }
              >
                {t("screenTranslate.cropReset")}
              </Button>
            </div>
          </section>

          {snapshot.usage.reported || snapshot.usage.requests > 0 ? (
            <section className="settings__group">
              <h2 className="settings__group-title">{t("screenTranslate.usageTitle")}</h2>
              <p className="settings__hint">
                {snapshot.usage.reported
                  ? t("screenTranslate.usageSummary", {
                      requests: snapshot.usage.requests,
                      total: snapshot.usage.totalTokens,
                    })
                  : t("screenTranslate.usageUnavailable")}
              </p>
            </section>
          ) : null}
        </>
      ) : null}
    </div>
  );
}
