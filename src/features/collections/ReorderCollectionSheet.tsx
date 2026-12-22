import { useState } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Sheet } from "@/components/Sheet";
import { collectionsApi, type CollectionView } from "@/lib/ipc/collections";

/** Move games up or down inside one collection with accessible buttons. */
export function ReorderCollectionSheet({
  view,
  onClose,
}: {
  view: CollectionView | null;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const upsertCollection = useAppStore((state) => state.upsertCollection);
  const cards = useAppStore((state) => state.cards);
  const [busy, setBusy] = useState(false);

  if (!view) return null;
  const collectionId = view.collection.meta.id;
  const titleOf = (gameId: string): string =>
    cards.find((card) => card.game.meta.id === gameId)?.game.title ?? gameId;

  const move = async (index: number, delta: number): Promise<void> => {
    const target = index + delta;
    if (target < 0 || target >= view.gameIds.length) return;
    const ordered = [...view.gameIds];
    const moved = ordered[index];
    const swapped = ordered[target];
    if (!moved || !swapped) return;
    ordered[index] = swapped;
    ordered[target] = moved;
    setBusy(true);
    try {
      const updated = await collectionsApi.reorderItems(collectionId, ordered);
      upsertCollection(updated);
    } catch {
      pushToast("error", t("collections.error"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Sheet open title={t("collections.orderTitle", { name: view.collection.name })} onClose={onClose}>
      {view.gameIds.length === 0 ? (
        <p className="caption">{t("collections.emptyCollection")}</p>
      ) : (
        <ol className="collections__order-list">
          {view.gameIds.map((gameId, index) => (
            <li key={gameId} className="collections__order-row">
              <span className="collections__order-title">{titleOf(gameId)}</span>
              <Button
                type="button"
                variant="ghost"
                disabled={busy || index === 0}
                aria-label={`${t("collections.moveUp")} ${titleOf(gameId)}`}
                onClick={() => void move(index, -1)}
              >
                {t("collections.moveUp")}
              </Button>
              <Button
                type="button"
                variant="ghost"
                disabled={busy || index === view.gameIds.length - 1}
                aria-label={`${t("collections.moveDown")} ${titleOf(gameId)}`}
                onClick={() => void move(index, 1)}
              >
                {t("collections.moveDown")}
              </Button>
            </li>
          ))}
        </ol>
      )}
    </Sheet>
  );
}
