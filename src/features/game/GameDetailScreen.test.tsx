import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes } from "react-router";
import { readFileSync } from "node:fs";

import { AppContext } from "@/app/AppProvider";
import { useAppStore } from "@/app/store";
import { createTranslator } from "@/i18n";
import type { GameCard, LocalArt, NsfwMode } from "@/lib/ipc/types";

const mocks = vi.hoisted(() => ({
  getGame: vi.fn(),
  listGameSessions: vi.fn(),
  listEndings: vi.fn(),
  listExecutables: vi.fn(),
  vndbDetail: vi.fn(),
  refreshDetail: vi.fn(),
  localArt: vi.fn(),
  screenshots: vi.fn(),
  screenshotFetch: vi.fn(),
  openExternal: vi.fn(),
  updateGame: vi.fn(),
  setAccent: vi.fn(),
  // `RoutesCard` asks for the joined route list; the mock has to answer it or the
  // card throws before the assertions run.
  gameRoutes: vi.fn(async () => []),
}));
vi.mock("@/lib/ipc/client", () => ({
  IpcError: class extends Error {},
  api: {
    getGame: mocks.getGame,
    listGameSessions: mocks.listGameSessions,
    listEndings: mocks.listEndings,
    trackingListExecutables: mocks.listExecutables,
    vndbDetail: mocks.vndbDetail,
    vndbRefreshDetail: mocks.refreshDetail,
    vndbLocalArt: mocks.localArt,
    vndbScreenshots: mocks.screenshots,
    vndbScreenshotFetch: mocks.screenshotFetch,
    openExternal: mocks.openExternal,
    updateGame: mocks.updateGame,
    setGameAccent: mocks.setAccent,
    gameRoutes: mocks.gameRoutes,
  },
}));
// The panels below the hero are unrelated to artwork policy.
vi.mock("@/features/tracking/MapExecutable", () => ({ MapExecutable: () => null }));
vi.mock("@/features/game/RoutesCard", () => ({ RoutesCard: () => null }));
vi.mock("@/features/game/WalkthroughCard", () => ({ WalkthroughCard: () => null }));
vi.mock("@/features/game/ReadingCard", () => ({ ReadingCard: () => null }));
vi.mock("@/features/game/PlayButton", () => ({ PlayButton: () => null }));
vi.mock("@/features/game/ScreenshotLibrary", () => ({ ScreenshotLibrary: () => null }));

const { GameDetailScreen } = await import("./GameDetailScreen");
const t = createTranslator("en");
const remoteCover = "https://t.vndb.org/cv/00/100.jpg";
const cachedCover = "data:image/jpeg;base64,Y292ZXI=";
const cachedBackdrop = "data:image/jpeg;base64,YmFja2Ryb3A=";
const cachedArt: LocalArt = {
  cover_data_url: cachedCover,
  backdrop_data_url: cachedBackdrop,
};

function detail(overrides: Partial<GameCard["game"]> = {}): GameCard {
  return {
    game: {
      meta: { id: "game-one", updated_at: 1, device_id_device: "test", deleted: false },
      title: "A visual novel",
      title_original: null,
      vndb_id: "v1",
      status: "playing",
      rating: null,
      notes: null,
      length_minutes: null,
      manual_playtime_ms: 0,
      accent_color: "#65d8c5",
      cover_url: remoteCover,
      cover_sexual: 1,
      cover_violence: 0,
      custom_cover_path: null,
      custom_cover_source_vndb: false,
      started_at: null,
      finished_at: null,
      ...overrides,
    },
    tracked_ms: 0,
    total_ms: 0,
    afk_ms: 0,
    unfocused_ms: 0,
  };
}

function vndbPayload(overrides: Record<string, unknown> = {}) {
  return {
    vn_id: "v1",
    title: "A visual novel",
    alttitle: null,
    titles: [],
    aliases: [],
    length_minutes: null,
    length: null,
    length_votes: null,
    description: null,
    rating: null,
    average: null,
    votecount: null,
    released: null,
    olang: null,
    devstatus: null,
    languages: [],
    platforms: [],
    tags: [],
    screenshots: [],
    developers: [],
    extlinks: [],
    characters: [],
    ...overrides,
  };
}

function setPolicy(nsfw: NsfwMode) {
  useAppStore.setState({
    prefs: {
      theme: "dark",
      language: "en",
      nsfw,
      reduce_effects: false,
    },
  });
}

function renderDetail() {
  return render(
    <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
      <MemoryRouter initialEntries={["/game/game-one"]}>
        <Routes>
          <Route path="/game/:id" element={<GameDetailScreen />} />
        </Routes>
      </MemoryRouter>
    </AppContext.Provider>,
  );
}

function heroImage(container: HTMLElement): HTMLImageElement | null {
  return container.querySelector<HTMLImageElement>(".detail__art img");
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.getGame.mockResolvedValue(detail());
  mocks.listGameSessions.mockResolvedValue({
    sessions: [],
    totalSessions: 0,
    countedMs: 0,
    afkMs: 0,
  });
  mocks.listEndings.mockResolvedValue([]);
  mocks.listExecutables.mockResolvedValue([]);
  mocks.vndbDetail.mockResolvedValue(null);
  mocks.localArt.mockResolvedValue(cachedArt);
  mocks.screenshots.mockResolvedValue({ shots: [], reported: 0, complete: true });
  mocks.screenshotFetch.mockRejectedValue(new Error("not cached"));
  mocks.openExternal.mockResolvedValue(undefined);
  mocks.updateGame.mockResolvedValue(undefined);
  mocks.setAccent.mockResolvedValue(undefined);
  setPolicy("blur");
});

describe("game detail artwork policy", () => {
  it("blurs an explicit hero cover under the Blur setting", async () => {
    const { container } = renderDetail();
    await waitFor(() =>
      expect(heroImage(container)).toHaveAttribute("src", cachedBackdrop),
    );
    expect(heroImage(container)).toHaveClass("cover__art--blurred");
    expect(screen.getByRole("button", { name: "Show once" })).toBeInTheDocument();
  });

  it("replaces an explicit hero cover with a neutral surface under Hide", async () => {
    setPolicy("hide");
    const { container } = renderDetail();
    await waitFor(() => expect(mocks.localArt).toHaveBeenCalledWith("v1"));
    expect(heroImage(container)).toBeNull();
    expect(container.querySelector(".cover__placeholder")).not.toBeNull();
    expect(screen.getByRole("button", { name: "Show once" })).toBeInTheDocument();
  });

  it("shows the sharp hero cover under Show all", async () => {
    setPolicy("show");
    const { container } = renderDetail();
    await waitFor(() => expect(heroImage(container)).toHaveAttribute("src", remoteCover));
    expect(heroImage(container)).not.toHaveClass("cover__art--blurred");
    expect(screen.queryByRole("button", { name: "Show once" })).toBeNull();
  });

  it("falls back to the cached cover when the remote hero image fails to load", async () => {
    setPolicy("show");
    const { container } = renderDetail();
    await waitFor(() => expect(heroImage(container)).toHaveAttribute("src", remoteCover));
    fireEvent.error(heroImage(container)!);
    await waitFor(() => expect(heroImage(container)).toHaveAttribute("src", cachedCover));
  });

  it("reveals the sharp hero cover on an explicit action, and revokes it", async () => {
    setPolicy("hide");
    const { container } = renderDetail();
    await userEvent.click(await screen.findByRole("button", { name: "Show once" }));
    expect(heroImage(container)).toHaveAttribute("src", remoteCover);

    act(() => setPolicy("blur"));
    // Revoking a reveal returns the cover to the setting, not to the sharp state.
    expect(heroImage(container)).toHaveAttribute("src", cachedBackdrop);
    expect(heroImage(container)).toHaveClass("cover__art--blurred");
  });

  it("leaves an unremarkable cover alone", async () => {
    setPolicy("blur");
    mocks.getGame.mockResolvedValue(detail({ cover_sexual: 0, cover_violence: 0 }));
    const { container } = renderDetail();
    await waitFor(() => expect(heroImage(container)).toHaveAttribute("src", remoteCover));
    expect(screen.queryByRole("button", { name: "Show once" })).toBeNull();
  });

  it("keeps the sharp cover hidden when the cached blur is missing", async () => {
    setPolicy("blur");
    mocks.localArt.mockResolvedValue({
      cover_data_url: cachedCover,
      backdrop_data_url: null,
    });
    const { container } = renderDetail();
    await waitFor(() => expect(mocks.localArt).toHaveBeenCalledWith("v1"));
    // A synthetic CSS blur is not an option on a scrolling surface, so without a
    // cached blur the artwork has to fall back to the neutral surface.
    expect(container.querySelector(".cover__placeholder")).not.toBeNull();
    expect(screen.getByRole("button", { name: "Show once" })).toBeInTheDocument();
  });
});

describe("game detail accent", () => {
  it("does not paint a concealed cover's accent into the hero", async () => {
    setPolicy("hide");
    const { container } = renderDetail();
    await waitFor(() => expect(mocks.localArt).toHaveBeenCalledWith("v1"));
    // The accent comes from the cached column while concealed: the sharp cover is
    // never sampled, so no palette is derived from artwork the user cannot see.
    expect(heroImage(container)).toBeNull();
    expect(container.querySelector(".detail__art-cover")).not.toBeNull();
  });
});

describe("returning to a game", () => {
  it("paints from the library card instead of a skeleton", async () => {
    // Render the cached library store card immediately on revisit without blanking to a skeleton.
    useAppStore.setState({ cards: [{ ...detail(), total_ms: 3_600_000 }] });

    const { container } = renderDetail();
    // Synchronous: no `await` before the skeleton assertion, because a skeleton on
    // the first frame is exactly the bug being fixed.
    expect(screen.queryByLabelText(t("common.loading"))).toBeNull();
    // The hero shell is rendered from the cached card, before any request returns.
    expect(container.querySelector(".detail__hero")).not.toBeNull();
    // The cached playtime is on screen before the refetch returns.
    expect(screen.getAllByText("1h").length).toBeGreaterThan(0);
    // The artwork itself still resolves asynchronously, through the same hook the
    // library uses; that is not what this test is about.
    await waitFor(() => expect(heroImage(container)).not.toBeNull());
  });

  it("still re-reads the row, because playtime and sessions move", async () => {
    // Painting from cache must not mean trusting it: a session logged in another
    // window has to land when the page comes back.
    useAppStore.setState({ cards: [detail()] });
    renderDetail();
    await waitFor(() => expect(mocks.getGame).toHaveBeenCalledWith("game-one"));
    await waitFor(() => expect(mocks.listGameSessions).toHaveBeenCalledWith("game-one"));
  });

  it("says when the session list is only the newest page", async () => {
    // The list is capped so a long-lived game does not load every session. The
    // cap must be stated, or a 50-row list reads as the whole history.
    mocks.listGameSessions.mockResolvedValue({
      sessions: [
        {
          meta: { id: "s1", updated_at: 1, device_id_device: "test", deleted: false },
          game_id: "game-one",
          chapter_id: null,
          started_at: 1_700_000_000_000,
          ended_at: 1_700_000_600_000,
          counted_ms: 600_000,
          afk_ms: 0,
          source: "desktop",
        },
      ],
      totalSessions: 122,
      countedMs: 13_266_000,
      afkMs: 0,
    });
    renderDetail();

    expect(await screen.findByText(/Showing 1 of 122 sessions/)).toBeInTheDocument();
  });

  it("does not refetch the cover on every return", async () => {
    // The cached card points at art the artwork hook can resolve from disk, so a
    // return must not re-issue the cached-art request it already answered.
    useAppStore.setState({ cards: [detail()] });
    const first = renderDetail();
    await waitFor(() => expect(mocks.localArt).toHaveBeenCalledWith("v1"));
    const callsAfterFirst = mocks.localArt.mock.calls.length;
    first.unmount();
    renderDetail();
    // At most one more: the hook resolves per mount, but nothing should loop.
    await waitFor(() =>
      expect(mocks.localArt.mock.calls.length).toBeLessThanOrEqual(callsAfterFirst + 1),
    );
  });
});

describe("game detail away chip", () => {
  it("shows recorded idle plus unfocused time as one Away figure", async () => {
    // 10 min recorded away + 20 min unfocused gap must read as 30 min, the same
    // combined figure the sessions list shows per session (`sessionAwayMs`).
    const card = detail();
    card.afk_ms = 600_000;
    card.unfocused_ms = 1_200_000;
    mocks.getGame.mockResolvedValue(card);
    renderDetail();

    expect(await screen.findByText("Away: 30 min")).toBeInTheDocument();
  });

  it("shows the chip when only unfocused time is present", async () => {
    const card = detail();
    card.afk_ms = 0;
    card.unfocused_ms = 600_000;
    mocks.getGame.mockResolvedValue(card);
    renderDetail();

    expect(await screen.findByText("Away: 10 min")).toBeInTheDocument();
  });
});

describe("game detail layout", () => {
  it("lets every expanded alias occupy a separate grid row", async () => {
    mocks.getGame.mockResolvedValue(detail({ title_original: "原題" }));
    useAppStore.setState({
      cards: [detail({ title_original: "原題" })],
      vndbDetails: {
        v1: vndbPayload({
          aliases: ["A long alternate name that can wrap", "別の名前", "Another alias"],
        }),
      },
    });
    const sourceStyle = document.createElement("style");
    const inherited = readFileSync("src/styles/screens.css", "utf8");
    // Include inherited alias rules from every breakpoint, without unrelated CSS jsdom cannot parse.
    const aliasRules = [
      ...inherited.matchAll(/\.detail__(?:alts|alt)\s*\{[^{}]*\}/g),
    ].map(([rule]) => rule);
    sourceStyle.textContent = [
      ...aliasRules,
      readFileSync("src/styles/game-header.css", "utf8"),
    ].join("\n");
    document.head.append(sourceStyle);
    try {
      const { container } = renderDetail();
      await screen.findByRole("heading", { name: "A visual novel" });
      const titles = container.querySelector<HTMLDetailsElement>(".detail__titles")!;
      await userEvent.click(titles.querySelector("summary")!);
      const list = titles.querySelector<HTMLElement>(".detail__alts")!;
      expect(getComputedStyle(list).display).toBe("grid");
      const aliases = list.querySelectorAll<HTMLElement>(".detail__alt");
      expect(aliases.length).toBeGreaterThanOrEqual(4);
      for (const alias of aliases) {
        const style = getComputedStyle(alias);
        expect(["", "auto"]).toContain(style.gridRow);
        expect(["", "auto"]).toContain(style.gridColumn);
        expect(style.display).toBe("grid");
      }
    } finally {
      sourceStyle.remove();
    }
  });

  it("keeps alternate titles in a closed native disclosure and facts outside the title column", async () => {
    mocks.getGame.mockResolvedValue(detail({ title_original: "原題" }));
    useAppStore.setState({
      cards: [detail({ title_original: "原題" })],
      vndbDetails: {
        v1: vndbPayload({ aliases: ["A very long alternative title", "Another alias"] }),
      },
    });
    const { container } = renderDetail();
    await screen.findByRole("heading", { name: "A visual novel" });
    const titles = container.querySelector<HTMLDetailsElement>(".detail__titles");
    expect(titles).not.toBeNull();
    expect(titles).not.toHaveAttribute("open");
    const summary = titles?.querySelector("summary");
    expect(summary).toHaveClass("detail__titles-toggle");
    expect(summary).toHaveTextContent("Also known as");
    expect(titles?.querySelectorAll(".detail__alt")).toHaveLength(3);
    expect(titles).toHaveTextContent("原題");
    expect(titles).toHaveTextContent("A very long alternative title");
    expect(container.querySelector(".detail__intro .detail__facts")).toBeNull();
    expect(container.querySelector(".detail__intro .detail__titles")).toBeNull();
    expect(container.querySelector(".detail__head > .detail__facts")).not.toBeNull();
    expect(container.querySelector(".detail__head > .detail__titles")).not.toBeNull();

    // Title leads the header, Play actions sit directly below the title, and alternate titles sit below facts.
    const heroChildren = Array.from(container.querySelectorAll(".detail__hero > *"));
    expect(heroChildren[0]).toHaveClass("detail__art");
    expect(heroChildren[1]).toHaveClass("detail__head");

    const headChildren = Array.from(container.querySelectorAll(".detail__head > *"));
    const introIndex = headChildren.findIndex((el) =>
      el.classList.contains("detail__intro"),
    );
    const actionsIndex = headChildren.findIndex((el) =>
      el.classList.contains("detail__actions"),
    );
    const factsIndex = headChildren.findIndex((el) =>
      el.classList.contains("detail__facts"),
    );
    const titlesIndex = headChildren.findIndex((el) =>
      el.classList.contains("detail__titles"),
    );
    const statusIndex = headChildren.findIndex((el) =>
      el.classList.contains("detail__status"),
    );
    expect(introIndex).toBe(0);
    expect(actionsIndex).toBe(1);
    expect(factsIndex).toBeGreaterThan(actionsIndex);
    expect(titlesIndex).toBeGreaterThan(factsIndex);
    expect(statusIndex).toBeGreaterThan(titlesIndex);

    if (!summary) throw new Error("Missing titles disclosure");
    await userEvent.click(summary);
    expect(titles).toHaveAttribute("open");
    await userEvent.click(summary);
    expect(titles).not.toHaveAttribute("open");
  });

  it("opens the main column with the executable card", async () => {
    // The executable mapping feeds the Play button in the hero, so its card is
    // the first thing in the reading column. This pins the container order, not
    // just a string: a card that lands before it must fail here.
    mocks.listExecutables.mockResolvedValue([
      {
        id: "exe-1",
        game_id: "game-one",
        exe_path: "C:/Games/saba.exe",
        exe_name: "saba.exe",
        runner_kind: null,
        launch_target: null,
        title_match: null,
      },
    ]);
    const { container } = renderDetail();
    await screen.findByRole("heading", { name: "A visual novel" });

    const mainColumn = container.querySelector(".detail__columns > div:first-child");
    expect(mainColumn).not.toBeNull();
    const firstCard = mainColumn?.querySelector(".card");
    expect(firstCard).not.toBeNull();
    expect(firstCard).toHaveClass("detail__executable");
    // Mapped executables stay visible; the add form is the collapsed disclosure.
    expect(
      container.querySelector(".detail__executable .executable-list"),
    ).not.toBeNull();
    expect(
      container.querySelector(".detail__executable .detail__exe-add"),
    ).not.toBeNull();
  });

  it("keeps Notes and the destructive action in the side rail", async () => {
    // The rail used to hold only Delete, so the writing surface lived in the
    // reading column and the rail wasted 400px. Both must now sit in the aside,
    // and Notes must have left the main column.
    renderDetail();
    await screen.findByRole("heading", { name: "A visual novel" });

    const aside = document.querySelector(".detail__aside");
    expect(aside?.querySelector(".textarea")).not.toBeNull();
    expect(aside?.querySelector(".btn--danger")).not.toBeNull();
    const mainColumn = document.querySelector(".detail__columns > div:first-child");
    expect(mainColumn?.querySelector(".textarea")).toBeNull();
  });
});

describe("VNDB metadata refresh across navigation", () => {
  beforeEach(() => {
    useAppStore.setState({ refreshingVndb: [], vndbDetails: {} });
  });

  it("keeps showing Refreshing after leaving and coming back", async () => {
    // The reported bug: the refresh kept running while the page was unmounted, but
    // the flag lived in component state, so returning showed "Refresh" over a live
    // request. The flag belongs to the store, which outlives navigation.
    mocks.vndbDetail.mockResolvedValue(vndbPayload());
    mocks.refreshDetail.mockReturnValue(new Promise(() => undefined)); // never settles
    const first = renderDetail();
    await waitFor(() => expect(mocks.getGame).toHaveBeenCalled());
    // The mount fetches (game, sessions, endings, executables, VNDB detail,
    // artwork, screenshots) resolve after getGame is called; let them land
    // inside act() instead of after the next await.
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });

    await userEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(screen.getByRole("button", { name: "Refreshing…" })).toBeInTheDocument();

    first.unmount();
    renderDetail();
    // Same for the second mount's fetches.
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });

    // Still in flight: the button must not claim it can be pressed again.
    expect(screen.getByRole("button", { name: "Refreshing…" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Refreshing…" })).toBeDisabled();
  });

  it("shows Refresh again once the refresh finishes", async () => {
    mocks.vndbDetail.mockResolvedValue(vndbPayload());
    mocks.refreshDetail.mockResolvedValue(vndbPayload());
    renderDetail();
    await waitFor(() => expect(mocks.getGame).toHaveBeenCalled());
    await userEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Refresh" })).toBeEnabled(),
    );
    expect(useAppStore.getState().refreshingVndb).toEqual([]);
  });

  it("reuses a payload it already fetched instead of asking again", async () => {
    // The payload used to die with the page, so every return re-requested a row
    // that had not changed.
    useAppStore.setState({
      vndbDetails: { v1: vndbPayload() },
    });
    renderDetail();
    // Painted from the cache on the first frame, before any request returns.
    expect(screen.queryByText("From VNDB")).not.toBeNull();
    // And the metadata row is not requested again; only the mutable gameplay
    // rows (playtime, sessions) are re-read.
    await waitFor(() => expect(mocks.getGame).toHaveBeenCalled());
    expect(mocks.vndbDetail).not.toHaveBeenCalled();
  });

  it("remembers a VNDB detail that came back empty", async () => {
    // "Asked, nothing there" must not look like "never asked", or a game whose
    // VNDB row has no details re-requests on every visit.
    useAppStore.setState({ vndbDetails: { v1: null } });
    renderDetail();
    await waitFor(() => expect(mocks.getGame).toHaveBeenCalled());
    expect(mocks.vndbDetail).not.toHaveBeenCalled();
  });
});
