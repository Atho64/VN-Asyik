import { describe, expect, it, vi, beforeEach, afterEach } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import type { ReactNode } from "react";

import { AppContext } from "@/app/AppProvider";
import { createTranslator } from "@/i18n";
import type { UsageAccessView } from "@/lib/ipc/types";

const t = createTranslator("en");

/** Covers Android usage-access permission states that cannot be rendered on desktop builds. */

// Hoisted because `vi.mock` is lifted above the imports, so anything it
// references has to exist before the module body runs.
const mocks = vi.hoisted(() => ({
  openUsageSettings: vi.fn().mockResolvedValue(undefined),
  androidSession: vi.fn(),
  androidStop: vi.fn(),
  setAutoResumeRoute: vi.fn(),
  available: false,
  autoResumeRoute: true,
  usage: {
    applicable: false,
    granted: false,
    settingsAction: null,
    reason: null,
  } as UsageAccessView,
}));
const openUsageSettings = mocks.openUsageSettings;

vi.mock("@/lib/ipc/client", () => ({
  api: {
    trackingCapability: vi.fn(async () => ({
      available: mocks.available,
      reason: mocks.available ? null : "unsupported on Android",
      enabled: true,
      mode: "auto",
      auto_resume_route: mocks.autoResumeRoute,
      poll_interval_ms: 2000,
    })),
    trackingSetAutoResumeRoute: mocks.setAutoResumeRoute,
    trackingListExecutables: vi.fn().mockResolvedValue([]),
    trackingListScanFolders: vi.fn().mockResolvedValue([]),
    trackingUsageAccess: vi.fn(async () => mocks.usage),
    trackingOpenUsageSettings: mocks.openUsageSettings,
    trackingCandidates: vi.fn().mockResolvedValue([]),
    trackingAndroidSession: mocks.androidSession,
    trackingAndroidStop: mocks.androidStop,
    listGames: vi.fn().mockResolvedValue([]),
  },
  IpcError: class IpcError extends Error {},
  // Mirrors the real delivery loop: the first tick waits for its own response,
  // then schedules the next one, so fake timers behave as they do in the app.
  startPolling: (run: () => Promise<void>, intervalMs: number) => {
    let stopped = false;
    let timer = 0;
    const tick = async (): Promise<void> => {
      if (stopped) return;
      try {
        await run();
      } finally {
        if (!stopped) timer = window.setTimeout(() => void tick(), intervalMs);
      }
    };
    void tick();
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
  },
}));

const { TrackingScreen } = await import("./TrackingScreen");

function renderScreen(
  usage: UsageAccessView,
  available = false,
  beforeExecutables?: ReactNode,
) {
  mocks.usage = usage;
  mocks.available = available;
  return render(
    <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
      <MemoryRouter>
        <TrackingScreen beforeExecutables={beforeExecutables} />
      </MemoryRouter>
    </AppContext.Provider>,
  );
}

const NOT_GRANTED: UsageAccessView = {
  applicable: true,
  granted: false,
  settingsAction: "android.settings.USAGE_ACCESS_SETTINGS",
  reason: null,
};

const SESSION = {
  active: true,
  gameId: "selected-game",
  package: "org.example.runner",
  startedAtMs: 1_000,
  countedMs: 60_000,
  lastImportedAtMs: 61_000,
  reason: null,
};

beforeEach(() => {
  vi.clearAllMocks();
  mocks.autoResumeRoute = true;
  mocks.androidSession.mockResolvedValue(SESSION);
  mocks.androidStop.mockResolvedValue({ ...SESSION, active: false });
  mocks.setAutoResumeRoute.mockImplementation(async (enabled: boolean) => ({
    available: mocks.available,
    reason: mocks.available ? null : "unsupported on Android",
    enabled: true,
    mode: "auto",
    auto_resume_route: enabled,
    poll_interval_ms: 2000,
  }));
});

afterEach(() => vi.useRealTimers());

describe("Android usage access card", () => {
  it("offers a way to grant access when it is missing", async () => {
    // This is the state that matters: without the card, Android records nothing
    // and the screen looks merely empty.
    renderScreen(NOT_GRANTED);
    expect(await screen.findByText("Access is not granted yet")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Open Settings" })).toBeInTheDocument();
  });

  it("opens the settings screen when the button is pressed", async () => {
    renderScreen(NOT_GRANTED);
    const button = await screen.findByRole("button", { name: "Open Settings" });
    await userEvent.click(button);
    expect(openUsageSettings).toHaveBeenCalledOnce();
  });

  it("shows a granted state without a dead button", async () => {
    // A button that opens a screen the user already enabled is a dead control;
    // the granted state says so instead.
    renderScreen({ ...NOT_GRANTED, granted: true });
    expect(await screen.findByText("Access granted")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Open Settings" })).toBeNull();
  });

  it("renders no card at all where usage access does not apply", async () => {
    // Desktop and macOS must not see an Android-only permission prompt.
    renderScreen(
      {
        applicable: false,
        granted: false,
        settingsAction: null,
        reason: null,
      },
      true,
    );
    await waitFor(() => {
      expect(screen.queryByText("Access is not granted yet")).toBeNull();
    });
    expect(screen.queryByRole("button", { name: "Open Settings" })).toBeNull();
  });
});

describe("Android session recovery status", () => {
  it("surfaces a UsageStats failure returned in an otherwise successful response", async () => {
    mocks.androidSession.mockResolvedValue({
      ...SESSION,
      reason: "Usage access permission was revoked",
    });
    renderScreen({ ...NOT_GRANTED, granted: true });
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Usage access permission was revoked",
    );
    expect(screen.queryByText("Session selected")).toBeNull();
  });

  it("clears a previous query error after a successful status poll", async () => {
    vi.useFakeTimers();
    mocks.androidSession.mockResolvedValueOnce({ ...SESSION, reason: "Query failed" });
    await act(async () => renderScreen({ ...NOT_GRANTED, granted: true }));
    expect(screen.getByRole("alert")).toHaveTextContent("Query failed");
    await act(async () => vi.advanceTimersByTimeAsync(2_000));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByText("Session selected")).toBeInTheDocument();
  });

  it("clears a recovery error when stopping the session succeeds", async () => {
    mocks.androidSession.mockResolvedValue({ ...SESSION, reason: "Query failed" });
    renderScreen({ ...NOT_GRANTED, granted: true });
    expect(await screen.findByRole("alert")).toHaveTextContent("Query failed");
    await userEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(await screen.findByText("Session saved")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("Linux Beta tracking notice", () => {
  it("shows a Beta notice on Linux while keeping tracking controls active", async () => {
    const { useAppStore } = await import("@/app/store");
    const prev = useAppStore.getState().platform;
    useAppStore.setState({
      platform: {
        os: "linux",
        kind: "desktop",
        process_tracking: "supported",
        chapter_detection: "supported",
        discord_presence: "supported",
        cloud_sync: "supported",
        first_class: false,
      },
    });
    try {
      renderScreen({ applicable: false, granted: false, settingsAction: null, reason: null }, true);
      expect(await screen.findByText(/Linux tracking is currently in Beta/i)).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Tracking" })).toBeInTheDocument();
    } finally {
      // Restoring the platform re-renders the still-mounted screen; keep
      // that store update inside act() too.
      act(() => {
        useAppStore.setState({ platform: prev });
      });
    }
  });
});

describe("Auto-resume last route timer toggle", () => {
  it("toggles auto-resume on desktop tracking settings", async () => {
    renderScreen({ applicable: false, granted: false, settingsAction: null, reason: null }, true);
    const chip = await screen.findByRole("button", {
      name: "Auto-resume last route timer",
    });
    expect(chip).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(chip);
    expect(mocks.setAutoResumeRoute).toHaveBeenCalledWith(false);
    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "Auto-resume last route timer" }),
      ).toHaveAttribute("aria-pressed", "false");
    });
  });

  it("exposes the auto-resume toggle on Android even when desktop process polling is unavailable", async () => {
    renderScreen({ ...NOT_GRANTED, granted: true }, false);
    const chip = await screen.findByRole("button", {
      name: "Auto-resume last route timer",
    });
    expect(chip).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(chip);
    expect(mocks.setAutoResumeRoute).toHaveBeenCalledWith(false);
  });

  it("renders beforeExecutables after the main tracking card and before linked apps or executables", async () => {
    const slot = (
      <section className="settings__group">
        <h2>Unfocused time</h2>
      </section>
    );
    const android = renderScreen({ ...NOT_GRANTED, granted: true }, false, slot);
    const androidTracking = await screen.findByRole("heading", { name: "Playtime tracking" });
    const androidSlot = screen.getByRole("heading", { name: "Unfocused time" });
    const androidApps = screen.getByRole("heading", { name: "Linked games and apps" });
    expect(
      androidTracking.compareDocumentPosition(androidSlot) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(
      androidSlot.compareDocumentPosition(androidApps) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    android.unmount();

    renderScreen(
      { applicable: false, granted: false, settingsAction: null, reason: null },
      true,
      slot,
    );
    const desktopTracking = await screen.findByRole("heading", { name: "Playtime tracking" });
    const desktopSlot = screen.getByRole("heading", { name: "Unfocused time" });
    const desktopExes = screen.getByRole("heading", { name: "Game executables" });
    expect(
      desktopTracking.compareDocumentPosition(desktopSlot) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(
      desktopSlot.compareDocumentPosition(desktopExes) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });
});
