import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import { AppContext } from "@/app/AppProvider";
import { useAppStore } from "@/app/store";
import { createTranslator } from "@/i18n";
import { api } from "@/lib/ipc/client";
import type { ScreenshotCard } from "@/lib/ipc/types";

const openMock = vi.fn();

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: openMock,
}));

vi.mock("@/lib/ipc/client", () => ({
  api: {
    screenshotList: vi.fn(),
    screenshotImage: vi.fn(),
    screenshotDelete: vi.fn(),
    screenshotStatus: vi.fn(),
    screenshotCapture: vi.fn(),
    screenshotImport: vi.fn(),
    screenshotUpdateCaption: vi.fn(),
    screenshotCopy: vi.fn(),
    screenshotSave: vi.fn(),
  },
  IpcError: class extends Error {},
}));

const { ScreenshotLibrary } = await import("./ScreenshotLibrary");

const shot: ScreenshotCard = {
  id: "shot-1",
  gameId: "game-1",
  width: 1280,
  height: 720,
  capturedAt: 1_700_000_000_000,
  source: "windows_window",
  caption: "",
};

function renderLibrary(): void {
  render(
    <AppContext.Provider
      value={{ t: createTranslator("en"), locale: "en", ready: true, bootError: null }}
    >
      <ScreenshotLibrary gameId="game-1" />
    </AppContext.Provider>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  useAppStore.setState({ toasts: [], platform: null });
  vi.mocked(api.screenshotStatus).mockResolvedValue({
    supported: true,
    gameId: "game-1",
    reason: null,
  });
  vi.mocked(api.screenshotImage).mockResolvedValue("data:image/jpeg;base64,AA==");
});

describe("the per-game screenshot library", () => {
  it("says what to do when nothing has been captured", async () => {
    vi.mocked(api.screenshotList).mockResolvedValue([]);
    renderLibrary();
    expect(await screen.findByText("Your screenshots")).toBeInTheDocument();
    expect(screen.getByText(/No screenshots yet/)).toBeInTheDocument();
  });

  it("points Linux users at import instead of a camera button that does not exist", async () => {
    useAppStore.setState({
      platform: {
        os: "linux",
        kind: "desktop",
        first_class: true,
        process_tracking: "supported",
        chapter_detection: "unavailable",
        discord_presence: "supported",
        cloud_sync: "unavailable",
      },
    });
    vi.mocked(api.screenshotList).mockResolvedValue([]);
    renderLibrary();
    expect(await screen.findByText("Your screenshots")).toBeInTheDocument();
    expect(screen.getByText(/Capture is not available on Linux/)).toBeInTheDocument();
    expect(screen.queryByText(/press the camera button/)).toBeNull();
  });

  it("lists a capture with its date and opens it", async () => {
    vi.mocked(api.screenshotList).mockResolvedValue([shot]);
    renderLibrary();

    const tile = await screen.findByRole("button", { name: /Open the screenshot/ });
    await waitFor(() => expect(api.screenshotImage).toHaveBeenCalledWith("shot-1"));
    expect(tile).toBeInTheDocument();
    expect(screen.getByText("1 screenshot")).toBeInTheDocument();
  });

  it("asks for the list of the game it was given", async () => {
    vi.mocked(api.screenshotList).mockResolvedValue([]);
    renderLibrary();
    await waitFor(() => expect(api.screenshotList).toHaveBeenCalledWith("game-1"));
  });

  it("imports user-selected photos and videos and filters them cleanly", async () => {
    const user = userEvent.setup();
    const videoShot: ScreenshotCard = {
      id: "vid-1",
      gameId: "game-1",
      width: 1280,
      height: 720,
      capturedAt: 1_700_000_001_000,
      source: "imported_video",
      caption: "Opening scene",
    };
    vi.mocked(api.screenshotList)
      .mockResolvedValueOnce([shot])
      .mockResolvedValueOnce([videoShot, shot]);
    openMock.mockResolvedValue(["C:/clips/op.mp4"]);
    vi.mocked(api.screenshotImport).mockResolvedValue([videoShot]);

    renderLibrary();
    await screen.findByText("1 screenshot");

    await user.click(screen.getByRole("button", { name: "Import photo / video" }));
    await waitFor(() =>
      expect(api.screenshotImport).toHaveBeenCalledWith("game-1", ["C:/clips/op.mp4"]),
    );

    expect(await screen.findByRole("button", { name: "Videos" })).toBeInTheDocument();
    expect(screen.getByText("Opening scene")).toBeInTheDocument();
  });
});
