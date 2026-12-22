import { getCurrentWindow } from "@tauri-apps/api/window";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createBrowserRouter, RouterProvider } from "react-router";

import { AppProvider } from "@/app/AppProvider";
import { AppShellWithMenu } from "@/app/AppShell";
import { HomeScreen } from "@/features/home/HomeScreen";
import { LibraryScreen } from "@/features/library/LibraryScreen";
import { RouteError } from "@/app/RouteError";
import "@/styles/index.css";

/** Split other routes lazily while keeping Home and Library eager so first paint has no blank frame. */
const router = createBrowserRouter([
  {
    path: "/screen-translate-overlay",
    errorElement: <RouteError />,
    lazy: async () => {
      const { ScreenTranslateOverlay, ScreenTranslatePaint } =
        await import("@/features/screenTranslate/ScreenTranslateOverlay");
      return {
        Component:
          getCurrentWindow().label === "screen-translate-paint"
            ? ScreenTranslatePaint
            : ScreenTranslateOverlay,
      };
    },
  },
  {
    path: "/",
    element: <AppShellWithMenu />,
    errorElement: <RouteError />,
    children: [
      { index: true, element: <HomeScreen /> },
      { path: "library", element: <LibraryScreen /> },
      {
        path: "game/:id",
        lazy: async () => {
          const { GameDetailScreen } = await import("@/features/game/GameDetailScreen");
          return { Component: GameDetailScreen };
        },
      },
      {
        path: "stats",
        lazy: async () => {
          const { StatsScreen } = await import("@/features/stats/StatsScreen");
          return { Component: StatsScreen };
        },
      },
      {
        path: "timeline",
        lazy: async () => {
          const { TimelineScreen } = await import("@/features/timeline/TimelineScreen");
          return { Component: TimelineScreen };
        },
      },
      {
        path: "settings",
        lazy: async () => {
          const { default: SettingsScreen } =
            await import("@/features/settings/SettingsScreen");
          return { Component: () => <SettingsScreen key="general" /> };
        },
      },
      {
        path: "sync",
        lazy: async () => {
          const { default: SettingsScreen } =
            await import("@/features/settings/SettingsScreen");
          return { Component: () => <SettingsScreen key="vndb" initialTab="vndb" /> };
        },
      },
      {
        path: "devices",
        lazy: async () => {
          const { default: SettingsScreen } =
            await import("@/features/settings/SettingsScreen");
          return {
            Component: () => <SettingsScreen key="transfer" initialTab="transfer" />,
          };
        },
      },
      {
        path: "tracking",
        lazy: async () => {
          const { default: SettingsScreen } =
            await import("@/features/settings/SettingsScreen");
          return {
            Component: () => <SettingsScreen key="tracking" initialTab="tracking" />,
          };
        },
      },
      {
        path: "recommend",
        lazy: async () => {
          const { RecommendScreen } =
            await import("@/features/recommend/RecommendScreen");
          return { Component: RecommendScreen };
        },
      },
      {
        path: "achievements",
        lazy: async () => {
          const { AchievementsScreen } =
            await import("@/features/achievements/AchievementsScreen");
          return { Component: AchievementsScreen };
        },
      },
      {
        path: "big-picture",
        lazy: async () => {
          const { BigPictureScreen } =
            await import("@/features/bigpicture/BigPictureScreen");
          return { Component: BigPictureScreen };
        },
      },
      {
        path: "presence",
        lazy: async () => {
          const { PresenceScreen } = await import("@/features/presence/PresenceScreen");
          return { Component: PresenceScreen };
        },
      },
    ],
  },
]);

const container = document.getElementById("root");
if (!container) {
  throw new Error("Root element missing from index.html");
}

const overlayWindow = window.location.pathname === "/screen-translate-overlay";
if (overlayWindow) {
  document.documentElement.dataset.window = "screen-translate-overlay";
}

createRoot(container).render(
  <StrictMode>
    <AppProvider overlayMode={overlayWindow}>
      <RouterProvider router={router} />
    </AppProvider>
  </StrictMode>,
);
