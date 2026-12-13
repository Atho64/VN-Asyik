import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import { AppContext } from "@/app/AppProvider";
import { createTranslator } from "@/i18n";
import type { GameCard } from "@/lib/ipc/types";
import { MS_PER_DAY } from "@/lib/time";

import {
  StatsCharts,
  buildMonthlySeries,
  buildPlaytimeSlices,
  buildRatingBuckets,
  buildWeekdaySeries,
} from "./StatsCharts";

const t = createTranslator("en");

function makeCard(
  id: string,
  title: string,
  totalMs: number,
  rating: number | null = null,
): GameCard {
  return {
    game: {
      meta: { id, updated_at: 0, device_id_device: "d1", deleted: false },
      title,
      title_original: null,
      vndb_id: null,
      status: "completed",
      rating,
      notes: null,
      length_minutes: null,
      manual_playtime_ms: 0,
      accent_color: null,
      cover_url: null,
      cover_sexual: null,
      cover_violence: null,
      custom_cover_path: null,
      custom_cover_source_vndb: false,
      started_at: null,
      finished_at: null,
    },
    tracked_ms: totalMs,
    afk_ms: 0,
    unfocused_ms: 0,
    total_ms: totalMs,
  };
}

describe("StatsCharts helpers", () => {
  it("groups top 5 playtime slices and bundles the remainder into Other", () => {
    const cards = [
      makeCard("1", "VN 1", 10_000_000),
      makeCard("2", "VN 2", 9_000_000),
      makeCard("3", "VN 3", 8_000_000),
      makeCard("4", "VN 4", 7_000_000),
      makeCard("5", "VN 5", 6_000_000),
      makeCard("6", "VN 6", 3_000_000),
      makeCard("7", "VN 7", 2_000_000),
    ];
    const slices = buildPlaytimeSlices(cards, "en", (count) => `Other (${count})`);
    expect(slices).toHaveLength(6);
    expect(slices[0]?.label).toBe("VN 1");
    expect(slices[5]?.label).toBe("Other (2)");
    expect(slices[5]?.value).toBe(5_000_000);
  });

  it("builds a 12-month series ending on the anchor month", () => {
    const anchorDay = Math.floor(Date.UTC(2026, 11, 15) / MS_PER_DAY);
    const prevMonthDay = Math.floor(Date.UTC(2026, 10, 10) / MS_PER_DAY);
    const series = buildMonthlySeries(
      [
        { day: anchorDay, ms: 3_600_000 },
        { day: prevMonthDay, ms: 7_200_000 },
      ],
      anchorDay,
      "en",
    );
    expect(series).toHaveLength(12);
    expect(series[11]?.key).toBe("2026-12");
    expect(series[11]?.ms).toBe(3_600_000);
    expect(series[10]?.key).toBe("2026-11");
    expect(series[10]?.ms).toBe(7_200_000);
  });

  it("buckets weekdays Monday through Sunday using UTC-encoded day indexes", () => {
    // 2026-11-30 is a Monday; 2026-12-06 is a Sunday.
    const monday = Math.floor(Date.UTC(2026, 10, 30) / MS_PER_DAY);
    const sunday = Math.floor(Date.UTC(2026, 11, 6) / MS_PER_DAY);
    const weekdays = buildWeekdaySeries(
      [
        { day: monday, ms: 1_800_000 },
        { day: sunday, ms: 3_600_000 },
      ],
      "en",
    );
    expect(weekdays[0]).toEqual({ weekday: 0, label: "Mon", ms: 1_800_000 });
    expect(weekdays[6]).toEqual({ weekday: 6, label: "Sun", ms: 3_600_000 });
  });

  it("computes 1..10 score buckets and average rating", () => {
    const result = buildRatingBuckets([
      makeCard("1", "A", 1000, 90),
      makeCard("2", "B", 1000, 85),
      makeCard("3", "C", 1000, null),
    ]);
    expect(result.ratedCount).toBe(2);
    expect(result.average).toBeCloseTo(8.75, 2);
    expect(result.buckets.find((b) => b.score === 9)?.count).toBe(2);
  });
});

describe("StatsCharts component", () => {
  it("renders donut, monthly trend, weekday, and score distribution charts", async () => {
    const user = userEvent.setup();
    const todayIndex = Math.floor(Date.UTC(2026, 11, 3) / MS_PER_DAY);
    render(
      <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
        <StatsCharts
          cards={[
            makeCard("g1", "Steins;Gate", 7_200_000, 90),
            makeCard("g2", "Clannad", 3_600_000, 80),
          ]}
          breakdown={{
            playing: 1,
            wishlist: 0,
            completed: 2,
            on_hold: 0,
            dropped: 0,
          }}
          byDay={[{ day: todayIndex, ms: 7_200_000 }]}
          todayIndex={todayIndex}
        />
      </AppContext.Provider>,
    );

    expect(
      screen.getByRole("heading", { name: "Library by status" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Playtime share" })).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Monthly reading trend" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Reading by weekday" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Score distribution" }),
    ).toBeInTheDocument();
    expect(screen.getByText("Avg 8.5")).toBeInTheDocument();

    // Hovering a legend item highlights its percentage in the donut center.
    await user.hover(screen.getByRole("button", { name: /Completed/i }));
    expect(screen.getAllByText("67%").length).toBeGreaterThanOrEqual(1);
  });
});
