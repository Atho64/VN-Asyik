import { useMemo, useState } from "react";

import { useI18n } from "@/app/useI18n";
import { Card, CardHeader } from "@/components/Card";
import type { GameCard, StatusBreakdown } from "@/lib/ipc/types";
import { statusOrder } from "@/lib/library";
import { MS_PER_DAY, formatDuration, formatDurationLong } from "@/lib/time";

export interface DayBucket {
  day: number;
  ms: number;
}

export interface DonutSlice {
  id: string;
  label: string;
  value: number;
  displayValue: string;
  color: string;
}

export interface MonthlyPoint {
  key: string;
  label: string;
  ms: number;
}

export interface WeekdayPoint {
  weekday: number;
  label: string;
  ms: number;
}

export interface RatingBucket {
  score: number;
  count: number;
}

const STATUS_COLORS: Record<string, string> = {
  playing: "#34d399",
  completed: "var(--accent)",
  wishlist: "#7aa2f7",
  on_hold: "var(--warning)",
  dropped: "var(--danger)",
};

const PLAYTIME_PALETTE = [
  "var(--accent)",
  "#7aa2f7",
  "#bb9af7",
  "var(--warning)",
  "var(--success)",
  "var(--text-faint)",
];

const WEEKDAY_LABELS_ID = ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"];
const WEEKDAY_LABELS_EN = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/** Aggregate the last 12 calendar months of reading time from UTC-encoded local day indexes. */
export function buildMonthlySeries(
  byDay: DayBucket[],
  todayIndex: number,
  locale: "en" | "id",
): MonthlyPoint[] {
  const anchor = new Date(todayIndex * MS_PER_DAY);
  const anchorYear = anchor.getUTCFullYear();
  const anchorMonth = anchor.getUTCMonth();

  const totals = new Map<string, number>();
  for (const entry of byDay) {
    if (entry.ms <= 0) continue;
    const date = new Date(entry.day * MS_PER_DAY);
    const key = `${date.getUTCFullYear()}-${String(date.getUTCMonth() + 1).padStart(2, "0")}`;
    totals.set(key, (totals.get(key) ?? 0) + entry.ms);
  }

  const formatter = new Intl.DateTimeFormat(locale === "id" ? "id-ID" : "en-US", {
    month: "short",
    timeZone: "UTC",
  });

  const points: MonthlyPoint[] = [];
  for (let offset = 11; offset >= 0; offset -= 1) {
    const date = new Date(Date.UTC(anchorYear, anchorMonth - offset, 1));
    const key = `${date.getUTCFullYear()}-${String(date.getUTCMonth() + 1).padStart(2, "0")}`;
    points.push({
      key,
      label: formatter.format(date),
      ms: totals.get(key) ?? 0,
    });
  }
  return points;
}

/** Aggregate total reading time by day of week (Monday = 0 .. Sunday = 6). */
export function buildWeekdaySeries(
  byDay: DayBucket[],
  locale: "en" | "id",
): WeekdayPoint[] {
  const labels = locale === "id" ? WEEKDAY_LABELS_ID : WEEKDAY_LABELS_EN;
  const totals = [0, 0, 0, 0, 0, 0, 0];
  for (const entry of byDay) {
    if (entry.ms <= 0) continue;
    const utcDay = new Date(entry.day * MS_PER_DAY).getUTCDay();
    const mondayIndex = (utcDay + 6) % 7;
    totals[mondayIndex] = (totals[mondayIndex] ?? 0) + entry.ms;
  }
  return totals.map((ms, weekday) => ({
    weekday,
    label: labels[weekday] ?? "",
    ms,
  }));
}

/** Group rated games (decivotes 10..100) into integer score buckets 1..10. */
export function buildRatingBuckets(cards: GameCard[]): {
  buckets: RatingBucket[];
  ratedCount: number;
  average: number | null;
} {
  const counts = Array.from({ length: 10 }, () => 0);
  let sum = 0;
  let ratedCount = 0;
  for (const card of cards) {
    if (card.game.rating === null) continue;
    const score = Math.min(10, Math.max(1, Math.round(card.game.rating / 10)));
    counts[score - 1] = (counts[score - 1] ?? 0) + 1;
    sum += card.game.rating / 10;
    ratedCount += 1;
  }
  return {
    buckets: counts.map((count, index) => ({ score: index + 1, count })),
    ratedCount,
    average: ratedCount > 0 ? sum / ratedCount : null,
  };
}

/** Build top-5 playtime slices plus a grouped "Other" slice when more games exist. */
export function buildPlaytimeSlices(
  cards: GameCard[],
  locale: "en" | "id",
  otherLabel: (count: number) => string,
): DonutSlice[] {
  const ranked = [...cards]
    .filter((card) => card.total_ms > 0)
    .sort((a, b) => b.total_ms - a.total_ms);

  const slices: DonutSlice[] = ranked.slice(0, 5).map((card, index) => ({
    id: card.game.meta.id,
    label: card.game.title,
    value: card.total_ms,
    displayValue: formatDuration(card.total_ms, locale),
    color: PLAYTIME_PALETTE[index] ?? "var(--accent)",
  }));

  if (ranked.length > 5) {
    const rest = ranked.slice(5);
    const restMs = rest.reduce((sum, card) => sum + card.total_ms, 0);
    if (restMs > 0) {
      slices.push({
        id: "__other__",
        label: otherLabel(rest.length),
        value: restMs,
        displayValue: formatDuration(restMs, locale),
        color: PLAYTIME_PALETTE[5] ?? "var(--text-faint)",
      });
    }
  }
  return slices;
}

/** Interactive SVG donut chart with center readout and clickable/focusable legend. */
function DonutChart({
  slices,
  centerLabel,
  centerValue,
  ariaLabel,
}: {
  slices: DonutSlice[];
  centerLabel: string;
  centerValue: string;
  ariaLabel: string;
}) {
  const [activeId, setActiveId] = useState<string | null>(null);
  const total = slices.reduce((sum, slice) => sum + slice.value, 0);
  const radius = 56;
  const circumference = 2 * Math.PI * radius;

  const segments = useMemo(() => {
    if (total <= 0) return [];
    let offset = 0;
    return slices.map((slice) => {
      const fraction = slice.value / total;
      const length = fraction * circumference;
      const currentOffset = offset;
      offset += length;
      return {
        ...slice,
        fraction,
        percent: Math.round(fraction * 100),
        dashArray: `${Math.max(0, length - 1.5)} ${circumference}`,
        dashOffset: -currentOffset,
      };
    });
  }, [slices, total, circumference]);

  const active = segments.find((segment) => segment.id === activeId) ?? null;

  return (
    <div className="donut">
      <div className="donut__ring" role="img" aria-label={ariaLabel}>
        <svg viewBox="0 0 140 140" className="donut__svg" aria-hidden="true">
          <circle
            className="donut__track"
            cx="70"
            cy="70"
            r={radius}
            fill="none"
            strokeWidth="13"
          />
          {segments.map((segment) => {
            const isDimmed = active !== null && active.id !== segment.id;
            return (
              <circle
                key={segment.id}
                className="donut__slice"
                cx="70"
                cy="70"
                r={radius}
                fill="none"
                stroke={segment.color}
                strokeWidth={active?.id === segment.id ? 16 : 13}
                strokeDasharray={segment.dashArray}
                strokeDashoffset={segment.dashOffset}
                transform="rotate(-90 70 70)"
                opacity={isDimmed ? 0.35 : 1}
                onMouseEnter={() => setActiveId(segment.id)}
                onMouseLeave={() => setActiveId(null)}
              />
            );
          })}
        </svg>
        <div className="donut__center" aria-live="polite">
          <span className="donut__value tnum">
            {active ? `${active.percent}%` : centerValue}
          </span>
          <span className="donut__label" title={active ? active.label : centerLabel}>
            {active ? active.displayValue : centerLabel}
          </span>
        </div>
      </div>

      <ul className="donut__legend">
        {segments.map((segment) => {
          const isActive = active?.id === segment.id;
          return (
            <li key={segment.id}>
              <button
                type="button"
                className="donut__legend-item"
                data-active={isActive ? "true" : "false"}
                onMouseEnter={() => setActiveId(segment.id)}
                onMouseLeave={() => setActiveId(null)}
                onFocus={() => setActiveId(segment.id)}
                onBlur={() => setActiveId(null)}
              >
                <span
                  className="donut__swatch"
                  style={{ background: segment.color }}
                  aria-hidden="true"
                />
                <span className="donut__legend-label" title={segment.label}>
                  {segment.label}
                </span>
                <span className="donut__legend-val tnum">{segment.displayValue}</span>
                <span className="donut__legend-pct tnum">{segment.percent}%</span>
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** Vertical column + trend chart for the last 12 calendar months with fixed, crisp proportions. */
function MonthlyTrendCard({
  points,
  locale,
}: {
  points: MonthlyPoint[];
  locale: "en" | "id";
}) {
  const { t } = useI18n();
  const [activeKey, setActiveKey] = useState<string | null>(null);
  const maxMs = Math.max(...points.map((point) => point.ms), 0);
  const active = points.find((point) => point.key === activeKey) ?? null;

  // Build normalized SVG polyline coordinates (0..1000 x 0..100) for the trend overlay.
  const linePoints = points
    .map((point, index) => {
      const cx = ((index + 0.5) / Math.max(points.length, 1)) * 1000;
      const ratio = maxMs > 0 ? point.ms / maxMs : 0;
      const cy = 100 - ratio * 92;
      return `${cx.toFixed(1)},${cy.toFixed(1)}`;
    })
    .join(" ");

  return (
    <Card className="stats-chart--wide">
      <CardHeader
        title={t("stats.chartMonthlyTrend")}
        aside={
          active ? (
            <span className="caption tnum stats-chart__readout">
              {active.label} · {formatDurationLong(active.ms, locale)}
            </span>
          ) : null
        }
      />
      {maxMs <= 0 ? (
        <p className="caption">{t("stats.chartNoActivity")}</p>
      ) : (
        <div
          className="monthly-chart"
          role="img"
          aria-label={t("stats.chartMonthlyTrend")}
        >
          <div className="monthly-chart__plot">
            <svg
              viewBox="0 0 1000 100"
              preserveAspectRatio="none"
              className="monthly-chart__overlay"
              aria-hidden="true"
            >
              {[25, 50, 75].map((y) => (
                <line
                  key={y}
                  className="bar-chart__grid"
                  x1="0"
                  x2="1000"
                  y1={y}
                  y2={y}
                  vectorEffect="non-scaling-stroke"
                />
              ))}
              <polyline
                className="bar-chart__trend"
                points={linePoints}
                fill="none"
                vectorEffect="non-scaling-stroke"
              />
            </svg>
            <div className="monthly-chart__cols">
              {points.map((point) => {
                const pct = maxMs > 0 ? Math.round((point.ms / maxMs) * 100) : 0;
                const isActive = active?.key === point.key;
                return (
                  <button
                    key={point.key}
                    type="button"
                    className="monthly-chart__col"
                    data-active={isActive ? "true" : "false"}
                    title={`${point.label}: ${formatDurationLong(point.ms, locale)}`}
                    onMouseEnter={() => setActiveKey(point.key)}
                    onMouseLeave={() => setActiveKey(null)}
                    onFocus={() => setActiveKey(point.key)}
                    onBlur={() => setActiveKey(null)}
                  >
                    <span className="monthly-chart__bar-wrap">
                      <span
                        className="monthly-chart__bar"
                        data-empty={point.ms === 0 ? "true" : "false"}
                        style={{ height: `${point.ms > 0 ? Math.max(6, pct) : 2}%` }}
                      />
                    </span>
                    <span className="monthly-chart__label">{point.label}</span>
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      )}
    </Card>
  );
}

/** Vertical column chart showing reading activity across days of the week. */
function WeekdayCard({
  points,
  locale,
}: {
  points: WeekdayPoint[];
  locale: "en" | "id";
}) {
  const { t } = useI18n();
  const [activeDay, setActiveDay] = useState<number | null>(null);
  const maxMs = Math.max(...points.map((point) => point.ms), 0);
  const peak = points.reduce<WeekdayPoint | null>(
    (best, point) => (!best || point.ms > best.ms ? point : best),
    null,
  );
  const active = points.find((point) => point.weekday === activeDay) ?? null;

  return (
    <Card>
      <CardHeader
        title={t("stats.chartWeekday")}
        aside={
          active ? (
            <span className="caption tnum stats-chart__readout">
              {active.label} · {formatDurationLong(active.ms, locale)}
            </span>
          ) : peak && peak.ms > 0 ? (
            <span className="caption tnum">
              {peak.label} · {formatDuration(peak.ms, locale)}
            </span>
          ) : null
        }
      />
      {maxMs <= 0 ? (
        <p className="caption">{t("stats.chartNoActivity")}</p>
      ) : (
        <div className="col-chart" role="img" aria-label={t("stats.chartWeekday")}>
          {points.map((point) => {
            const pct = maxMs > 0 ? Math.round((point.ms / maxMs) * 100) : 0;
            const isPeak = peak && point.weekday === peak.weekday && point.ms > 0;
            return (
              <button
                key={point.weekday}
                type="button"
                className="col-chart__item"
                data-peak={isPeak ? "true" : "false"}
                data-active={activeDay === point.weekday ? "true" : "false"}
                title={`${point.label}: ${formatDurationLong(point.ms, locale)}`}
                onMouseEnter={() => setActiveDay(point.weekday)}
                onMouseLeave={() => setActiveDay(null)}
                onFocus={() => setActiveDay(point.weekday)}
                onBlur={() => setActiveDay(null)}
              >
                <span className="col-chart__track">
                  <span
                    className="col-chart__fill"
                    style={{ height: `${point.ms > 0 ? Math.max(8, pct) : 2}%` }}
                  />
                </span>
                <span className="col-chart__label">{point.label}</span>
              </button>
            );
          })}
        </div>
      )}
    </Card>
  );
}

/** Histogram of user ratings from 1 to 10. */
function RatingDistributionCard({ cards }: { cards: GameCard[] }) {
  const { t } = useI18n();
  const [activeScore, setActiveScore] = useState<number | null>(null);
  const { buckets, ratedCount, average } = useMemo(
    () => buildRatingBuckets(cards),
    [cards],
  );
  const maxCount = Math.max(...buckets.map((bucket) => bucket.count), 0);
  const active = buckets.find((bucket) => bucket.score === activeScore) ?? null;

  return (
    <Card>
      <CardHeader
        title={t("stats.chartRatingDist")}
        aside={
          active ? (
            <span className="caption tnum stats-chart__readout">
              {active.score}/10 · {t("stats.chartGamesCount", { count: active.count })}
            </span>
          ) : average !== null ? (
            <span className="caption tnum">
              {t("stats.chartAvgRating", { value: average.toFixed(1) })}
            </span>
          ) : null
        }
      />
      {ratedCount === 0 ? (
        <p className="caption">{t("stats.chartNoRatings")}</p>
      ) : (
        <div className="col-chart col-chart--dense" role="img" aria-label={t("stats.chartRatingDist")}>
          {buckets.map((bucket) => {
            const pct = maxCount > 0 ? Math.round((bucket.count / maxCount) * 100) : 0;
            return (
              <button
                key={bucket.score}
                type="button"
                className="col-chart__item"
                data-active={activeScore === bucket.score ? "true" : "false"}
                title={`${bucket.score}/10: ${t("stats.chartGamesCount", { count: bucket.count })}`}
                onMouseEnter={() => setActiveScore(bucket.score)}
                onMouseLeave={() => setActiveScore(null)}
                onFocus={() => setActiveScore(bucket.score)}
                onBlur={() => setActiveScore(null)}
              >
                <span className="col-chart__count tnum">
                  {bucket.count > 0 ? bucket.count : ""}
                </span>
                <span className="col-chart__track">
                  <span
                    className="col-chart__fill col-chart__fill--rating"
                    style={{ height: `${bucket.count > 0 ? Math.max(10, pct) : 2}%` }}
                  />
                </span>
                <span className="col-chart__label tnum">{bucket.score}</span>
              </button>
            );
          })}
        </div>
      )}
    </Card>
  );
}

/** Collection of donut, monthly trend, weekday, and score distribution charts for StatsScreen. */
export function StatsCharts({
  cards,
  breakdown,
  byDay,
  todayIndex,
}: {
  cards: GameCard[];
  breakdown: StatusBreakdown | null;
  byDay: DayBucket[];
  todayIndex: number;
}) {
  const { t, locale } = useI18n();

  const statusSlices = useMemo<DonutSlice[]>(() => {
    if (!breakdown) return [];
    const lookup: Record<string, number> = {
      playing: breakdown.playing,
      wishlist: breakdown.wishlist,
      completed: breakdown.completed,
      on_hold: breakdown.on_hold,
      dropped: breakdown.dropped,
    };
    return statusOrder
      .map((status) => {
        const value = lookup[status] ?? 0;
        return {
          id: status,
          label: t(`status.${status}`),
          value,
          displayValue: String(value),
          color: STATUS_COLORS[status] ?? "var(--accent)",
        };
      })
      .filter((slice) => slice.value > 0);
  }, [breakdown, t]);

  const totalVns = statusSlices.reduce((sum, slice) => sum + slice.value, 0);

  const playtimeSlices = useMemo(
    () =>
      buildPlaytimeSlices(cards, locale, (count) => t("stats.chartOther", { count })),
    [cards, locale, t],
  );
  const totalMs = useMemo(
    () => cards.reduce((sum, card) => sum + card.total_ms, 0),
    [cards],
  );

  const monthly = useMemo(
    () => buildMonthlySeries(byDay, todayIndex, locale),
    [byDay, todayIndex, locale],
  );
  const weekday = useMemo(() => buildWeekdaySeries(byDay, locale), [byDay, locale]);

  return (
    <section className="stats-charts" aria-label={t("stats.overview")}>
      <div className="stats-charts__grid">
        {statusSlices.length > 0 ? (
          <Card>
            <CardHeader title={t("stats.chartStatus")} />
            <DonutChart
              slices={statusSlices}
              centerLabel={t("stats.chartTotalVns")}
              centerValue={String(totalVns)}
              ariaLabel={t("stats.chartStatus")}
            />
          </Card>
        ) : null}

        {playtimeSlices.length > 0 ? (
          <Card>
            <CardHeader title={t("stats.chartPlaytimeShare")} />
            <DonutChart
              slices={playtimeSlices}
              centerLabel={t("stats.chartTotalHours")}
              centerValue={formatDuration(totalMs, locale)}
              ariaLabel={t("stats.chartPlaytimeShare")}
            />
          </Card>
        ) : null}

        <MonthlyTrendCard points={monthly} locale={locale} />
        <WeekdayCard points={weekday} locale={locale} />
        <RatingDistributionCard cards={cards} />
      </div>
    </section>
  );
}
