import { useState } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Icon } from "@/components/Icon";
import { Sheet } from "@/components/Sheet";
import { collectionsApi } from "@/lib/ipc/collections";
import { useCollections } from "./useCollections";

/** Create, rename, pin, reorder and delete collections. */
export function CollectionsSheet({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const { collections, loaded, error, reload } = useCollections({ autoLoad: open });
  const [name, setName] = useState("");
  const [formError, setFormError] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState("");
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const run = async (action: () => Promise<unknown>): Promise<boolean> => {
    setBusy(true);
    try {
      await action();
      await reload();
      return true;
    } catch {
      pushToast("error", t("collections.error"));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const create = async (): Promise<void> => {
    const trimmed = name.trim();
    if (!trimmed) {
      setFormError(t("collections.nameRequired"));
      return;
    }
    setFormError(null);
    if (await run(() => collectionsApi.create(trimmed))) setName("");
  };

  const saveRename = async (id: string): Promise<void> => {
    const trimmed = editName.trim();
    if (!trimmed) {
      pushToast("error", t("collections.nameRequired"));
      return;
    }
    if (await run(() => collectionsApi.update({ id, name: trimmed }))) {
      setEditingId(null);
      setEditName("");
    }
  };

  const move = async (index: number, delta: number): Promise<void> => {
    const target = index + delta;
    if (target < 0 || target >= collections.length) return;
    const ordered = collections.map((view) => view.collection.meta.id);
    const moved = ordered[index];
    const swapped = ordered[target];
    if (!moved || !swapped) return;
    ordered[index] = swapped;
    ordered[target] = moved;
    await run(() => collectionsApi.reorder(ordered));
  };

  const remove = async (id: string): Promise<void> => {
    const ok = await run(() => collectionsApi.remove(id));
    if (!ok) return;
    setConfirmDeleteId(null);
    const browse = useAppStore.getState().libraryBrowse;
    if (browse.collectionId === id) {
      useAppStore.getState().updateLibraryBrowse({ collectionId: null });
    }
  };

  return (
    <Sheet open={open} title={t("collections.manage")} onClose={onClose}>
      <form
        className="collections__create"
        onSubmit={(event) => {
          event.preventDefault();
          void create();
        }}
      >
        <input
          className="input"
          type="text"
          maxLength={200}
          value={name}
          placeholder={t("collections.namePlaceholder")}
          aria-label={t("collections.namePlaceholder")}
          onChange={(event) => setName(event.target.value)}
        />
        <Button type="submit" variant="primary" disabled={busy || name.trim() === ""}>
          <Icon name="plus" />
          {t("collections.create")}
        </Button>
      </form>
      {formError ? (
        <p className="notice notice--danger" role="alert">
          {formError}
        </p>
      ) : null}

      {error && collections.length === 0 ? (
        <p className="notice notice--danger" role="alert">
          {error}
        </p>
      ) : !loaded ? (
        <p className="caption">{t("common.loading")}</p>
      ) : collections.length === 0 ? (
        <div className="collections__empty">
          <p className="collections__empty-title">{t("collections.empty")}</p>
          <p className="caption">{t("collections.emptyBody")}</p>
        </div>
      ) : (
        <ul className="collections__list">
          {collections.map((view, index) => {
            const id = view.collection.meta.id;
            const isEditing = editingId === id;
            const confirming = confirmDeleteId === id;
            return (
              <li key={id} className="collections__row">
                {isEditing ? (
                  <form
                    className="collections__rename"
                    onSubmit={(event) => {
                      event.preventDefault();
                      void saveRename(id);
                    }}
                  >
                    <input
                      className="input"
                      type="text"
                      maxLength={200}
                      value={editName}
                      aria-label={t("collections.rename")}
                      onChange={(event) => setEditName(event.target.value)}
                    />
                    <Button type="submit" variant="primary" disabled={busy}>
                      {t("collections.save")}
                    </Button>
                    <Button
                      type="button"
                      disabled={busy}
                      onClick={() => {
                        setEditingId(null);
                        setEditName("");
                      }}
                    >
                      {t("collections.cancel")}
                    </Button>
                  </form>
                ) : (
                  <>
                    <div className="collections__info">
                      <span className="collections__name">{view.collection.name}</span>
                      <span className="caption tnum">
                        {t("collections.count", { count: view.itemCount })}
                        {view.collection.pinned ? ` · ${t("collections.pinned")}` : ""}
                      </span>
                    </div>
                    {confirming ? (
                      <div className="collections__confirm">
                        <span className="caption">
                          {t("collections.deleteConfirm", { name: view.collection.name })}
                        </span>
                        <Button
                          type="button"
                          variant="primary"
                          disabled={busy}
                          onClick={() => void remove(id)}
                        >
                          {t("collections.delete")}
                        </Button>
                        <Button
                          type="button"
                          disabled={busy}
                          onClick={() => setConfirmDeleteId(null)}
                        >
                          {t("collections.cancel")}
                        </Button>
                      </div>
                    ) : (
                      <div className="collections__actions">
                        <Button
                          type="button"
                          variant="ghost"
                          disabled={busy}
                          aria-label={`${t("collections.rename")} ${view.collection.name}`}
                          onClick={() => {
                            setEditingId(id);
                            setEditName(view.collection.name);
                            setConfirmDeleteId(null);
                          }}
                        >
                          {t("collections.rename")}
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          disabled={busy}
                          onClick={() =>
                            void run(() =>
                              collectionsApi.update({
                                id,
                                pinned: !view.collection.pinned,
                              }),
                            )
                          }
                        >
                          {view.collection.pinned
                            ? t("collections.unpin")
                            : t("collections.pin")}
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          disabled={busy || index === 0}
                          aria-label={`${t("collections.moveUp")} ${view.collection.name}`}
                          onClick={() => void move(index, -1)}
                        >
                          {t("collections.moveUp")}
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          disabled={busy || index === collections.length - 1}
                          aria-label={`${t("collections.moveDown")} ${view.collection.name}`}
                          onClick={() => void move(index, 1)}
                        >
                          {t("collections.moveDown")}
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          disabled={busy}
                          aria-label={`${t("collections.delete")} ${view.collection.name}`}
                          onClick={() => setConfirmDeleteId(id)}
                        >
                          <Icon name="trash" size={14} />
                          {t("collections.delete")}
                        </Button>
                      </div>
                    )}
                  </>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </Sheet>
  );
}
