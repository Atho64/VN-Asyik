/** Read-only accent resolution ordered by cost: DB `accent_color`, 32x32 bitmap sample, or title-hash fallback. */

import { useEffect, useState } from "react";

import { extractPalette, fallbackPalette, type AccentPalette } from "./palette";

const sessionCache = new Map<string, AccentPalette>();
const pending = new Map<string, Promise<AccentPalette | null>>();
// Local cover URLs contain the entire encoded image, so entry count alone is not a bound.
const MAX_CACHE_ENTRIES = 64;
const MAX_CACHE_KEY_BYTES = 4 * 1024 * 1024;
let cacheKeyBytes = 0;

const SAMPLE_SIZE = 32;

function rememberPalette(url: string, palette: AccentPalette): void {
  const bytes = url.length * 2;
  if (bytes > MAX_CACHE_KEY_BYTES) return;
  if (sessionCache.delete(url)) cacheKeyBytes -= bytes;
  while (
    sessionCache.size >= MAX_CACHE_ENTRIES ||
    cacheKeyBytes + bytes > MAX_CACHE_KEY_BYTES
  ) {
    const oldest = sessionCache.keys().next().value;
    if (oldest === undefined) break;
    sessionCache.delete(oldest);
    cacheKeyBytes -= oldest.length * 2;
  }
  sessionCache.set(url, palette);
  cacheKeyBytes += bytes;
}

function paletteFromCached(value: string): AccentPalette | null {
  if (!/^#[0-9a-f]{6}$/i.test(value)) return null;
  return {
    accent: value,
    accentSoft: `${value}2e`,
    onAccent: "#0b0c10",
  };
}

async function paletteFromImage(url: string): Promise<AccentPalette | null> {
  try {
    const response = await fetch(url);
    if (!response.ok) return null;
    const blob = await response.blob();
    const bitmap = await createImageBitmap(blob);
    try {
      const canvas = document.createElement("canvas");
      canvas.width = SAMPLE_SIZE;
      canvas.height = SAMPLE_SIZE;
      const context = canvas.getContext("2d", { willReadFrequently: true });
      if (!context) return null;
      context.drawImage(bitmap, 0, 0, SAMPLE_SIZE, SAMPLE_SIZE);
      const data = context.getImageData(0, 0, SAMPLE_SIZE, SAMPLE_SIZE).data;
      return extractPalette(data, SAMPLE_SIZE, SAMPLE_SIZE);
    } finally {
      bitmap.close();
    }
  } catch {
    // Offline, blocked by CSP, or a CORS failure: the fallback palette covers it.
    return null;
  }
}

function samplePalette(url: string, key: string): Promise<AccentPalette | null> {
  const cached = sessionCache.get(key);
  if (cached) return Promise.resolve(cached);
  const existing = pending.get(key);
  if (existing) return existing;
  const request = paletteFromImage(url).then((palette) => {
    pending.delete(key);
    if (palette) rememberPalette(key, palette);
    return palette;
  });
  pending.set(key, request);
  return request;
}

export function usePalette(
  coverUrl: string | null,
  cachedAccent: string | null,
  title: string,
  cacheKey?: string,
): AccentPalette {
  const lookupKey = coverUrl ? (cacheKey ?? coverUrl) : null;
  /** Resolve palette synchronously from DB cache, missing-cover fallback, or session cache before falling back to bitmap sampling. */
  const synchronous = ((): AccentPalette | null => {
    if (cachedAccent) {
      const cached = paletteFromCached(cachedAccent);
      if (cached) return cached;
    }
    if (!lookupKey) return fallbackPalette(title);
    return sessionCache.get(lookupKey) ?? null;
  })();

  const [computed, setComputed] = useState<{
    key: string;
    palette: AccentPalette;
  } | null>(null);

  const needsCompute = synchronous === null && coverUrl !== null && lookupKey !== null;
  const computeKey = needsCompute ? `${lookupKey}\u0000${title}` : "";

  useEffect(() => {
    if (!needsCompute || !coverUrl || !lookupKey) return undefined;
    let cancelled = false;

    void samplePalette(coverUrl, lookupKey).then((result) => {
      if (cancelled) return;
      const resolved = result ?? fallbackPalette(title);
      setComputed({ key: computeKey, palette: resolved });
    });

    return () => {
      cancelled = true;
    };
  }, [needsCompute, coverUrl, lookupKey, computeKey, title]);

  if (synchronous) return synchronous;
  if (computed && computed.key === computeKey) return computed.palette;
  return fallbackPalette(title);
}
