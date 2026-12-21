import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import { AppContext } from "@/app/AppProvider";
import { createTranslator } from "@/i18n";
import type { CapturePreview, ScreenTranslateSnapshot } from "@/lib/ipc/types";
import { ScreenTranslateOverlay, ScreenTranslatePaint } from "./ScreenTranslateOverlay";

const result = {
  id: "r1",
  gameId: "g1",
  gameTitle: "Test VN",
  sourceText: "今日はいい天気",
  lines: [
    {
      text: "今日はいい天気",
      bbox: { x: 0.1, y: 0.6, width: 0.8, height: 0.1 },
      chars: [],
      vertical: false,
    },
  ],
  words: [
    {
      surface: "今日",
      reading: "きょう",
      romaji: "kyou",
      pitch: "1",
      explanation: "Menunjuk waktu saat ini.",
      dictionary: "today; this day",
      ruby: {
        text: "きょう",
        romaji: "kyou",
        bbox: { x: 0.1, y: 0.6, width: 0.2, height: 0.1 },
      },
      meaning: "hari ini (konteks)",
      bbox: { x: 0.1, y: 0.6, width: 0.2, height: 0.1 },
    },
    {
      surface: "天気",
      reading: "てんき",
      romaji: "tenki",
      pitch: null,
      explanation: "",
      dictionary: "",
      meaning: "cuaca",
      bbox: { x: 0.5, y: 0.6, width: 0.2, height: 0.1 },
    },
  ],
  translation: "Hari ini cuacanya bagus.",
  sentenceNote: "Kalimat percakapan santai.",
  grammar: [
    {
      pattern: "〜は",
      explanation: "Menandai topik kalimat (hari ini).",
    },
  ],
  offlineOnly: false,
  targetLanguage: "id",
  ocrMs: 96,
  analysisMs: 420,
  captureMs: 30,
  usage: { promptTokens: 100, completionTokens: 20, totalTokens: 120 },
  createdAtMs: 1_700_000_000_000,
};

const preview: CapturePreview = {
  gameId: "g1",
  gameTitle: "Test VN",
  width: 1920,
  height: 1080,
  source: "windows_window",
  crop: { x: 0.05, y: 0.58, width: 0.9, height: 0.36 },
  previewDataUrl: "data:image/jpeg;base64,AAAA",
  overlayScale: 1.5,
};

function snapshot(
  overrides: Partial<ScreenTranslateSnapshot> = {},
): ScreenTranslateSnapshot {
  return {
    settings: {
      enabled: true,
      activeProfileId: "default",
      profiles: [
        {
          id: "default",
          name: "Demo profile",
          baseUrl: "https://provider.example/v1",
          model: "demo-model",
        },
      ],
      targetLanguage: "id",
      contextLines: 4,
      crop: { left: 0.05, top: 0.58, right: 0.95, bottom: 0.94 },
      showFurigana: true,
      showTranslation: true,
      showGrammar: true,
      furiganaMode: "kana",
      translationPosition: "auto",
      anki: {
        url: "http://127.0.0.1:8765",
        deck: "VN Asyik",
        model: "Basic",
        fieldExpression: "Expression",
        fieldReading: "Reading",
        fieldMeaning: "Meaning",
        fieldSentence: "Sentence",
        fieldTranslation: "Translation",
        fieldExplanation: "Explanation",
      },
      autoMode: false,
      autoIntervalMs: 400,
      autoSettleMs: 700,
      autoMinCooldownMs: 2000,
      autoMaxRequests: 60,
      autoMaxTokens: 50000,
    },
    profileKeys: [{ profileId: "default", hasKey: true, keyPreview: "sk-t...7890" }],
    platform: "windows",
    supported: true,
    unsupportedReason: null,
    hotkey: "Ctrl+Shift+O",
    modelReady: true,
    modelDownloading: false,
    modelBytes: 45_970_040,
    modelError: null,
    localDataReady: true,
    localDataDownloading: false,
    localDataBytes: 4_689_496,
    localDataError: null,
    trackedGameId: "g1",
    trackedGameTitle: "Test VN",
    trackedGameCrop: null,
    lastResult: result,
    history: [
      {
        id: "r1",
        gameId: "g1",
        gameTitle: "Test VN",
        sourceText: "今日はいい天気",
        translation: "Hari ini cuacanya bagus.",
        ocrMs: 96,
        analysisMs: 420,
        captureMs: 30,
        createdAtMs: 1_700_000_000_000,
      },
    ],
    usage: {
      reported: true,
      requests: 1,
      promptTokens: 100,
      completionTokens: 20,
      totalTokens: 120,
    },
    busy: false,
    autoPaused: false,
    autoBudgetReached: false,
    lastError: null,
    android: null,
    ...overrides,
  };
}

vi.mock("@/lib/ipc/screenTranslate", () => ({
  listenScreenTranslateState: vi.fn(() => Promise.resolve(() => undefined)),
}));

vi.mock("@/lib/ipc/client", () => ({
  api: {
    screenTranslateSnapshot: vi.fn(),
    screenTranslateAnalyze: vi.fn(),
    screenTranslateSaveDisplay: vi.fn(),
    screenTranslateSetHitRegions: vi.fn(),
    screenTranslateCapturePreview: vi.fn(),
    screenTranslateSetGameCrop: vi.fn(),
    screenTranslateClearGameCrop: vi.fn(),
    screenTranslateSetAutoPaused: vi.fn(),
    screenTranslateSpeak: vi.fn(),
    screenTranslateAnkiAdd: vi.fn(),
  },
  IpcError: class IpcError extends Error {
    readonly code: string;
    constructor(code: string, message: string) {
      super(message);
      this.code = code;
    }
  },
}));

beforeEach(() => {
  vi.clearAllMocks();
});

async function renderOverlay(state: ScreenTranslateSnapshot = snapshot()) {
  const client = await import("@/lib/ipc/client");
  vi.mocked(client.api.screenTranslateSnapshot).mockResolvedValue(state);
  vi.mocked(client.api.screenTranslateSetHitRegions).mockResolvedValue();
  vi.mocked(client.api.screenTranslateAnalyze).mockResolvedValue(result);
  vi.mocked(client.api.screenTranslateCapturePreview).mockResolvedValue(preview);
  vi.mocked(client.api.screenTranslateSetGameCrop).mockResolvedValue(state);
  vi.mocked(client.api.screenTranslateSetAutoPaused).mockResolvedValue(state);
  vi.mocked(client.api.screenTranslateSpeak).mockResolvedValue();
  vi.mocked(client.api.screenTranslateAnkiAdd).mockResolvedValue();
  render(
    <AppContext.Provider
      value={{ t: createTranslator("en"), locale: "en", ready: true, bootError: null }}
    >
      <ScreenTranslateOverlay />
      <ScreenTranslatePaint />
    </AppContext.Provider>,
  );
  return client.api;
}

describe("ScreenTranslateOverlay", () => {
  it("starts with two controls and no panel", async () => {
    await renderOverlay(snapshot({ lastResult: null, history: [] }));
    expect(await screen.findByRole("button", { name: "Analyze" })).toHaveAttribute(
      "title",
      expect.stringContaining("Ctrl+Shift+O"),
    );
    expect(screen.getAllByRole("button")).toHaveLength(2);
    expect(document.querySelector(".screen-translate-card")).toBeNull();
  });

  it("paints ruby and passive hover meaning, and pins interactive actions only on click", async () => {
    const api = await renderOverlay();
    const word = await screen.findByRole("button", { name: "今日 きょう" });
    expect(word).toHaveStyle({ left: "10.000%", top: "60.000%" });
    const ruby = await screen.findByText("きょう");
    expect(ruby.parentElement).toHaveClass("screen-translate-ruby");
    expect(ruby.parentElement).toHaveStyle({ left: "10.000%", top: "60.000%" });
    expect(ruby.closest("[data-hit]")).toBeNull();
    const caption = screen
      .getByText(result.translation)
      .closest(".screen-translate-caption");
    expect(caption).toBeTruthy();
    expect(caption).not.toHaveTextContent(result.sentenceNote);
    expect(caption).not.toHaveTextContent("Grammar");
    expect(caption).not.toHaveTextContent("〜は");
    expect(screen.queryByRole("tooltip")).toBeNull();
    fireEvent.mouseEnter(word);
    const tip = await screen.findByRole("tooltip");
    expect(document.querySelector(".screen-translate-caption")).toBeNull();
    expect(tip).toHaveTextContent("hari ini (konteks)");
    expect(tip).toHaveTextContent("Menunjuk waktu saat ini.");
    expect(tip).toHaveTextContent("Dict (EN) · today; this day");
    expect(tip).toHaveTextContent("[1]");
    expect(tip).not.toHaveTextContent("〜は");
    expect(tip.style.left).toContain("20%");
    expect(tip.closest("[data-hit]")).toBeNull();
    fireEvent.mouseLeave(word);
    await waitFor(() => expect(screen.queryByRole("tooltip")).toBeNull());
    expect(document.querySelector(".screen-translate-caption")).not.toBeNull();

    fireEvent.click(word);
    fireEvent.mouseLeave(word);
    const pinned = await screen.findByRole("dialog", { name: "今日" });
    expect(document.querySelector(".screen-translate-caption")).toBeNull();
    expect(pinned.closest("[data-hit]")).toBeNull();
    expect(pinned).not.toHaveTextContent("〜は");
    const speakBtn = await screen.findByRole("button", { name: "Speak word" });
    expect(speakBtn.closest("[data-hit]")).toHaveClass("screen-translate-pinned-actions");
    await userEvent.click(speakBtn);
    expect(api.screenTranslateSpeak).toHaveBeenCalledWith("きょう");
    await userEvent.click(screen.getByRole("button", { name: "+ Anki" }));
    expect(api.screenTranslateAnkiAdd).toHaveBeenCalledWith(
      expect.objectContaining({
        expression: "今日",
        reading: "きょう",
      }),
    );
    expect(await screen.findByText('Added "今日" to deck VN Asyik.')).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "今日" })).toBeNull(),
    );
    expect(document.querySelector(".screen-translate-caption")).not.toBeNull();

    await userEvent.click(screen.getByRole("button", { name: "More tools" }));
    await userEvent.click(screen.getByRole("button", { name: "History" }));
    expect(document.querySelector(".screen-translate-caption")).toBeNull();
    expect(screen.getByText("OCR 96 ms · AI 420 ms")).toBeInTheDocument();
    expect(screen.queryByText("〜は")).toBeNull();
    await userEvent.click(screen.getByRole("tab", { name: "Grammar" }));
    expect(screen.getByText("〜は")).toBeInTheDocument();
    expect(screen.queryByText("OCR 96 ms · AI 420 ms")).toBeNull();
    await userEvent.click(screen.getByRole("tab", { name: "Furigana" }));
    expect(screen.getByRole("tabpanel")).toHaveTextContent("hari ini (konteks)");
    expect(screen.queryByText("〜は")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    await waitFor(() =>
      expect(document.querySelector(".screen-translate-caption")).not.toBeNull(),
    );
  });

  it("renders romaji furigana, custom translation position, and omits missing pitch", async () => {
    const base = snapshot();
    await renderOverlay(
      snapshot({
        settings: {
          ...base.settings,
          furiganaMode: "romaji",
          translationPosition: "top",
        },
      }),
    );
    const romajiRuby = await screen.findByText("kyou");
    expect(romajiRuby.parentElement).toHaveClass("screen-translate-ruby");
    const caption = screen
      .getByText(result.translation)
      .closest(".screen-translate-caption");
    expect(caption).toHaveAttribute("data-top", "true");
    expect(caption).not.toHaveTextContent("〜は");

    const weatherWord = screen.getByRole("button", { name: "天気 てんき" });
    fireEvent.mouseEnter(weatherWord);
    const tip = await screen.findByRole("tooltip");
    expect(tip.querySelector(".screen-translate-pitch")).toBeNull();
    fireEvent.mouseLeave(weatherWord);

    await userEvent.click(screen.getByRole("button", { name: "More tools" }));
    await userEvent.click(screen.getByRole("button", { name: "Grammar" }));
    expect(await screen.findByText("〜は")).toBeInTheDocument();
  });

  it("exposes auto-mode pause toggle when auto mode is enabled", async () => {
    const base = snapshot();
    const api = await renderOverlay(
      snapshot({
        settings: { ...base.settings, autoMode: true },
      }),
    );
    const pauseBtn = await screen.findByRole("button", { name: "Pause auto" });
    await userEvent.click(pauseBtn);
    expect(api.screenTranslateSetAutoPaused).toHaveBeenCalledWith(true);
  });

  it("publishes physical word and toolbar rectangles only at 150% scaling", async () => {
    const api = await renderOverlay();
    await screen.findByText(result.translation);
    const elements = Array.from(document.querySelectorAll("[data-hit]"));
    expect(elements.map((el) => el.className)).toEqual([
      "screen-translate-toolbar",
      "screen-translate-word",
      "screen-translate-word",
    ]);
    vi.stubGlobal("devicePixelRatio", 1.5);
    try {
      elements.forEach((el, index) =>
        vi
          .spyOn(el, "getBoundingClientRect")
          .mockReturnValue(new DOMRect(10 + 100 * index, 20, 40, 30)),
      );
      fireEvent(window, new Event("resize"));
      expect(api.screenTranslateSetHitRegions).toHaveBeenLastCalledWith(
        [15, 165, 315].map((x) => ({ x, y: 30, width: 60, height: 45 })),
      );
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("keeps the caption off low dialogue even when segmentation is unavailable", async () => {
    await renderOverlay(
      snapshot({
        lastResult: {
          ...result,
          words: [],
          lines: [
            { ...result.lines[0]!, bbox: { x: 0.1, y: 0.9, width: 0.7, height: 0.08 } },
          ],
        },
      }),
    );
    expect(
      (await screen.findByText(result.translation)).closest(".screen-translate-caption"),
    ).toHaveAttribute("data-top", "true");
    expect(document.querySelectorAll("[data-hit]")).toHaveLength(1);
  });

  it("clears stale word targets while loading and on error", async () => {
    await renderOverlay(snapshot({ busy: true }));
    await screen.findByRole("button", { name: "Reading the screen…" });
    expect(document.querySelectorAll("[data-hit]")).toHaveLength(1);
    expect(document.querySelector(".screen-translate-word")).toBeNull();
  });

  it("leaves error text click-through", async () => {
    await renderOverlay(
      snapshot({ lastError: { code: "screen_translate_no_text", message: "No text" } }),
    );
    expect((await screen.findByRole("alert")).closest("[data-hit]")).toBeNull();
    expect(document.querySelectorAll("[data-hit]")).toHaveLength(1);
  });

  it("toggles translation through the persisted display command", async () => {
    const api = await renderOverlay();
    const next = snapshot({
      settings: { ...snapshot().settings, showTranslation: false },
    });
    vi.mocked(api.screenTranslateSaveDisplay).mockResolvedValue(next);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "More tools" }));
    const toggle = await screen.findByRole("button", { name: "Translation" });
    await user.click(toggle);
    expect(api.screenTranslateSaveDisplay).toHaveBeenCalledWith(true, false, true);
    await waitFor(() =>
      expect(screen.queryByText("Hari ini cuacanya bagus.")).toBeNull(),
    );
  });

  it("omits empty grammar points and hides grammar tab when toggled off", async () => {
    const base = snapshot();
    await renderOverlay(
      snapshot({
        lastResult: { ...result, grammar: [] },
      }),
    );
    await screen.findByText(result.translation);
    await userEvent.click(screen.getByRole("button", { name: "More tools" }));
    await userEvent.click(screen.getByRole("button", { name: "Grammar" }));
    expect(
      await screen.findByText("No grammar points for this line."),
    ).toBeInTheDocument();

    cleanup();

    await renderOverlay(
      snapshot({
        settings: { ...base.settings, showGrammar: false },
      }),
    );
    await userEvent.click(await screen.findByRole("button", { name: "More tools" }));
    expect(screen.queryByRole("button", { name: "Grammar" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "History" }));
    expect(screen.queryByRole("tab", { name: "Grammar" })).toBeNull();
    expect(screen.queryByText("〜は")).toBeNull();
  });

  it("runs analysis from the overlay button", async () => {
    const api = await renderOverlay();
    await userEvent.click(await screen.findByRole("button", { name: "Analyze" }));
    expect(api.screenTranslateAnalyze).toHaveBeenCalledTimes(1);
  });

  it("shows the raw capture test image and crop box", async () => {
    const api = await renderOverlay();
    await userEvent.click(await screen.findByRole("button", { name: "More tools" }));
    await userEvent.click(await screen.findByRole("button", { name: "Test capture" }));
    expect(api.screenTranslateCapturePreview).toHaveBeenCalledTimes(1);
    const image = await screen.findByAltText("Raw capture of the game screen");
    expect(image).toHaveAttribute("width", "1920");
    expect(image).toHaveAttribute("height", "1080");
    expect(screen.getByText(/Raw capture test/)).toBeInTheDocument();
  });

  it("saves a per-game crop from the overlay editor", async () => {
    const api = await renderOverlay();
    await userEvent.click(await screen.findByRole("button", { name: "More tools" }));
    await userEvent.click(await screen.findByRole("button", { name: "Text area" }));
    expect(screen.queryByRole("slider")).toBeNull();
    expect(screen.getByLabelText("Left")).toHaveValue("5");
    const preview = screen.getByRole("img", { name: "Text area preview" });
    await userEvent.click(screen.getByRole("button", { name: "Increase Left by 1%" }));
    expect(screen.getByLabelText("Left")).toHaveValue("6");
    const box = preview.querySelector<HTMLElement>(".screen-translate-crop-preview__box");
    expect(box?.style.left).toBe("6%");
    await userEvent.click(
      await screen.findByRole("button", { name: "Save crop for this game" }),
    );
    expect(api.screenTranslateSetGameCrop).toHaveBeenCalledWith("g1", {
      left: 0.06,
      top: 0.58,
      right: 0.95,
      bottom: 0.94,
    });
    expect(await screen.findByText("Crop saved for this game.")).toBeInTheDocument();
  });
});
