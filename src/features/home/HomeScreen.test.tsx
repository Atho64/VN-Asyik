import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useAppStore } from "@/app/store";
import type { GameCard, HomeSummary } from "@/lib/ipc/types";
import { HomeScreen } from "./HomeScreen";

const mocks = vi.hoisted(() => ({
  homeSummary: vi.fn(),
}));

vi.mock("@/app/useI18n", async () => {
  const { createTranslator } = await import("@/i18n");
  const t = createTranslator("en");
  return { useI18n: () => ({ t, locale: "en" }) };
});
vi.mock("@/lib/ipc/client", () => ({
  api: { homeSummary: mocks.homeSummary },
  IpcError: class extends Error {},
}));
// CoverCard and GameRow own artwork loading and context menus; the Home test
// only checks which bounded cards Home passes down and where they link.
vi.mock("@/components/CoverCard", () => ({
  CoverCard: ({ card }: { card: GameCard }) => (
    <a href={`/game/${card.game.meta.id}`} data-testid={`cover-${card.game.meta.id}`}>
      {card.game.title}
    </a>
  ),
  GameRow: ({ card, detail }: { card: GameCard; detail?: string }) => (
    <a href={`/game/${card.game.meta.id}`} data-testid={`row-${card.game.meta.id}`}>
      {card.game.title}
      {detail ? <span>{detail}</span> : null}
    </a>
  ),
}));
vi.mock("@/features/achievements/icons", () => ({
  achievementIcon: () => "<svg></svg>",
}));

function card(id: string, title: string): GameCard {
  return {
    game: {
      meta: { id, updated_at: 0, device_id_device: "test", deleted: false },
      title,
      title_original: null,
      vndb_id: null,
      status: "playing",
      rating: null,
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
    tracked_ms: 3_600_000,
    afk_ms: 0,
    unfocused_ms: 0,
    total_ms: 3_600_000,
  };
}

const lastPlayedAt = new Date(2026, 10, 14, 9, 30).getTime();

const populated: HomeSummary = {
  continueReading: [
    { card: card("g1", "Fate/stay night"), lastPlayedAt, lastSessionMs: 600_000 },
  ],
  todayGoals: [
    {
      goal: {
        meta: { id: "goal-1", updated_at: 1, device_id_device: "test", deleted: false },
        title: "Two hours a day",
        kind: "playtime_minutes",
        period: "daily",
        target_value: 120,
        manual_progress: 0,
        unit: null,
        pinned: true,
        created_at: 1,
      },
      currentValue: 60,
    },
  ],
  stats: {
    totalMs: 36_000_000,
    weekMs: 9_000_000,
    currentStreakDays: 3,
    statuses: { playing: 2, wishlist: 1, completed: 4, on_hold: 0, dropped: 0 },
  },
  recentAchievements: [{ slug: "first-session", unlockedAt: lastPlayedAt }],
  nextUp: [card("g2", "Steins;Gate")],
};

function renderHome() {
  return render(
    <MemoryRouter initialEntries={["/"]}>
      <Routes>
        <Route path="/" element={<HomeScreen />} />
        <Route path="/timeline" element={<div>timeline-screen</div>} />
      </Routes>
    </MemoryRouter>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  useAppStore.setState({ timelineTab: "journey" });
  mocks.homeSummary.mockResolvedValue(populated);
});

describe("HomeScreen", () => {
  it("renders bounded sections from one summary payload", async () => {
    const { container } = renderHome();
    await waitFor(() => expect(screen.getByText("Continue reading")).toBeInTheDocument());

    const continueList = container.querySelector(".home__continue-list");
    expect(continueList).not.toBeNull();
    expect(continueList?.querySelector('[data-testid="row-g1"]')).not.toBeNull();
    expect(container.querySelector(".home__grid")).toBeNull();
    expect(container.querySelector('[data-testid^="cover-"]')).toBeNull();
    expect(screen.getByTestId("row-g1")).toHaveAttribute("href", "/game/g1");
    expect(screen.getByText(/Last played/)).toBeInTheDocument();
    expect(screen.getByText(/Last session 10m/)).toBeInTheDocument();
    expect(screen.getByText("Two hours a day")).toBeInTheDocument();
    expect(screen.getByText("1h / 2h")).toBeInTheDocument();
    expect(screen.getByText("10h")).toBeInTheDocument();
    expect(screen.getByText("2h 30m")).toBeInTheDocument();
    expect(screen.getByText("4")).toBeInTheDocument();
    expect(screen.getByText("3 days")).toBeInTheDocument();
    expect(screen.getByText("First Steps")).toBeInTheDocument();
    expect(screen.getByTestId("row-g2")).toHaveAttribute("href", "/game/g2");
    expect(mocks.homeSummary).toHaveBeenCalledTimes(1);
  });

  it("keeps up to three continue-reading rows compact instead of full covers", async () => {
    const first = populated.continueReading[0];
    if (!first) throw new Error("fixture needs one continue-reading item");
    mocks.homeSummary.mockResolvedValue({
      ...populated,
      continueReading: [
        first,
        { card: card("g3", "Tsukihime"), lastPlayedAt, lastSessionMs: 300_000 },
        { card: card("g4", "Mahoutsukai no Yoru"), lastPlayedAt, lastSessionMs: 60_000 },
      ],
    });
    const { container } = renderHome();
    await waitFor(() => expect(screen.getByText("Continue reading")).toBeInTheDocument());
    const rows = container.querySelectorAll(".home__continue-list [data-testid^='row-']");
    expect(rows).toHaveLength(3);
    expect(container.querySelector('[data-testid^="cover-"]')).toBeNull();
  });

  it("shows the empty state when the library has nothing yet", async () => {
    mocks.homeSummary.mockResolvedValue({
      continueReading: [],
      todayGoals: [],
      stats: {
        totalMs: 0,
        weekMs: 0,
        currentStreakDays: 0,
        statuses: { playing: 0, wishlist: 0, completed: 0, on_hold: 0, dropped: 0 },
      },
      recentAchievements: [],
      nextUp: [],
    });
    renderHome();
    await waitFor(() =>
      expect(screen.getByText("Your library is still empty")).toBeInTheDocument(),
    );
    expect(screen.getByRole("link", { name: /Open library/i })).toHaveAttribute(
      "href",
      "/library",
    );
  });

  it("recovers from a failed load with Retry", async () => {
    mocks.homeSummary.mockRejectedValueOnce(new Error("boom"));
    renderHome();
    await waitFor(() =>
      expect(screen.getByText("Could not load Home")).toBeInTheDocument(),
    );
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.getByText("Continue reading")).toBeInTheDocument());
    expect(mocks.homeSummary).toHaveBeenCalledTimes(2);
  });

  it("opens the Timeline goals tab from the goal card", async () => {
    mocks.homeSummary.mockResolvedValue({ ...populated, todayGoals: [] });
    renderHome();
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Set a goal" })).toBeInTheDocument(),
    );
    fireEvent.click(screen.getByRole("button", { name: "Set a goal" }));
    await waitFor(() => expect(screen.getByText("timeline-screen")).toBeInTheDocument());
    expect(useAppStore.getState().timelineTab).toBe("goals");
  });
});
