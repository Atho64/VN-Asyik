/**
 * Provider that loads the app shell data once and keeps the DOM attributes that
 * the CSS reads (`data-theme`, `data-reduce-effects`, `lang`) in sync with prefs.
 */

import { createContext, useEffect, useLayoutEffect, useMemo, useState, type ReactNode } from "react";

import { api, IpcError } from "@/lib/ipc/client";
import { onForegroundReturn } from "@/lib/foreground";
import type { GameCard } from "@/lib/ipc/types";
import { savedBrowseEqual, toSavedLibraryBrowse } from "@/lib/library";
import { updateAppearance } from "@/lib/theme";
import {
  createTranslator,
  ensureLocaleLoaded,
  hasLocaleLoaded,
  resolveLocale,
  type Translator,
} from "@/i18n";
import { focusArt } from "@/components/Backdrop";
import {
  prefersMoreContrast,
  prefersReducedTransparency,
  resolveTheme,
  useAppStore,
} from "./store";

interface AppContextValue {
  t: Translator;
  locale: ReturnType<typeof resolveLocale>;
  ready: boolean;
  bootError: string | null;
}

export const AppContext = createContext<AppContextValue | null>(null);

async function loadLibrary(os: string | undefined): Promise<GameCard[]> {
  if (os === "android") {
    try {
      // Recover UsageStats before reading totals, including after process death.
      await api.trackingAndroidSession();
    } catch {
      // Keep saved data usable; the tracking screen reports recovery failures.
    }
  }
  return api.listGames();
}

export function AppProvider({
  children,
  overlayMode = false,
}: {
  children: ReactNode;
  /** The desktop Terjemah Layar overlay only needs prefs and appearance. */
  overlayMode?: boolean;
}) {
  const prefs = useAppStore((state) => state.prefs);
  const prefsLoaded = useAppStore((state) => state.prefsLoaded);
  const setPrefs = useAppStore((state) => state.setPrefs);
  const setPlatform = useAppStore((state) => state.setPlatform);
  const platform = useAppStore((state) => state.platform);
  const setCards = useAppStore((state) => state.setCards);
  const setLibraryError = useAppStore((state) => state.setLibraryError);
  const setUpdate = useAppStore((state) => state.setUpdate);
  const appearance = useAppStore((state) => state.appearance);
  const setAppearance = useAppStore((state) => state.setAppearance);
  const uiPrefs = useAppStore((state) => state.uiPrefs);
  const uiPrefsLoaded = useAppStore((state) => state.uiPrefsLoaded);
  const setUiPrefs = useAppStore((state) => state.setUiPrefs);
  const hydrateUiPrefs = useAppStore((state) => state.hydrateUiPrefs);
  const libraryLoaded = useAppStore((state) => state.libraryLoaded);
  const bootError = useAppStore((state) => state.libraryError);

  const requestedLocale = resolveLocale(prefs.language);
  const [idReady, setIdReady] = useState(() => hasLocaleLoaded("id"));
  useEffect(() => {
    if (requestedLocale !== "id" || idReady) return undefined;
    let cancelled = false;
    void ensureLocaleLoaded("id").then(() => {
      if (!cancelled) setIdReady(true);
    });
    return () => {
      cancelled = true;
    };
  }, [requestedLocale, idReady]);

  const locale = requestedLocale === "id" && idReady ? "id" : "en";
  const t = useMemo(() => createTranslator(locale), [locale]);

  // One boot pass: prefs, platform capabilities, then the library itself. The
  // library is separate so its failure does not blank the whole app. The
  // transparent overlay window skips library and network work entirely.
  useEffect(() => {
    let cancelled = false;

    const boot = async (): Promise<void> => {
      if (overlayMode) {
        const loadedPrefs = await api.getPrefs().catch(() => null);
        if (cancelled) return;
        if (loadedPrefs) setPrefs(loadedPrefs);
        else useAppStore.setState({ prefsLoaded: true });
        return;
      }
      try {
        const [loadedPrefs, platform, loadedUiPrefs, loadedStartup] = await Promise.all([
          api.getPrefs().catch(() => null),
          api.platformInfo().catch(() => null),
          typeof api.uiPrefsGet === "function"
            ? api.uiPrefsGet().catch(() => null)
            : Promise.resolve(null),
          typeof api.startupPrefsGet === "function"
            ? api.startupPrefsGet().catch(() => null)
            : Promise.resolve(null),
        ]);
        if (cancelled) return;
        if (loadedPrefs) setPrefs(loadedPrefs);
        else useAppStore.setState({ prefsLoaded: true });
        if (loadedUiPrefs) hydrateUiPrefs(loadedUiPrefs);
        else useAppStore.setState({ uiPrefsLoaded: true });
        // The Big Picture boot navigation reads this; a failed read must not
        // keep a stale mode from a previous run.
        useAppStore.getState().hydrateStartupPrefs(loadedStartup ?? {
          prefs: { startup_mode: "manual", close_to_tray: true },
          supported: false,
          autostart: null,
        });
        if (platform) setPlatform(platform);

        try {
          const cards = await loadLibrary(platform?.os);
          if (!cancelled) setCards(cards);
        } catch (error) {
          if (!cancelled) {
            setLibraryError(
              error instanceof IpcError ? error.message : t("library.errorTitle"),
            );
          }
        }
      } catch (error) {
        if (!cancelled) {
          setLibraryError(error instanceof Error ? error.message : t("common.error"));
        }
      }
    };

    void boot();
    return () => {
      cancelled = true;
    };
    // Boot runs once per window mode. `t` is only used for the fallback message.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [overlayMode]);

  useEffect(() => {
    if (platform?.os !== "android") return undefined;
    let cancelled = false;
    const stopReturn = onForegroundReturn(() => {
      void loadLibrary(platform.os)
        .then((cards) => {
          if (!cancelled) setCards(cards);
        })
        .catch(() => {
          // The tracking screen exposes usage access and import errors.
        });
    });
    return () => {
      cancelled = true;
      stopReturn();
    };
  }, [platform?.os, setCards]);

  // Sync DOM theme attributes with explicit user preferences (CSS contract in tokens.css).
  useEffect(() => {
    const root = document.documentElement;
    const apply = (): void => {
      root.dataset.theme = appearance?.theme?.base ?? resolveTheme(prefs.theme);
      root.dataset.reduceEffects = prefs.reduce_effects ? "true" : "false";
      root.dataset.platform = platform?.os ?? "unknown";
      root.lang = locale;
    };
    apply();

    if (prefs.theme !== "system" || !window.matchMedia) return;
    const query = window.matchMedia("(prefers-color-scheme: light)");
    query.addEventListener("change", apply);
    return () => query.removeEventListener("change", apply);
  }, [prefs.theme, prefs.reduce_effects, locale, platform?.os, appearance?.theme?.base]);

  // The tray menu is built in Rust before the frontend knows the locale, so it
  // starts in English. Relabel it as soon as the UI knows the language, and
  // again on every switch: the tray is a user-visible surface like any other.
  useEffect(() => {
    if (overlayMode) return;
    void api.traySetLabels(t("tray.show"), t("tray.hide"), t("tray.quit")).catch(() => {
      // Platforms without a tray have nothing to relabel.
    });
  }, [t, overlayMode]);

  useEffect(() => {
    let cancelled = false;
    void api
      .appearanceGet()
      .then((result) => {
        if (!cancelled) setAppearance(result);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [setAppearance]);

  /* Theme and accent apply via CSS custom properties so one update recolors controls
   * globally; `updateAppearance` is the single writer (theme -> accent -> game tint). */
  useEffect(() => {
    const apply = (): void => {
      const theme = appearance?.theme ?? null;
      updateAppearance({
        theme,
        mode: theme?.base ?? resolveTheme(prefs.theme),
        accent: appearance?.accent ?? null,
        gameTint: appearance?.gameTint ?? true,
        media: {
          reducedTransparency: prefersReducedTransparency(),
          moreContrast: prefersMoreContrast(),
          reduceEffects: prefs.reduce_effects,
        },
      });
    };
    apply();
    // A system theme switch flips the surface the accent must read against, and
    // the two accessibility queries change what a theme is allowed to paint, so
    // re-resolve live rather than waiting for the next prefs change.
    if (!window.matchMedia) return;
    const listeners: Array<() => void> = [];
    const watch = (query: string): void => {
      const list = window.matchMedia(query);
      list.addEventListener("change", apply);
      listeners.push(() => list.removeEventListener("change", apply));
    };
    if (prefs.theme === "system") watch("(prefers-color-scheme: light)");
    watch("(prefers-reduced-transparency: reduce)");
    watch("(prefers-contrast: more)");
    return () => {
      for (const stop of listeners) stop();
    };
  }, [
    appearance?.accent,
    appearance?.theme,
    appearance?.gameTint,
    prefs.theme,
    prefs.reduce_effects,
  ]);

  /* Ask GitHub once per launch; the answer is cached for six hours server-side,
   * so this is one request a day in practice. A failure is silent on purpose: a
   * library screen must not show an error because a release feed was unreachable. */
  useEffect(() => {
    if (overlayMode) return;
    let cancelled = false;
    void api
      .updateCheck(false)
      .then((result) => {
        if (!cancelled) setUpdate(result);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [setUpdate, overlayMode]);

  useLayoutEffect(() => {
    // The focused card can leave the virtual range while its artwork remains
    // in the shell. Revoke every previous reveal when the content policy changes,
    // including when that card is no longer mounted to react to preferences.
    focusArt(null);
  }, [prefs.nsfw]);

  // Reduce effects is suggested, never forced, on platforms that ask for it.
  useEffect(() => {
    if (overlayMode) return;
    if (prefersReducedTransparency() && !prefs.reduce_effects) {
      void api
        .setReduceEffects(true)
        .then(setPrefs)
        .catch(() => undefined);
    }
    // Only on first resolution of prefs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (!uiPrefsLoaded || !uiPrefs?.library_remember_browse) return;
    if (typeof api.uiPrefsSet !== "function") return;
    let timer: number | undefined;
    const persistIfChanged = (browse: ReturnType<typeof useAppStore.getState>["libraryBrowse"]): void => {
      const next = toSavedLibraryBrowse(browse);
      const saved = useAppStore.getState().uiPrefs?.library_saved_browse;
      if (saved && savedBrowseEqual(next, saved)) return;
      if (timer !== undefined) window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        void api
          .uiPrefsSet({ library_saved_browse: next })
          .then(setUiPrefs)
          .catch(() => undefined);
      }, 150);
    };
    persistIfChanged(useAppStore.getState().libraryBrowse);
    const unsubscribe = useAppStore.subscribe((state, prev) => {
      if (state.libraryBrowse !== prev.libraryBrowse) {
        persistIfChanged(state.libraryBrowse);
      }
    });
    return () => {
      unsubscribe();
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [uiPrefsLoaded, uiPrefs?.library_remember_browse, uiPrefs?.library_saved_browse, setUiPrefs]);

  const value = useMemo<AppContextValue>(
    () => ({
      t,
      locale,
      ready: overlayMode ? prefsLoaded : libraryLoaded,
      bootError,
    }),
    [t, locale, libraryLoaded, prefsLoaded, overlayMode, bootError],
  );

  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}
