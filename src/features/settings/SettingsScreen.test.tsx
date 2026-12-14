import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { AppContext } from "@/app/AppProvider";
import { useAppStore } from "@/app/store";
import { createTranslator } from "@/i18n";

vi.mock("@/lib/ipc/client", () => ({
  api: {
    getAfkConfig: vi.fn().mockResolvedValue(null),
    getCountUnfocused: vi.fn().mockResolvedValue(false),
    setCountUnfocused: vi.fn().mockImplementation(async (value: boolean) => value),
    vndbSyncSettings: vi.fn().mockResolvedValue(null),
    syncStatus: vi.fn().mockResolvedValue({
      deviceId: "settings-device",
      folder: null,
      lastSyncAtMs: null,
      games: 0,
      chapters: 0,
      sessions: 0,
    }),
    syncConflicts: vi.fn().mockResolvedValue([]),
  },
  IpcError: class extends Error {},
}));
vi.mock("./LocalePanel", () => ({ LocalePanel: () => <p>Windows locale tools</p> }));
vi.mock("./PresencePanel", () => ({ PresencePanel: () => <p>Discord Presence</p> }));
vi.mock("./TitleParsingPanel", () => ({ TitleParsingPanel: () => <p>Window titles</p> }));
vi.mock("@/features/tracking/TrackingScreen", () => ({
  TrackingScreen: ({
    beforeExecutables,
  }: {
    beforeExecutables?: React.ReactNode;
  }) => (
    <>
      <p>Tracking panel</p>
      {beforeExecutables}
    </>
  ),
}));

const { default: SettingsScreen } = await import("./SettingsScreen");

beforeEach(() => {
  vi.clearAllMocks();
  useAppStore.setState({
    prefs: {
      theme: "dark",
      language: "en",
      nsfw: "blur",
      reduce_effects: false,
    },
    platform: {
      os: "android",
      kind: "mobile",
      first_class: true,
      process_tracking: "supported",
      chapter_detection: "unavailable",
      discord_presence: "unavailable",
      cloud_sync: "unavailable",
    },
    toasts: [],
  });
});

function renderSettings(
  initialTab?: "general" | "tracking" | "vndb" | "transfer",
  locale: "en" | "id" = "en",
) {
  return render(
    <AppContext.Provider
      value={{ t: createTranslator(locale), locale, ready: true, bootError: null }}
    >
      {/* Settings links out to the Discord presence page, so a router must exist. */}
      <MemoryRouter>
        <SettingsScreen initialTab={initialTab ?? "general"} />
      </MemoryRouter>
    </AppContext.Provider>,
  );
}

describe("unified settings data tab", () => {
  it("keeps backup actions in the tab only, with no duplicate shortcut in General", async () => {
    renderSettings();
    const tabs = screen.getByRole("tablist");
    expect(
      within(tabs).getAllByRole("tab", { name: "Backup & transfer" }),
    ).toHaveLength(1);
    // The tab is the only way in: no shortcut row duplicating it in General.
    expect(screen.getAllByRole("tab", { name: "Backup & transfer" })).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Export backup" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Import backup" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Export file" })).toBeNull();
    await userEvent.click(
      within(tabs).getByRole("tab", { name: "Backup & transfer" }),
    );
    expect(screen.getAllByRole("button", { name: "Export file" })).toHaveLength(1);
    expect(screen.getAllByRole("button", { name: "Import file" })).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Export backup" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Import backup" })).toBeNull();
  });

  it("does not duplicate the Discord page inside General settings", () => {
    useAppStore.setState({
      platform: {
        ...useAppStore.getState().platform!,
        os: "windows",
        kind: "desktop",
        discord_presence: "supported",
      },
    });
    renderSettings();
    // Discord has its own sidebar destination; General must not repeat it.
    expect(
      screen.queryByRole("heading", { name: "Discord Rich Presence" }),
    ).toBeNull();
  });

  it.each(["android", "windows"] as const)(
    "opens the unified tab directly on %s",
    async (os) => {
      useAppStore.setState({
        platform: {
          ...useAppStore.getState().platform!,
          os,
          kind: os === "android" ? "mobile" : "desktop",
        },
      });
      renderSettings("transfer");
      expect(
        screen.getByRole("heading", { name: "Backup & transfer" }),
      ).toBeInTheDocument();
      expect(screen.getAllByRole("button", { name: "Export file" })).toHaveLength(1);
      expect(screen.getAllByRole("button", { name: "Import file" })).toHaveLength(1);
      // The embedded DeviceSyncScreen fetches its status on mount; let those
      // state updates land inside act().
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
        await Promise.resolve();
      });
    },
  );

  it("shows Indonesian labels for the unified tab and mode controls", async () => {
    renderSettings("transfer", "id");
    expect(
      screen.getByRole("heading", { name: "Cadangan & transfer" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("radio")).toBeNull();
    expect(screen.getByRole("button", { name: "Impor file" })).toBeInTheDocument();
    // Same mount fetch as above.
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
  });

  it("keeps tracking, window-title parsing, and the AFK group in the tab only", async () => {
    useAppStore.setState({
      platform: {
        ...useAppStore.getState().platform!,
        os: "windows",
        kind: "desktop",
      },
    });
    renderSettings();
    const tabs = screen.getByRole("tablist");
    expect(within(tabs).getAllByRole("tab", { name: "Tracking" })).toHaveLength(1);
    // The tab is the only way in: both window-title chapter parsing and the
    // AFK group moved out of General with the screen, so tracking settings are
    // not split across two tabs.
    expect(screen.queryByText("Window titles")).toBeNull();
    expect(screen.queryByRole("heading", { name: "Idle detection" })).toBeNull();
    await userEvent.click(within(tabs).getByRole("tab", { name: "Tracking" }));
    expect(screen.getByText("Tracking panel")).toBeInTheDocument();
    expect(screen.getByText("Window titles")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Idle detection" })).toBeInTheDocument();
  });

  it("does not expose Windows locale or window-title controls on Android", () => {
    renderSettings();
    expect(screen.queryByText("Windows locale tools")).toBeNull();
    expect(screen.queryByText("Window titles")).toBeNull();
    expect(screen.getByText("This device")).toBeInTheDocument();
  });

  it("does not expose window-title or AFK controls in the Android tracking tab", () => {
    renderSettings("tracking");
    expect(screen.getByText("Tracking panel")).toBeInTheDocument();
    expect(screen.queryByText("Window titles")).toBeNull();
    expect(screen.queryByRole("heading", { name: "Idle detection" })).toBeNull();
  });

  it("shows the unfocused-time toggle in the Android tracking tab and saves the new value", async () => {
    const { api } = await import("@/lib/ipc/client");
    renderSettings("tracking");
    // Let the mount fetch for the setting land, so the chip reflects the
    // stored value before it is clicked.
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    const chip = screen.getByRole("button", {
      name: "Do not count unfocused time as playtime",
    });
    await userEvent.click(chip);
    // The click's async save must land inside act().
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(api.setCountUnfocused).toHaveBeenCalledWith(true);
    expect(
      screen.getByRole("button", {
        name: "Count unfocused time as playtime",
      }),
    ).toBeInTheDocument();
  });

  it("places the app language section first on the General tab", () => {
    renderSettings("general");
    const headings = screen.getAllByRole("heading", { level: 2 });
    expect(headings[0]).toHaveTextContent("Language");
  });

  it("labels Linux as Beta in Capabilities without hiding tracking", () => {
    useAppStore.setState({
      platform: {
        ...useAppStore.getState().platform!,
        os: "linux",
        kind: "desktop",
        first_class: false,
      },
    });
    renderSettings("general");
    expect(screen.getByText("Linux (Beta)")).toBeInTheDocument();
    expect(
      screen.getByText(/Linux support is currently in Beta/i),
    ).toBeInTheDocument();
    const tabs = screen.getByRole("tablist");
    expect(within(tabs).getByRole("tab", { name: "Tracking" })).toBeInTheDocument();
  });
});
