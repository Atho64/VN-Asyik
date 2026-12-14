import { registerCacheReset } from "@/lib/cacheRegistry";
import { api } from "@/lib/ipc/client";
import type { LaunchCapability } from "@/lib/ipc/types";

let cachedCapability: LaunchCapability | null | undefined;
let pendingCapability: Promise<LaunchCapability | null> | null = null;

export function peekLaunchCapability(): LaunchCapability | null | undefined {
  return cachedCapability;
}

export function loadLaunchCapability(): Promise<LaunchCapability | null> {
  if (cachedCapability !== undefined) return Promise.resolve(cachedCapability);
  if (pendingCapability) return pendingCapability;
  pendingCapability = api
    .launchCapability()
    .then((next) => {
      cachedCapability = next;
      return next;
    })
    .catch(() => null)
    .finally(() => {
      pendingCapability = null;
    });
  return pendingCapability;
}

export function setLaunchCapabilityCache(next: LaunchCapability): void {
  cachedCapability = next;
}

export function clearLaunchCapabilityCache(): void {
  cachedCapability = undefined;
  pendingCapability = null;
}

registerCacheReset(clearLaunchCapabilityCache);
