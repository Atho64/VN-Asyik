import { useEffect, useState } from "react";

import { useAppStore } from "@/app/store";
import { registerCacheReset } from "@/lib/cacheRegistry";
import { updateAppearance } from "@/lib/theme";
import { api } from "@/lib/ipc/client";
import { isExplicit } from "@/lib/library";
import { fallbackPalette } from "@/lib/palette";
import { usePalette } from "@/lib/usePalette";
import type { Game, LocalArt } from "@/lib/ipc/types";

/** Content visibility policy for explicit art (`blur` uses a pre-blurred copy, `hide` renders a neutral surface). */
export type ArtPolicy = "visible" | "blur" | "hide";

export interface Artwork {
  game: Game;
  /** Resolved image URL candidate list, or `null` while unknown. */
  artUrl: string | null;
  /** Image to paint (`blur` uses a pre-blurred copy so a concealing component never renders the sharp original). */
  imageUrl: string | null;
  /** Library backdrop target; `null` while art must stay concealed so hidden covers cannot leak. */
  backdropUrl: string | null;
  /** Cached pre-blurred data URL (`null` when absent or concealed) so canvas share cards avoid tainting. */
  localBackdropUrl: string | null;
  /** What the calling surface must do with the artwork. */
  policy: ArtPolicy;
  palette: ReturnType<typeof fallbackPalette>;
  fallback: ReturnType<typeof fallbackPalette>;
  /** Turn this artwork's concealment off for the current policy value. */
  reveal: () => void;
  /** True once the user revealed this exact artwork under this exact policy. */
  revealed: boolean;
  /** Remember an image URL that failed to load, so the next candidate is used. */
  imageFailed: () => void;
  /** True when no candidate is left to try and nothing is cached. */
  hasArt: boolean;
}

interface UseArtworkOptions {
  /**
   * Re-read this URL instead of the locally cached art. The library prefers the
   * cache; the detail screen renders the cover the row actually stored.
   */
  preferRemote?: boolean;
  /** Key used to publish the accent to the shell. Defaults to the game id. */
  accentOwner?: string;
  /** Skip bitmap palette sampling when the caller does not read `palette`. */
  skipPalette?: boolean;
}

interface ArtEntry {
  art: LocalArt | null;
  bytes: number;
}

const MAX_ART_ENTRIES = 64;
const MAX_ART_BYTES = 16 * 1024 * 1024;
const localArtCache = new Map<string, ArtEntry>();
const customArtCache = new Map<string, ArtEntry>();
const localPending = new Map<string, Promise<LocalArt | null>>();
const customPending = new Map<string, Promise<LocalArt | null>>();
let totalArtBytes = 0;

function artByteSize(art: LocalArt | null): number {
  if (!art) return 0;
  return (art.cover_data_url?.length ?? 0) + (art.backdrop_data_url?.length ?? 0);
}

function evictOneOldest(): boolean {
  const localOldest = localArtCache.keys().next().value;
  if (localOldest !== undefined) {
    const removed = localArtCache.get(localOldest);
    localArtCache.delete(localOldest);
    totalArtBytes -= removed?.bytes ?? 0;
    return true;
  }
  const customOldest = customArtCache.keys().next().value;
  if (customOldest !== undefined) {
    const removed = customArtCache.get(customOldest);
    customArtCache.delete(customOldest);
    totalArtBytes -= removed?.bytes ?? 0;
    return true;
  }
  return false;
}

function rememberArt(cache: Map<string, ArtEntry>, key: string, art: LocalArt | null): void {
  const bytes = artByteSize(art);
  if (bytes > MAX_ART_BYTES) return;
  const existing = cache.get(key);
  if (existing) {
    cache.delete(key);
    totalArtBytes -= existing.bytes;
  }
  while (
    (localArtCache.size + customArtCache.size >= MAX_ART_ENTRIES ||
      totalArtBytes + bytes > MAX_ART_BYTES) &&
    evictOneOldest()
  ) {
    // Evict oldest entries until within entry and byte budgets.
  }
  cache.set(key, { art, bytes });
  totalArtBytes += bytes;
}

function peekArt(cache: Map<string, ArtEntry>, key: string): LocalArt | null | undefined {
  const entry = cache.get(key);
  if (!entry) return undefined;
  cache.delete(key);
  cache.set(key, entry);
  return entry.art;
}

function loadArt(
  cache: Map<string, ArtEntry>,
  pending: Map<string, Promise<LocalArt | null>>,
  key: string,
  fetcher: () => Promise<LocalArt>,
  onError?: (caught: unknown) => void,
): Promise<LocalArt | null> {
  const hit = peekArt(cache, key);
  if (hit !== undefined) return Promise.resolve(hit);
  const active = pending.get(key);
  if (active) return active;
  const request = fetcher()
    .then((art) => {
      rememberArt(cache, key, art);
      return art;
    })
    .catch((caught: unknown) => {
      onError?.(caught);
      return null;
    })
    .finally(() => {
      pending.delete(key);
    });
  pending.set(key, request);
  return request;
}

function deleteArtKey(cache: Map<string, ArtEntry>, key?: string): void {
  if (!key) {
    for (const entry of cache.values()) totalArtBytes -= entry.bytes;
    cache.clear();
    return;
  }
  const existing = cache.get(key);
  if (existing) {
    totalArtBytes -= existing.bytes;
    cache.delete(key);
  }
}

export function invalidateLocalArt(vnId?: string): void {
  deleteArtKey(localArtCache, vnId);
}

export function invalidateCustomArt(gameId?: string): void {
  deleteArtKey(customArtCache, gameId);
}

export function clearArtworkCache(): void {
  localArtCache.clear();
  customArtCache.clear();
  localPending.clear();
  customPending.clear();
  totalArtBytes = 0;
}

registerCacheReset(clearArtworkCache);

/** Shared artwork resolver enforcing cache-first lookup, remote fallback, and centralized NSFW policy. */
export function useArtwork(game: Game, options: UseArtworkOptions = {}): Artwork {
  const nsfw = useAppStore((state) => state.prefs.nsfw);
  const { preferRemote = false, skipPalette = false } = options;
  const artKey = `${game.meta.id}:${game.vndb_id ?? ""}:${game.cover_url ?? ""}:${game.custom_cover_path ?? ""}`;
  const revealScope = `${artKey}:${nsfw}:${game.cover_sexual}:${game.cover_violence}`;
  const [reveal, setReveal] = useState({ scope: revealScope, shown: false });
  if (reveal.scope !== revealScope) {
    setReveal({ scope: revealScope, shown: false });
  }

  const syncLocal = game.vndb_id ? peekArt(localArtCache, game.vndb_id) : undefined;
  const hasCustomCover = Boolean(game.custom_cover_path);
  const syncCustom = hasCustomCover ? peekArt(customArtCache, game.meta.id) : undefined;

  const [cached, setCached] = useState<{ key: string; art: LocalArt | null } | null>(
    () => (syncLocal !== undefined ? { key: artKey, art: syncLocal } : null),
  );
  const [custom, setCustom] = useState<{ key: string; art: LocalArt | null } | null>(
    () => (syncCustom !== undefined ? { key: artKey, art: syncCustom } : null),
  );
  const [failed, setFailed] = useState<{ key: string; urls: string[] } | null>(null);

  useEffect(() => {
    if (!game.vndb_id || syncLocal !== undefined) return undefined;
    let cancelled = false;
    void loadArt(localArtCache, localPending, game.vndb_id, () =>
      api.vndbLocalArt(game.vndb_id!),
    ).then((art) => {
      if (!cancelled) setCached({ key: artKey, art });
    });
    return () => {
      cancelled = true;
    };
  }, [artKey, game.vndb_id, syncLocal]);

  useEffect(() => {
    if (!hasCustomCover || syncCustom !== undefined) return undefined;
    let cancelled = false;
    void loadArt(
      customArtCache,
      customPending,
      game.meta.id,
      () => api.gameCustomArt(game.meta.id),
      (caught) => {
        if (!cancelled) console.error("game_custom_art failed", caught);
      },
    ).then((art) => {
      if (!cancelled) setCustom({ key: artKey, art });
    });
    return () => {
      cancelled = true;
    };
  }, [artKey, game.meta.id, hasCustomCover, syncCustom]);

  const localArt =
    cached?.key === artKey ? cached.art : syncLocal !== undefined ? syncLocal : null;
  const customArt =
    custom?.key === artKey ? custom.art : syncCustom !== undefined ? syncCustom : null;
  const customReady = !hasCustomCover || custom?.key === artKey || syncCustom !== undefined;
  const cacheReady = !game.vndb_id || cached?.key === artKey || syncLocal !== undefined;
  const failedUrls = failed?.key === artKey ? failed.urls : [];

  const hasArt = Boolean(
    game.cover_url ||
    game.custom_cover_path ||
    localArt?.cover_data_url ||
    localArt?.backdrop_data_url,
  );
  const revealed = reveal.scope === revealScope && reveal.shown;
  const explicit = isExplicit(game);
  const concealed = nsfw !== "show" && explicit && hasArt && !revealed;

  // Resolve local lookups before remote URLs so offline libraries avoid flashing uncached covers.
  const candidates = preferRemote
    ? [game.cover_url, customArt?.cover_data_url, localArt?.cover_data_url]
    : [customArt?.cover_data_url, localArt?.cover_data_url, game.cover_url];
  const immediateRemote =
    preferRemote &&
    !concealed &&
    !hasCustomCover &&
    typeof game.cover_url === "string" &&
    game.cover_url.length > 0 &&
    !failedUrls.includes(game.cover_url);
  const artUrl = immediateRemote
    ? game.cover_url
    : cacheReady && customReady
      ? (candidates.find(
          (url): url is string =>
            typeof url === "string" && url.length > 0 && !failedUrls.includes(url),
        ) ?? null)
      : null;

  // Scrolling lists cannot afford live CSS blur; require a pre-blurred copy or fall back to hide.
  const blurredUrl = customArt?.backdrop_data_url ?? localArt?.backdrop_data_url ?? null;
  const policy: ArtPolicy = !concealed
    ? "visible"
    : nsfw === "blur" && blurredUrl
      ? "blur"
      : "hide";
  const imageUrl = policy === "blur" ? blurredUrl : policy === "hide" ? null : artUrl;
  const localBackdropUrl = concealed
    ? null
    : (customArt?.backdrop_data_url ?? localArt?.backdrop_data_url ?? null);
  const backdropUrl = concealed ? null : (localBackdropUrl ?? artUrl);

  const paletteKey = artUrl?.startsWith("data:") ? `${artKey}:local` : `${artKey}:remote`;
  const palette = usePalette(
    skipPalette || concealed ? null : artUrl,
    game.accent_color,
    game.title,
    paletteKey,
  );
  const fallback = fallbackPalette(game.title);

  return {
    game,
    artUrl,
    imageUrl,
    backdropUrl,
    localBackdropUrl,
    policy,
    palette,
    fallback,
    reveal: () => setReveal({ scope: revealScope, shown: true }),
    revealed,
    imageFailed: () => {
      if (!artUrl) return;
      setFailed((current) => ({
        key: artKey,
        urls: [...(current?.key === artKey ? current.urls : []), artUrl],
      }));
    },
    hasArt,
  };
}

/** Publishes artwork accent variables unless Appearance locks a custom accent colour. */
export function applyAccent(palette: ReturnType<typeof fallbackPalette>): void {
  updateAppearance({ tint: palette });
}
