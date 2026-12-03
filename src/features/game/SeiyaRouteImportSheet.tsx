import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Chip } from "@/components/Chip";
import { Icon } from "@/components/Icon";
import { Sheet } from "@/components/Sheet";
import { requestAchievementsRefresh } from "@/lib/ipc/achievements";
import { api } from "@/lib/ipc/client";
import type {
  WalkthroughIndexEntry,
  WalkthroughRoute,
  WalkthroughView,
} from "@/lib/ipc/types";

type NameSource = "original" | "google" | "manual";

interface SeiyaRouteImportSheetProps {
  open: boolean;
  gameId: string;
  vnId?: string | null;
  existingRouteNames: string[];
  onClose: () => void;
  onImported: () => Promise<void>;
}

function normalizeRouteName(name: string): string {
  return name.trim().toLowerCase().replace(/\s+/g, " ");
}

const ROUTE_HEADER_SEPARATORS = /[・•･、,/／&＆]+/;

/**
 * Clean a single route segment after splitting a Seiya-Saiga column header.
 * Google Translate frequently renders `共通` (Common) as "Biasa" or "Umum" in
 * Indonesian; normalizing standalone labels to "Common" keeps route names clean
 * and matches an existing "Common" route.
 */
function cleanSegment(raw: string, translated: boolean): string {
  const trimmed = raw
    .replace(/^[◆◇■□●○★☆【「『\s]+/, "")
    .replace(/[】」』\s]+$/, "")
    .trim();
  if (!trimmed) return "";
  if (translated) {
    const lower = trimmed.toLowerCase();
    if (
      lower === "biasa" ||
      lower === "umum" ||
      lower === "rute biasa" ||
      lower === "rute umum" ||
      lower === "common route" ||
      lower === "common"
    ) {
      return "Common";
    }
  }
  return trimmed;
}

/**
 * Split combined Seiya-Saiga column headers (e.g. `共通・白羽優理` or
 * `Yuki Fujino, Yaya Rindou, Asahi Tachibana`) into individual, deduplicated
 * route entries.
 */
function extractRouteCandidates(
  routes: WalkthroughRoute[],
  translated: boolean,
): { key: string; name: string }[] {
  const seen = new Set<string>();
  const out: { key: string; name: string }[] = [];
  for (const route of routes) {
    const parts = route.title.split(ROUTE_HEADER_SEPARATORS);
    for (const part of parts) {
      const name = cleanSegment(part, translated);
      const norm = normalizeRouteName(name);
      if (!norm || seen.has(norm)) continue;
      seen.add(norm);
      out.push({ key: norm, name });
    }
  }
  return out;
}

function pickInitialSource(
  view: WalkthroughView,
  targetLang: "en" | "id",
): NameSource {
  if (view.translations[`manual_${targetLang}`]?.length) return "manual";
  if (view.translations[`google_${targetLang}`]?.length) return "google";
  return "original";
}

function routesForSource(
  view: WalkthroughView | null,
  source: NameSource,
  targetLang: "en" | "id",
): WalkthroughRoute[] {
  if (!view) return [];
  if (source === "manual") {
    return view.translations[`manual_${targetLang}`] ?? view.routes;
  }
  if (source === "google") {
    return view.translations[`google_${targetLang}`] ?? view.routes;
  }
  return view.routes;
}

export function SeiyaRouteImportSheet(props: SeiyaRouteImportSheetProps) {
  if (!props.open) return null;
  return <SeiyaRouteImportSheetContent {...props} />;
}

function SeiyaRouteImportSheetContent({
  open,
  gameId,
  vnId,
  existingRouteNames,
  onClose,
  onImported,
}: SeiyaRouteImportSheetProps) {
  const { t, locale } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);
  const targetLang: "en" | "id" = locale === "id" ? "id" : "en";

  const [loading, setLoading] = useState(true);
  const [walkthrough, setWalkthrough] = useState<WalkthroughView | null>(null);
  const [source, setSource] = useState<NameSource>("original");
  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set());
  const [editedNames, setEditedNames] = useState<Record<string, string>>({});
  const [switchingGuide, setSwitchingGuide] = useState(false);

  const [candidates, setCandidates] = useState<WalkthroughIndexEntry[]>([]);
  const [searchingCandidates, setSearchingCandidates] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [searchResults, setSearchResults] = useState<WalkthroughIndexEntry[] | null>(
    null,
  );
  const [searching, setSearching] = useState(false);
  const [customUrl, setCustomUrl] = useState("");

  const [fetching, setFetching] = useState(false);
  const [translating, setTranslating] = useState(false);
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const existingNormalized = useMemo(
    () => new Set(existingRouteNames.map(normalizeRouteName)),
    [existingRouteNames],
  );
  const existingRef = useRef(existingNormalized);
  useEffect(() => {
    existingRef.current = existingNormalized;
  }, [existingNormalized]);

  const activeRoutes = useMemo(
    () => routesForSource(walkthrough, source, targetLang),
    [walkthrough, source, targetLang],
  );

  const routeItems = useMemo(() => {
    const candidatesList = extractRouteCandidates(activeRoutes, source !== "original");
    return candidatesList.map((item) => ({
      id: item.key,
      name: item.name,
      exists: existingNormalized.has(item.key),
    }));
  }, [activeRoutes, source, existingNormalized]);

  const selectableIds = useMemo(
    () => routeItems.filter((item) => !item.exists).map((item) => item.id),
    [routeItems],
  );

  const applyWalkthrough = useCallback(
    (view: WalkthroughView, preferredSource?: NameSource) => {
      const nextSource = preferredSource ?? pickInitialSource(view, targetLang);
      setWalkthrough(view);
      setSource(nextSource);
      setSwitchingGuide(false);
      setError(null);
      const list = extractRouteCandidates(
        routesForSource(view, nextSource, targetLang),
        nextSource !== "original",
      );
      const initial = new Set<string>();
      for (const item of list) {
        if (!existingRef.current.has(item.key)) initial.add(item.key);
      }
      setSelectedIds(initial);
      setEditedNames({});
    },
    [targetLang],
  );

  const loadCandidates = useCallback(async () => {
    if (!api.walkthroughSearchCandidate) return;
    setSearchingCandidates(true);
    try {
      const matches = await api.walkthroughSearchCandidate(gameId, vnId ?? null);
      setCandidates(Array.isArray(matches) ? matches : []);
    } catch {
      setCandidates([]);
    } finally {
      setSearchingCandidates(false);
    }
  }, [gameId, vnId]);

  useEffect(() => {
    let cancelled = false;

    void (async () => {
      try {
        const view = await api.walkthroughGet(gameId, vnId ?? null);
        if (cancelled) return;
        if (view && view.routes.length > 0) {
          applyWalkthrough(view);
        } else {
          setWalkthrough(null);
          setSelectedIds(new Set());
          void loadCandidates();
        }
      } catch (caught) {
        if (!cancelled) {
          setError(caught instanceof Error ? caught.message : String(caught));
        }
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [gameId, vnId, applyWalkthrough, loadCandidates]);

  const handleSourceChange = (next: NameSource) => {
    setSource(next);
    if (!walkthrough) return;
    const list = extractRouteCandidates(
      routesForSource(walkthrough, next, targetLang),
      next !== "original",
    );
    const nextSelected = new Set<string>();
    for (const item of list) {
      if (!existingNormalized.has(item.key)) nextSelected.add(item.key);
    }
    setSelectedIds(nextSelected);
    setEditedNames({});
  };

  const handleFetch = async (url?: string | null) => {
    setFetching(true);
    setError(null);
    try {
      const view = await api.walkthroughFetch(gameId, vnId ?? null, url ?? null);
      applyWalkthrough(view);
      window.dispatchEvent(
        new CustomEvent("vn:walkthrough-changed", { detail: { gameId } }),
      );
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setFetching(false);
    }
  };

  const handleSearch = async () => {
    const trimmed = searchQuery.trim();
    if (!trimmed) {
      setSearchResults(null);
      return;
    }
    setSearching(true);
    setError(null);
    try {
      const results = await api.walkthroughSearch(trimmed);
      setSearchResults(results);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setSearching(false);
    }
  };

  const handleTranslate = async () => {
    setTranslating(true);
    setError(null);
    try {
      const view = await api.walkthroughTranslate(
        gameId,
        "google",
        targetLang,
        vnId ?? null,
      );
      applyWalkthrough(view, "google");
      window.dispatchEvent(
        new CustomEvent("vn:walkthrough-changed", { detail: { gameId } }),
      );
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setTranslating(false);
    }
  };

  const toggleId = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const toggleAll = () => {
    if (selectedIds.size === selectableIds.length) {
      setSelectedIds(new Set());
    } else {
      setSelectedIds(new Set(selectableIds));
    }
  };

  const selectedRoutes = routeItems
    .filter((item) => !item.exists && selectedIds.has(item.id))
    .map((item) => ({
      id: item.id,
      name: (editedNames[item.id] ?? item.name).trim(),
    }))
    .filter((item) => item.name.length > 0 && !existingNormalized.has(normalizeRouteName(item.name)));

  const handleImport = async () => {
    if (selectedRoutes.length === 0 || importing) return;
    setImporting(true);
    setError(null);
    let created = 0;
    try {
      for (const item of selectedRoutes) {
        await api.createRoute(gameId, item.name);
        created += 1;
      }
      requestAchievementsRefresh();
      await onImported();
      pushToast("success", t("routes.seiyaImported", { count: String(created) }));
      onClose();
    } catch (caught) {
      if (created > 0) {
        requestAchievementsRefresh();
        await onImported();
      }
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setImporting(false);
    }
  };

  const hasGoogle = Boolean(walkthrough?.translations[`google_${targetLang}`]?.length);
  const hasManual = Boolean(walkthrough?.translations[`manual_${targetLang}`]?.length);
  const showPicker = Boolean(walkthrough) && !switchingGuide;
  const busy = fetching || translating || importing;

  return (
    <Sheet
      open={open}
      title={t("routes.seiyaTitle")}
      onClose={() => {
        if (!importing) onClose();
      }}
      footer={
        showPicker ? (
          <>
            <Button variant="ghost" onClick={onClose} disabled={importing}>
              {t("common.cancel")}
            </Button>
            <Button
              variant="primary"
              disabled={busy || selectedRoutes.length === 0}
              onClick={() => void handleImport()}
            >
              {importing
                ? t("routes.seiyaImporting")
                : t("routes.seiyaImportConfirm", {
                    count: String(selectedRoutes.length),
                  })}
            </Button>
          </>
        ) : (
          <Button variant="ghost" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </Button>
        )
      }
    >
      <div className="seiya-import">
        <p className="caption">{t("routes.seiyaHint")}</p>

        {error ? (
          <p className="notice notice--danger" role="alert">
            {error}
          </p>
        ) : null}

        {loading ? (
          <p className="caption" role="status">
            {t("common.loading")}
          </p>
        ) : showPicker && walkthrough ? (
          <>
            <div className="seiya-import__source">
              <div className="seiya-import__meta">
                <strong>{walkthrough.title}</strong>
                <span className="caption">{walkthrough.sourceUrl}</span>
              </div>
              <Button
                variant="ghost"
                disabled={busy}
                onClick={() => {
                  setSwitchingGuide(true);
                  if (candidates.length === 0) void loadCandidates();
                }}
              >
                {t("routes.seiyaChangeGuide")}
              </Button>
            </div>

            <div className="seiya-import__toolbar">
              <div className="seiya-import__langs">
                <Chip
                  selected={source === "original"}
                  onClick={() => handleSourceChange("original")}
                >
                  {t("walkthrough.langOriginal")}
                </Chip>
                {hasGoogle ? (
                  <Chip
                    selected={source === "google"}
                    onClick={() => handleSourceChange("google")}
                  >
                    {t("walkthrough.langGoogle")}
                  </Chip>
                ) : null}
                {hasManual ? (
                  <Chip
                    selected={source === "manual"}
                    onClick={() => handleSourceChange("manual")}
                  >
                    {t("walkthrough.langManual")}
                  </Chip>
                ) : null}
                {!hasGoogle && !hasManual ? (
                  <Button
                    variant="ghost"
                    disabled={busy}
                    onClick={() => void handleTranslate()}
                  >
                    {translating
                      ? t("walkthrough.translating")
                      : t("routes.seiyaTranslateNames")}
                  </Button>
                ) : null}
              </div>
              {selectableIds.length > 0 ? (
                <Button variant="ghost" disabled={busy} onClick={toggleAll}>
                  {selectedIds.size === selectableIds.length
                    ? t("routes.seiyaSelectNone")
                    : t("routes.seiyaSelectAll")}
                </Button>
              ) : null}
            </div>

            {routeItems.length === 0 ? (
              <p className="caption">{t("routes.seiyaNoRoutes")}</p>
            ) : (
              <ul className="seiya-import__list">
                {routeItems.map((item) => {
                  const currentName = editedNames[item.id] ?? item.name;
                  return (
                    <li key={item.id} className="seiya-import__item">
                      <div className="seiya-import__row">
                        <input
                          type="checkbox"
                          aria-label={currentName || item.name}
                          checked={item.exists || selectedIds.has(item.id)}
                          disabled={item.exists || busy}
                          onChange={() => toggleId(item.id)}
                        />
                        {item.exists ? (
                          <>
                            <span className="seiya-import__name">{item.name}</span>
                            <Chip className="chip--quiet">
                              {t("routes.seiyaAlreadyAdded")}
                            </Chip>
                          </>
                        ) : (
                          <input
                            className="input input--compact seiya-import__name-input"
                            type="text"
                            value={currentName}
                            disabled={busy}
                            aria-label={t("routes.nameLabel")}
                            onChange={(event) => {
                              const next = event.target.value;
                              setEditedNames((prev) => ({ ...prev, [item.id]: next }));
                            }}
                          />
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </>
        ) : (
          <div className="seiya-import__fetch">
            {walkthrough ? (
              <div>
                <Button
                  variant="ghost"
                  disabled={busy}
                  onClick={() => setSwitchingGuide(false)}
                >
                  <Icon name="chevronLeft" size={14} />
                  {t("routes.seiyaBackToList")}
                </Button>
              </div>
            ) : null}

            <div className="seiya-import__auto">
              <Button
                variant="primary"
                disabled={busy}
                onClick={() => void handleFetch(null)}
              >
                {fetching ? t("walkthrough.fetching") : t("routes.seiyaAutoFetch")}
              </Button>
            </div>

            {searchingCandidates ? (
              <p className="caption" role="status">
                {t("common.loading")}
              </p>
            ) : candidates.length > 0 ? (
              <div className="seiya-import__candidates">
                <span className="field__label">{t("routes.seiyaMatches")}</span>
                <ul className="seiya-import__candidate-list">
                  {candidates.map((entry) => (
                    <li key={entry.url}>
                      <Button
                        variant="secondary"
                        disabled={busy}
                        onClick={() => void handleFetch(entry.url)}
                      >
                        {entry.title}
                      </Button>
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}

            <form
              className="seiya-import__search"
              onSubmit={(event) => {
                event.preventDefault();
                void handleSearch();
              }}
            >
              <input
                className="input"
                type="text"
                value={searchQuery}
                onChange={(event) => setSearchQuery(event.target.value)}
                placeholder={t("walkthrough.searchPlaceholder")}
                aria-label={t("walkthrough.searchLabel")}
                disabled={busy}
              />
              <Button type="submit" variant="secondary" disabled={busy || searching}>
                <Icon name="search" size={14} />
                {t("walkthrough.searchBtn")}
              </Button>
            </form>

            {searchResults ? (
              searchResults.length === 0 ? (
                <p className="caption">{t("walkthrough.noResults")}</p>
              ) : (
                <ul className="seiya-import__candidate-list">
                  {searchResults.map((entry) => (
                    <li key={entry.url}>
                      <Button
                        variant="secondary"
                        disabled={busy}
                        onClick={() => void handleFetch(entry.url)}
                      >
                        {entry.title}
                      </Button>
                    </li>
                  ))}
                </ul>
              )
            ) : null}

            <form
              className="seiya-import__search"
              onSubmit={(event) => {
                event.preventDefault();
                const url = customUrl.trim();
                if (url) void handleFetch(url);
              }}
            >
              <input
                className="input"
                type="url"
                value={customUrl}
                onChange={(event) => setCustomUrl(event.target.value)}
                placeholder="https://seiya-saiga.com/game/..."
                aria-label={t("walkthrough.customUrlLabel")}
                disabled={busy}
              />
              <Button
                type="submit"
                variant="secondary"
                disabled={busy || !customUrl.trim()}
              >
                {t("walkthrough.fetch")}
              </Button>
            </form>
          </div>
        )}
      </div>
    </Sheet>
  );
}
