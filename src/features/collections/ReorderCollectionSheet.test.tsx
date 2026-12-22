import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { AppContext } from "@/app/AppProvider";
import { useAppStore } from "@/app/store";
import { createTranslator } from "@/i18n";
import type { CollectionView } from "@/lib/ipc/collections";
import type { GameCard } from "@/lib/ipc/types";
import { ReorderCollectionSheet } from "./ReorderCollectionSheet";

const mocks = vi.hoisted(() => ({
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

const view: CollectionView = {
  collection: {
    meta: { id: "c1", updated_at: 1, device_id_device: "test", deleted: false },
    name: "Favorites",
    description: "",
    pinned: false,
    position: 0,
    created_at: 1,
  },
  itemCount: 2,
  gameIds: ["g1", "g2"],
};

beforeEach(() => {
  vi.clearAllMocks();
  useAppStore.setState({
    cards: [card("g1", "Fate/stay night"), card("g2", "Steins;Gate")],
    collections: [view],
    collectionsLoaded: true,
    toasts: [],
  });
});

describe("ReorderCollectionSheet", () => {
  it("moves a game down and persists the new order", async () => {
    const updated: CollectionView = { ...view, gameIds: ["g2", "g1"] };
    mocks.reorderItems.mockResolvedValue(updated);
    render(
      <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
        <ReorderCollectionSheet view={view} onClose={() => undefined} />
      </AppContext.Provider>,
    );
    expect(screen.getByText("Order in Favorites")).toBeInTheDocument();
    expect(screen.getByText("Fate/stay night")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Move down Fate/stay night" }));
    await waitFor(() =>
      expect(mocks.reorderItems).toHaveBeenCalledWith("c1", ["g2", "g1"]),
    );
    await waitFor(() =>
      expect(useAppStore.getState().collections[0]?.gameIds).toEqual(["g2", "g1"]),
    );
  });
});
