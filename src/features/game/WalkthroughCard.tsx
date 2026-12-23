import { memo, useCallback, useEffect, useRef, useState } from "react";
import { useI18n } from "@/app/useI18n";
import { useAppStore } from "@/app/store";
import { Button } from "@/components/Button";
import { Card, CardHeader } from "@/components/Card";
import { Icon } from "@/components/Icon";
import { screenTranslateErrorText } from "@/features/screenTranslate/errors";
import { api, IpcError } from "@/lib/ipc/client";
import { useNearViewport } from "@/lib/useNearViewport";
import { WalkthroughTranslationEditor } from "./WalkthroughTranslationEditor";
import type {
  WalkthroughView,
  WalkthroughIndexEntry,
  WalkthroughRoute,
  WalkthroughItem,
} from "@/lib/ipc/types";

interface WalkthroughCardProps {
  gameId: string;
  vnId?: string | null;
  forceLoad?: boolean;
}

type LangMode = "original" | "google" | "ai" | "manual";

function formatUrlSlug(url: string): string {
  try {
    const parsed = new URL(url);
    const path = parsed.pathname.replace(/^\/game\//, "").replace(/^\//, "");
    return path || url;
  } catch {
    return url;
  }
}

function getPlatformBadge(url: string): { label: string; isConsole: boolean } {
  const lower = url.toLowerCase();
  if (lower.includes("/switch/")) return { label: "Switch", isConsole: true };
  if (lower.includes("/ps4/")) return { label: "PS4", isConsole: true };
  if (lower.includes("/ps3/")) return { label: "PS3", isConsole: true };
  if (lower.includes("/vita/")) return { label: "PS Vita", isConsole: true };
  if (lower.includes("/psp/")) return { label: "PSP", isConsole: true };
  return { label: "PC", isConsole: false };
}

export const WalkthroughCard = memo(function WalkthroughCard({
  gameId,
  vnId,
  forceLoad = false,
}: WalkthroughCardProps) {
  const { locale } = useI18n();
  return (
    <WalkthroughContent
      key={`${gameId}:${vnId ?? ""}:${locale}`}
      gameId={gameId}
      vnId={vnId ?? null}
      forceLoad={forceLoad}
    />
  );
});

function WalkthroughContent({ gameId, vnId, forceLoad = false }: WalkthroughCardProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const near = useNearViewport(containerRef, "300px", forceLoad);
  const { t, locale } = useI18n();
  const pushToast = useAppStore((state) => state.pushToast);

  const [data, setData] = useState<WalkthroughView | null>(null);
  const [loading, setLoading] = useState(true);
  const [fetching, setFetching] = useState(false);
  const [translating, setTranslating] = useState(false);
  const [candidates, setCandidates] = useState<WalkthroughIndexEntry[]>([]);
  const [searchingCandidate, setSearchingCandidate] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [searchResults, setSearchResults] = useState<WalkthroughIndexEntry[] | null>(
    null,
  );
  const [isSearching, setIsSearching] = useState(false);
  const [showSwitchSearch, setShowSwitchSearch] = useState(false);
  const [selectedRouteId, setSelectedRouteId] = useState<string>("all");
  const [langMode, setLangMode] = useState<LangMode>("original");
  const [customUrl, setCustomUrl] = useState("");
  const [showInput, setShowInput] = useState(false);
  const [editing, setEditing] = useState(false);
  const [savingEdits, setSavingEdits] = useState(false);
  const [editError, setEditError] = useState<string | null>(null);
  const translationEpoch = useRef(0);

  const targetLang = locale === "id" ? "id" : "en";

  useEffect(() => {
    if (!near) return undefined;
    let cancelled = false;

    api
      .walkthroughGet(gameId, vnId)
      .then((res: WalkthroughView | null) => {
        if (cancelled) return;
        setData(res);
        setLoading(false);

        if (res) {
          const gKey = `google_${targetLang}`;
          const aiKey = `ai_${targetLang}`;
          if (res.translations[`manual_${targetLang}`]) {
            setLangMode("manual");
          } else if (res.translations[aiKey]) {
            setLangMode("ai");
          } else if (res.translations[gKey]) {
            setLangMode("google");
          }
        } else {
          setSearchingCandidate(true);
          void api
            .walkthroughSearchCandidate(gameId, vnId)
            .then((matches: WalkthroughIndexEntry[] | WalkthroughIndexEntry | null) => {
              if (cancelled) return;
              if (Array.isArray(matches)) {
                setCandidates(matches);
              } else if (matches) {
                setCandidates([matches]);
              } else {
                setCandidates([]);
              }
            })
            .finally(() => {
              if (!cancelled) setSearchingCandidate(false);
            });
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setLoading(false);
          pushToast("error", String(err));
        }
      });

    const onWalkthroughChanged = (event: Event) => {
      const detail = (event as CustomEvent<{ gameId?: string }>).detail;
      if (detail?.gameId && detail.gameId !== gameId) return;
      void api
        .walkthroughGet(gameId, vnId)
        .then((res: WalkthroughView | null) => {
          if (cancelled || !res) return;
          setData(res);
          const gKey = `google_${targetLang}`;
          const aiKey = `ai_${targetLang}`;
          if (res.translations[`manual_${targetLang}`]) {
            setLangMode("manual");
          } else if (res.translations[aiKey]) {
            setLangMode("ai");
          } else if (res.translations[gKey]) {
            setLangMode("google");
          } else {
            setLangMode("original");
          }
        })
        .catch(() => undefined);
    };
    window.addEventListener("vn:walkthrough-changed", onWalkthroughChanged);

    return () => {
      cancelled = true;
      translationEpoch.current += 1;
      window.removeEventListener("vn:walkthrough-changed", onWalkthroughChanged);
    };
  }, [gameId, vnId, targetLang, pushToast, t, near]);

  const handleFetch = useCallback(
    async (urlToFetch?: string | null) => {
      translationEpoch.current += 1;
      setTranslating(false);
      setEditing(false);
      setFetching(true);
      try {
        const res = await api.walkthroughFetch(gameId, vnId, urlToFetch);
        setData(res);
        setLangMode("original");
        setCandidates([]);
        setSearchResults(null);
        setSearchQuery("");
        setShowInput(false);
        setShowSwitchSearch(false);
        pushToast("success", t("walkthrough.fetch"));
      } catch (err: unknown) {
        pushToast("error", String(err));
      } finally {
        setFetching(false);
      }
    },
    [gameId, vnId, pushToast, t],
  );

  const handleSearch = async (query: string) => {
    const trimmed = query.trim();
    if (!trimmed) {
      setSearchResults(null);
      return;
    }
    setIsSearching(true);
    try {
      const results = await api.walkthroughSearch(trimmed);
      setSearchResults(results);
    } catch (err: unknown) {
      pushToast("error", String(err));
    } finally {
      setIsSearching(false);
    }
  };

  const handleTranslate = async (provider: "google" | "ai" = "google") => {
    const epoch = ++translationEpoch.current;
    setTranslating(true);
    try {
      const res = await api.walkthroughTranslate(gameId, provider, targetLang, vnId);
      if (epoch !== translationEpoch.current) return;
      setData((current) =>
        current ? { ...res, checkedItems: current.checkedItems } : res,
      );
      setLangMode(provider);
      pushToast(
        "success",
        t(provider === "ai" ? "walkthrough.translateAi" : "walkthrough.translateGoogle"),
      );
    } catch (err: unknown) {
      if (epoch !== translationEpoch.current) return;
      const message =
        err instanceof IpcError
          ? screenTranslateErrorText(t, err.code, err.message)
          : String(err);
      pushToast("error", message);
    } finally {
      if (epoch === translationEpoch.current) setTranslating(false);
    }
  };

  const handleToggle = async (itemId: string) => {
    if (!data) return;

    const prevChecked = data.checkedItems;
    const isChecked = prevChecked.includes(itemId);
    const nextChecked = isChecked
      ? prevChecked.filter((id) => id !== itemId)
      : [...prevChecked, itemId];

    setData({ ...data, checkedItems: nextChecked });

    try {
      const synced = await api.walkthroughToggleItem(gameId, itemId);
      setData((curr) => (curr ? { ...curr, checkedItems: synced } : null));
    } catch (err: unknown) {
      setData((curr) => (curr ? { ...curr, checkedItems: prevChecked } : null));
      pushToast("error", String(err));
    }
  };

  const handleSaveEdits = async (texts: string[]) => {
    if (!data) return;
    const epoch = ++translationEpoch.current;
    setSavingEdits(true);
    setEditError(null);
    try {
      const res = await api.walkthroughSaveManual(
        gameId,
        targetLang,
        data.sourceUrl,
        data.routes,
        texts,
        vnId,
      );
      if (epoch !== translationEpoch.current) return;
      setData((current) =>
        current ? { ...res, checkedItems: current.checkedItems } : res,
      );
      setLangMode("manual");
      setEditing(false);
      pushToast("success", t("walkthrough.editsSaved"));
    } catch (err: unknown) {
      if (epoch === translationEpoch.current) setEditError(String(err));
    } finally {
      if (epoch === translationEpoch.current) setSavingEdits(false);
    }
  };

  const handleClearProgress = async () => {
    if (!data || !window.confirm(t("walkthrough.resetConfirm"))) return;
    try {
      await api.walkthroughClearProgress(gameId);
      setData({ ...data, checkedItems: [] });
    } catch (err: unknown) {
      pushToast("error", String(err));
    }
  };

  const currentRoutes: WalkthroughRoute[] = (() => {
    if (!data) return [];
    if (langMode === "google") {
      const gKey = `google_${targetLang}`;
      if (data.translations[gKey]) return data.translations[gKey];
    } else if (langMode === "ai") {
      const aiKey = `ai_${targetLang}`;
      if (data.translations[aiKey]) return data.translations[aiKey];
    } else if (langMode === "manual") {
      if (data.translations[`manual_${targetLang}`])
        return data.translations[`manual_${targetLang}`]!;
    }
    return data.routes;
  })();

  const glossaryCount = data ? Object.keys(data.characterGlossary).length : 0;

  const displayedRoutes =
    selectedRouteId === "all"
      ? currentRoutes
      : currentRoutes.filter((r) => r.id === selectedRouteId);

  const allChoiceIds: string[] = [];
  for (const r of currentRoutes) {
    for (const item of r.items) {
      if (item.kind === "choice") {
        allChoiceIds.push(item.id);
      }
    }
  }
  const totalChoices = allChoiceIds.length;
  const completedChoices = data
    ? data.checkedItems.filter((id) => allChoiceIds.includes(id)).length
    : 0;

  const renderGuideEntry = (entry: WalkthroughIndexEntry, actionLabel: string) => {
    const badge = getPlatformBadge(entry.url);
    return (
      <div key={entry.url} className="wt__result-row">
        <div className="wt__result-main">
          <div className="wt__result-title-row">
            <span
              className={
                badge.isConsole
                  ? "wt__platform-badge wt__platform-badge--console"
                  : "wt__platform-badge"
              }
            >
              {badge.label}
            </span>
            <span className="wt__result-title">{entry.title}</span>
          </div>
          <div className="wt__result-slug">{formatUrlSlug(entry.url)}</div>
        </div>
        <Button
          variant="primary"
          onClick={() => void handleFetch(entry.url)}
          disabled={fetching}
        >
          {fetching ? t("walkthrough.fetching") : actionLabel}
        </Button>
      </div>
    );
  };

  const renderSearchSection = (inSwitchMode = false) => (
    <div
      className={
        inSwitchMode ? "wt__search-panel wt__search-panel--switch" : "wt__search-panel"
      }
    >
      {inSwitchMode && (
        <div className="wt__switch-head">
          <span className="wt__switch-title">{t("walkthrough.searchOtherGuide")}</span>
          <Button
            size="icon"
            variant="ghost"
            onClick={() => setShowSwitchSearch(false)}
            aria-label={t("common.close")}
          >
            <Icon name="close" size={12} />
          </Button>
        </div>
      )}

      <form
        onSubmit={(e) => {
          e.preventDefault();
          void handleSearch(searchQuery);
        }}
        className="wt__form-row"
      >
        <div className="wt__search-field">
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder={t("walkthrough.searchPlaceholder")}
            aria-label={t("walkthrough.searchLabel")}
            className="wt__search-input"
          />
          <div className="wt__search-icon">
            <Icon name="search" size={14} />
          </div>
        </div>
        <Button
          type="submit"
          variant="secondary"
          disabled={isSearching || !searchQuery.trim()}
        >
          {isSearching ? t("walkthrough.searching") : t("walkthrough.searchBtn")}
        </Button>
      </form>

      {searchResults !== null ? (
        searchResults.length === 0 ? (
          <div className="wt__no-results">{t("walkthrough.noResults")}</div>
        ) : (
          <div className="wt__results">
            <span className="wt__results-label">
              {t("walkthrough.searchResults", { count: String(searchResults.length) })}
            </span>
            <div className="wt__results-list">
              {searchResults.map((entry) =>
                renderGuideEntry(entry, t("walkthrough.select")),
              )}
            </div>
          </div>
        )
      ) : null}

      {!searchResults && candidates.length > 0 && (
        <div className="wt__results">
          <div className="wt__results-head">
            <span className="wt__results-label wt__results-label--accent">
              {t("walkthrough.candidatesFound", { count: String(candidates.length) })}
            </span>
            <span className="wt__results-source">{t("walkthrough.matchSource")}</span>
          </div>
          <div className="wt__results-list">
            {candidates.map((cand) => renderGuideEntry(cand, t("walkthrough.fetch")))}
          </div>
        </div>
      )}

      <div className="wt__manual-url">
        {!showInput ? (
          <div className="wt__manual-url-row">
            <Button variant="ghost" onClick={() => setShowInput(true)}>
              <Icon name="plus" size={12} />
              {t("walkthrough.orManualUrl")}
            </Button>
            <span className="wt__tip">{t("walkthrough.autoSearchTip")}</span>
          </div>
        ) : (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const trimmed = customUrl.trim();
              if (!trimmed) {
                pushToast("error", t("walkthrough.urlRequired"));
                return;
              }
              void handleFetch(trimmed);
            }}
            className="wt__form-row"
          >
            <input
              type="url"
              value={customUrl}
              onChange={(e) => setCustomUrl(e.target.value)}
              placeholder={t("walkthrough.customUrlPlaceholder")}
              aria-label={t("walkthrough.customUrlLabel")}
              className="wt__url-input"
              required
            />
            <Button
              type="submit"
              variant="primary"
              disabled={fetching || !customUrl.trim()}
            >
              {fetching ? t("walkthrough.fetching") : t("walkthrough.fetch")}
            </Button>
            <Button type="button" variant="ghost" onClick={() => setShowInput(false)}>
              {t("common.cancel")}
            </Button>
          </form>
        )}
      </div>
    </div>
  );

  return (
    <div ref={containerRef}>
      <Card>
      <CardHeader
        title={t("walkthrough.title")}
        aside={
          data ? (
            <div className="wt__header-actions">
              <span className="wt__progress">
                {t("walkthrough.progress", {
                  checked: String(completedChoices),
                  total: String(totalChoices),
                })}
              </span>
              <Button
                size="icon"
                variant={showSwitchSearch ? "secondary" : "ghost"}
                disabled={editing || savingEdits}
                onClick={() => setShowSwitchSearch((prev) => !prev)}
                title={t("walkthrough.switchGuide")}
                aria-label={t("walkthrough.switchGuide")}
              >
                <Icon name="search" size={14} />
              </Button>
              <Button
                size="icon"
                variant="ghost"
                onClick={() => void handleFetch(data.sourceUrl)}
                disabled={fetching || editing || savingEdits}
                title={t("walkthrough.reload")}
                aria-label={t("walkthrough.reload")}
              >
                <Icon name="sync" size={14} />
              </Button>
            </div>
          ) : null
        }
      />

      <p className="wt__intro">{t("walkthrough.intro")}</p>

      {loading ? (
        <div className="wt__loading" role="status">
          {t("walkthrough.fetching")}
        </div>
      ) : !data ? (
        <div className="wt__empty">
          <p className="wt__empty-text">{t("walkthrough.empty")}</p>

          {searchingCandidate && (
            <div className="wt__searching" role="status">
              <Icon name="search" size={13} />
              <span>{t("walkthrough.searchingDirectory")}</span>
            </div>
          )}

          {renderSearchSection(false)}
        </div>
      ) : (
        <div className="wt__content">
          {showSwitchSearch && renderSearchSection(true)}

          <div className="wt__toolbar">
            <div className="wt__lang-group">
              <button
                type="button"
                onClick={() => setLangMode("original")}
                disabled={editing}
                aria-pressed={langMode === "original"}
                className={
                  langMode === "original"
                    ? "wt__lang-btn wt__lang-btn--active"
                    : "wt__lang-btn"
                }
              >
                {t("walkthrough.langOriginal")}
              </button>
              <button
                type="button"
                onClick={() => {
                  const key = `google_${targetLang}`;
                  if (data.translations[key]) {
                    setLangMode("google");
                  } else {
                    void handleTranslate("google");
                  }
                }}
                disabled={translating || editing}
                aria-pressed={langMode === "google"}
                className={
                  langMode === "google"
                    ? "wt__lang-btn wt__lang-btn--active"
                    : "wt__lang-btn"
                }
              >
                {t("walkthrough.langGoogle")}
              </button>
              <button
                type="button"
                onClick={() => {
                  const key = `ai_${targetLang}`;
                  if (data.translations[key]) {
                    setLangMode("ai");
                  } else {
                    void handleTranslate("ai");
                  }
                }}
                disabled={translating || editing}
                aria-pressed={langMode === "ai"}
                className={
                  langMode === "ai" ? "wt__lang-btn wt__lang-btn--active" : "wt__lang-btn"
                }
              >
                <Icon name="spark" size={12} />
                {t("walkthrough.langAi")}
              </button>
              {data.translations[`manual_${targetLang}`] ? (
                <Button
                  variant={langMode === "manual" ? "primary" : "ghost"}
                  disabled={editing}
                  onClick={() => setLangMode("manual")}
                  aria-pressed={langMode === "manual"}
                >
                  {t("walkthrough.langManual")}
                </Button>
              ) : null}
            </div>

            <div className="walkthrough__translation-actions">
              {langMode === "google" ? (
                <Button
                  variant="secondary"
                  disabled={translating || fetching || editing}
                  onClick={() => void handleTranslate("google")}
                >
                  {t("walkthrough.refreshGoogle")}
                </Button>
              ) : null}
              {langMode === "ai" ? (
                <Button
                  variant="secondary"
                  disabled={translating || fetching || editing}
                  onClick={() => void handleTranslate("ai")}
                >
                  {t("walkthrough.refreshAi")}
                </Button>
              ) : null}
              <Button
                disabled={translating || fetching || editing}
                onClick={() => {
                  setEditError(null);
                  setEditing(true);
                }}
              >
                {t("walkthrough.editTranslation")}
              </Button>
              {glossaryCount > 0 ? (
                <span
                  className="wt__glossary"
                  title={Object.entries(data.characterGlossary)
                    .map(([k, v]) => `${k} -> ${v}`)
                    .join(", ")}
                >
                  {t("walkthrough.glossaryActive", { count: String(glossaryCount) })}
                </span>
              ) : null}

              {translating ? (
                <span role="status" className="wt__translating">
                  {t("walkthrough.translating")}
                </span>
              ) : null}
            </div>
          </div>

          {editing ? (
            <WalkthroughTranslationEditor
              original={data.routes}
              initial={currentRoutes}
              saving={savingEdits}
              error={editError}
              onSave={(texts) => void handleSaveEdits(texts)}
              onCancel={() => setEditing(false)}
            />
          ) : (
            <>
              {currentRoutes.length > 1 ? (
                <div className="wt__route-tabs">
                  <Button
                    variant={selectedRouteId === "all" ? "primary" : "ghost"}
                    onClick={() => setSelectedRouteId("all")}
                  >
                    {t("walkthrough.allRoutes")}
                  </Button>
                  {currentRoutes.map((r) => (
                    <Button
                      key={r.id}
                      variant={selectedRouteId === r.id ? "primary" : "ghost"}
                      onClick={() => setSelectedRouteId(r.id)}
                    >
                      {r.title}
                    </Button>
                  ))}
                </div>
              ) : null}

              <div className="wt__routes">
                {displayedRoutes.map((route) => (
                  <div key={route.id} className="wt__route">
                    <div className="wt__route-head">
                      <span className="wt__route-title">{route.title}</span>
                      <span className="wt__route-count">
                        {route.items.filter((i) => i.kind === "choice").length}{" "}
                        {t("walkthrough.kind.choice")}
                      </span>
                    </div>

                    <div className="wt__items">
                      {route.items.map((item) => (
                        <WalkthroughItemRow
                          key={item.id}
                          item={item}
                          isChecked={data.checkedItems.includes(item.id)}
                          onToggle={() => void handleToggle(item.id)}
                          t={t}
                        />
                      ))}
                    </div>
                  </div>
                ))}
              </div>
            </>
          )}

          <div className="wt__footer">
            <a
              href={data.sourceUrl}
              target="_blank"
              rel="noopener noreferrer"
              onClick={(e) => {
                e.preventDefault();
                void api.openExternal(data.sourceUrl);
              }}
              className="wt__source-link"
            >
              {t("walkthrough.source", { title: data.title })}
            </a>

            {completedChoices > 0 ? (
              <Button
                variant="ghost"
                disabled={editing}
                onClick={() => void handleClearProgress()}
              >
                {t("walkthrough.resetProgress")}
              </Button>
            ) : null}
          </div>
        </div>
      )}
    </Card>
    </div>
  );
}

function WalkthroughItemRow({
  item,
  isChecked,
  onToggle,
  t,
}: {
  item: WalkthroughItem;
  isChecked: boolean;
  onToggle: () => void;
  t: (k: string) => string;
}) {
  if (item.kind === "choice") {
    return (
      <label className={isChecked ? "wt__choice wt__choice--checked" : "wt__choice"}>
        <input
          type="checkbox"
          checked={isChecked}
          onChange={onToggle}
          className="wt__choice-box"
        />
        <span className="wt__choice-text">{item.text}</span>
      </label>
    );
  }

  if (item.kind === "save") {
    return (
      <div className="wt__marker">
        <span className="wt__marker-badge wt__marker-badge--save">
          {t("walkthrough.kind.save")}
        </span>
        <span className="wt__marker-text">{item.text}</span>
      </div>
    );
  }

  if (item.kind === "ending") {
    return (
      <div className="wt__marker">
        <span className="wt__marker-badge wt__marker-badge--ending">
          {t("walkthrough.kind.ending")}
        </span>
        <span className="wt__marker-text">{item.text}</span>
      </div>
    );
  }

  if (item.kind === "date") {
    return <div className="wt__date">{item.text}</div>;
  }

  if (item.kind === "action") {
    return <div className="wt__action">↳ {item.text}</div>;
  }

  return <div className="wt__note">{item.text}</div>;
}
