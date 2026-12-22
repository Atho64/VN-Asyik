import { useEffect, useMemo, useState, type FormEvent } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Icon } from "@/components/Icon";
import { api, IpcError } from "@/lib/ipc/client";
import type { GameCard, ScreenTranslateGlossaryEntry } from "@/lib/ipc/types";
import { screenTranslateErrorText } from "./errors";

const MAX_GLOSSARY_ENTRIES = 200;

interface NameGlossarySectionProps {
  trackedGameId: string | null;
}

interface GlossaryLoadState {
  gameId: string;
  requestId: number;
  entries: ScreenTranslateGlossaryEntry[];
  error: boolean;
}

function normalizeKey(value: string): string {
  return value.replace(/\s+/gu, "");
}

export function NameGlossarySection({ trackedGameId }: NameGlossarySectionProps) {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);

  const [games, setGames] = useState<GameCard[]>([]);
  const [gamesLoaded, setGamesLoaded] = useState(false);
  const [chosenGameId, setChosenGameId] = useState<string>("");
  const [reloadNonce, setReloadNonce] = useState(0);

  const [loaded, setLoaded] = useState<GlossaryLoadState>({
    gameId: "",
    requestId: -1,
    entries: [],
    error: false,
  });
  const [busy, setBusy] = useState<"save" | "import" | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);

  const [sourceDraft, setSourceDraft] = useState("");
  const [targetDraft, setTargetDraft] = useState("");
  const [readingDraft, setReadingDraft] = useState("");

  useEffect(() => {
    let active = true;
    void api
      .listGames()
      .then((list) => {
        if (!active) return;
        const sorted = [...list].sort((a, b) =>
          a.game.title.localeCompare(b.game.title),
        );
        setGames(sorted);
        setGamesLoaded(true);
      })
      .catch(() => {
        if (!active) return;
        setGamesLoaded(true);
      });
    return () => {
      active = false;
    };
  }, []);

  const selectedGameId = useMemo(() => {
    if (games.length === 0) return "";
    if (chosenGameId && games.some((item) => item.game.meta.id === chosenGameId)) {
      return chosenGameId;
    }
    if (trackedGameId && games.some((item) => item.game.meta.id === trackedGameId)) {
      return trackedGameId;
    }
    return games[0]?.game.meta.id ?? "";
  }, [games, chosenGameId, trackedGameId]);

  const selectedGame = useMemo(
    () => games.find((item) => item.game.meta.id === selectedGameId) ?? null,
    [games, selectedGameId],
  );

  useEffect(() => {
    if (!selectedGameId) return;
    let active = true;
    void api
      .screenTranslateGetGlossary(selectedGameId)
      .then((list) => {
        if (!active) return;
        setLoaded({
          gameId: selectedGameId,
          requestId: reloadNonce,
          entries: list,
          error: false,
        });
      })
      .catch(() => {
        if (!active) return;
        setLoaded({
          gameId: selectedGameId,
          requestId: reloadNonce,
          entries: [],
          error: true,
        });
      });
    return () => {
      active = false;
    };
  }, [selectedGameId, reloadNonce]);

  const loading =
    Boolean(selectedGameId) &&
    (loaded.gameId !== selectedGameId || loaded.requestId !== reloadNonce);
  const loadError = !loading && loaded.gameId === selectedGameId && loaded.error;
  const entries = useMemo(
    () => (loaded.gameId === selectedGameId && !loaded.error ? loaded.entries : []),
    [loaded, selectedGameId],
  );

  const reportError = (error: unknown) => {
    const message =
      error instanceof IpcError
        ? screenTranslateErrorText(t, error.code, error.message)
        : t("common.error");
    pushToast("error", message);
  };

  const persist = async (nextEntries: ScreenTranslateGlossaryEntry[]) => {
    if (!selectedGameId) return false;
    setBusy("save");
    try {
      const saved = await api.screenTranslateSaveGlossary(selectedGameId, nextEntries);
      setLoaded({
        gameId: selectedGameId,
        requestId: reloadNonce,
        entries: saved,
        error: false,
      });
      setConfirmClear(false);
      return true;
    } catch (error) {
      reportError(error);
      return false;
    } finally {
      setBusy(null);
    }
  };

  const handleAdd = async (event: FormEvent) => {
    event.preventDefault();
    const source = sourceDraft.trim();
    const target = targetDraft.trim();
    const reading = readingDraft.trim();
    if (!source || !target || !selectedGameId) return;

    const key = normalizeKey(source);
    const existingIndex = entries.findIndex((item) => normalizeKey(item.source) === key);
    const nextEntry: ScreenTranslateGlossaryEntry = { source, target, reading };
    const nextEntries =
      existingIndex >= 0
        ? entries.map((item, idx) => (idx === existingIndex ? nextEntry : item))
        : [...entries, nextEntry];

    const ok = await persist(nextEntries);
    if (ok) {
      setSourceDraft("");
      setTargetDraft("");
      setReadingDraft("");
    }
  };

  const handleRemove = (index: number) => {
    const nextEntries = entries.filter((_, idx) => idx !== index);
    void persist(nextEntries);
  };

  const handleClear = () => {
    void persist([]);
  };

  const handleImportVndb = async () => {
    if (!selectedGameId) return;
    setBusy("import");
    try {
      const result = await api.screenTranslateImportVndbGlossary(selectedGameId);
      setLoaded({
        gameId: selectedGameId,
        requestId: reloadNonce,
        entries: result.entries,
        error: false,
      });
      setConfirmClear(false);
      if (result.added > 0) {
        pushToast(
          "success",
          t("screenTranslate.glossaryImported", { added: result.added }),
        );
      } else {
        pushToast("info", t("screenTranslate.glossaryImportedNone"));
      }
    } catch (error) {
      reportError(error);
    } finally {
      setBusy(null);
    }
  };

  const hasVndb = Boolean(selectedGame?.game.vndb_id?.trim());
  const canAdd =
    Boolean(selectedGameId) &&
    sourceDraft.trim().length > 0 &&
    targetDraft.trim().length > 0 &&
    busy === null;

  return (
    <section className="settings__group">
      <h2 className="settings__group-title">{t("screenTranslate.glossaryTitle")}</h2>
      <p className="settings__hint">{t("screenTranslate.glossaryHint")}</p>

      {gamesLoaded && games.length === 0 ? (
        <p className="settings__hint">{t("screenTranslate.glossaryNoGames")}</p>
      ) : (
        <div className="screen-translate-glossary">
          <div className="screen-translate-glossary__bar">
            <div className="settings__field screen-translate-glossary__picker">
              <label
                htmlFor="screen-translate-glossary-game"
                className="settings__label"
              >
                {t("screenTranslate.glossaryGameLabel")}
              </label>
              <select
                id="screen-translate-glossary-game"
                className="select"
                value={selectedGameId}
                disabled={games.length === 0 || busy !== null}
                onChange={(event) => {
                  setChosenGameId(event.target.value);
                  setConfirmClear(false);
                }}
              >
                {games.map((item) => (
                  <option key={item.game.meta.id} value={item.game.meta.id}>
                    {item.game.title}
                  </option>
                ))}
              </select>
            </div>
            <Button
              disabled={!selectedGameId || !hasVndb || busy !== null}
              onClick={() => void handleImportVndb()}
            >
              <Icon name="sync" size={14} />
              {busy === "import"
                ? t("screenTranslate.glossaryImportingVndb")
                : t("screenTranslate.glossaryImportVndb")}
            </Button>
          </div>

          {selectedGame && !hasVndb ? (
            <p className="settings__hint">{t("screenTranslate.glossaryNoVndbHint")}</p>
          ) : null}

          <form
            className="screen-translate-glossary__form"
            onSubmit={(event) => void handleAdd(event)}
          >
            <div className="screen-translate-glossary__field">
              <label
                htmlFor="screen-translate-glossary-source"
                className="screen-translate-glossary__label"
              >
                {t("screenTranslate.glossarySourceLabel")}
              </label>
              <input
                id="screen-translate-glossary-source"
                className="input"
                maxLength={64}
                autoComplete="off"
                value={sourceDraft}
                placeholder={t("screenTranslate.glossarySourcePlaceholder")}
                disabled={!selectedGameId || busy !== null}
                onChange={(event) => setSourceDraft(event.target.value)}
              />
            </div>

            <div className="screen-translate-glossary__field">
              <label
                htmlFor="screen-translate-glossary-target"
                className="screen-translate-glossary__label"
              >
                {t("screenTranslate.glossaryTargetLabel")}
              </label>
              <input
                id="screen-translate-glossary-target"
                className="input"
                maxLength={80}
                autoComplete="off"
                value={targetDraft}
                placeholder={t("screenTranslate.glossaryTargetPlaceholder")}
                disabled={!selectedGameId || busy !== null}
                onChange={(event) => setTargetDraft(event.target.value)}
              />
            </div>

            <div className="screen-translate-glossary__field">
              <label
                htmlFor="screen-translate-glossary-reading"
                className="screen-translate-glossary__label"
              >
                {t("screenTranslate.glossaryReadingLabel")}
              </label>
              <input
                id="screen-translate-glossary-reading"
                className="input"
                maxLength={96}
                autoComplete="off"
                value={readingDraft}
                placeholder={t("screenTranslate.glossaryReadingPlaceholder")}
                disabled={!selectedGameId || busy !== null}
                onChange={(event) => setReadingDraft(event.target.value)}
              />
            </div>

            <Button type="submit" disabled={!canAdd}>
              <Icon name="plus" size={14} />
              {t("screenTranslate.glossaryAdd")}
            </Button>
          </form>

          {loading ? (
            <p className="settings__hint" role="status">
              {t("screenTranslate.glossaryLoading")}
            </p>
          ) : loadError ? (
            <div className="screen-translate-panel__actions" role="alert">
              <span className="screen-translate-panel__error">
                {t("screenTranslate.glossaryLoadError")}
              </span>
              <Button onClick={() => setReloadNonce((n) => n + 1)}>
                {t("screenTranslate.refresh")}
              </Button>
            </div>
          ) : entries.length === 0 ? (
            <p className="settings__hint">{t("screenTranslate.glossaryEmpty")}</p>
          ) : (
            <>
              <ul className="screen-translate-glossary__list">
                {entries.map((entry, index) => (
                  <li
                    key={`${entry.source}-${index}`}
                    className="screen-translate-glossary__item"
                  >
                    <div className="screen-translate-glossary__text">
                      <span className="screen-translate-glossary__source">
                        {entry.source}
                      </span>
                      <span className="screen-translate-glossary__arrow" aria-hidden="true">
                        →
                      </span>
                      <span className="screen-translate-glossary__target">
                        {entry.target}
                      </span>
                      {entry.reading ? (
                        <span className="screen-translate-glossary__reading">
                          {entry.reading}
                        </span>
                      ) : null}
                    </div>
                    <button
                      type="button"
                      className="screen-translate-glossary__remove"
                      disabled={busy !== null}
                      aria-label={t("screenTranslate.glossaryRemoveAria", {
                        source: entry.source,
                      })}
                      onClick={() => handleRemove(index)}
                    >
                      <Icon name="close" size={14} />
                    </button>
                  </li>
                ))}
              </ul>

              <div className="screen-translate-glossary__footer">
                <span className="settings__hint">
                  {t("screenTranslate.glossaryCount", {
                    count: entries.length,
                    max: MAX_GLOSSARY_ENTRIES,
                  })}
                </span>
                <div className="screen-translate-panel__actions">
                  {confirmClear ? (
                    <>
                      <Button
                        variant="ghost"
                        disabled={busy !== null}
                        onClick={() => setConfirmClear(false)}
                      >
                        {t("common.cancel")}
                      </Button>
                      <Button
                        variant="danger"
                        disabled={busy !== null}
                        onClick={handleClear}
                      >
                        {t("screenTranslate.glossaryConfirmClear")}
                      </Button>
                    </>
                  ) : (
                    <Button
                      variant="ghost"
                      disabled={busy !== null}
                      onClick={() => setConfirmClear(true)}
                    >
                      {t("screenTranslate.glossaryClear")}
                    </Button>
                  )}
                </div>
              </div>
            </>
          )}
        </div>
      )}
    </section>
  );
}
