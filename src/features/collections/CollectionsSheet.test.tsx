import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { AppContext } from "@/app/AppProvider";
import { useAppStore } from "@/app/store";
import { createTranslator } from "@/i18n";
import { initialLibraryBrowse } from "@/lib/library";
import type { CollectionView } from "@/lib/ipc/collections";
import { CollectionsSheet } from "./CollectionsSheet";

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

function view(
  id: string,
  name: string,
  itemCount = 0,
  pinned = false,
): CollectionView {
  return {
    collection: {
      meta: { id, updated_at: 1, device_id_device: "test", deleted: false },
      name,
      description: "",
      pinned,
      position: 0,
      created_at: 1,
    },
    itemCount,
    gameIds: [],
  };
}

function renderSheet() {
  return render(
    <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
      <CollectionsSheet open onClose={() => undefined} />
    </AppContext.Provider>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.list.mockResolvedValue([view("c1", "Favorites", 2), view("c2", "Key", 1)]);
  mocks.create.mockResolvedValue(view("c3", "Reread").collection);
  mocks.update.mockResolvedValue(view("c1", "Favorites").collection);
  mocks.remove.mockResolvedValue(null);
  mocks.reorder.mockResolvedValue([view("c2", "Key"), view("c1", "Favorites")]);
  useAppStore.setState({
    collections: [],
    collectionsLoaded: false,
    collectionsError: null,
    collectionPickerGameId: null,
    toasts: [],
    libraryBrowse: initialLibraryBrowse,
  });
});

describe("CollectionsSheet", () => {
  it("creates a collection and reloads the list", async () => {
    renderSheet();
    await waitFor(() => expect(screen.getByText("Favorites")).toBeInTheDocument());
    const input = screen.getByRole("textbox", { name: "Collection name" });
    fireEvent.change(input, { target: { value: "  Reread  " } });
    fireEvent.click(screen.getByRole("button", { name: "Create" }));
    await waitFor(() => expect(mocks.create).toHaveBeenCalledWith("Reread"));
    await waitFor(() => expect(mocks.list).toHaveBeenCalledTimes(2));
    expect(input).toHaveValue("");
  });

  it("refuses a blank name without calling the backend", async () => {
    renderSheet();
    await waitFor(() => expect(screen.getByText("Favorites")).toBeInTheDocument());
    fireEvent.click(screen.getByRole("button", { name: "Create" }));
    expect(mocks.create).not.toHaveBeenCalled();
  });

  it("renames, pins and reorders through the api", async () => {
    renderSheet();
    await waitFor(() => expect(screen.getByText("Favorites")).toBeInTheDocument());

    fireEvent.click(screen.getByRole("button", { name: "Rename Favorites" }));
    const renameInput = screen.getByRole("textbox", { name: "Rename" });
    fireEvent.change(renameInput, { target: { value: "Favourites" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(mocks.update).toHaveBeenCalledWith({ id: "c1", name: "Favourites" }),
    );

    fireEvent.click(screen.getAllByRole("button", { name: "Pin" })[0]!);
    await waitFor(() =>
      expect(mocks.update).toHaveBeenCalledWith({ id: "c1", pinned: true }),
    );

    fireEvent.click(screen.getByRole("button", { name: "Move down Favorites" }));
    await waitFor(() =>
      expect(mocks.reorder).toHaveBeenCalledWith(["c2", "c1"]),
    );
  });

  it("asks for confirmation before deleting and clears the selected collection", async () => {
    useAppStore.setState({
      libraryBrowse: { ...initialLibraryBrowse, collectionId: "c1" },
    });
    renderSheet();
    await waitFor(() => expect(screen.getByText("Favorites")).toBeInTheDocument());

    fireEvent.click(screen.getByRole("button", { name: "Delete Favorites" }));
    expect(screen.getByText('Delete "Favorites"? The games stay in your library.')).toBeInTheDocument();
    expect(mocks.remove).not.toHaveBeenCalled();

    const row = screen.getByText('Delete "Favorites"? The games stay in your library.').closest("li");
    if (!row) throw new Error("expected row");
    fireEvent.click(within(row).getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(mocks.remove).toHaveBeenCalledWith("c1"));
    await waitFor(() =>
      expect(useAppStore.getState().libraryBrowse.collectionId).toBeNull(),
    );
  });

  it("shows an empty state when there are no collections", async () => {
    mocks.list.mockResolvedValue([]);
    renderSheet();
    await waitFor(() =>
      expect(screen.getByText("No collections yet")).toBeInTheDocument(),
    );
  });
});
