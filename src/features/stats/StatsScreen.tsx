import { useEffect, useMemo, useState } from "react";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { AllTimeWrapped } from "@/features/stats/AllTimeWrapped";
import { OnThisDay } from "@/features/stats/OnThisDay";
import { StatsCharts } from "@/features/stats/StatsCharts";
import { TastePanel } from "@/features/stats/TastePanel";
import { AchievementStatsCard } from "@/features/achievements/AchievementStatsCard";
import { TimeStats } from "@/features/stats/TimeStats";
import { YearReview } from "@/features/stats/YearReview";
import { Card, CardHeader } from "@/components/Card";
import { EmptyState } from "@/components/EmptyState";
import {
  AnimatedTabPanel,
  SlidingTabList,
  useDirectionalKey,
} from "@/components/TabMotion";
import { api } from "@/lib/ipc/client";
import { statusOrder } from "@/lib/library";
import { currentStreak, longestStreak } from "@/lib/streak";
import { MS_PER_DAY, MS_PER_MINUTE, dayIndex, formatDurationLong } from "@/lib/time";
import type { StatusBreakdown } from "@/lib/ipc/types";

/** 53 weeks x 7 days, the standard contribution-graph span. */
const WEEKS = 53;

const STATS_TABS = [
  ["overview", "stats.tabOverview"],
  ["activity", "stats.tabActivity"],
  ["recap", "stats.tabRecap"],
  ["taste", "stats.tabTaste"],
] as const;

type StatsTab = (typeof STATS_TABS)[number][0];

const RECAP_MODES = [
  ["yearly", "stats.recapYearly"],
  ["allTime", "stats.recapAllTime"],
] as const;

type RecapMode = (typeof RECAP_MODES)[number][0];

interface DayCell {
  day: number;
  ms: number;
}

/** Editorial stats view built from backend session aggregates (empty library shows an empty state). */
export function StatsScreen() {
  const { t, locale } = useI18n();
  const cards = useAppStore((state) => state.cards);
  const loaded = useAppStore((state) => state.libraryLoaded);

  const [tab, setTab] = useState<StatsTab>("overview");
  const [recapMode, setRecapMode] = useState<RecapMode>("yearly");
  const tabDir = useDirectionalKey(
    tab,
    STATS_TABS.map(([v]) => v),
  );
  const recapDir = useDirectionalKey(
    recapMode,
    RECAP_MODES.map(([v]) => v),
  );
  const [breakdown, setBreakdown] = useState<StatusBreakdown | null>(null);
  const [byDay, setByDay] = useState<DayCell[]>([]);
  const [finishedDays, setFinishedDays] = useState<Set<number>>(new Set());
  const [startedDays, setStartedDays] = useState<Set<number>>(new Set());
  const [dayMarkersLoaded, setDayMarkersLoaded] = useState(false);
  const [failed, setFailed] = useState(false);
  // Capture once using local calendar day indexes to match backend `playtime_by_day` buckets.
  const [todayIndex] = useState(() =>
    dayIndex(Date.now() - new Date().getTimezoneOffset() * 60_000),
  );

  useEffect(() => {
    let cancelled = false;
    void Promise.all([api.statusBreakdown(), api.playtimeByDay()])
      .then(([statusRows, days]) => {
        if (cancelled) return;
        setBreakdown(statusRows);
        setByDay(days.map(([day, ms]) => ({ day, ms })));
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (tab !== "activity" || dayMarkersLoaded) return undefined;
    let cancelled = false;
    void Promise.all([api.finishedByDay(), api.startedByDay()])
      .then(([finished, started]) => {
        if (cancelled) return;
        setFinishedDays(new Set(finished.map(([day]) => day)));
        setStartedDays(new Set(started.map(([day]) => day)));
        setDayMarkersLoaded(true);
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [tab, dayMarkersLoaded]);

  const heatmapDateFormatter = useMemo(
    () =>
      new Intl.DateTimeFormat(locale === "id" ? "id-ID" : "en-GB", {
        // A day index encodes a calendar date as-if-UTC; rendering in UTC
        // shows that exact date in every timezone.
        timeZone: "UTC",
      }),
    [locale],
  );

  const totalMs = useMemo(
    () => cards.reduce((sum, card) => sum + card.total_ms, 0),
    [cards],
  );
  const trackedGames = useMemo(
    () => cards.filter((card) => card.total_ms > 0).length,
    [cards],
  );
  const awayMs = useMemo(
    () => cards.reduce((sum, card) => sum + card.afk_ms + card.unfocused_ms, 0),
    [cards],
  );
  const top = useMemo(
    () =>
      [...cards]
        .filter((card) => card.total_ms > 0)
        .sort((a, b) => b.total_ms - a.total_ms)
        .slice(0, 8),
    [cards],
  );

  const heatmap = useMemo(() => {
    if (byDay.length === 0 && finishedDays.size === 0 && startedDays.size === 0)
      return null;
    const byIndex = new Map(byDay.map((entry) => [entry.day, entry.ms]));
    const today = todayIndex;
    const first = today - WEEKS * 7 + 1;
    const cells: DayCell[] = [];
    for (let day = first; day <= today; day += 1) {
      cells.push({ day, ms: byIndex.get(day) ?? 0 });
    }
    const max = Math.max(1, ...cells.map((cell) => cell.ms));
    return { cells, max };
  }, [byDay, todayIndex, finishedDays, startedDays]);

  // Streaks run over the whole recorded history, not the 53-week window: a
  // long streak from last year is still the longest streak.
  const streak = useMemo(() => {
    const dayTuples = byDay.map(({ day, ms }) => [day, ms] as [number, number]);
    return {
      current: currentStreak(dayTuples, todayIndex),
      longest: longestStreak(dayTuples),
    };
  }, [byDay, todayIndex]);

  if (!loaded) {
    return (
      <div aria-busy="true" aria-label={t("stats.loading")}>
        <div
          className="skeleton"
          style={{ height: 72, width: "40%", marginBottom: 24 }}
        />
        <div className="skeleton" style={{ height: 160 }} />
      </div>
    );
  }

  if (failed) {
    return <EmptyState title={t("stats.errorTitle")} body={t("common.error")} />;
  }

  if (totalMs === 0) {
    // An anniversary is not a statistic: a reader who wrote checkpoints but
    // recorded no time still has memories worth resurfacing, so the card sits
    // above the empty state rather than behind it.
    return (
      <>
        <OnThisDay />
        <EmptyState title={t("stats.emptyTitle")} body={t("stats.emptyBody")} />
      </>
    );
  }

  const maxTop = top[0]?.total_ms ?? 1;
  const breakdownTotal = breakdown
    ? breakdown.playing +
      breakdown.wishlist +
      breakdown.completed +
      breakdown.on_hold +
      breakdown.dropped
    : 0;

  const countFor = (status: string): number => {
    if (!breakdown) return 0;
    switch (status) {
      case "playing":
        return breakdown.playing;
      case "wishlist":
        return breakdown.wishlist;
      case "completed":
        return breakdown.completed;
      case "on_hold":
        return breakdown.on_hold;
      default:
        return breakdown.dropped;
    }
  };

  const level = (ms: number, max: number): number => {
    if (ms <= 0) return 0;
    return Math.min(4, Math.max(1, Math.ceil((ms / max) * 4)));
  };

  return (
    <div className="stats-page">
      <header className="page-head">
        <h1 className="page-title">{t("stats.title")}</h1>
      </header>

      <SlidingTabList activeKey={tab} label={t("stats.tabs")}>
        {STATS_TABS.map(([value, labelKey]) => (
          <button
            key={value}
            type="button"
            role="tab"
            aria-selected={tab === value}
            className="tabs__tab"
            onClick={() => setTab(value)}
          >
            {t(labelKey)}
          </button>
        ))}
      </SlidingTabList>

      <AnimatedTabPanel activeKey={tab} direction={tabDir}>
      {tab === "overview" ? (
        <>
          <OnThisDay />
          {/* The total and the status split are one thought ("how much, and of
              what"), so they share one card like every other block on this page.
              Previously they sat as bare text on the backdrop while the sections
              under them were cards, which read as a different page. */}
          <Card>
            <CardHeader title={t("stats.overview")} />
            <div className="stats__lede">
              <div>
                <p className="caption">{t("stats.totalTime")}</p>
                <p className="stats__number">
                  {locale === "id"
                    ? formatDurationLong(totalMs, locale)
                    : `${Math.floor(totalMs / 3_600_000)}`}
                </p>
                {locale === "en" ? (
                  <p className="stats__unit">
                    {t("stats.unitHours")}
                    {totalMs % 3_600_000 > 0
                      ? ` · ${Math.floor((totalMs % 3_600_000) / MS_PER_MINUTE)} ${t("stats.unitMin")}`
                      : ""}
                  </p>
                ) : null}
                <p className="body" style={{ marginTop: "var(--space-3)" }}>
                  {t("stats.gamesTracked")}: <span className="tnum">{trackedGames}</span>
                </p>
                {awayMs > 0 ? (
                  <p className="caption" style={{ marginTop: "var(--space-1)" }}>
                    {t("stats.awayTime")}:{" "}
                    <span className="tnum">{formatDurationLong(awayMs, locale)}</span>
                  </p>
                ) : null}
              </div>

              <div className="stats__rows">
                <p className="caption" style={{ marginBottom: 4 }}>
                  {t("stats.byStatus")}
                </p>
                {statusOrder.map((status) => {
                  const count = countFor(status);
                  const ratio = breakdownTotal > 0 ? count / breakdownTotal : 0;
                  return (
                    <div className="stats__row" key={status}>
                      <span>{t(`status.${status}`)}</span>
                      <span className="stats__bar">
                        <span
                          className="stats__bar-fill"
                          style={{
                            width: `${Math.round(ratio * 100)}%`,
                            display: "block",
                          }}
                        />
                      </span>
                      <span className="tnum caption">{count}</span>
                    </div>
                  );
                })}
              </div>
            </div>
          </Card>

          <StatsCharts
            cards={cards}
            breakdown={breakdown}
            byDay={byDay}
            todayIndex={todayIndex}
          />

          <Card>
            <CardHeader title={t("stats.topGames")} />
            <div className="stats__rows">
              {top.map((card) => (
                <div className="stats__row" key={card.game.meta.id}>
                  <span className="stats__game-title" title={card.game.title}>
                    {card.game.title}
                  </span>
                  <span className="stats__bar">
                    <span
                      className="stats__bar-fill"
                      style={{
                        width: `${Math.round((card.total_ms / maxTop) * 100)}%`,
                        display: "block",
                      }}
                    />
                  </span>
                  <span className="tnum caption">
                    {formatDurationLong(card.total_ms, locale)}
                  </span>
                </div>
              ))}
            </div>
          </Card>
          <AchievementStatsCard />
        </>
      ) : null}

      {tab === "activity" ? (
        <>
          <Card>
            <CardHeader
              title={t("stats.heatmap")}
              aside={
                <span className="heatmap__streaks caption tnum">
                  <span>{t("stats.streakCurrent", { days: streak.current })}</span>
                  <span>{t("stats.streakLongest", { days: streak.longest })}</span>
                </span>
              }
            />
            {heatmap ? (
              <div className="heatmap" role="img" aria-label={t("stats.heatmap")}>
                {heatmap.cells.map((cell) => {
                  const finished = finishedDays.has(cell.day);
                  const started = startedDays.has(cell.day);
                  const day = heatmapDateFormatter.format(
                    new Date(cell.day * MS_PER_DAY),
                  );
                  return (
                    <span
                      key={cell.day}
                      className="heatmap__cell"
                      data-level={level(cell.ms, heatmap.max)}
                      data-finished={finished ? "true" : "false"}
                      data-started={started ? "true" : "false"}
                      title={`${day}: ${formatDurationLong(cell.ms, locale)}${
                        started ? ` · ${t("stats.heatmapStarted")}` : ""
                      }${finished ? ` · ${t("stats.heatmapFinished")}` : ""}`}
                    >
                      {started || finished ? (
                        <span className="heatmap__marks" aria-hidden="true">
                          {started ? <DayMarker kind="started" /> : null}
                          {finished ? <DayMarker kind="finished" /> : null}
                        </span>
                      ) : null}
                    </span>
                  );
                })}
              </div>
            ) : (
              <p className="body">{t("stats.emptyBody")}</p>
            )}
            {heatmap ? (
              <div className="heatmap__footer caption">
                <span className="heatmap__scale" aria-hidden="true">
                  {t("stats.heatmapLegend")}
                  <span className="heatmap__swatches">
                    {[0, 1, 2, 3, 4].map((value) => (
                      <span key={value} className="heatmap__swatch" data-level={value} />
                    ))}
                  </span>
                  {t("stats.heatmapLegendMore")}
                </span>
                <span className="heatmap__legend">
                  <span>
                    <DayMarker kind="started" /> {t("stats.heatmapLegendStarted")}
                  </span>
                  <span>
                    <DayMarker kind="finished" /> {t("stats.heatmapLegendFinished")}
                  </span>
                </span>
              </div>
            ) : null}
          </Card>
          <TimeStats />
        </>
      ) : null}

      {tab === "recap" ? (
        <>
          <div className="stats__recap-bar">
            <SlidingTabList
              activeKey={recapMode}
              label={t("stats.recapMode")}
              className="time__tabs stats__recap-tabs"
            >
              {RECAP_MODES.map(([mode, labelKey]) => (
                <button
                  key={mode}
                  type="button"
                  role="tab"
                  aria-selected={recapMode === mode}
                  className="time__tab"
                  data-active={recapMode === mode ? "true" : "false"}
                  onClick={() => setRecapMode(mode)}
                >
                  {t(labelKey)}
                </button>
              ))}
            </SlidingTabList>
          </div>
          <AnimatedTabPanel activeKey={recapMode} direction={recapDir}>
            {recapMode === "yearly" ? <YearReview byDay={byDay} /> : <AllTimeWrapped />}
          </AnimatedTabPanel>
        </>
      ) : null}

      {tab === "taste" ? <TastePanel /> : null}
      </AnimatedTabPanel>
    </div>
  );
}

function DayMarker({ kind }: { kind: "started" | "finished" }) {
  return (
    <svg
      className={`heatmap__marker heatmap__marker--${kind}`}
      viewBox="0 0 6 6"
      width="6"
      height="6"
      aria-hidden="true"
    >
      <circle cx="3" cy="3" r="1.75" />
    </svg>
  );
}
