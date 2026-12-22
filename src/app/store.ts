/** Shared store for cross-screen identity, persistent filters, and the VNDB detail cache. */

import { create } from "zustand";
import {
  initialLibraryBrowse,
  resolveInitialLibraryBrowse,
  type LibraryBrowse,
} from "@/lib/library";
import type { CollectionView } from "@/lib/ipc/collections";
import type {
  AppearanceView,
  DetailPayload,
  GameCard,
  PlatformInfo,
  Prefs,
  StartupPrefsView,
  UiPrefs,
  UpdateView,
} from "@/lib/ipc/types";

export type ToastKind = "info" | "success" | "error";

/** Achievement screen filters, kept in the store so they survive navigation. */
export interface AchievementsBrowse {
  status: "all" | "unlocked" | "locked";
  tier: "all" | "bronze" | "silver" | "gold";
  query: string;
}

export const initialAchievementsBrowse: AchievementsBrowse = {
  status: "all",
  tier: "all",
  query: "",
};

export interface Toast {
  id: number;
  kind: ToastKind;
  message: string;
}

export interface ThemeResolution {
  /** What the user chose. */
  mode: string;
  /** What is actually applied right now (`dark` or `light`). */
  applied: "dark" | "light";
}

interface AppState {
  prefs: Prefs;
  prefsLoaded: boolean;
  platform: PlatformInfo | null;
  cards: GameCard[];
  libraryLoaded: boolean;
  libraryError: string | null;
  /** Stored in app state because the screen unmounts on navigation. */
  libraryBrowse: LibraryBrowse;
  /** Live collections with live member ids; loaded lazily by collection UI. */
  collections: CollectionView[];
  collectionsLoaded: boolean;
  collectionsError: string | null;
  /** Game id whose "Add to collection" sheet is open, if any. */
  collectionPickerGameId: string | null;
  /** Stored in app state so Timeline search survives route changes. */
  timelineQuery: string;
  /** Stored in app state so the active Timeline tab survives route changes. */
  timelineTab: "journey" | "notes" | "goals" | "screenshots";
  setTimelineTab: (tab: "journey" | "notes" | "goals" | "screenshots") => void;
  /** Stored in app state so achievement filters and search survive route changes. */
  achievementsBrowse: AchievementsBrowse;
  updateAchievementsBrowse: (patch: Partial<AchievementsBrowse>) => void;
  toasts: Toast[];
  paletteOpen: boolean;
  /** In-flight VNDB refreshes tracked here because game pages unmount on navigation. */
  refreshingVndb: string[];
  /** Cached VNDB details keyed by VN id; `null` marks "checked, nothing cached" to avoid re-fetching. */
  vndbDetails: Record<string, DetailPayload | null>;

  setPrefs: (prefs: Prefs) => void;
  setPlatform: (platform: PlatformInfo) => void;
  setCards: (cards: GameCard[]) => void;
  setLibraryError: (message: string | null) => void;
  /** Merge a change into the library browsing state. */
  updateLibraryBrowse: (patch: Partial<LibraryBrowse>) => void;
  setCollections: (collections: CollectionView[]) => void;
  setCollectionsError: (message: string | null) => void;
  upsertCollection: (view: CollectionView) => void;
  removeCollection: (id: string) => void;
  openCollectionPicker: (gameId: string) => void;
  closeCollectionPicker: () => void;
  setTimelineQuery: (query: string) => void;
  upsertCard: (card: GameCard) => void;
  removeCard: (id: string) => void;
  pushToast: (kind: ToastKind, message: string) => void;
  dismissToast: (id: number) => void;
  setPaletteOpen: (open: boolean) => void;
  /** Mark a game's metadata refresh as started or finished. */
  setRefreshingVndb: (gameId: string, refreshing: boolean) => void;
  /** Remember a fetched VNDB detail payload. */
  cacheVndbDetail: (vnId: string, detail: DetailPayload | null) => void;
  /**
   * The last update answer. Kept in the store because two screens read it: the
   * library shows the button, Settings shows the version detail.
   */
  update: UpdateView | null;
  setUpdate: (update: UpdateView | null) => void;
  /** Accent colour and background image, applied by the provider. */
  appearance: AppearanceView | null;
  setAppearance: (appearance: AppearanceView | null) => void;
  /** Desktop sidebar compact icon mode + library startup preferences. */
  uiPrefs: UiPrefs | null;
  uiPrefsLoaded: boolean;
  sidebarCompact: boolean;
  setSidebarCompact: (compact: boolean) => void;
  setUiPrefs: (prefs: UiPrefs) => void;
  hydrateUiPrefs: (prefs: UiPrefs) => void;
  /** Window behaviour on launch: mode, close action, OS autostart state. */
  startupPrefs: StartupPrefsView | null;
  hydrateStartupPrefs: (view: StartupPrefsView) => void;
}

const SIDEBAR_COMPACT_STORAGE_KEY = "vn_asyik_sidebar_compact";

function readStoredSidebarCompact(): boolean {
  try {
    return (
      typeof window !== "undefined" &&
      window.localStorage?.getItem(SIDEBAR_COMPACT_STORAGE_KEY) === "1"
    );
  } catch {
    return false;
  }
}

function writeStoredSidebarCompact(compact: boolean): void {
  try {
    if (typeof window !== "undefined" && window.localStorage) {
      window.localStorage.setItem(SIDEBAR_COMPACT_STORAGE_KEY, compact ? "1" : "0");
    }
  } catch {
    // Private browsing or test shims without writable localStorage simply skip caching.
  }
}

const defaultPrefs: Prefs = {
  theme: "dark",
  language: "en",
  nsfw: "blur",
  reduce_effects: false,
};

let toastId = 0;

export const useAppStore = create<AppState>((set) => ({
  prefs: defaultPrefs,
  prefsLoaded: false,
  platform: null,
  cards: [],
  libraryLoaded: false,
  libraryError: null,
  libraryBrowse: initialLibraryBrowse,
  collections: [],
  collectionsLoaded: false,
  collectionsError: null,
  collectionPickerGameId: null,
  timelineQuery: "",
  timelineTab: "journey",
  achievementsBrowse: initialAchievementsBrowse,
  toasts: [],
  paletteOpen: false,
  refreshingVndb: [],
  vndbDetails: {},
  update: null,
  appearance: null,
  uiPrefs: null,
  uiPrefsLoaded: false,
  sidebarCompact: readStoredSidebarCompact(),
  startupPrefs: null,

  setUpdate: (update) => set({ update }),
  setAppearance: (appearance) => set({ appearance }),
  setSidebarCompact: (compact) => {
    writeStoredSidebarCompact(compact);
    set((state) => ({
      sidebarCompact: compact,
      uiPrefs: state.uiPrefs ? { ...state.uiPrefs, sidebar_compact: compact } : state.uiPrefs,
    }));
  },
  setUiPrefs: (uiPrefs) => {
    writeStoredSidebarCompact(uiPrefs.sidebar_compact);
    set({
      uiPrefs,
      uiPrefsLoaded: true,
      sidebarCompact: uiPrefs.sidebar_compact,
    });
  },
  hydrateUiPrefs: (uiPrefs) => {
    writeStoredSidebarCompact(uiPrefs.sidebar_compact);
    set((state) => {
      const resolved = resolveInitialLibraryBrowse(uiPrefs);
      return {
        uiPrefs,
        uiPrefsLoaded: true,
        sidebarCompact: uiPrefs.sidebar_compact,
        libraryBrowse: {
          ...resolved,
          query: state.libraryBrowse.query,
        },
      };
    });
  },

  hydrateStartupPrefs: (startupPrefs) => set({ startupPrefs }),

  setPrefs: (prefs) => set({ prefs, prefsLoaded: true }),
  setPlatform: (platform) => set({ platform }),
  setCards: (cards) => set({ cards, libraryLoaded: true, libraryError: null }),
  setLibraryError: (libraryError) => set({ libraryError, libraryLoaded: true }),
  updateLibraryBrowse: (patch) =>
    set((state) => ({ libraryBrowse: { ...state.libraryBrowse, ...patch } })),
  setCollections: (collections) =>
    set({ collections, collectionsLoaded: true, collectionsError: null }),
  setCollectionsError: (collectionsError) =>
    set({ collectionsError, collectionsLoaded: true }),
  upsertCollection: (view) =>
    set((state) => {
      const index = state.collections.findIndex(
        (entry) => entry.collection.meta.id === view.collection.meta.id,
      );
      if (index === -1) return { collections: [...state.collections, view] };
      const next = [...state.collections];
      next[index] = view;
      return { collections: next };
    }),
  removeCollection: (id) =>
    set((state) => ({
      collections: state.collections.filter((entry) => entry.collection.meta.id !== id),
    })),
  openCollectionPicker: (collectionPickerGameId) => set({ collectionPickerGameId }),
  closeCollectionPicker: () => set({ collectionPickerGameId: null }),
  setTimelineQuery: (timelineQuery) => set({ timelineQuery }),
  setTimelineTab: (timelineTab) => set({ timelineTab }),
  updateAchievementsBrowse: (patch) =>
    set((state) => ({ achievementsBrowse: { ...state.achievementsBrowse, ...patch } })),
  upsertCard: (card) =>
    set((state) => {
      const index = state.cards.findIndex(
        (entry) => entry.game.meta.id === card.game.meta.id,
      );
      if (index === -1) return { cards: [card, ...state.cards] };
      const next = [...state.cards];
      next[index] = card;
      return { cards: next };
    }),
  removeCard: (id) =>
    set((state) => ({
      cards: state.cards.filter((entry) => entry.game.meta.id !== id),
    })),
  pushToast: (kind, message) =>
    set((state) => {
      toastId += 1;
      const toast: Toast = { id: toastId, kind, message };
      return { toasts: [...state.toasts, toast].slice(-3) };
    }),
  dismissToast: (id) =>
    set((state) => ({ toasts: state.toasts.filter((toast) => toast.id !== id) })),
  setPaletteOpen: (paletteOpen) => set({ paletteOpen }),
  cacheVndbDetail: (vnId, detail) => {
    // `null` is stored, not deleted: it means "asked, there is nothing cached",
    // which stops a game without VNDB details from re-requesting on every visit.
    // A metadata refresh writes the new payload over it.
    set((state) => ({ vndbDetails: { ...state.vndbDetails, [vnId]: detail } }));
  },
  setRefreshingVndb: (gameId, refreshing) =>
    set((state) => ({
      refreshingVndb: refreshing
        ? [...new Set([...state.refreshingVndb, gameId])]
        : state.refreshingVndb.filter((id) => id !== gameId),
    })),
}));

/** Resolve `system` against the OS preference without a layout effect. */
export function resolveTheme(mode: string): "dark" | "light" {
  if (mode === "light") return "light";
  if (mode === "dark") return "dark";
  if (typeof window !== "undefined" && window.matchMedia) {
    return window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
  }
  return "dark";
}

/** Whether the OS asks for reduced transparency. */
export function prefersReducedTransparency(): boolean {
  if (typeof window === "undefined" || !window.matchMedia) return false;
  return window.matchMedia("(prefers-reduced-transparency: reduce)").matches;
}

/**
 * Whether the OS asks for more contrast.
 *
 * Read in TypeScript as well as in `tokens.css` because a custom theme writes
 * inline properties, and an inline property beats the stylesheet's media query.
 * Without this the setting would silently stop working for anyone using a theme.
 */
export function prefersMoreContrast(): boolean {
  if (typeof window === "undefined" || !window.matchMedia) return false;
  return window.matchMedia("(prefers-contrast: more)").matches;
}
