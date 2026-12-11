import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { AppContext } from "@/app/AppProvider";
import { createTranslator } from "@/i18n";
import { IpcError } from "@/lib/ipc/client";
import type * as ClientModule from "@/lib/ipc/client";
import type { ReadingContext, ReadingEntry } from "@/lib/ipc/reading";
import { ReadingCard } from "./ReadingCard";

const openMock = vi.hoisted(() => vi.fn());
const mocks = vi.hoisted(() => ({
  context: vi.fn(),
  session: vi.fn(),
  save: vi.fn(),
  remove: vi.fn(),
  journalExport: vi.fn(),
  screenshotList: vi.fn(),
  screenshotImage: vi.fn(),
  screenshotMedia: vi.fn(),
  screenshotStatus: vi.fn(),
  screenshotImport: vi.fn(),
  trackingStatus: vi.fn(),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: openMock,
}));
vi.mock("@/lib/ipc/reading", () => ({ readingApi: mocks }));
// The export action and the pinned-media controls go through the shared client, not
// through `readingApi`. Keep the real module (the component imports `IpcError`
// from it) and replace only the calls this screen makes.
vi.mock("@/lib/ipc/client", async (importOriginal) => ({
  ...(await importOriginal<typeof ClientModule>()),
  api: {
    journalExport: mocks.journalExport,
    screenshotList: mocks.screenshotList,
    screenshotImage: mocks.screenshotImage,
    screenshotMedia: mocks.screenshotMedia,
    screenshotStatus: mocks.screenshotStatus,
    screenshotImport: mocks.screenshotImport,
    trackingStatus: mocks.trackingStatus,
  },
}));

const entry: ReadingEntry = {
  meta: { id: "note-1", updated_at: 100, device_id_device: "test", deleted: false },
  game_id: "game-1",
  session_id: "session-1",
  created_at: 100,
  played_at: 90,
  note: "Before the choice",
  save_slot: "12",
  route_name: "Shizuku",
  chapter_name: "August 7",
  photo_image_id: "",
};
const initial: ReadingContext = {
  latestSession: {
    id: "session-1",
    startedAt: 1000,
    endedAt: 61000,
    countedMs: 60000,
    afkMs: 0,
    routeName: "Shizuku",
    chapterName: "August 7",
  },
  entries: [entry],
  hasMore: false,
};

function mount(sessionId: string | null = null, onEntriesChange = vi.fn()) {
  const guide = vi.fn();
  render(
    <AppContext.Provider
      value={{ t: createTranslator("en"), locale: "en", ready: true, bootError: null }}
    >
      <ReadingCard
        gameId="game-1"
        title="Symphonic Rain"
        onWalkthrough={guide}
        selectedSessionId={sessionId}
        onEntriesChange={onEntriesChange}
      />
    </AppContext.Provider>,
  );
  return guide;
}

beforeEach(() => {
  vi.resetAllMocks();
  mocks.context.mockResolvedValue(initial);
  mocks.save.mockResolvedValue(entry);
  mocks.remove.mockResolvedValue(null);
});

describe("reading checkpoints", () => {
  it("ignores a late response after switching the selected session", async () => {
    let finishOld: (value: unknown) => void = () => undefined;
    mocks.session.mockImplementation((_game: string, sessionId: string) =>
      sessionId === "slow-session"
        ? new Promise((resolve) => {
            finishOld = resolve;
          })
        : Promise.resolve({
            session: {
              ...initial.latestSession,
              id: "new-session",
              routeName: "New route",
            },
            entries: [],
            hasMore: false,
          }),
    );
    const view = (sessionId: string) => (
      <AppContext.Provider
        value={{ t: createTranslator("en"), locale: "en", ready: true, bootError: null }}
      >
        <ReadingCard
          gameId="game-1"
          title="Symphonic Rain"
          onWalkthrough={() => undefined}
          selectedSessionId={sessionId}
        />
      </AppContext.Provider>
    );
    const mounted = render(view("slow-session"));
    mounted.rerender(view("new-session"));
    const details = screen.getByRole("dialog", { name: "Reading session" });
    expect(await within(details).findByText("New route")).toBeInTheDocument();
    await act(async () =>
      finishOld({
        session: {
          ...initial.latestSession,
          id: "slow-session",
          routeName: "Stale route",
        },
        entries: [],
        hasMore: false,
      }),
    );
    expect(within(details).getByText("New route")).toBeInTheDocument();
    expect(within(details).queryByText("Stale route")).not.toBeInTheDocument();
  });

  it("adds to the selected older session and keeps that association across refreshes", async () => {
    const older = {
      ...initial.latestSession!,
      id: "old-session",
      routeName: "Old route",
      chapterName: "Old chapter",
      afkMs: 120000,
    };
    mocks.session.mockResolvedValue({ session: older, entries: [], hasMore: false });
    const user = userEvent.setup();
    const changed = vi.fn();
    mount("old-session", changed);
    const details = await screen.findByRole("dialog", { name: "Reading session" });
    expect(await within(details).findByText("Old route")).toBeInTheDocument();
    expect(within(details).getByText("2 min")).toBeInTheDocument();
    expect(within(details).queryByText("Before the choice")).not.toBeInTheDocument();
    expect(details.querySelector(".reading__session-facts")).toBeInTheDocument();
    await user.click(within(details).getByRole("button", { name: "Add journal entry" }));
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(screen.getByLabelText("Route")).toHaveValue("Old route");
    const storyBox = screen.getByLabelText("Story notes");
    expect(storyBox).toHaveClass("reading__journal-input");
    expect(storyBox).toHaveAttribute(
      "placeholder",
      expect.stringContaining("What happened in this scene?"),
    );
    await user.type(storyBox, "Earlier choice");
    mocks.context.mockResolvedValue({
      ...initial,
      latestSession: { ...initial.latestSession, id: "newest-session" },
    });
    fireEvent(window, new Event("focus"));
    await waitFor(() => expect(mocks.context).toHaveBeenCalledTimes(2));
    mocks.save.mockRejectedValueOnce(new Error("disk full"));
    await user.click(screen.getByRole("button", { name: "Save entry" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Your text is still here");
    expect(changed).not.toHaveBeenCalled();
    expect(screen.getByLabelText("Story notes")).toHaveValue("Earlier choice");
    const saved = {
      ...entry,
      session_id: "old-session",
      note: "Earlier choice",
      route_name: "Old route",
    };
    mocks.session.mockResolvedValue({ session: older, entries: [saved], hasMore: false });
    await user.click(screen.getByRole("button", { name: "Save entry" }));
    expect(mocks.save).toHaveBeenLastCalledWith(
      expect.objectContaining({
        session_id: "old-session",
        route_name: "Old route",
        chapter_name: "Old chapter",
        note: "Earlier choice",
      }),
    );
    const reopened = await screen.findByRole("dialog", { name: "Reading session" });
    expect(await within(reopened).findByText("Earlier choice")).toBeInTheDocument();
    expect(changed).toHaveBeenCalledOnce();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  it("folds unfocused time into Away so the session numbers add up", async () => {
    // Atho's Haruoto session: 08:07-11:01 (2h 54m span), 29 min read, 9 min
    // away. The missing 2h 16m was unfocused time the dialog never showed;
    // it now lands in the Away row: 9 min + 2h 16m = 2h 25m.
    const gapped = {
      ...initial.latestSession!,
      id: "gapped-session",
      startedAt: 0,
      endedAt: 174 * 60000,
      countedMs: 29 * 60000,
      afkMs: 9 * 60000,
    };
    mocks.session.mockResolvedValue({ session: gapped, entries: [], hasMore: false });
    mount("gapped-session");
    const details = await screen.findByRole("dialog", { name: "Reading session" });
    expect(within(details).queryByText("Not focused")).not.toBeInTheDocument();
    expect(within(details).getByText("Away")).toBeInTheDocument();
    expect(within(details).getByText("2h 25m")).toBeInTheDocument();
    expect(within(details).getByText("29 min")).toBeInTheDocument();
  });

  it("hides the Away row when the numbers already add up", async () => {
    // latestSession spans exactly its counted time, so nothing is away and
    // nothing is unfocused.
    mocks.session.mockResolvedValue({
      session: initial.latestSession,
      entries: [],
      hasMore: false,
    });
    mount("session-1");
    const details = await screen.findByRole("dialog", { name: "Reading session" });
    expect(within(details).queryByText("Away")).not.toBeInTheDocument();
    expect(within(details).queryByText("Not focused")).not.toBeInTheDocument();
  });

  it("pages only the selected session's notes, then edits and deletes with revision checks", async () => {
    const older = { ...initial.latestSession!, id: "old-session" };
    const notes = Array.from({ length: 10 }, (_, i) => ({
      ...entry,
      meta: { ...entry.meta, id: `old-${i}` },
      session_id: "old-session",
      note: `Old checkpoint ${i}`,
    }));
    mocks.session.mockResolvedValue({ session: older, entries: notes, hasMore: true });
    const user = userEvent.setup();
    const changed = vi.fn();
    mount("old-session", changed);
    const details = await screen.findByRole("dialog", { name: "Reading session" });
    await within(details).findByText("Old checkpoint 0");
    mocks.session.mockResolvedValueOnce({
      session: older,
      entries: [
        { ...notes[0], meta: { ...entry.meta, id: "old-10" }, note: "Old checkpoint 10" },
      ],
      hasMore: false,
    });
    await user.click(within(details).getByRole("button", { name: "Show older entries" }));
    expect(await within(details).findByText("Old checkpoint 10")).toBeInTheDocument();
    expect(mocks.session).toHaveBeenLastCalledWith("game-1", "old-session", 10);
    await user.click(within(details).getAllByRole("button", { name: "Edit entry" })[0]!);
    await user.clear(screen.getByLabelText("Save slot"));
    await user.type(screen.getByLabelText("Save slot"), "21");
    await user.click(screen.getByRole("button", { name: "Save entry" }));
    await screen.findByRole("dialog", { name: "Reading session" });
    expect(mocks.save).toHaveBeenCalledWith(
      expect.objectContaining({
        id: "old-0",
        expected_updated_at: 100,
        session_id: "old-session",
        save_slot: "21",
      }),
    );
    const updatedDetails = screen.getByRole("dialog", { name: "Reading session" });
    await within(updatedDetails).findByText("Old checkpoint 0");
    await user.click(
      within(updatedDetails).getAllByRole("button", { name: "Delete entry" })[0]!,
    );
    expect(mocks.remove).not.toHaveBeenCalled();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Delete entry",
      }),
    );
    await screen.findByRole("dialog", { name: "Reading session" });
    expect(mocks.remove).toHaveBeenCalledWith("game-1", notes[0]);
    expect(changed).toHaveBeenCalledTimes(2);
  });

  it("shows a recoverable session error without offering an unlinked checkpoint", async () => {
    mocks.session.mockRejectedValueOnce(new IpcError("not_found", "gone"));
    const user = userEvent.setup();
    mount("missing-session");
    const details = await screen.findByRole("dialog", { name: "Reading session" });
    expect(await within(details).findByRole("alert")).toHaveTextContent(
      "Could not refresh this session",
    );
    expect(
      within(details).queryByRole("button", { name: "Add journal entry" }),
    ).not.toBeInTheDocument();
    mocks.session.mockResolvedValue({
      session: { ...initial.latestSession, id: "missing-session" },
      entries: [],
      hasMore: false,
    });
    await user.click(within(details).getByRole("button", { name: "Reload journal" }));
    expect(
      await within(details).findByRole("button", { name: "Add journal entry" }),
    ).toBeEnabled();
  });

  it("offers a manual checkpoint without inventing a session or chapter", async () => {
    mocks.context.mockResolvedValue({ latestSession: null, entries: [], hasMore: false });
    const user = userEvent.setup();
    const guide = mount();
    expect(await screen.findByText(/No reading session recorded/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Open walkthrough" }));
    expect(guide).toHaveBeenCalledOnce();
    await user.click(screen.getByRole("button", { name: "Add journal entry" }));
    expect(screen.getByRole("button", { name: "Save entry" })).toBeDisabled();
    await user.type(screen.getByLabelText("Save slot"), "12");
    await user.click(screen.getByRole("button", { name: "Save entry" }));
    expect(mocks.save).toHaveBeenCalledWith(
      expect.objectContaining({
        game_id: "game-1",
        session_id: null,
        save_slot: "12",
        note: "",
        route_name: "",
        chapter_name: "",
      }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("keeps a historical note distinct from an unattributed latest session", async () => {
    mocks.context.mockResolvedValue({
      ...initial,
      latestSession: { ...initial.latestSession, routeName: null, chapterName: null },
    });
    mount();
    expect(await screen.findByText("Before the choice")).toBeInTheDocument();
    const session = screen
      .getByText("Last recorded reading session")
      .closest(".reading__session") as HTMLElement;
    expect(
      within(session).getByText("No route or chapter recorded for this session."),
    ).toBeInTheDocument();
    expect(within(session).queryByText("Shizuku")).not.toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Story journal" }).closest("section"),
    ).toHaveClass("reading-card");
    expect(
      screen.getByText("Latest journal entry").closest(".reading__overview"),
    ).toBeInTheDocument();
  });

  it("captures the form's session and preserves text when a save fails", async () => {
    const user = userEvent.setup();
    mocks.save.mockRejectedValueOnce(new Error("disk full"));
    mount();
    await screen.findByText("Before the choice");
    await user.click(screen.getByRole("button", { name: "Add journal entry" }));
    await user.type(screen.getByLabelText("Story notes"), "Continue tomorrow");
    expect(screen.getByLabelText("Route")).toHaveValue("Shizuku");
    mocks.context.mockResolvedValue({
      ...initial,
      latestSession: {
        ...initial.latestSession,
        id: "new-session",
        routeName: "New route",
      },
    });
    fireEvent(window, new Event("focus"));
    await waitFor(() => expect(mocks.context).toHaveBeenCalledTimes(2));
    await user.click(screen.getByRole("button", { name: "Save entry" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Your text is still here");
    expect(screen.getByLabelText("Story notes")).toHaveValue("Continue tomorrow");
    expect(mocks.save).toHaveBeenCalledWith(
      expect.objectContaining({ session_id: "session-1", route_name: "Shizuku" }),
    );
  });

  it("submits once while pending and does not dismiss the form before saving", async () => {
    let finish: (value: ReadingEntry) => void = () => undefined;
    mocks.save.mockImplementation(
      () =>
        new Promise<ReadingEntry>((resolve) => {
          finish = resolve;
        }),
    );
    const user = userEvent.setup();
    mount();
    await screen.findByText("Before the choice");
    await user.click(screen.getByRole("button", { name: "Edit entry" }));
    await user.dblClick(screen.getByRole("button", { name: "Save entry" }));
    expect(mocks.save).toHaveBeenCalledOnce();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await act(async () => finish(entry));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("uses revision checks for editing and requires confirmation for deletion", async () => {
    const user = userEvent.setup();
    mount();
    await screen.findByText("Before the choice");
    await user.click(screen.getByRole("button", { name: "Edit entry" }));
    await user.clear(screen.getByLabelText("Save slot"));
    await user.type(screen.getByLabelText("Save slot"), "13");
    mocks.save.mockRejectedValueOnce(new IpcError("reading_conflict", "changed"));
    await user.click(screen.getByRole("button", { name: "Save entry" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("changed or was deleted");
    expect(mocks.save).toHaveBeenCalledWith(
      expect.objectContaining({
        id: entry.meta.id,
        expected_updated_at: 100,
        save_slot: "13",
      }),
    );
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await user.click(screen.getByRole("button", { name: "Delete entry" }));
    expect(mocks.remove).not.toHaveBeenCalled();
    const dialog = screen.getByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Delete entry" }));
    expect(mocks.remove).toHaveBeenCalledWith("game-1", entry);
  });

  it("loads older notes on demand and can recover from an initial read error", async () => {
    mocks.context.mockRejectedValueOnce(new Error("offline"));
    const user = userEvent.setup();
    mount();
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not refresh");
    const entries = Array.from({ length: 10 }, (_, i) => ({
      ...entry,
      meta: { ...entry.meta, id: `note-${i}` },
      note: `Checkpoint ${i}`,
    }));
    mocks.context.mockResolvedValueOnce({ ...initial, entries, hasMore: true });
    await user.click(screen.getByRole("button", { name: "Reload journal" }));
    await screen.findByText("Checkpoint 0");
    expect(screen.queryByText("Checkpoint 1")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "All journal entries" }));
    expect(screen.getByText("Checkpoint 1")).toBeInTheDocument();
    mocks.context.mockResolvedValueOnce({
      ...initial,
      entries: [{ ...entry, meta: { ...entry.meta, id: "older" }, note: "Older note" }],
      hasMore: false,
    });
    await user.click(screen.getByRole("button", { name: "Show older entries" }));
    expect(await screen.findByText("Older note")).toBeInTheDocument();
    expect(mocks.context).toHaveBeenLastCalledWith("game-1", 10);
    expect(
      screen.queryByRole("button", { name: "Show older entries" }),
    ).not.toBeInTheDocument();
  });
});

const shot = {
  id: "local-shot-1",
  gameId: "game-1",
  width: 1280,
  height: 720,
  capturedAt: 1_700_000_000_000,
  source: "windows_window",
  caption: "",
};

const videoShot = {
  id: "local-vid-1",
  gameId: "game-1",
  width: 1280,
  height: 720,
  capturedAt: 1_700_000_001_000,
  source: "imported_video",
  caption: "Opening clip",
};

describe("journal media and export", () => {
  beforeEach(() => {
    mocks.screenshotStatus.mockResolvedValue({
      supported: true,
      gameId: null,
      reason: "screenshot_no_game",
    });
    mocks.screenshotList.mockResolvedValue([shot]);
    mocks.screenshotImage.mockResolvedValue("data:image/jpeg;base64,AAAA");
    mocks.screenshotMedia.mockResolvedValue({
      shot,
      dataUrl: "data:image/jpeg;base64,AAAA",
    });
    mocks.journalExport.mockResolvedValue({
      saved: true,
      filename: "Symphonic-Rain-journal.md",
      entries: 1,
      photos: 1,
      concealed: 0,
    });
  });

  it("attaches a local screenshot to a checkpoint and saves its id", async () => {
    const user = userEvent.setup();
    mount();
    await user.click(await screen.findByRole("button", { name: "Add journal entry" }));
    await user.click(screen.getByRole("button", { name: "Attach screenshot or video" }));

    const picker = await screen.findByRole("dialog", {
      name: "Attach screenshot or video",
    });
    await user.click(
      await within(picker).findByRole("button", {
        name: "Attach this screenshot to Symphonic Rain",
      }),
    );

    // The chosen capture is painted in the form, and it alone is enough to save:
    // a media diary entry does not need a caption.
    const form = screen.getByRole("dialog", { name: "Add journal entry" });
    expect(
      await within(form).findByAltText(/Screenshot attached to a journal/),
    ).toBeInTheDocument();
    const save = within(form).getByRole("button", { name: "Save entry" });
    expect(save).toBeEnabled();
    await user.click(save);
    expect(mocks.save).toHaveBeenCalledWith(
      expect.objectContaining({ photo_image_id: "local-shot-1" }),
    );
  });

  it("lets readers filter and attach a local video clip", async () => {
    const user = userEvent.setup();
    mocks.screenshotList.mockResolvedValue([videoShot, shot]);
    mocks.screenshotImage.mockImplementation((id: string) =>
      Promise.resolve(
        id === "local-vid-1"
          ? "data:video/mp4;base64,AAAA"
          : "data:image/jpeg;base64,AAAA",
      ),
    );
    mocks.screenshotMedia.mockResolvedValue({
      shot: videoShot,
      dataUrl: "data:video/mp4;base64,AAAA",
    });

    mount();
    await user.click(await screen.findByRole("button", { name: "Add journal entry" }));
    await user.click(screen.getByRole("button", { name: "Attach screenshot or video" }));

    const picker = await screen.findByRole("dialog", {
      name: "Attach screenshot or video",
    });
    await user.click(await within(picker).findByRole("button", { name: "Videos" }));
    expect(
      within(picker).queryByRole("button", {
        name: "Attach this screenshot to Symphonic Rain",
      }),
    ).not.toBeInTheDocument();

    await user.click(
      within(picker).getByRole("button", {
        name: /Attach this video to Symphonic Rain/,
      }),
    );

    const form = screen.getByRole("dialog", { name: "Add journal entry" });
    expect(
      await within(form).findByRole("button", {
        name: "Play attached video from Symphonic Rain",
      }),
    ).toBeInTheDocument();
    await user.click(within(form).getByRole("button", { name: "Save entry" }));
    expect(mocks.save).toHaveBeenCalledWith(
      expect.objectContaining({ photo_image_id: "local-vid-1" }),
    );
  });

  it("renders a pinned local photo on an existing checkpoint, fetching each id once", async () => {
    // Distinct id avoids leaking into the module-level media cache while verifying one fetch per item.
    const pinned = { ...shot, id: "local-shot-999" };
    mocks.screenshotMedia.mockResolvedValue({
      shot: pinned,
      dataUrl: "data:image/jpeg;base64,AAAA",
    });
    mocks.context.mockResolvedValue({
      ...initial,
      entries: [{ ...entry, photo_image_id: "local-shot-999" }],
    });
    mount();
    expect(
      await screen.findByAltText(/Screenshot attached to a journal/),
    ).toBeInTheDocument();
    expect(mocks.screenshotMedia).toHaveBeenCalledWith("local-shot-999");
    // The same media on a second checkpoint must not be fetched again.
    mocks.screenshotMedia.mockClear();
    mocks.context.mockResolvedValue({
      ...initial,
      entries: [
        { ...entry, photo_image_id: "local-shot-999" },
        {
          ...entry,
          meta: { ...entry.meta, id: "note-2" },
          photo_image_id: "local-shot-999",
        },
      ],
    });
    fireEvent(window, new Event("focus"));
    await waitFor(() => expect(mocks.context).toHaveBeenCalledTimes(2));
    expect(mocks.screenshotMedia).not.toHaveBeenCalled();
  });

  it("imports a screenshot or video directly from the journal picker", async () => {
    const user = userEvent.setup();
    mocks.screenshotList.mockResolvedValueOnce([]).mockResolvedValueOnce([videoShot]);
    openMock.mockResolvedValue(["C:/clips/opening.mp4"]);
    mocks.screenshotImport.mockResolvedValue([videoShot]);

    mount();
    await user.click(await screen.findByRole("button", { name: "Add journal entry" }));
    await user.click(screen.getByRole("button", { name: "Attach screenshot or video" }));

    const picker = await screen.findByRole("dialog", {
      name: "Attach screenshot or video",
    });
    expect(
      await within(picker).findByText(/No screenshots or videos for this game yet/),
    ).toBeInTheDocument();

    await user.click(
      within(picker).getByRole("button", { name: "Import photo / video" }),
    );
    await waitFor(() =>
      expect(mocks.screenshotImport).toHaveBeenCalledWith("game-1", [
        "C:/clips/opening.mp4",
      ]),
    );
    expect(
      await within(picker).findByRole("button", {
        name: /Attach this video to Symphonic Rain/,
      }),
    ).toBeInTheDocument();
  });

  it("exports the journal in the format the reader picks", async () => {
    const user = userEvent.setup();
    mount();
    await user.click(await screen.findByRole("button", { name: "Export journal" }));
    const sheet = await screen.findByRole("dialog", { name: "Export journal" });
    await user.click(within(sheet).getByRole("button", { name: "Markdown (.md)" }));
    await waitFor(() =>
      expect(mocks.journalExport).toHaveBeenCalledWith("game-1", "markdown"),
    );
  });

  it("writes into the running session without waiting for it to end", async () => {
    mocks.trackingStatus.mockResolvedValue({
      game_id: "game-1",
      phase: "tracking",
      session_id: "live-1",
    });
    const user = userEvent.setup();
    mount();
    expect(await screen.findByText(/A session is running/)).toBeInTheDocument();
    await user.click(await screen.findByRole("button", { name: "Add journal entry" }));
    expect(
      screen.getByText(/written in the session that is running now/),
    ).toBeInTheDocument();
    await user.type(screen.getByLabelText("Story notes"), "Found the second key");
    await user.click(screen.getByRole("button", { name: "Save entry" }));
    expect(mocks.save).toHaveBeenCalledWith(
      expect.objectContaining({
        session_id: null,
        live_session_id: "live-1",
        note: "Found the second key",
      }),
    );
  });

  it("keeps the old session link when no run is open for this game", async () => {
    mocks.trackingStatus.mockResolvedValue({
      game_id: "another-game",
      phase: "tracking",
      session_id: "live-2",
    });
    const user = userEvent.setup();
    mount();
    await user.click(await screen.findByRole("button", { name: "Add journal entry" }));
    expect(screen.queryByText(/A session is running/)).not.toBeInTheDocument();
    await user.type(screen.getByLabelText("Story notes"), "After the session");
    await user.click(screen.getByRole("button", { name: "Save entry" }));
    expect(mocks.save).toHaveBeenCalledWith(
      expect.objectContaining({ session_id: "session-1", live_session_id: null }),
    );
  });
});
