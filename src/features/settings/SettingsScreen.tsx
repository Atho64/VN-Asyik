import { useEffect, useState } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Chip } from "@/components/Chip";
import { Icon } from "@/components/Icon";
import {
  AnimatedTabPanel,
  SlidingTabList,
  useDirectionalKey,
} from "@/components/TabMotion";
import { AiProviderPanel } from "@/features/settings/AiProviderPanel";
import { AppearancePanel } from "@/features/settings/AppearancePanel";
import { LocalePanel } from "@/features/settings/LocalePanel";
import { StoragePanel } from "@/features/settings/StoragePanel";
import { ScreenTranslatePanel } from "@/features/screenTranslate/ScreenTranslatePanel";
import { TitleParsingPanel } from "@/features/settings/TitleParsingPanel";
import {
  LibraryLaunchSection,
  StartupSection,
  WindowLaunchSection,
} from "@/features/settings/LaunchPrefsPanel";
import { TrackingScreen } from "@/features/tracking/TrackingScreen";
import { UpdatePanel } from "@/features/update/UpdatePanel";
import { SyncScreen } from "@/features/sync/SyncScreen";
import { DeviceSyncScreen } from "@/features/sync/DeviceSyncScreen";
import { api, IpcError } from "@/lib/ipc/client";
import { statusOrder } from "@/lib/library";
import type {
  AfkConfig,
  ConflictPolicy,
  PlatformInfo,
  RefreshAllOutcome,
  Support,
  SyncSettings,
} from "@/lib/ipc/types";

export type SettingsTab =
  | "general"
  | "tracking"
  | "ai"
  | "translate"
  | "vndb"
  | "transfer"
  | "storage";

/**
 * Settings screen consolidating General preferences, Tracking, VNDB Sync, and
 * Device Data Transfer & Backup into a single place.
 */
export default function SettingsScreen({
  initialTab,
}: { initialTab?: SettingsTab } = {}) {
  const { t } = useI18n();
  const prefs = useAppStore((state) => state.prefs);
  const setPrefs = useAppStore((state) => state.setPrefs);
  const appearance = useAppStore((state) => state.appearance);
  const platform = useAppStore((state) => state.platform);
  const pushToast = useAppStore((state) => state.pushToast);
  const [tab, setTab] = useState<SettingsTab>(initialTab ?? "general");
  const [afk, setAfk] = useState<AfkConfig | null>(null);
  // Initialised to the default (off), not null: the mount fetch only ever
  // flips it to true, so a stored false never triggers a state update and
  // the toggle is usable before the fetch lands.
  const [countUnfocused, setCountUnfocused] = useState<boolean>(false);
  const [syncSettings, setSyncSettings] = useState<SyncSettings | null>(null);

  useEffect(() => {
    let cancelled = false;
    void api
      .getAfkConfig()
      .then((config) => {
        if (!cancelled) setAfk(config);
      })
      .catch(() => undefined);
    void api
      .getCountUnfocused()
      .then((value) => {
        if (!cancelled) setCountUnfocused(value);
      })
      .catch(() => undefined);
    void api
      .vndbSyncSettings()
      .then((settings) => {
        if (!cancelled) setSyncSettings(settings);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);

  const apply = async (action: () => Promise<typeof prefs>): Promise<void> => {
    try {
      setPrefs(await action());
    } catch (caught) {
      pushToast("error", caught instanceof IpcError ? caught.message : t("common.error"));
    }
  };

  const isWindows = platform?.os === "windows";
  const tabDir = useDirectionalKey(tab, [
    "general",
    "tracking",
    "ai",
    "translate",
    "vndb",
    "transfer",
    "storage",
  ]);

  return (
    <div className="settings">
      <header className="page-head">
        <h1 className="page-title">{t("nav.settings")}</h1>
        <p className="page-sub">{t("app.name")}</p>
      </header>

      <SlidingTabList
        activeKey={tab}
        label={t("nav.settings")}
        className="tabs settings__tabs"
      >
        {(
          [
            ["general", "settings", "settings.tabGeneral"],
            ["tracking", "play", "nav.tracking"],
            ["ai", "spark", "settings.tabAi"],
            ["translate", "screen", "settings.tabScreenTranslate"],
            ["vndb", "sync", "settings.tabVndb"],
            ["transfer", "shelf", "settings.tabTransfer"],
            ["storage", "grid", "settings.tabStorage"],
          ] as const
        ).map(([value, icon, labelKey]) => (
          <button
            key={value}
            type="button"
            role="tab"
            aria-selected={tab === value}
            className="tabs__tab"
            onClick={() => setTab(value)}
          >
            <Icon name={icon} size={14} />
            {t(labelKey)}
          </button>
        ))}
      </SlidingTabList>

      <AnimatedTabPanel activeKey={tab} direction={tabDir}>
      {tab === "storage" ? <StoragePanel /> : null}

      {tab === "ai" ? <AiProviderPanel /> : null}

      {tab === "translate" ? (
        <ScreenTranslatePanel onOpenAiSettings={() => setTab("ai")} />
      ) : null}

      {tab === "vndb" ? (
        <>
          <SyncScreen />
          <MetadataRefreshPanel />
          {syncSettings ? (
            <VndbSyncPreferences
              syncSettings={syncSettings}
              setSyncSettings={setSyncSettings}
            />
          ) : null}
        </>
      ) : null}

      {/* Tracking joins the tab row with window-title parsing and the AFK group
          beside it: chapter detection, the idle threshold and the away-time
          toggle are tracking behaviour, so this one tab answers "how are my
          playtime and chapters measured" end to end. */}
      {tab === "tracking" ? (
        <>
          <TrackingScreen
            beforeExecutables={
              /* The unfocused-time rule sits between the main tracking controls
                 and the linked-apps/executables list so it stays near the top
                 without displacing Usage Access or the active session card.
                 Unlike idle detection below, it is not Windows-gated since
                 focus tracking works on Linux too. */
              <section className="settings__group">
                <h2 className="settings__group-title">{t("settings.unfocused")}</h2>

                <div className="settings__row">
                  <span className="settings__label">
                    {t("settings.unfocusedLabel")}
                    <span className="settings__hint">{t("settings.unfocusedHint")}</span>
                  </span>
                  <div className="settings__control">
                    <Chip
                      selected={countUnfocused === true}
                      onClick={() => {
                        void (async () => {
                          try {
                            setCountUnfocused(
                              await api.setCountUnfocused(!countUnfocused),
                            );
                          } catch (caught) {
                            pushToast(
                              "error",
                              caught instanceof IpcError
                                ? caught.message
                                : t("common.error"),
                            );
                          }
                        })();
                      }}
                    >
                      {countUnfocused
                        ? t("settings.unfocusedInclude")
                        : t("settings.unfocusedExclude")}
                    </Chip>
                  </div>
                </div>
              </section>
            }
          />
          {isWindows ? <TitleParsingPanel /> : null}
          {isWindows ? (
            <section className="settings__group">
              <h2 className="settings__group-title">{t("settings.afk")}</h2>

              <div className="settings__row">
                <span className="settings__label">
                  {t("settings.afkThreshold")}
                  <span className="settings__hint">{t("settings.afkThresholdHint")}</span>
                </span>
                <div className="settings__control">
                  {[30_000, 60_000, 300_000].map((threshold) => (
                    <Chip
                      key={threshold}
                      selected={afk?.threshold_ms === threshold}
                      onClick={() => {
                        if (!afk) return;
                        void (async () => {
                          try {
                            setAfk(await api.setAfkConfig(threshold, afk.exclude_afk));
                          } catch (caught) {
                            pushToast(
                              "error",
                              caught instanceof IpcError
                                ? caught.message
                                : t("common.error"),
                            );
                          }
                        })();
                      }}
                    >
                      {t("settings.seconds", { count: threshold / 1000 })}
                    </Chip>
                  ))}
                </div>
              </div>

              <div className="settings__row">
                <span className="settings__label">
                  {t("settings.awayLabel")}
                  <span className="settings__hint">{t("settings.afkExcludeHint")}</span>
                </span>
                <div className="settings__control">
                  <Chip
                    selected={afk?.exclude_afk === true}
                    onClick={() => {
                      if (!afk) return;
                      void (async () => {
                        try {
                          setAfk(
                            await api.setAfkConfig(afk.threshold_ms, !afk.exclude_afk),
                          );
                        } catch (caught) {
                          pushToast(
                            "error",
                            caught instanceof IpcError
                              ? caught.message
                              : t("common.error"),
                          );
                        }
                      })();
                    }}
                  >
                    {afk?.exclude_afk
                      ? t("settings.afkExclude")
                      : t("settings.afkInclude")}
                  </Chip>
                </div>
              </div>
            </section>
          ) : null}
        </>
      ) : null}

      {tab === "transfer" ? <DeviceSyncScreen /> : null}

      {tab === "general" ? (
        <>
          <section className="settings__group">
            <h2 className="settings__group-title">{t("settings.language")}</h2>
            <div className="settings__row">
              <span className="settings__label">{t("settings.appLanguage")}</span>
              <div className="settings__control">
                <Chip
                  selected={prefs.language === "en"}
                  onClick={() => void apply(() => api.setLanguage("en"))}
                >
                  English
                </Chip>
                <Chip
                  selected={prefs.language === "id"}
                  onClick={() => void apply(() => api.setLanguage("id"))}
                >
                  Indonesia
                </Chip>
              </div>
            </div>
          </section>

          <section className="settings__group">
            <h2 className="settings__group-title">{t("settings.appearance")}</h2>

            <div className="settings__row">
              <span className="settings__label">
                {t("settings.theme")}
                {appearance?.theme ? (
                  <span className="settings__hint">
                    {t("settings.themeOverridden", { name: appearance.theme.name })}
                  </span>
                ) : null}
              </span>
              <div className="settings__control">
                {(
                  [
                    ["dark", "settings.themeDark"],
                    ["light", "settings.themeLight"],
                    ["system", "settings.themeSystem"],
                  ] as const
                ).map(([value, labelKey]) => (
                  <Chip
                    key={value}
                    selected={!appearance?.theme && prefs.theme === value}
                    // A theme carries its own mode, so this control cannot change
                    // what is on screen while one is active. Disabled with a
                    // reason beats a chip that silently does nothing.
                    disabled={Boolean(appearance?.theme)}
                    onClick={() => void apply(() => api.setTheme(value))}
                  >
                    {t(labelKey)}
                  </Chip>
                ))}
              </div>
            </div>

            <div className="settings__row">
              <span className="settings__label">
                {t("settings.effectsLabel")}
                <span className="settings__hint">{t("settings.reduceEffectsHint")}</span>
              </span>
              <div className="settings__control">
                <Chip
                  selected={prefs.reduce_effects}
                  onClick={() =>
                    void apply(() => api.setReduceEffects(!prefs.reduce_effects))
                  }
                >
                  {prefs.reduce_effects
                    ? t("settings.effectsReduced")
                    : t("settings.effectsOn")}
                </Chip>
              </div>
            </div>

            <AppearancePanel />
          </section>

          <section className="settings__group">
            <h2 className="settings__group-title">{t("settings.content")}</h2>
            <div className="settings__row">
              <span className="settings__label">{t("settings.nsfw")}</span>
              <div className="settings__control">
                {(
                  [
                    ["show", "settings.nsfwShow"],
                    ["blur", "settings.nsfwBlur"],
                    ["hide", "settings.nsfwHide"],
                  ] as const
                ).map(([value, labelKey]) => (
                  <Chip
                    key={value}
                    selected={prefs.nsfw === value}
                    onClick={() => void apply(() => api.setNsfwMode(value))}
                  >
                    {t(labelKey)}
                  </Chip>
                ))}
              </div>
            </div>
          </section>

          <section className="settings__group">
            <h2 className="settings__group-title">{t("settings.updates")}</h2>
            <UpdatePanel />
          </section>

          <LibraryLaunchSection />
          {platform?.kind === "desktop" ? <StartupSection /> : null}
          {platform?.kind === "desktop" ? <WindowLaunchSection /> : null}

          {isWindows ? (
            <section className="settings__group">
              <h2 className="settings__group-title">{t("settings.languageTools")}</h2>
              <LocalePanel />
            </section>
          ) : null}

          <section className="settings__group">
            <h2 className="settings__group-title">{t("settings.platform")}</h2>
            {platform ? <CapabilityMatrix platform={platform} /> : null}
          </section>
        </>
      ) : null}
      </AnimatedTabPanel>
    </div>
  );
}

/** Resumable batch refresh for cached VNDB metadata, paced by the shared rate limiter. */
function MetadataRefreshPanel() {
  const { t } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<RefreshAllOutcome | null>(null);

  const refreshAll = async (startAt?: number): Promise<void> => {
    setBusy(true);
    try {
      const outcome = await api.vndbRefreshAll(startAt);
      setResult(outcome);
      if (outcome.failed.length === 0) {
        pushToast(
          "success",
          t("settings.refreshDone", { updated: String(outcome.updated) }),
        );
      } else {
        // One dead VN id must not hide the games that did update.
        pushToast(
          "error",
          t("settings.refreshPartial", {
            updated: String(outcome.updated),
            failed: String(outcome.failed.length),
          }),
        );
      }
    } catch (caught) {
      pushToast("error", caught instanceof IpcError ? caught.message : t("common.error"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="settings__group">
      <h2 className="settings__group-title">{t("settings.metadataTitle")}</h2>
      <div className="settings__row">
        <span className="settings__label">
          {t("settings.refreshLabel")}
          <span className="settings__hint">{t("settings.refreshHint")}</span>
        </span>
        <div className="settings__control">
          <Button
            variant="secondary"
            disabled={busy}
            onClick={() => {
              void refreshAll();
            }}
          >
            {busy ? t("settings.refreshRunning") : t("settings.refreshAll")}
          </Button>
        </div>
      </div>

      {result ? (
        <p className="settings__hint" role="status">
          {t("settings.refreshResult", {
            updated: String(result.updated),
            attempted: String(result.attempted),
          })}
          {result.cancelled
            ? ` ${t("settings.refreshUnfinished", { at: String(result.lastIndex) })}`
            : ""}
        </p>
      ) : null}

      {result && result.failed.length > 0 ? (
        <details className="settings__details">
          <summary>{t("settings.refreshFailures")}</summary>
          <ul className="settings__hint">
            {result.failed.map((entry) => (
              <li key={entry}>{entry}</li>
            ))}
          </ul>
        </details>
      ) : null}

      {result?.cancelled ? (
        <Button
          variant="secondary"
          disabled={busy}
          onClick={() => {
            void refreshAll(result.lastIndex);
          }}
        >
          {t("settings.refreshResume")}
        </Button>
      ) : null}
    </section>
  );
}

function VndbSyncPreferences({
  syncSettings,
  setSyncSettings,
}: {
  syncSettings: SyncSettings;
  setSyncSettings: (next: SyncSettings) => void;
}) {
  const { t } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);

  return (
    <section className="settings__group">
      <h2 className="settings__group-title">{t("sync.policyTitle")}</h2>
      <div style={{ display: "grid", gap: "var(--space-2)" }}>
        {(
          [
            ["ask", "sync.policyAsk", "sync.policyAskHint"],
            ["prefer_local", "sync.policyLocal", "sync.policyLocalHint"],
            ["prefer_remote", "sync.policyRemote", "sync.policyRemoteHint"],
            ["newest", "sync.policyNewest", "sync.policyNewestHint"],
          ] as const
        ).map(([value, labelKey, hintKey]) => (
          <button
            type="button"
            className="settings__row settings__row--choice"
            key={value}
            data-active={syncSettings.policy === value ? "true" : "false"}
            aria-pressed={syncSettings.policy === value}
            onClick={() => {
              void (async () => {
                try {
                  const next = await api.vndbSaveSyncSettings(
                    syncSettings.mapping,
                    value as ConflictPolicy,
                  );
                  setSyncSettings(next);
                } catch (caught) {
                  pushToast(
                    "error",
                    caught instanceof IpcError ? caught.message : t("common.error"),
                  );
                }
              })();
            }}
          >
            <span className="settings__label">
              {t(labelKey)}
              <span className="settings__hint">{t(hintKey)}</span>
            </span>
            {syncSettings.policy === value ? (
              <span className="settings__inuse">
                <Icon name="check" />
                {t("sync.policyInUse")}
              </span>
            ) : null}
          </button>
        ))}
      </div>

      <h2 className="settings__group-title" style={{ marginTop: "var(--space-4)" }}>
        {t("sync.labelsTitle")}
      </h2>
      <p className="settings__hint">{t("sync.labelsHelp")}</p>
      {statusOrder.map((status) => (
        <div className="settings__row" key={status}>
          <span className="settings__label">{t(`status.${status}`)}</span>
          <div className="settings__control">
            <input
              className="input"
              type="number"
              min={0}
              max={999}
              style={{ width: "var(--input-number-width)" }}
              value={syncSettings.mapping[status]}
              aria-label={`${t("sync.labelsTitle")}: ${t(`status.${status}`)}`}
              onChange={(event) => {
                const value = Number(event.target.value);
                if (!Number.isFinite(value) || value < 0) return;
                setSyncSettings({
                  ...syncSettings,
                  mapping: { ...syncSettings.mapping, [status]: value },
                });
              }}
              onBlur={() => {
                void (async () => {
                  try {
                    const next = await api.vndbSaveSyncSettings(
                      syncSettings.mapping,
                      syncSettings.policy,
                    );
                    setSyncSettings(next);
                  } catch (caught) {
                    pushToast(
                      "error",
                      caught instanceof IpcError && caught.code === "collision"
                        ? t("sync.collision")
                        : caught instanceof IpcError
                          ? caught.message
                          : t("common.error"),
                    );
                  }
                })();
              }}
            />
          </div>
        </div>
      ))}
    </section>
  );
}

function CapabilityMatrix({ platform }: { platform: PlatformInfo }) {
  const { t } = useI18n();
  const rows: Array<[string, Support]> = [
    [t("capability.processTracking"), platform.process_tracking],
    [t("capability.chapterDetection"), platform.chapter_detection],
    [t("capability.discordPresence"), platform.discord_presence],
    [t("capability.cloudSync"), platform.cloud_sync],
  ];

  const osLabel = platform.os === "linux" ? t("settings.platformOsLinuxBeta") : platform.os;

  return (
    <div className="capabilities">
      <div className="capabilities__row">
        <span className="caption">{t("settings.platformOs")}</span>
        <span className="caption">{osLabel}</span>
      </div>
      {platform.os === "linux" ? (
        <p className="notice notice--warn">{t("settings.linuxBetaNotice")}</p>
      ) : null}
      {rows.map(([label, support]) => (
        <div className="capabilities__row" key={label}>
          <span>{label}</span>
          <span
            className="caption"
            style={{
              color:
                support === "supported"
                  ? "var(--success)"
                  : support === "experimental"
                    ? "var(--warning)"
                    : "var(--text-faint)",
            }}
          >
            {t(`support.${support}`)}
          </span>
        </div>
      ))}
    </div>
  );
}
