import type { Locale } from "@/i18n";
import type { YearReviewGame } from "@/lib/ipc/types";
import { formatDurationLong } from "@/lib/time";

/** One label/value pair in a stats figures grid. */
export function Figure({
  label,
  value,
  hint,
}: {
  label: string;
  value: string;
  hint?: string;
}) {
  return (
    <div className="figures__item">
      <dt className="figures__label">{label}</dt>
      <dd className="figures__value tnum">{value}</dd>
      {hint && <dd className="figures__hint">{hint}</dd>}
    </div>
  );
}

/** Horizontal ranked bar list shared by yearly and all-time recaps. */
export function TopGamesList({
  games,
  heading,
  locale,
}: {
  games: YearReviewGame[];
  heading: string;
  locale: Locale;
}) {
  if (games.length === 0) return null;
  const max = games[0]?.countedMs || 1;
  return (
    <div className="stats__rows">
      <p className="caption" style={{ marginBottom: 4 }}>
        {heading}
      </p>
      {games.map((game) => (
        <div className="stats__row" key={game.gameId}>
          <span
            style={{
              overflow: "hidden",
              textOverflow: "ellipsis",
              whiteSpace: "nowrap",
            }}
            title={game.title}
          >
            {game.title}
          </span>
          <span className="stats__bar">
            <span
              className="stats__bar-fill"
              style={{
                width: `${Math.round((game.countedMs / max) * 100)}%`,
                display: "block",
              }}
            />
          </span>
          <span className="tnum caption">
            {formatDurationLong(game.countedMs, locale)}
          </span>
        </div>
      ))}
    </div>
  );
}
