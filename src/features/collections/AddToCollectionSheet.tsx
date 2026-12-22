import { useState } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Icon } from "@/components/Icon";
import { Sheet } from "@/components/Sheet";
import { collectionsApi } from "@/lib/ipc/collections";
import { useCollections } from "./useCollections";

/**
 * Shell-owned picker for adding or removing one game across collections.
 * Opened from game cards, the Home screen and the game detail page.
 */
export function AddToCollectionSheet() {
  const { t } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const gameId = useAppStore((state) => state.collectionPickerGameId);
  const close = useAppStore((state) => state.closeCollectionPicker);
  const gameTitle = useAppStore((state) => {
    if (!state.collectionPickerGameId) return "";
    return (
      state.cards.find((card) => card.game.meta.id === state.collectionPickerGameId)
        ?.game.title ?? ""
    );
  });
  const { collections, loaded, error, reload } = useCollections({
    autoLoad: gameId !== null,
  });
  const [newName, setNewName] = useState("");
  const [busy, setBusy] = useState(false);

  if (!gameId) return null;

  const toggle = async (collectionId: string, collectionName: string, member: boolean) => {
    setBusy(true);
    try {
      if (member) {
        await collectionsApi.removeGame(collectionId, gameId);
        pushToast("info", t("collections.removed", { name: collectionName }));
      } else {
        await collectionsApi.addGame(collectionId, gameId);
        pushToast("success", t("collections.added", { name: collectionName }));
      }
      await reload();
    } catch {
      pushToast("error", t("collections.error"));
    } finally {
      setBusy(false);
    }
  };

  const createAndAdd = async (): Promise<void> => {
    const trimmed = newName.trim();
    if (!trimmed) return;
    setBusy(true);
    try {
      const created = await collectionsApi.create(trimmed);
      await collectionsApi.addGame(created.meta.id, gameId);
      setNewName("");
      await reload();
      pushToast("success", t("collections.added", { name: created.name }));
    } catch {
      pushToast("error", t("collections.error"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Sheet open title={t("collections.addTo")} onClose={close}>
      {gameTitle ? (
        <p className="caption">
          {t("collections.addToHint", { title: gameTitle })}
        </p>
      ) : null}
      {error && collections.length === 0 ? (
        <p className="notice notice--danger" role="alert">
          {error}
        </p>
      ) : !loaded ? (
        <p className="caption">{t("common.loading")}</p>
      ) : collections.length === 0 ? (
        <p className="caption">{t("collections.empty")}</p>
      ) : (
        <ul className="collections__picker">
          {collections.map((view) => {
            const member = view.gameIds.includes(gameId);
            return (
              <li key={view.collection.meta.id}>
                <button
                  type="button"
                  className="collections__pick"
                  aria-pressed={member}
                  disabled={busy}
                  onClick={() =>
                    void toggle(
                      view.collection.meta.id,
                      view.collection.name,
                      member,
                    )
                  }
                >
                  <Icon name={member ? "check" : "plus"} size={16} />
                  <span className="collections__pick-name">{view.collection.name}</span>
                  <span className="caption tnum">
                    {t("collections.count", { count: view.itemCount })}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
      <form
        className="collections__create"
        onSubmit={(event) => {
          event.preventDefault();
          void createAndAdd();
        }}
      >
        <input
          className="input"
          type="text"
          maxLength={200}
          value={newName}
          placeholder={t("collections.namePlaceholder")}
          aria-label={t("collections.namePlaceholder")}
          onChange={(event) => setNewName(event.target.value)}
        />
        <Button type="submit" variant="primary" disabled={busy || newName.trim() === ""}>
          <Icon name="plus" />
          {t("collections.create")}
        </Button>
      </form>
    </Sheet>
  );
}
