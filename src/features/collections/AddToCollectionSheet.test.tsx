import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { AppContext } from "@/app/AppProvider";
import { useAppStore } from "@/app/store";
import { createTranslator } from "@/i18n";
import type { GameCard } from "@/lib/ipc/types";
import type { CollectionView } from "@/lib/ipc/collections";
import { AddToCollectionSheet } from "./AddToCollectionSheet";

const mocks = vi.hoisted(() => ({
  list: vi.fn(),
  create: vi.fn(),
  update: vi.fn(),
  remove: vi.fn(),
  addGame: vi.fn(),
  removeGame: vi.fn(),
  reorder: vi.fn(),
  reorderItems: vi.fn(),
}));

vi.mock("@/lib/ipc/collections", () => ({ collectionsApi: mocks }));

const t = createTranslator("en");

function card(id: string, title: string): GameCard {
  return {
    game: {
      meta: { id, updated_at: 0, device_id_device: "test", deleted: false },
      title,
      title_original: null,
      vndb_id: null,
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

function view(id: string, name: string, gameIds: string[]): CollectionView {
  return {
    collection: {
      meta: { id, updated_at: 1, device_id_device: "test", deleted: false },
      name,
      description: "",
      pinned: false,
      position: 0,
      created_at: 1,
    },
    itemCount: gameIds.length,
    gameIds,
  };
}

function renderSheet() {
  return render(
    <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
      <AddToCollectionSheet />
    </AppContext.Provider>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.addGame.mockResolvedValue({});
  mocks.removeGame.mockResolvedValue(null);
  useAppStore.setState({
    cards: [card("g1", "Fate/stay night")],
    collections: [],
    collectionsLoaded: false,
    collectionsError: null,
    collectionPickerGameId: "g1",
    toasts: [],
  });
});

describe("AddToCollectionSheet", () => {
  it("renders nothing without a picked game", () => {
    useAppStore.setState({ collectionPickerGameId: null });
    const { container } = renderSheet();
    expect(container).toBeEmptyDOMElement();
    expect(mocks.list).not.toHaveBeenCalled();
  });

  it("adds and removes the game from a collection", async () => {
    mocks.list
      .mockResolvedValueOnce([view("c1", "Favorites", [])])
      .mockResolvedValueOnce([view("c1", "Favorites", ["g1"])]);
    renderSheet();
    await waitFor(() =>
      expect(screen.getByText("Choose collections for Fate/stay night")).toBeInTheDocument(),
    );
    const pick = await screen.findByRole("button", { name: /Favorites/ });
    expect(pick).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(pick);
    await waitFor(() => expect(mocks.addGame).toHaveBeenCalledWith("c1", "g1"));
    await waitFor(() => expect(screen.getByRole("button", { name: /Favorites/ })).toHaveAttribute("aria-pressed", "true"));
    expect(useAppStore.getState().toasts.at(-1)?.message).toBe("Added to Favorites");

    mocks.list.mockResolvedValueOnce([view("c1", "Favorites", [])]);
    fireEvent.click(screen.getByRole("button", { name: /Favorites/ }));
    await waitFor(() => expect(mocks.removeGame).toHaveBeenCalledWith("c1", "g1"));
  });

  it("creates a collection and adds the game in one step", async () => {
    mocks.list.mockResolvedValue([]);
    mocks.create.mockResolvedValue(view("c9", "Reread", []).collection);
    renderSheet();
    await waitFor(() =>
      expect(screen.getByText("No collections yet")).toBeInTheDocument(),
    );
    const input = screen.getByRole("textbox", { name: "Collection name" });
    fireEvent.change(input, { target: { value: "Reread" } });
    fireEvent.click(screen.getByRole("button", { name: "Create" }));
    await waitFor(() => expect(mocks.create).toHaveBeenCalledWith("Reread"));
    await waitFor(() => expect(mocks.addGame).toHaveBeenCalledWith("c9", "g1"));
    expect(input).toHaveValue("");
  });
});
