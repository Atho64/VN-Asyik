import { useCallback, useEffect } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { IpcError } from "@/lib/ipc/client";
import { collectionsApi, type CollectionView } from "@/lib/ipc/collections";

/**
 * Lazy collection list loader shared by the library, home, game page and
 * sheets. The store keeps one copy so every surface shows the same membership.
 */
export function useCollections({ autoLoad = true }: { autoLoad?: boolean } = {}) {
  const { t } = useI18n();
  const collections = useAppStore((state) => state.collections);
  const loaded = useAppStore((state) => state.collectionsLoaded);
  const error = useAppStore((state) => state.collectionsError);
  const setCollections = useAppStore((state) => state.setCollections);
  const setCollectionsError = useAppStore((state) => state.setCollectionsError);

  const reload = useCallback(async (): Promise<CollectionView[] | null> => {
    try {
      const next = await collectionsApi.list();
      setCollections(next);
      return next;
    } catch (caught) {
      setCollectionsError(
        caught instanceof IpcError ? caught.message : t("collections.error"),
      );
      return null;
    }
  }, [setCollections, setCollectionsError, t]);

  useEffect(() => {
    if (!autoLoad || loaded) return;
    void reload();
  }, [autoLoad, loaded, reload]);

  return { collections, loaded, error, reload };
}
