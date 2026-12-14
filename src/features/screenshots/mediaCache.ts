import { registerCacheReset } from "@/lib/cacheRegistry";
import { api } from "@/lib/ipc/client";
import type { ScreenshotCard } from "@/lib/ipc/types";

export function isVideoShot(shot: ScreenshotCard | null | undefined): boolean {
  return shot?.source === "imported_video";
}

/** Convert a base64 data URL into a Blob URL so Chromium/WebView2 can seek and buffer videos reliably. */
export function dataUrlToBlobUrl(dataUrl: string): string | null {
  if (!dataUrl.startsWith("data:") || typeof URL.createObjectURL !== "function") {
    return null;
  }
  const comma = dataUrl.indexOf(",");
  if (comma === -1) return null;
  const header = dataUrl.slice(5, comma);
  const mime = header.split(";")[0] || "application/octet-stream";
  const base64 = dataUrl.slice(comma + 1);
  try {
    const binary = atob(base64);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    return URL.createObjectURL(new Blob([bytes], { type: mime }));
  } catch {
    return null;
  }
}

const MAX_IMAGE_ENTRIES = 24;
// Skip caching large base64 videos (>2 MB) so WebView heap stays bounded.
const MAX_CACHED_DATA_URL_CHARS = 2 * 1024 * 1024;
const imageCache = new Map<string, string>();
const pendingImages = new Map<string, Promise<string | null>>();

export function peekScreenshotImage(id: string): string | null {
  const hit = imageCache.get(id);
  if (hit === undefined) return null;
  imageCache.delete(id);
  imageCache.set(id, hit);
  return hit;
}

export function loadScreenshotImage(id: string): Promise<string | null> {
  const hit = peekScreenshotImage(id);
  if (hit !== null) return Promise.resolve(hit);
  const pending = pendingImages.get(id);
  if (pending) return pending;
  const request = api
    .screenshotImage(id)
    .then((next) => {
      if (next.length <= MAX_CACHED_DATA_URL_CHARS) {
        imageCache.delete(id);
        while (imageCache.size >= MAX_IMAGE_ENTRIES) {
          const oldest = imageCache.keys().next().value;
          if (oldest === undefined) break;
          imageCache.delete(oldest);
        }
        imageCache.set(id, next);
      }
      return next;
    })
    .catch(() => null)
    .finally(() => {
      pendingImages.delete(id);
    });
  pendingImages.set(id, request);
  return request;
}

export function invalidateScreenshotImage(id?: string): void {
  if (id) {
    imageCache.delete(id);
    pendingImages.delete(id);
  } else {
    imageCache.clear();
    pendingImages.clear();
  }
}

registerCacheReset(() => invalidateScreenshotImage());
