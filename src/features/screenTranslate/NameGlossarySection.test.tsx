import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import { AppContext } from "@/app/AppProvider";
import { useAppStore } from "@/app/store";
import { createTranslator } from "@/i18n";
import type { GameCard } from "@/lib/ipc/types";
import { NameGlossarySection } from "./NameGlossarySection";

function makeGame(id: string, title: string, vndbId: string | null): GameCard {
  return {
    game: {
      meta: { id, updated_at: 1, device_id_device: "d1", deleted: false },
      title,
      title_original: null,
      vndb_id: vndbId,
      status: "playing",
      rating: null,
      notes: null,
      length_minutes: null,
      manual_playtime_ms: 0,
      accent_color: null,
      cover_url: null,
      cover_sexual: null,
      cover_violence: null,
      custom_cover_path: null,
      custom_cover_source_vndb: false,
      started_at: null,
      finished_at: null,
    },
    tracked_ms: 0,
    afk_ms: 0,
    unfocused_ms: 0,
    total_ms: 0,
  };
}

vi.mock("@/lib/ipc/client", () => ({
  api: {
    listGames: vi.fn(),
    screenTranslateGetGlossary: vi.fn(),
    screenTranslateSaveGlossary: vi.fn(),
    screenTranslateImportVndbGlossary: vi.fn(),
  },
  IpcError: class IpcError extends Error {
    readonly code: string;
    constructor(code: string, message: string) {
      super(message);
      this.code = code;
    }
  },
}));

beforeEach(() => {
  vi.clearAllMocks();
  useAppStore.setState({ toasts: [] });
});

function renderGlossary(trackedGameId: string | null = null) {
  return render(
    <AppContext.Provider
      value={{ t: createTranslator("en"), locale: "en", ready: true, bootError: null }}
    >
      <NameGlossarySection trackedGameId={trackedGameId} />
    </AppContext.Provider>,
  );
}

describe("NameGlossarySection", () => {
  it("selects the tracked game, adds and removes a name, and imports from VNDB", async () => {
    const user = userEvent.setup();
    const client = await import("@/lib/ipc/client");
    vi.mocked(client.api.listGames).mockResolvedValue([
      makeGame("g-local", "Local VN", null),
      makeGame("g-rewrite", "Rewrite", "v751"),
    ]);
    vi.mocked(client.api.screenTranslateGetGlossary).mockResolvedValue([]);
    vi.mocked(client.api.screenTranslateSaveGlossary).mockImplementation(
      async (_gameId, entries) => entries,
    );
    vi.mocked(client.api.screenTranslateImportVndbGlossary).mockResolvedValue({
      entries: [
        { source: "神戸小鳥", target: "Kanbe Kotori", reading: "かんべことり" },
        { source: "天王寺瑚太朗", target: "Tennouji Kotarou", reading: "" },
      ],
      added: 1,
      skipped: 1,
    });

    renderGlossary("g-rewrite");

    const picker = await screen.findByLabelText("Game");
    await waitFor(() => expect(picker).toHaveValue("g-rewrite"));
    expect(client.api.screenTranslateGetGlossary).toHaveBeenCalledWith("g-rewrite");

    await user.type(screen.getByLabelText("Kanji / JP"), "神戸小鳥");
    await user.type(screen.getByLabelText("Name"), "Kanbe Kotori");
    await user.type(screen.getByLabelText("Reading (optional)"), "かんべことり");
    await user.click(screen.getByRole("button", { name: "Add" }));

    await waitFor(() =>
      expect(client.api.screenTranslateSaveGlossary).toHaveBeenCalledWith("g-rewrite", [
        { source: "神戸小鳥", target: "Kanbe Kotori", reading: "かんべことり" },
      ]),
    );
    expect(await screen.findByText("Kanbe Kotori")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Import VNDB" }));
    await waitFor(() =>
      expect(client.api.screenTranslateImportVndbGlossary).toHaveBeenCalledWith(
        "g-rewrite",
      ),
    );
    expect(await screen.findByText("Tennouji Kotarou")).toBeInTheDocument();
    expect(useAppStore.getState().toasts.at(-1)?.message).toBe(
      "Imported 1 names from VNDB.",
    );

    await user.click(screen.getByRole("button", { name: "Remove 神戸小鳥" }));
    await waitFor(() =>
      expect(client.api.screenTranslateSaveGlossary).toHaveBeenLastCalledWith(
        "g-rewrite",
        [{ source: "天王寺瑚太朗", target: "Tennouji Kotarou", reading: "" }],
      ),
    );
  });

  it("disables VNDB import with an honest hint when the selected game has no VNDB link", async () => {
    const client = await import("@/lib/ipc/client");
    vi.mocked(client.api.listGames).mockResolvedValue([
      makeGame("g-local", "Local VN", null),
    ]);
    vi.mocked(client.api.screenTranslateGetGlossary).mockResolvedValue([]);

    renderGlossary();

    expect(
      await screen.findByText(
        "Link this game to VNDB to enable one-click character import.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Import VNDB" })).toBeDisabled();
  });

  it("shows a retryable error state when loading fails", async () => {
    const user = userEvent.setup();
    const client = await import("@/lib/ipc/client");
    vi.mocked(client.api.listGames).mockResolvedValue([
      makeGame("g-rewrite", "Rewrite", "v751"),
    ]);
    vi.mocked(client.api.screenTranslateGetGlossary)
      .mockRejectedValueOnce(new Error("boom"))
      .mockResolvedValueOnce([{ source: "小鳥", target: "Kotori", reading: "ことり" }]);

    renderGlossary("g-rewrite");

    expect(
      await screen.findByText("Could not load the glossary for this game."),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("Kotori")).toBeInTheDocument();
  });
});
