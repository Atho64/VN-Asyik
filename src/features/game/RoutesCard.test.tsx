import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { AppContext } from "@/app/AppProvider";
import { createTranslator } from "@/i18n";
import type * as IpcClient from "@/lib/ipc/client";
import type {
  ChapterCapabilityView,
  ChapterView,
  Ending,
  ManualTimerView,
  RouteView,
} from "@/lib/ipc/types";

const mocks = vi.hoisted(() => ({
  gameRoutes: vi.fn(),
  trackingManualStatus: vi.fn(),
  trackingChapterCapability: vi.fn(),
  createRoute: vi.fn(),
  renameRoute: vi.fn(),
  mergeRoutes: vi.fn(),
  deleteRoute: vi.fn(),
  deleteChapter: vi.fn(),
  setChapterRoute: vi.fn(),
  setEndingRoute: vi.fn(),
  trackingManualStart: vi.fn(),
  trackingManualStartRoute: vi.fn(),
  trackingManualStop: vi.fn(),
  trackingRenameChapter: vi.fn(),
  trackingCreateChapter: vi.fn(),
  trackingManualPause: vi.fn(),
  trackingManualResume: vi.fn(),
  trackingAutoRouteStatus: vi.fn(),
  trackingClearAutoRoute: vi.fn(),
  createEnding: vi.fn(),
  listEndings: vi.fn(),
  updateEnding: vi.fn(),
  deleteEnding: vi.fn(),
  walkthroughGet: vi.fn(),
  walkthroughSearchCandidate: vi.fn(),
  walkthroughSearch: vi.fn(),
  walkthroughFetch: vi.fn(),
  walkthroughTranslate: vi.fn(),
}));

vi.mock("@/lib/ipc/client", async (importOriginal) => ({
  ...(await importOriginal<typeof IpcClient>()),
  IpcError: class extends Error {},
  api: mocks,
}));

const { RoutesCard } = await import("./RoutesCard");
const t = createTranslator("en");

function chapter(overrides: Partial<ChapterView> = {}): ChapterView {
  return {
    id: "c1",
    rawName: "Prologue",
    displayName: "Prologue",
    renamed: false,
    manual: false,
    order: 0,
    routeKey: null,
    routeName: null,
    routeLabel: "",
    reached: false,
    playtimeMs: 0,
    routeId: null,
    ...overrides,
  };
}

function ending(overrides: Partial<Ending> = {}): Ending {
  return {
    meta: {
      id: "e1",
      updated_at: 1,
      device_id_device: "d1",
      deleted: false,
    },
    game_id: "g1",
    name: "Good End",
    route: null,
    route_id: null,
    achieved: false,
    achieved_at: null,
    ...overrides,
  };
}

function route(overrides: Partial<RouteView> = {}): RouteView {
  return {
    id: "r1",
    name: "Shiroha",
    origin: "engine",
    chapters: [chapter()],
    endings: [],
    chaptersReached: 0,
    chaptersTotal: 1,
    endingsReached: 0,
    endingsTotal: 0,
    playtimeMs: 0,
    mergeCandidates: [],
    ...overrides,
  };
}

const capability: ChapterCapabilityView = {
  platform: "windows",
  sources: ["windowTitle"],
  automatic: true,
  engine: "siglus",
  unavailableReason: null,
};

const idleTimer: ManualTimerView = {
  active: false,
  chapterId: null,
  routeId: null,
  chapterName: null,
  elapsedMs: 0,
  activeMs: 0,
  afkMs: 0,
  running: false,
  phase: "idle",
};

function renderCard() {
  return render(
    <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
      <RoutesCard gameId="g1" />
    </AppContext.Provider>,
  );
}

beforeEach(() => {
  for (const mock of Object.values(mocks)) mock.mockReset();
  mocks.trackingManualStatus.mockResolvedValue(idleTimer);
  mocks.trackingChapterCapability.mockResolvedValue(capability);
  mocks.trackingAutoRouteStatus.mockResolvedValue({
    enabled: true,
    routeId: null,
    chapterId: null,
    targetName: null,
  });
  mocks.trackingClearAutoRoute.mockResolvedValue({
    enabled: true,
    routeId: null,
    chapterId: null,
    targetName: null,
  });
  mocks.listEndings.mockResolvedValue([]);
});

describe("Routes card", () => {
  it("keeps polling while the route is unfocused and labels the reason", async () => {
    vi.useFakeTimers();
    try {
      const unfocused = {
        ...idleTimer,
        active: true,
        running: true,
        phase: "unfocused",
        routeId: "r1",
        chapterName: "Shiroha",
        elapsedMs: 4_000,
      };
      mocks.gameRoutes.mockResolvedValue([route()]);
      mocks.trackingManualStatus.mockResolvedValue(unfocused);
      renderCard();
      await act(async () => undefined);
      expect(screen.getByText("Window not focused")).toBeTruthy();
      expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
      mocks.trackingManualStatus.mockResolvedValue({
        ...unfocused,
        phase: "tracking",
        elapsedMs: 5_000,
      });
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1_000);
      });
      expect(screen.getByText("Timing Shiroha")).toBeTruthy();
      expect(screen.getAllByText("5s").length).toBeGreaterThan(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("does not overlap slow timer reads", async () => {
    vi.useFakeTimers();
    try {
      const running = {
        ...idleTimer,
        active: true,
        running: true,
        phase: "tracking",
        routeId: "r1",
        chapterName: "Shiroha",
        elapsedMs: 5_000,
      };
      let resolveRead!: (value: typeof running) => void;
      mocks.gameRoutes.mockResolvedValue([route()]);
      mocks.trackingManualStatus
        .mockResolvedValueOnce(running)
        .mockImplementationOnce(
          () =>
            new Promise((resolve) => {
              resolveRead = resolve;
            }),
        )
        .mockResolvedValue({ ...running, elapsedMs: 8_000 });
      renderCard();
      await act(async () => undefined);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(3_000);
      });
      expect(mocks.trackingManualStatus).toHaveBeenCalledTimes(2);
      await act(async () => {
        resolveRead({ ...running, elapsedMs: 7_000 });
      });
      expect(screen.getAllByText("7s").length).toBeGreaterThan(0);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1_000);
      });
      expect(screen.getAllByText("8s").length).toBeGreaterThan(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("ignores a timer read that finishes after Pause", async () => {
    const running = {
      ...idleTimer,
      active: true,
      running: true,
      phase: "tracking",
      routeId: "r1",
      chapterName: "Shiroha",
      elapsedMs: 5_000,
    };
    const paused = { ...running, running: false, phase: "paused", elapsedMs: 6_000 };
    let resolveRead!: (value: typeof running) => void;
    mocks.gameRoutes.mockResolvedValue([route()]);
    mocks.trackingManualStatus
      .mockResolvedValueOnce(running)
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolveRead = resolve;
          }),
      )
      .mockImplementation(() => new Promise(() => undefined));
    mocks.trackingManualPause.mockResolvedValue(paused);
    renderCard();
    await waitFor(() => expect(mocks.trackingManualStatus).toHaveBeenCalledTimes(2));
    await userEvent.click(await screen.findByRole("button", { name: "Pause" }));
    expect(await screen.findByRole("button", { name: "Resume" })).toBeTruthy();
    await act(async () => {
      resolveRead({ ...running, elapsedMs: 7_000 });
    });
    expect(screen.getByRole("button", { name: "Resume" })).toBeTruthy();
    expect(screen.queryByText("Timing Shiroha")).toBeNull();
    expect(screen.getAllByText("6s").length).toBeGreaterThan(0);
  });

  it("puts a route's chapters and endings under one heading", async () => {
    // The whole point of the merge: one story, one section. Before this a chapter
    // list and an ending list were separate columns grouped two different ways.
    mocks.gameRoutes.mockResolvedValue([
      route({
        chapters: [chapter({ id: "c1", displayName: "Prologue" })],
        endings: [ending({ meta: { ...ending().meta, id: "e1" }, name: "Good End" })],
        endingsTotal: 1,
      }),
    ]);

    renderCard();

    expect(await screen.findByText("Shiroha")).toBeTruthy();
    expect(screen.getByText("Prologue")).toBeTruthy();
    expect(screen.getByText("Good End")).toBeTruthy();
  });

  it("adds a chapter from inside a route and links it to that route", async () => {
    // A route with no chapter has nothing to time, so the card looked like a dead
    // end: a disabled Start button and no way to give the route any content.
    mocks.gameRoutes.mockResolvedValue([
      route({ id: "r1", chapters: [], chaptersTotal: 0 }),
    ]);
    mocks.trackingCreateChapter.mockResolvedValue("c_new");

    renderCard();

    await userEvent.click(await screen.findByText("Add chapter"));
    await userEvent.type(screen.getByPlaceholderText("Chapter name"), "Prologue");
    await userEvent.click(screen.getByRole("button", { name: "Add" }));

    await waitFor(() => {
      // The route id is what puts the chapter on this route; without it the chapter
      // lands in the unlinked bucket and the route stays empty.
      expect(mocks.trackingCreateChapter).toHaveBeenCalledWith(
        "g1",
        "Prologue",
        null,
        "r1",
      );
    });
  });

  it("offers Add chapter in the unlinked bucket too", async () => {
    // A library with no routes yet needs a way to create the first chapter.
    mocks.gameRoutes.mockResolvedValue([
      route({ id: null, name: "", origin: "manual", chapters: [], chaptersTotal: 0 }),
    ]);

    renderCard();

    expect(await screen.findByText("Add chapter")).toBeTruthy();
  });

  it("shows chapters and endings that belong to no route at all", async () => {
    // A route-less row that vanishes when a route exists is the bug that would make
    // the card unusable on a fresh library with detection off.
    mocks.gameRoutes.mockResolvedValue([
      route({ id: null, name: "", origin: "manual", chapters: [chapter()], endings: [] }),
    ]);

    renderCard();

    expect(await screen.findByText("No route")).toBeTruthy();
    expect(screen.getByText("Prologue")).toBeTruthy();
  });

  it("explains where a duplicated route came from", async () => {
    // The backfill deliberately creates both halves unlinked rather than guessing a
    // mapping, so the two rows need to be distinguishable before a merge.
    mocks.gameRoutes.mockResolvedValue([
      route({ id: "r1", name: "Shiroha", origin: "engine" }),
      route({ id: "r2", name: "Shiroha", origin: "ending", chapters: [] }),
    ]);

    renderCard();

    expect(await screen.findByText("From chapters")).toBeTruthy();
    expect(screen.getByText("From endings")).toBeTruthy();
  });

  it("offers a merge only when there is another route to merge into, collapsed behind Merge", async () => {
    mocks.gameRoutes.mockResolvedValue([
      route({ id: "r1", mergeCandidates: ["r2"] }),
      route({ id: "r2", name: "Mio", chapters: [], mergeCandidates: ["r1"] }),
    ]);

    const user = userEvent.setup();
    renderCard();

    await screen.findByText("Shiroha");
    // Merge targets stay hidden until the user asks to merge, so games with many
    // routes do not flood the card with buttons.
    expect(screen.queryByText("Same route as Mio")).toBeNull();
    const mergeButtons = screen.getAllByRole("button", { name: "Merge" });
    await user.click(mergeButtons[0]!);
    expect(screen.getByText("Same route as Mio")).toBeTruthy();
    await user.click(mergeButtons[1]!);
    expect(screen.getByText("Same route as Shiroha")).toBeTruthy();
  });

  it("wraps the merge buttons in their own container, not the library row", async () => {
    // Regression: keep merge buttons in `.chapter-group__merge`, not `.row` (`44px 1fr auto` grid clips them).
    mocks.gameRoutes.mockResolvedValue([
      route({ id: "r1", mergeCandidates: ["r2"] }),
      route({ id: "r2", name: "Mio", chapters: [], mergeCandidates: ["r1"] }),
    ]);

    const user = userEvent.setup();
    const { container } = renderCard();

    await screen.findByText("Shiroha");
    await user.click(screen.getAllByRole("button", { name: "Merge" })[0]!);
    const merge = (await screen.findByText("Same route as Mio")).closest(
      ".chapter-group__merge",
    );
    expect(merge).not.toBeNull();
    // The library row class must not appear anywhere in the routes card.
    expect(container.querySelector(".row")).toBeNull();
  });

  it("merges a route through the command, not by editing rows", async () => {
    mocks.gameRoutes.mockResolvedValue([
      route({ id: "r1", mergeCandidates: ["r2"] }),
      route({ id: "r2", name: "Mio", chapters: [], mergeCandidates: ["r1"] }),
    ]);
    mocks.mergeRoutes.mockResolvedValue(null);

    const user = userEvent.setup();
    renderCard();

    await screen.findByText("Shiroha");
    await user.click(screen.getAllByRole("button", { name: "Merge" })[0]!);
    // Shiroha (r1) merges into Mio (r2), which is the target the label names.
    await user.click(await screen.findByText("Same route as Mio"));

    await waitFor(() => {
      expect(mocks.mergeRoutes).toHaveBeenCalledWith("r1", "r2");
    });
  });

  it("deletes a route after confirmation", async () => {
    mocks.gameRoutes.mockResolvedValue([route({ id: "r1", name: "Shiroha" })]);
    mocks.deleteRoute.mockResolvedValue(undefined);

    const user = userEvent.setup();
    renderCard();

    await screen.findByText("Shiroha");
    await user.click(screen.getByRole("button", { name: "Delete" }));
    expect(await screen.findByRole("dialog", { name: "Delete route" })).toBeTruthy();

    const confirmButtons = screen.getAllByRole("button", { name: "Delete" });
    await user.click(confirmButtons[confirmButtons.length - 1]!);

    await waitFor(() => {
      expect(mocks.deleteRoute).toHaveBeenCalledWith("r1");
    });
  });

  it("deletes a chapter after confirmation", async () => {
    mocks.gameRoutes.mockResolvedValue([
      route({ id: "r1", name: "Shiroha", chapters: [chapter({ id: "c1", displayName: "Prologue" })] }),
    ]);
    mocks.deleteChapter.mockResolvedValue(undefined);

    const user = userEvent.setup();
    renderCard();

    await screen.findByText("Prologue");
    await user.click(screen.getByRole("button", { name: "Delete Prologue" }));
    expect(await screen.findByRole("dialog", { name: "Delete chapter" })).toBeTruthy();

    const confirmButtons = screen.getAllByRole("button", { name: "Delete" });
    await user.click(confirmButtons[confirmButtons.length - 1]!);

    await waitFor(() => {
      expect(mocks.deleteChapter).toHaveBeenCalledWith("c1");
    });
  });

  it("counts reached chapters and endings on the same line", async () => {
    mocks.gameRoutes.mockResolvedValue([
      route({
        chapters: [chapter({ reached: true }), chapter({ id: "c2" })],
        chaptersReached: 1,
        chaptersTotal: 2,
        endingsTotal: 1,
        endingsReached: 1,
      }),
    ]);

    renderCard();

    expect(await screen.findByText(/1\/2 chapters/)).toBeTruthy();
    expect(screen.getByText(/1 of 1/)).toBeTruthy();
  });

  it("starts the timer on the selected chapter", async () => {
    mocks.gameRoutes.mockResolvedValue([route()]);
    mocks.trackingManualStart.mockResolvedValue({
      active: true,
      chapterId: "c1",
      routeId: null,
      chapterName: "Prologue",
      elapsedMs: 0,
      running: true,
    });

    renderCard();

    await userEvent.click(await screen.findByText("Prologue"));
    // The button names its target: "Start" beside a list does not say which chapter
    // it starts, and picking the wrong row records time against the wrong chapter.
    await userEvent.click(screen.getByRole("button", { name: /Start: Prologue/ }));

    await waitFor(() => {
      expect(mocks.trackingManualStart).toHaveBeenCalledWith("c1", "g1");
    });
  });

  it("times a route with no chapter named", async () => {
    // "Record an hour on the Shiroha route" used to require inventing a chapter to
    // blame it on, which polluted the chapter list with rows that only held time.
    mocks.gameRoutes.mockResolvedValue([
      route({ id: "r1", chapters: [], chaptersTotal: 0 }),
    ]);
    mocks.trackingManualStartRoute.mockResolvedValue({
      active: true,
      chapterId: null,
      routeId: "r1",
      chapterName: "Shiroha",
      elapsedMs: 0,
      running: true,
    });

    renderCard();

    await userEvent.click(await screen.findByText("Time this route"));

    await waitFor(() => {
      expect(mocks.trackingManualStartRoute).toHaveBeenCalledWith("r1", "g1");
    });
    // It must not fall through to the chapter path, which needs a chapter id.
    expect(mocks.trackingManualStart).not.toHaveBeenCalled();
  });

  it("shows Stop on the route that is being timed", async () => {
    mocks.gameRoutes.mockResolvedValue([route({ id: "r1" })]);
    mocks.trackingManualStatus.mockResolvedValue({
      active: true,
      chapterId: null,
      routeId: "r1",
      chapterName: "Shiroha",
      elapsedMs: 5_000,
      running: true,
    });

    renderCard();

    expect(await screen.findByText("Timing Shiroha")).toBeTruthy();
    // Two stops on purpose: one on the route header, one in the timer strip, so the
    // control is where the user is looking whichever they reach for.
    expect(
      screen.getAllByRole("button", { name: "Stop and save" }).length,
    ).toBeGreaterThan(0);
    // And the route must not offer Start while it is the thing being timed.
    expect(screen.queryByText("Time this route")).toBeNull();
  });

  it("does not offer a route timer in the unlinked bucket", async () => {
    // There is no route row to attribute the time to, so a session with neither
    // chapter nor route would be time nobody can point at.
    mocks.gameRoutes.mockResolvedValue([
      route({ id: null, name: "", origin: "manual", chapters: [chapter()] }),
    ]);

    renderCard();

    await screen.findByText("Prologue");
    expect(screen.queryByText("Time this route")).toBeNull();
  });

  it("says detection is unavailable rather than promising it", async () => {
    // Three outcomes, not two: the old copy collapsed "platform cannot read" and
    // "no verified profile for this build" into a promise that never came true.
    mocks.trackingChapterCapability.mockResolvedValue({
      ...capability,
      automatic: false,
      unavailableReason: "engineHasNoVerifiedSource",
    });
    mocks.gameRoutes.mockResolvedValue([]);

    renderCard();

    expect(await screen.findByText(/kiri|siglus|no verified/i)).toBeTruthy();
  });

  it("surfaces a failed load instead of showing an empty state", async () => {
    mocks.gameRoutes.mockRejectedValue(new Error("database is locked"));

    renderCard();

    expect(await screen.findByText(/could not be loaded/i)).toBeTruthy();
    expect(screen.getByText("database is locked")).toBeTruthy();
  });

  it("offers the time-correction actions it is given", async () => {
    const onAddTime = vi.fn();
    const onAdjustPlaytime = vi.fn();
    const user = userEvent.setup();
    mocks.gameRoutes.mockResolvedValue([]);
    render(
      <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
        <RoutesCard
          gameId="g1"
          onAddTime={onAddTime}
          onAdjustPlaytime={onAdjustPlaytime}
        />
      </AppContext.Provider>,
    );
    await user.click(await screen.findByRole("button", { name: "Add time" }));
    expect(onAddTime).toHaveBeenCalledTimes(1);
    await user.click(screen.getByRole("button", { name: "Adjust playtime" }));
    expect(onAdjustPlaytime).toHaveBeenCalledTimes(1);
  });

  it("shows the remembered next-launch route when idle and lets the reader clear it", async () => {
    mocks.gameRoutes.mockResolvedValue([route()]);
    mocks.trackingAutoRouteStatus.mockResolvedValue({
      enabled: true,
      routeId: "r1",
      chapterId: null,
      targetName: "Shiroha",
    });

    renderCard();

    expect(await screen.findByText("Next launch will time Shiroha")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "Clear" }));
    expect(mocks.trackingClearAutoRoute).toHaveBeenCalledWith("g1");
    await waitFor(() => {
      expect(screen.queryByText("Next launch will time Shiroha")).toBeNull();
    });
  });

  it("refreshes the manual timer when the window regains focus after an auto-resumed launch", async () => {
    mocks.gameRoutes.mockResolvedValue([route()]);
    renderCard();
    expect(await screen.findByText("Shiroha")).toBeTruthy();

    mocks.trackingManualStatus.mockResolvedValue({
      ...idleTimer,
      active: true,
      running: true,
      phase: "tracking",
      routeId: "r1",
      chapterName: "Shiroha",
      elapsedMs: 4_000,
    });
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
    });

    expect(await screen.findByText("Timing Shiroha")).toBeTruthy();
  });

  it("imports selected routes from a cached Seiya-Saiga walkthrough, splits combined headers, and skips existing ones", async () => {
    mocks.gameRoutes.mockResolvedValue([route({ name: "Common" })]);
    mocks.createRoute.mockResolvedValue("new-id");
    mocks.walkthroughGet.mockResolvedValue({
      gameId: "g1",
      title: "Haruoto Alice * Gram",
      sourceUrl: "https://seiya-saiga.com/game/nana/harugura.html",
      notes: null,
      routes: [
        { id: "route_0", title: "共通・白羽優理", items: [] },
        { id: "route_1", title: "藤乃雪、凛堂耶々", items: [] },
      ],
      checkedItems: [],
      translations: {
        google_en: [
          { id: "route_0", title: "Biasa・Shirahane Yuuri", items: [] },
          { id: "route_1", title: "Yuki Fujino, Yaya Rindou", items: [] },
        ],
      },
      characterGlossary: {},
    });

    const user = userEvent.setup();
    renderCard();
    expect(await screen.findByText("Common")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "From Seiya-Saiga" }));
    expect(await screen.findByText("Haruoto Alice * Gram")).toBeTruthy();

    // "Biasa" normalizes to "Common" and matches the existing route, so it is skipped.
    expect(screen.getByText("Already added")).toBeTruthy();
    const yuuriCheckbox = screen.getByRole("checkbox", { name: "Shirahane Yuuri" });
    const yukiCheckbox = screen.getByRole("checkbox", { name: "Yuki Fujino" });
    const yayaCheckbox = screen.getByRole("checkbox", { name: "Yaya Rindou" });
    expect(yuuriCheckbox).toBeChecked();
    expect(yukiCheckbox).toBeChecked();
    expect(yayaCheckbox).toBeChecked();

    // Edit one route name before importing, and uncheck Yaya.
    const yuuriInput = screen.getByDisplayValue("Shirahane Yuuri");
    await user.clear(yuuriInput);
    await user.type(yuuriInput, "Yuuri");
    await user.click(yayaCheckbox);
    await user.click(screen.getByRole("button", { name: "Import 2 route(s)" }));

    await waitFor(() => {
      expect(mocks.createRoute).toHaveBeenCalledTimes(2);
    });
    expect(mocks.createRoute).toHaveBeenNthCalledWith(1, "g1", "Yuuri");
    expect(mocks.createRoute).toHaveBeenNthCalledWith(2, "g1", "Yuki Fujino");
  });

  it("fetches a Seiya-Saiga guide when none is cached yet and imports its routes", async () => {
    mocks.gameRoutes.mockResolvedValue([]);
    mocks.createRoute.mockResolvedValue("new-id");
    mocks.walkthroughGet.mockResolvedValue(null);
    mocks.walkthroughSearchCandidate.mockResolvedValue([
      {
        title: "サマーポケッツ",
        url: "https://seiya-saiga.com/game/key/summer_pockets.html",
      },
    ]);
    mocks.walkthroughFetch.mockResolvedValue({
      gameId: "g1",
      title: "サマーポケッツ",
      sourceUrl: "https://seiya-saiga.com/game/key/summer_pockets.html",
      notes: null,
      routes: [
        { id: "route_0", title: "しろは", items: [] },
        { id: "route_1", title: "蒼", items: [] },
      ],
      checkedItems: [],
      translations: {},
      characterGlossary: {},
    });

    const user = userEvent.setup();
    renderCard();
    await screen.findByText("No routes yet");

    await user.click(screen.getByRole("button", { name: "From Seiya-Saiga" }));
    const matchBtn = await screen.findByRole("button", { name: "サマーポケッツ" });
    await user.click(matchBtn);

    expect(mocks.walkthroughFetch).toHaveBeenCalledWith(
      "g1",
      null,
      "https://seiya-saiga.com/game/key/summer_pockets.html",
    );
    await user.click(await screen.findByRole("button", { name: "Import 2 route(s)" }));

    await waitFor(() => {
      expect(mocks.createRoute).toHaveBeenCalledTimes(2);
    });
    expect(mocks.createRoute).toHaveBeenNthCalledWith(1, "g1", "しろは");
    expect(mocks.createRoute).toHaveBeenNthCalledWith(2, "g1", "蒼");
  });
});
