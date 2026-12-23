import { useCallback, useEffect, useRef, useState } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { screenTranslateErrorText } from "@/features/screenTranslate/errors";
import type { Translator } from "@/i18n";
import { api, IpcError } from "@/lib/ipc/client";
import type {
  ProviderProfile,
  ScreenTranslateSettings,
  ScreenTranslateSnapshot,
} from "@/lib/ipc/types";

const MAX_PROVIDER_PROFILES = 12;

const PROVIDER_PRESETS = [
  {
    id: "openai",
    labelKey: "screenTranslate.preset.openai",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4o-mini",
  },
  {
    id: "openrouter",
    labelKey: "screenTranslate.preset.openrouter",
    baseUrl: "https://openrouter.ai/api/v1",
    model: "openai/gpt-4o-mini",
  },
  {
    id: "deepseek",
    labelKey: "screenTranslate.preset.deepseek",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
  },
  {
    id: "gemini",
    labelKey: "screenTranslate.preset.gemini",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    model: "gemini-2.5-flash",
  },
  {
    id: "groq",
    labelKey: "screenTranslate.preset.groq",
    baseUrl: "https://api.groq.com/openai/v1",
    model: "llama-3.3-70b-versatile",
  },
  {
    id: "mistral",
    labelKey: "screenTranslate.preset.mistral",
    baseUrl: "https://api.mistral.ai/v1",
    model: "mistral-small-latest",
  },
  {
    id: "ollama",
    labelKey: "screenTranslate.preset.ollama",
    baseUrl: "http://127.0.0.1:11434/v1",
    model: "qwen2.5:7b",
  },
  {
    id: "lmstudio",
    labelKey: "screenTranslate.preset.lmstudio",
    baseUrl: "http://127.0.0.1:1234/v1",
    model: "local-model",
  },
] as const;

function errorMessage(t: Translator, error: unknown): string {
  if (error instanceof IpcError) {
    return screenTranslateErrorText(t, error.code, error.message);
  }
  return t("common.error");
}

function newProfileId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `profile-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

export function aiProfileName(
  profile: ProviderProfile,
  index: number,
  t: Translator,
): string {
  const trimmed = profile.name.trim();
  return trimmed || t("screenTranslate.profileDefaultName", { n: index + 1 });
}

/**
 * Shared BYOK OpenAI-compatible AI provider settings panel, used by both
 * Terjemah Layar (Screen Translate) and Walkthrough AI translation.
 */
export function AiProviderPanel() {
  const { t } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const [snapshot, setSnapshot] = useState<ScreenTranslateSnapshot | null>(null);
  const [draft, setDraft] = useState<ScreenTranslateSettings | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState(false);
  const [keyDraft, setKeyDraft] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [fetchedModels, setFetchedModels] = useState<{
    profileId: string;
    baseUrl: string;
    models: string[];
  } | null>(null);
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

  const persistSettings = async (
    savePendingKey = true,
  ): Promise<ScreenTranslateSnapshot | null> => {
    if (!draft || !snapshot) return null;
    let saved = await api.screenTranslateSaveSettings(draft);
    applySnapshot(saved);
    const key = keyDraft.trim();
    if (savePendingKey && key) {
      saved = await api.screenTranslateSaveApiKey(saved.settings.activeProfileId, key);
      applySnapshot(saved);
      setKeyDraft("");
    }
    return saved;
  };

  const saveSettings = () => {
    void run("save", async () => {
      await persistSettings();
      pushToast("success", t("screenTranslate.saved"));
    });
  };

  const saveKey = () => {
    const key = keyDraft.trim();
    if (!key) {
      pushToast("error", t("screenTranslate.error.invalidApiKey"));
      return;
    }
    const profileId = draft?.activeProfileId;
    if (!profileId) return;
    void run("key", async () => {
      const saved = await persistSettings(false);
      const targetProfileId = saved?.settings.activeProfileId ?? profileId;
      const next = await api.screenTranslateSaveApiKey(targetProfileId, key);
      setSnapshot(next);
      setKeyDraft("");
      pushToast("success", t("screenTranslate.keySaved"));
    });
  };

  const clearKey = () => {
    const profileId = draft?.activeProfileId;
    if (!profileId) return;
    void run("key", async () => {
      const next = await api.screenTranslateClearApiKey(profileId);
      setSnapshot(next);
      pushToast("success", t("screenTranslate.keyCleared"));
    });
  };

  const testConnection = () => {
    void run("test", async () => {
      await persistSettings();
      const result = await api.screenTranslateTestProvider();
      pushToast("success", t("screenTranslate.testOk", { ms: result.latencyMs }));
    });
  };

  const fetchModels = () => {
    void run("models", async () => {
      const saved = await persistSettings();
      const list = await api.screenTranslateListProviderModels();
      const active = saved?.settings.profiles.find(
        (profile) => profile.id === saved.settings.activeProfileId,
      );
      setFetchedModels({
        profileId: saved?.settings.activeProfileId ?? "",
        baseUrl: active?.baseUrl ?? "",
        models: list,
      });
      pushToast(
        list.length === 0 ? "info" : "success",
        list.length === 0
          ? t("screenTranslate.modelsEmpty")
          : t("screenTranslate.modelsFetched", { n: list.length }),
      );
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
  const activePresetId =
    PROVIDER_PRESETS.find(
      (preset) =>
        preset.baseUrl === activeProfile.baseUrl && preset.model === activeProfile.model,
    )?.id ?? "custom";

  const updateActiveProfile = (patch: Partial<ProviderProfile>) => {
    setDraft((current) => {
      if (!current) return current;
      const activeId = current.profiles.some(
        (profile) => profile.id === current.activeProfileId,
      )
        ? current.activeProfileId
        : current.profiles[0]?.id;
      if (!activeId) return current;
      return {
        ...current,
        profiles: current.profiles.map((profile) =>
          profile.id === activeId ? { ...profile, ...patch } : profile,
        ),
      };
    });
  };

  const addProfile = () => {
    if (draft.profiles.length >= MAX_PROVIDER_PROFILES) return;
    const id = newProfileId();
    setDraft({
      ...draft,
      activeProfileId: id,
      profiles: [...draft.profiles, { id, name: "", baseUrl: "", model: "" }],
    });
    setKeyDraft("");
  };

  const deleteActiveProfile = () => {
    if (draft.profiles.length <= 1) return;
    const remaining = draft.profiles.filter((profile) => profile.id !== activeProfile.id);
    setDraft({
      ...draft,
      profiles: remaining,
      activeProfileId: remaining[0]?.id ?? draft.activeProfileId,
    });
    setKeyDraft("");
  };

  const selectProfile = (profileId: string) => {
    setDraft({ ...draft, activeProfileId: profileId });
    setKeyDraft("");
  };

  const applyPreset = (presetId: string) => {
    const preset = PROVIDER_PRESETS.find((item) => item.id === presetId);
    if (!preset) return;
    updateActiveProfile({
      baseUrl: preset.baseUrl,
      model: preset.model,
      ...(activeProfile.name.trim() ? {} : { name: t(preset.labelKey) }),
    });
  };

  return (
    <div className="screen-translate-panel">
      <section className="settings__group">
        <h2 className="settings__group-title">{t("settings.aiProviderTitle")}</h2>
        <p className="settings__hint">{t("settings.aiProviderIntro")}</p>

        <div className="settings__field">
          <label htmlFor="screen-translate-profile" className="settings__label">
            {t("screenTranslate.profileLabel")}
          </label>
          <div className="screen-translate-panel__actions screen-translate-panel__profile-row">
            <select
              id="screen-translate-profile"
              className="select"
              value={activeProfile.id}
              onChange={(event) => selectProfile(event.target.value)}
            >
              {draft.profiles.map((profile, index) => (
                <option key={profile.id} value={profile.id}>
                  {aiProfileName(profile, index, t)}
                </option>
              ))}
            </select>
            <Button
              disabled={draft.profiles.length >= MAX_PROVIDER_PROFILES}
              onClick={addProfile}
            >
              {t("screenTranslate.addProfile")}
            </Button>
            <Button
              variant="ghost"
              disabled={draft.profiles.length <= 1}
              onClick={deleteActiveProfile}
            >
              {t("screenTranslate.deleteProfile")}
            </Button>
          </div>
          <span className="settings__hint">{t("screenTranslate.profileHint")}</span>
        </div>

        <div className="settings__field">
          <label htmlFor="screen-translate-profile-name" className="settings__label">
            {t("screenTranslate.profileName")}
          </label>
          <input
            id="screen-translate-profile-name"
            className="input"
            maxLength={60}
            value={activeProfile.name}
            placeholder={aiProfileName(activeProfile, activeProfileIndex, t)}
            onChange={(event) => updateActiveProfile({ name: event.target.value })}
          />
        </div>

        <div className="settings__field">
          <label htmlFor="screen-translate-profile-preset" className="settings__label">
            {t("screenTranslate.profilePreset")}
          </label>
          <select
            id="screen-translate-profile-preset"
            className="select"
            value={activePresetId}
            onChange={(event) => applyPreset(event.target.value)}
          >
            <option value="custom">{t("screenTranslate.preset.custom")}</option>
            {PROVIDER_PRESETS.map((preset) => (
              <option key={preset.id} value={preset.id}>
                {t(preset.labelKey)}
              </option>
            ))}
          </select>
        </div>

        <div className="settings__field">
          <label htmlFor="screen-translate-base-url" className="settings__label">
            {t("screenTranslate.baseUrl")}
          </label>
          <input
            id="screen-translate-base-url"
            className="input"
            type="url"
            inputMode="url"
            spellCheck={false}
            value={activeProfile.baseUrl}
            placeholder={t("screenTranslate.baseUrlPlaceholder")}
            onChange={(event) => updateActiveProfile({ baseUrl: event.target.value })}
          />
          <span className="settings__hint">{t("screenTranslate.baseUrlHint")}</span>
        </div>

        <div className="settings__field">
          <label htmlFor="screen-translate-model" className="settings__label">
            {t("screenTranslate.model")}
          </label>
          <input
            id="screen-translate-model"
            className="input"
            spellCheck={false}
            value={activeProfile.model}
            placeholder={t("screenTranslate.modelPlaceholder")}
            onChange={(event) => updateActiveProfile({ model: event.target.value })}
          />
          <div className="screen-translate-panel__actions">
            <Button disabled={busy === "models"} onClick={fetchModels}>
              {busy === "models"
                ? t("screenTranslate.fetchingModels")
                : t("screenTranslate.fetchModels")}
            </Button>
            {fetchedModels &&
            fetchedModels.profileId === activeProfile.id &&
            fetchedModels.baseUrl === activeProfile.baseUrl &&
            fetchedModels.models.length > 0 ? (
              <select
                className="select"
                aria-label={t("screenTranslate.chooseModel")}
                value={
                  fetchedModels.models.includes(activeProfile.model)
                    ? activeProfile.model
                    : ""
                }
                onChange={(event) => {
                  if (event.target.value) {
                    updateActiveProfile({ model: event.target.value });
                  }
                }}
              >
                <option value="">{t("screenTranslate.chooseModel")}</option>
                {fetchedModels.models.map((model) => (
                  <option key={model} value={model}>
                    {model}
                  </option>
                ))}
              </select>
            ) : null}
          </div>
          <span className="settings__hint">{t("screenTranslate.modelFetchHint")}</span>
        </div>

        <div className="settings__field">
          <label htmlFor="screen-translate-api-key" className="settings__label">
            {t("screenTranslate.apiKey")}
          </label>
          <input
            id="screen-translate-api-key"
            className="input"
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={keyDraft}
            placeholder={t("screenTranslate.apiKeyPlaceholder")}
            onChange={(event) => setKeyDraft(event.target.value)}
          />
          <span className="settings__hint">
            {activeProfileKey?.hasKey && activeProfileKey.keyPreview
              ? t("screenTranslate.apiKeyStored", {
                  preview: activeProfileKey.keyPreview,
                })
              : t("screenTranslate.apiKeyNotStored")}
          </span>
          <span className="settings__hint">{t("screenTranslate.apiKeyHint")}</span>
          <div className="screen-translate-panel__actions">
            <Button disabled={busy === "key"} onClick={saveKey}>
              {t("screenTranslate.saveKey")}
            </Button>
            {activeProfileKey?.hasKey ? (
              <Button variant="ghost" disabled={busy === "key"} onClick={clearKey}>
                {t("screenTranslate.clearKey")}
              </Button>
            ) : null}
          </div>
        </div>

        <div className="screen-translate-panel__actions">
          <Button variant="primary" disabled={busy === "save"} onClick={saveSettings}>
            {t("screenTranslate.saveSettings")}
          </Button>
          <Button disabled={busy === "test"} onClick={testConnection}>
            {busy === "test"
              ? t("screenTranslate.testing")
              : t("screenTranslate.testConnection")}
          </Button>
        </div>
      </section>
    </div>
  );
}
