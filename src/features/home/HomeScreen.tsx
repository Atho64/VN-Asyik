import { useCallback, useEffect, useState } from "react";
import { Link, useNavigate } from "react-router";

import { useAppStore } from "@/app/store";
import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import { Card, CardHeader } from "@/components/Card";
import { Chip } from "@/components/Chip";
import { GameRow } from "@/components/CoverCard";
import { useCollections } from "@/features/collections/useCollections";
import { EmptyState } from "@/components/EmptyState";
import { Icon } from "@/components/Icon";
import { ProgressRing } from "@/components/ProgressRing";
import { achievementIcon } from "@/features/achievements/icons";
import { formatGoalAmount } from "@/features/timeline/GoalsPanel";
import { api, IpcError } from "@/lib/ipc/client";
import type { HomeSummary, ReadingGoalView } from "@/lib/ipc/types";
import { formatDateTime, formatDuration, formatDurationLong } from "@/lib/time";

/**
 * Landing screen: a bounded summary of what the reader is playing, today's
 * goal, a few headline figures, recent achievements and wishlist picks.
 */
export function HomeScreen() {
  const { t, locale } = useI18n();
  const navigate = useNavigate();
  const setTimelineTab = useAppStore((state) => state.setTimelineTab);
  const updateLibraryBrowse = useAppStore((state) => state.updateLibraryBrowse);
  const { collections } = useCollections();
  const [summary, setSummary] = useState<HomeSummary | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async (): Promise<void> => {
    setLoading(true);
    setError(null);
    try {
      setSummary(await api.homeSummary());
    } catch (caught) {
      setError(caught instanceof IpcError ? caught.message : t("common.error"));
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    let active = true;
    void (async () => {
      try {
        const next = await api.homeSummary();
        if (!active) return;
        setSummary(next);
        setError(null);
      } catch (caught) {
        if (active) {
          setError(caught instanceof IpcError ? caught.message : t("common.error"));
        }
      } finally {
        if (active) setLoading(false);
      }
    })();
    return () => {
      active = false;
    };
  }, [t]);

  const openGoals = (): void => {
    setTimelineTab("goals");
    void navigate("/timeline");
  };

  if (loading && !summary) {
    return (
      <div className="home" aria-busy="true" aria-label={t("home.loading")}>
        <div className="skeleton" style={{ height: 34, width: "35%" }} />
        <div className="home__continue-list">
          {Array.from({ length: 3 }, (_, index) => (
            <div key={index} className="skeleton home__continue-skeleton" />
          ))}
        </div>
      </div>
    );
  }

  if (error && !summary) {
    return (
      <EmptyState
        title={t("home.errorTitle")}
        body={error}
        action={
          <Button variant="secondary" onClick={() => void load()}>
            {t("home.retry")}
          </Button>
        }
      />
    );
  }

  if (!summary) return null;

  const statuses = summary.stats.statuses;
  const libraryTotal =
    statuses.playing +
    statuses.wishlist +
    statuses.completed +
    statuses.on_hold +
    statuses.dropped;
  const libraryEmpty =
    summary.continueReading.length === 0 &&
    summary.nextUp.length === 0 &&
    summary.todayGoals.length === 0 &&
    summary.recentAchievements.length === 0 &&
    libraryTotal === 0;

  if (libraryEmpty) {
    return (
      <div className="home">
        <header className="page-head">
          <h1 className="page-title">{t("home.title")}</h1>
          <p className="page-sub">{t("home.subtitle")}</p>
        </header>
        <EmptyState
          title={t("home.emptyTitle")}
          body={t("home.emptyBody")}
          action={
            <Link className="btn btn--primary" to="/library">
              <Icon name="library" />
              {t("home.emptyCta")}
            </Link>
          }
        />
      </div>
    );
  }

  const { stats } = summary;

  return (
    <div className="home">
      <header className="page-head">
        <h1 className="page-title">{t("home.title")}</h1>
        <p className="page-sub">{t("home.subtitle")}</p>
      </header>

      <div className="home__sections">
        <Card className="home__continue">
          <CardHeader title={t("home.continueTitle")} />
          {summary.continueReading.length > 0 ? (
            <div className="home__continue-list">
              {summary.continueReading.map((item) => (
                <GameRow
                  key={item.card.game.meta.id}
                  card={item.card}
                  detail={`${t("home.lastPlayed", {
                    when: formatDateTime(item.lastPlayedAt, locale),
                  })} · ${t("home.lastSession", {
                    duration: formatDuration(item.lastSessionMs, locale),
                  })}`}
                />
              ))}
            </div>
          ) : (
            <p className="caption">{t("home.continueEmpty")}</p>
          )}
        </Card>

        <Card className="home__goal">
          <CardHeader
            title={t("home.todayGoalTitle")}
            aside={
              <Button variant="ghost" onClick={openGoals}>
                {summary.todayGoals.length > 0
                  ? t("home.viewAll")
                  : t("home.todayGoalCta")}
              </Button>
            }
          />
          {summary.todayGoals.length > 0 ? (
            <ul className="home__goals">
              {summary.todayGoals.map((view) => (
                <HomeGoalRow key={view.goal.meta.id} view={view} />
              ))}
            </ul>
          ) : (
            <p className="caption">{t("home.todayGoalEmpty")}</p>
          )}
        </Card>

        <Card className="home__stats">
          <CardHeader title={t("home.statsTitle")} />
          <dl className="home__stat-grid">
            <div className="home__stat">
              <dt className="caption">{t("home.statsTotal")}</dt>
              <dd className="home__stat-value tnum">
                {formatDurationLong(stats.totalMs, locale)}
              </dd>
            </div>
            <div className="home__stat">
              <dt className="caption">{t("home.statsWeek")}</dt>
              <dd className="home__stat-value tnum">
                {formatDurationLong(stats.weekMs, locale)}
              </dd>
            </div>
            <div className="home__stat">
              <dt className="caption">{t("home.statsFinished")}</dt>
              <dd className="home__stat-value tnum">{stats.statuses.completed}</dd>
            </div>
            <div className="home__stat">
              <dt className="caption">{t("home.statsPlaying")}</dt>
              <dd className="home__stat-value tnum">{stats.statuses.playing}</dd>
            </div>
            <div className="home__stat">
              <dt className="caption">{t("home.statsStreak")}</dt>
              <dd className="home__stat-value tnum">
                {t("home.streakValue", { count: stats.currentStreakDays })}
              </dd>
            </div>
          </dl>
        </Card>

        {collections.length > 0 ? (
          <Card className="home__collections">
            <CardHeader
              title={t("collections.title")}
              aside={
                <Link className="btn btn--ghost" to="/library">
                  {t("home.viewAll")}
                </Link>
              }
            />
            <div className="home__collection-chips">
              {collections.slice(0, 4).map((entry) => {
                const id = entry.collection.meta.id;
                return (
                  <Chip
                    key={id}
                    onClick={() => {
                      updateLibraryBrowse({ collectionId: id });
                      void navigate("/library");
                    }}
                  >
                    {entry.collection.name}
                    <span className="library__collection-count tnum">
                      {entry.itemCount}
                    </span>
                  </Chip>
                );
              })}
            </div>
          </Card>
        ) : null}

        <Card className="home__achievements">
          <CardHeader
            title={t("home.achievementsTitle")}
            aside={
              summary.recentAchievements.length > 0 ? (
                <Link className="btn btn--ghost" to="/achievements">
                  {t("home.viewAll")}
                </Link>
              ) : undefined
            }
          />
          {summary.recentAchievements.length > 0 ? (
            <ul className="home__achievement-list">
              {summary.recentAchievements.map((item) => {
                const icon = achievementIcon(item.slug);
                return (
                  <li key={item.slug} className="home__achievement">
                    {icon ? (
                      <span
                        className="home__achievement-icon"
                        aria-hidden="true"
                        dangerouslySetInnerHTML={{ __html: icon }}
                      />
                    ) : null}
                    <div className="home__achievement-body">
                      <span className="home__achievement-name">
                        {t(`achievements.names.${item.slug}`)}
                      </span>
                      <span className="caption tnum">
                        {t("home.achievementUnlocked", {
                          when: formatDateTime(item.unlockedAt, locale),
                        })}
                      </span>
                    </div>
                  </li>
                );
              })}
            </ul>
          ) : (
            <p className="caption">{t("home.achievementsEmpty")}</p>
          )}
        </Card>

        <Card className="home__next-up">
          <CardHeader
            title={t("home.nextUpTitle")}
            aside={
              summary.nextUp.length > 0 ? (
                <Link className="btn btn--ghost" to="/library">
                  {t("home.viewAll")}
                </Link>
              ) : undefined
            }
          />
          {summary.nextUp.length > 0 ? (
            <div className="home__next-list">
              {summary.nextUp.map((card) => (
                <GameRow key={card.game.meta.id} card={card} />
              ))}
            </div>
          ) : (
            <p className="caption">{t("home.nextUpEmpty")}</p>
          )}
        </Card>
      </div>
    </div>
  );
}

function HomeGoalRow({ view }: { view: ReadingGoalView }) {
  const { t, locale } = useI18n();
  const { goal, currentValue } = view;
  const ratio =
    goal.target_value > 0
      ? Math.min(1, Math.max(0, currentValue / goal.target_value))
      : 0;
  const percent = Math.round(ratio * 100);
  const vnUnit = t("goals.unitVn");
  const currentText = formatGoalAmount(goal.kind, currentValue, goal.unit, locale, vnUnit);
  const targetText = formatGoalAmount(
    goal.kind,
    goal.target_value,
    goal.unit,
    locale,
    vnUnit,
  );
  return (
    <li className="home__goal-row">
      <ProgressRing
        progress={ratio}
        size={40}
        strokeWidth={3}
        label={`${percent}%`}
        title={`${goal.title}: ${percent}%`}
      />
      <div className="home__goal-body">
        <span className="home__goal-title">{goal.title}</span>
        <span className="caption tnum">
          {currentText} / {targetText}
        </span>
      </div>
    </li>
  );
}
