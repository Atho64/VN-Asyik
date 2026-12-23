import { useEffect, useRef, useState } from "react";
import { NavLink, Outlet, useLocation, useNavigate } from "react-router";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Backdrop, focusArt } from "@/components/Backdrop";
import { updateAppearance } from "@/lib/theme";
import { listenScreenshotShortcut } from "@/lib/ipc/screenshots";
import { listenScreenTranslateNotice } from "@/lib/ipc/screenTranslate";
import { screenTranslateErrorText } from "@/features/screenTranslate/errors";
import { Icon } from "@/components/Icon";
import { Toasts } from "@/components/Toasts";
import { ContextMenuProvider } from "@/app/ContextMenuProvider";
import { NowPlayingBar } from "@/features/tracking/NowPlayingBar";
import { CommandPalette } from "@/features/palette/CommandPalette";
import { AddGameSheet } from "@/features/library/AddGameSheet";
import { AddToCollectionSheet } from "@/features/collections/AddToCollectionSheet";
import { Button } from "@/components/Button";
import { Sheet } from "@/components/Sheet";
import { api } from "@/lib/ipc/client";
import { DesktopRail, type NavEntry } from "@/app/DesktopRail";
import appIcon from "@/assets/vn-asyik.svg";
import {
  indicatorStyle,
  useDirectionalKey,
  useSlidingIndicator,
} from "@/components/TabMotion";
import {
  useAchievementUnlockToasts,
  useAchievementsRefresh,
} from "@/features/achievements/events";

/**
 * Top-level navigation: Home, Library, Stats, Timeline, Discover, Achievements,
 * Presence, and Settings. Tracking, VNDB Sync and Device Data Transfer live
 * inside Settings to keep the main navigation uncluttered.
 */
const navEntries: NavEntry[] = [
  { to: "/", labelKey: "nav.home", icon: "home" },
  { to: "/library", labelKey: "nav.library", icon: "library" },
  { to: "/stats", labelKey: "nav.stats", icon: "stats" },
  { to: "/timeline", labelKey: "nav.timeline", icon: "clock" },
  { to: "/recommend", labelKey: "nav.recommend", icon: "spark" },
  { to: "/achievements", labelKey: "nav.achievements", icon: "achievements" },
  { to: "/presence", labelKey: "nav.presence", icon: "gamepad" },
  { to: "/settings", labelKey: "nav.settings", icon: "settings" },
];

const mobilePaths = new Set(["/", "/library", "/stats", "/settings"]);
const mobileEntries = navEntries.filter((entry) => mobilePaths.has(entry.to));
const moreEntries = navEntries.filter((entry) => !mobilePaths.has(entry.to));
const ROUTE_ORDER = [
  "/",
  "/library",
  "/recommend",
  "/stats",
  "/timeline",
  "/achievements",
  "/presence",
  "/settings",
] as const;

function normalizeRouteKey(pathname: string): string {
  if (
    pathname === "/sync" ||
    pathname === "/devices" ||
    pathname === "/tracking"
  ) {
    return "/settings";
  }
  return pathname;
}

export function AppShell() {
  const { t } = useI18n();
  const paletteOpen = useAppStore((state) => state.paletteOpen);
  const appearance = useAppStore((state) => state.appearance);
  const setPaletteOpen = useAppStore((state) => state.setPaletteOpen);
  const [moreOpen, setMoreOpen] = useState(false);
  const [addOpen, setAddOpen] = useState(false);
  const mainRef = useRef<HTMLElement>(null);
  const bottomNavRef = useRef<HTMLElement>(null);
  const { pathname } = useLocation();
  const navigate = useNavigate();
  const moreActive = moreEntries.some((entry) => entry.to === pathname);
  const settingsActive =
    pathname === "/settings" ||
    pathname === "/sync" ||
    pathname === "/devices" ||
    pathname === "/tracking";
  const routeKey = normalizeRouteKey(pathname);
  const routeDir = useDirectionalKey(routeKey, ROUTE_ORDER);
  const bottomIndicator = useSlidingIndicator(
    bottomNavRef,
    `${routeKey}:${moreActive ? "more" : "tab"}`,
    '.bottomnav__item.active, .bottomnav__item[aria-current="page"], .bottomnav__item[data-active="true"]',
  );

  // Achievement unlock toasts and the single coalesced refresh listener live in
  // the shell so they run on every screen, not only while the catalog is open.
  useAchievementUnlockToasts();
  useAchievementsRefresh();

  // The global shortcut captures from Rust; this only reports what happened.
  useEffect(() => {
    let stop: (() => void) | undefined;
    let disposed = false;
    void listenScreenshotShortcut((result) => {
      const { pushToast } = useAppStore.getState();
      if (result.ok) {
        pushToast("success", t("screenshot.captured"));
        return;
      }
      const key = `screenshot.error.${result.code ?? "screenshot_failed"}`;
      const translated = t(key);
      pushToast("error", translated === key ? t("common.error") : translated);
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else stop = unlisten;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      stop?.();
    };
  }, [t]);

  // The global hotkey runs analysis in Rust; failures arrive here so the
  // reader sees a clear toast instead of a silent no-op.
  useEffect(() => {
    let stop: (() => void) | undefined;
    let disposed = false;
    void listenScreenTranslateNotice((notice) => {
      const { pushToast } = useAppStore.getState();
      pushToast("error", screenTranslateErrorText(t, notice.code, notice.message));
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else stop = unlisten;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      stop?.();
    };
  }, [t]);

  useEffect(() => {
    // The library restores its own scroll position when returning from a
    // VN page; scrolling to top here would stomp that (parent effects run
    // after child effects).
    if (pathname !== "/library") mainRef.current?.scrollTo?.({ top: 0 });
    if (pathname !== "/library" && !pathname.startsWith("/game/")) {
      // Clearing the tint, not the accent: `removeProperty` also deleted the
      // reader's own accent, which then stayed gone until the next restart.
      updateAppearance({ tint: null });
      focusArt(null);
    }
  }, [pathname]);

  // The launch mode chosen in Settings applies on every launch: Big Picture
  // navigates once after boot, after the prefs have hydrated. Manual and tray
  // need nothing here (tray stays hidden until called up).
  const startupMode = useAppStore((state) => state.startupPrefs?.prefs.startup_mode);
  const navigatedForBoot = useRef(false);
  useEffect(() => {
    if (navigatedForBoot.current || startupMode === undefined) return;
    navigatedForBoot.current = true;
    if (startupMode === "big_picture") {
      navigate("/big-picture");
    }
  }, [startupMode, navigate]);

  // Leaving Big Picture drops the fullscreen the launch mode set; entering it
  // by hand never forces fullscreen, matching the old behaviour.
  const wasBigPicture = useRef(false);
  useEffect(() => {
    const bigPicture = pathname === "/big-picture";
    if (wasBigPicture.current && !bigPicture) {
      void api.windowSetFullscreen(false).catch(() => {});
    }
    wasBigPicture.current = bigPicture;
  }, [pathname]);

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || e.repeat || e.altKey) return;
      if (
        (e.ctrlKey || e.metaKey) &&
        !e.shiftKey &&
        (e.code === "KeyK" || e.key.toLowerCase() === "k")
      ) {
        e.preventDefault();
        setPaletteOpen(!useAppStore.getState().paletteOpen);
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && (e.key === "H" || e.key === "h")) {
        e.preventDefault();
        void api.toggleWindow();
      }
      // Big Picture is the one mode worth a global shortcut: it is opened from a
      // sofa, where reaching the toolbar is the awkward part.
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && (e.key === "B" || e.key === "b")) {
        e.preventDefault();
        void navigate("/big-picture");
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [navigate, setPaletteOpen]);

  const activeNavEntry =
    navEntries.find((entry) => entry.to === routeKey) ?? navEntries[0];
  const isBigPicture = pathname === "/big-picture";
  const isLibrary = pathname === "/library";

  return (
    <div className={isBigPicture ? "app app--big-picture" : "app"}>
      {/* A chosen wallpaper replaces the living artwork wash: a wallpaper is a
       * deliberate choice, and two full-screen images fighting over the same
       * pixels is a blur, not a backdrop. */}
      {appearance?.background ? (
        <div
          className="app-backdrop"
          aria-hidden
          style={{ backgroundImage: `url(${appearance.background})` }}
        >
          <div
            className="backdrop__scrim"
            style={{ opacity: appearance.backgroundDim }}
          />
        </div>
      ) : (
        <Backdrop />
      )}

      <DesktopRail entries={navEntries} settingsActive={settingsActive} />

      <div className="app__content">
        {!isBigPicture ? (
          <header className="topbar">
            <div className="topbar__left">
              <img className="topbar__mark" src={appIcon} alt="" />
              <span className="topbar__section">
                {activeNavEntry ? t(activeNavEntry.labelKey) : t("app.name")}
              </span>
            </div>
            <div className="topbar__actions">
              <button
                type="button"
                className={
                  isLibrary ? "topbar__search topbar__search--compact" : "topbar__search"
                }
                onClick={() => setPaletteOpen(true)}
                aria-keyshortcuts="Control+K Meta+K"
                aria-label={t("library.search")}
                title={t("library.search")}
              >
                <Icon name="search" size={15} />
                {!isLibrary ? (
                  <span className="topbar__search-text">{t("library.search")}</span>
                ) : null}
                <kbd className="rail__kbd">Ctrl K</kbd>
              </button>
              {!isLibrary ? (
                <>
                  <Button
                    variant="ghost"
                    size="icon"
                    className="topbar__bp"
                    onClick={() => void navigate("/big-picture")}
                    title={t("bp.entryHint")}
                    aria-label={t("bp.title")}
                  >
                    <Icon name="screen" size={17} />
                  </Button>
                  <Button
                    variant="primary"
                    className="topbar__add"
                    onClick={() => setAddOpen(true)}
                  >
                    <Icon name="plus" size={15} />
                    <span className="topbar__add-label">{t("add.title")}</span>
                  </Button>
                </>
              ) : null}
            </div>
          </header>
        ) : null}
        <main ref={mainRef} className="app__main" id="main-content">
          {isBigPicture ? (
            <Outlet />
          ) : (
            <div key={pathname} className="route-stage" data-dir={routeDir}>
              <Outlet />
            </div>
          )}
        </main>
        <NowPlayingBar />
      </div>

      <nav
        ref={bottomNavRef}
        className="bottomnav"
        aria-label={t("app.name")}
        data-indicator={bottomIndicator.visible ? "ready" : "idle"}
      >
        <span
          className="bottomnav__indicator"
          data-animated={bottomIndicator.animated ? "true" : "false"}
          style={indicatorStyle(bottomIndicator)}
          aria-hidden="true"
        />
        {mobileEntries.map((entry) => (
          <NavLink
            key={entry.to}
            to={entry.to}
            end
            className={({ isActive }) =>
              `bottomnav__item${
                isActive || (entry.to === "/settings" && settingsActive) ? " active" : ""
              }`
            }
          >
            <Icon name={entry.icon} size={18} />
            <span className="bottomnav__label">{t(entry.labelKey)}</span>
          </NavLink>
        ))}
        <button
          type="button"
          className="bottomnav__item"
          data-active={moreActive ? "true" : "false"}
          aria-expanded={moreOpen}
          aria-haspopup="dialog"
          onClick={() => setMoreOpen(true)}
        >
          <Icon name="grid" size={18} />
          <span className="bottomnav__label">{t("nav.more")}</span>
        </button>
      </nav>

      <Sheet open={moreOpen} title={t("nav.more")} onClose={() => setMoreOpen(false)}>
        <nav className="more-nav" aria-label={t("nav.more")}>
          {moreEntries.map((entry) => (
            <NavLink
              key={entry.to}
              to={entry.to}
              end
              className="more-nav__item"
              onClick={() => setMoreOpen(false)}
            >
              <Icon name={entry.icon} size={20} />
              {t(entry.labelKey)}
            </NavLink>
          ))}
          <Button
            variant="ghost"
            onClick={() => {
              setMoreOpen(false);
              setPaletteOpen(true);
            }}
          >
            <Icon name="search" />
            {t("library.search")}
          </Button>
        </nav>
      </Sheet>

      {paletteOpen ? <CommandPalette onAddGame={() => setAddOpen(true)} /> : null}
      {addOpen ? <AddGameSheet open onClose={() => setAddOpen(false)} /> : null}
      <AddToCollectionSheet />
      <Toasts />
    </div>
  );
}

/** The shell with the context menu mounted once around it. */
export function AppShellWithMenu() {
  return (
    <ContextMenuProvider>
      <AppShell />
    </ContextMenuProvider>
  );
}
