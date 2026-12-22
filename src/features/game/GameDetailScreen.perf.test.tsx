import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes } from "react-router";

import { AppContext } from "@/app/AppProvider";
import { ContextMenuProvider } from "@/app/ContextMenuProvider";
import { useAppStore } from "@/app/store";
import * as useI18nMod from "@/app/useI18n";
import { CoverCard } from "@/components/CoverCard";
import { createTranslator } from "@/i18n";
import type { GameCard } from "@/lib/ipc/types";

const invokeCalls = vi.hoisted(() => [] as Array<{ cmd: string; args: unknown }>);

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args?: unknown) => {
    invokeCalls.push({ cmd, args });
    switch (cmd) {
      case "get_game":
        return makeCard();
      case "list_game_sessions":
        return {
          sessions: [
            {
              meta: { id: "s1", updated_at: 100, device_id_device: "d", deleted: false },
              game_id: "g1",
              chapter_id: null,
              source: "android",
              started_at: 1_700_000_000_000,
              ended_at: 1_700_000_600_000,
              counted_ms: 600_000,
              afk_ms: 0,
            },
          ],
          notePreviews: {},
          totalSessions: 1,
          countedMs: 600_000,
          afkMs: 0,
        };
      case "tracking_list_executables":
        return [];
      case "vndb_local_art":
        return {
          cover_data_url: "data:image/jpeg;base64,Y292ZXI=",
          backdrop_data_url: "data:image/jpeg;base64,YmFja2Ryb3A=",
        };
      case "vndb_detail":
        return {
          vn_id: "v1",
          title: "Test VN",
          alttitle: null,
          titles: [],
          aliases: [],
          length_minutes: 600,
          length: 3,
          length_votes: 10,
          description: "Desc",
          rating: 75,
          average: 75,
          votecount: 100,
          released: "2020-01-01",
          olang: "ja",
          devstatus: 0,
          languages: ["ja"],
          platforms: ["win"],
          tags: [],
          screenshots: [],
          developers: [],
          extlinks: [],
          characters: [],
        };
      case "launch_capability":
        return {
          canLaunch: true,
          emulator: "disabled",
          emulatorPath: null,
          configuredDir: null,
          guid: null,
          profiles: [],
          note: null,
        };
      case "tracking_status":
        return {
          available: false,
          unavailable_reason: "android",
          enabled: true,
          mode: "active_only",
          auto_resume_route: false,
          phase: "idle",
          game_id: null,
          session_id: null,
          active_ms: 0,
          afk_ms: 0,
          unfocused_ms: 0,
          chapter: null,
          candidates: [],
          probe_paused: false,
          probe_error: null,
        };
      case "reading_context":
        return { latestSession: null, entries: [], hasMore: false };
      case "tracking_android_apps":
        return Array.from({ length: 120 }, (_, i) => ({
          package: `com.app.${i}`,
          label: `App ${i}`,
        }));
      case "screenshot_list":
        return Array.from({ length: 10 }, (_, i) => ({
          id: `shot-${i}`,
          gameId: "g1",
          width: 1280,
          height: 720,
          capturedAt: 1_700_000_000_000 + i,
          source: "android_capture",
          caption: "",
        }));
      case "screenshot_image":
        return "data:image/jpeg;base64,AA==";
      case "screenshot_status":
        return { supported: true, gameId: "g1", reason: null };
      case "vndb_screenshots":
        return {
          shots: Array.from({ length: 15 }, (_, i) => ({
            image_id: `sf${i}`,
            vndb_url: `https://vndb.org/sf${i}`,
            src: "data:image/jpeg;base64,c2hhcnA=",
            blurred_src: "data:image/jpeg;base64,Ymx1cg==",
            sharp: true,
            explicit: i < 3,
            width: 640,
            height: 360,
          })),
          reported: 15,
          complete: true,
          pending: 0,
        };
      case "game_routes":
        return [];
      case "collections_list":
        return [];
      case "tracking_manual_status":
        return {
          active: false,
          running: false,
          game_id: null,
          chapter_id: null,
          route_id: null,
          elapsed_ms: 0,
          started_at_ms: null,
        };
      case "tracking_chapter_capability":
        return { supported: false, reason: "android", source: null };
      case "tracking_auto_route_status":
        return {
          game_id: "g1",
          route_id: null,
          route_name: null,
          chapter_id: null,
          chapter_name: null,
        };
      case "walkthrough_get":
        return null;
      case "walkthrough_search_candidate":
        return [];
      default:
        return null;
    }
  }),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => undefined) }));

const { GameDetailScreen } = await import("./GameDetailScreen");
const t = createTranslator("en");

function makeCard(): GameCard {
  return {
    game: {
      meta: { id: "g1", updated_at: 1, device_id_device: "d", deleted: false },
      title: "Test VN",
      title_original: null,
      vndb_id: "v1",
      status: "playing",
      rating: null,
      notes: "",
      length_minutes: 600,
      manual_playtime_ms: 0,
      accent_color: "#65d8c5",
      cover_url: "https://t.vndb.org/cv/00/100.jpg",
      cover_sexual: 0,
      cover_violence: 0,
      custom_cover_path: null,
      custom_cover_source_vndb: false,
      started_at: null,
      finished_at: null,
    },
    tracked_ms: 600_000,
    total_ms: 600_000,
    afk_ms: 0,
    unfocused_ms: 0,
  };
}

class MockIntersectionObserver {
  observe = vi.fn();
  unobserve = vi.fn();
  disconnect = vi.fn();
  takeRecords = vi.fn(() => []);
  constructor(_cb: IntersectionObserverCallback) {}
}

describe("GameDetailScreen perf baseline", () => {
  beforeEach(() => {
    invokeCalls.length = 0;
    vi.stubGlobal("IntersectionObserver", MockIntersectionObserver);
    useAppStore.setState({
      cards: [makeCard()],
      vndbDetails: {},
      refreshingVndb: [],
      platform: {
        os: "android",
        kind: "mobile",
        first_class: true,
        process_tracking: "unavailable",
        chapter_detection: "unavailable",
        discord_presence: "supported",
        cloud_sync: "unavailable",
      },
      prefs: {
        theme: "dark",
        language: "en",
        nsfw: "blur",
        reduce_effects: false,
      },
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("measures IPC calls on initial Android open, revisit from Library, and Notes typing renders", async () => {
    const i18nSpy = vi.spyOn(useI18nMod, "useI18n");

    const detail = render(
      <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
        <MemoryRouter initialEntries={["/game/g1"]}>
          <Routes>
            <Route path="/game/:id" element={<GameDetailScreen />} />
          </Routes>
        </MemoryRouter>
      </AppContext.Provider>,
    );

    await waitFor(() => {
      expect(screen.getByRole("heading", { name: "Test VN" })).toBeInTheDocument();
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 80));
    });

    const initialTotal = invokeCalls.length;

    const rendersBeforeType = i18nSpy.mock.calls.length;
    const notesBox = screen.getByLabelText("Notes");
    await userEvent.type(notesBox, "hello");
    const rendersFor5Chars = i18nSpy.mock.calls.length - rendersBeforeType;
    detail.unmount();

    // Measure Library CoverCard -> Detail revisit
    invokeCalls.length = 0;
    const lib = render(
      <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
        <ContextMenuProvider>
          <MemoryRouter>
            <CoverCard card={makeCard()} />
          </MemoryRouter>
        </ContextMenuProvider>
      </AppContext.Provider>,
    );
    await act(async () => {
      await new Promise((r) => setTimeout(r, 40));
    });
    lib.unmount();

    invokeCalls.length = 0;
    const revisit = render(
      <AppContext.Provider value={{ t, locale: "en", ready: true, bootError: null }}>
        <MemoryRouter initialEntries={["/game/g1"]}>
          <Routes>
            <Route path="/game/:id" element={<GameDetailScreen />} />
          </Routes>
        </MemoryRouter>
      </AppContext.Provider>,
    );
    await act(async () => {
      await new Promise((r) => setTimeout(r, 80));
    });
    const revisitArtCalls = invokeCalls.filter((c) => c.cmd === "vndb_local_art").length;
    const revisitLaunchCalls = invokeCalls.filter(
      (c) => c.cmd === "launch_capability",
    ).length;
    const revisitTotal = invokeCalls.length;
    revisit.unmount();

    // 13 includes the lazy collections_list call for the collection chips.
    expect(initialTotal).toBeLessThanOrEqual(13);
    expect(rendersFor5Chars).toBeLessThanOrEqual(10);
    expect(revisitTotal).toBeLessThanOrEqual(9);
    expect(revisitArtCalls).toBe(0);
    expect(revisitLaunchCalls).toBe(0);
  });
});
