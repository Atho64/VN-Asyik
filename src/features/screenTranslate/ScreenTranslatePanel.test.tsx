import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import { AppContext } from "@/app/AppProvider";
import { useAppStore } from "@/app/store";
import { createTranslator } from "@/i18n";
import type { ScreenTranslateSnapshot } from "@/lib/ipc/types";
import { AiProviderPanel } from "@/features/settings/AiProviderPanel";
import { ScreenTranslatePanel } from "./ScreenTranslatePanel";

const snapshot: ScreenTranslateSnapshot = {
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
  localDataReady: false,
  localDataDownloading: false,
  localDataBytes: 0,
  localDataError: null,
  trackedGameId: null,
  trackedGameTitle: null,
  trackedGameCrop: null,
  lastResult: null,
  history: [],
  usage: {
    reported: true,
    requests: 2,
    promptTokens: 240,
    completionTokens: 60,
    totalTokens: 300,
  },
  busy: false,
  autoPaused: false,
  autoBudgetReached: false,
  lastError: null,
  android: null,
};

vi.mock("@/lib/ipc/client", () => ({
  api: {
    listGames: vi.fn(),
    screenTranslateSnapshot: vi.fn(),
    screenTranslateSaveSettings: vi.fn(),
    screenTranslateSetEnabled: vi.fn(),
    screenTranslateSaveApiKey: vi.fn(),
    screenTranslateClearApiKey: vi.fn(),
    screenTranslateSaveDisplay: vi.fn(),
    screenTranslateTestProvider: vi.fn(),
    screenTranslateListProviderModels: vi.fn(),
    screenTranslateDownloadModels: vi.fn(),
    screenTranslateDownloadLocalData: vi.fn(),
    screenTranslateSetAutoPaused: vi.fn(),
    screenTranslateAnkiStatus: vi.fn(),
    screenTranslateAndroidStart: vi.fn(),
    screenTranslateAndroidStop: vi.fn(),
    screenTranslateGetGlossary: vi.fn(),
    screenTranslateSaveGlossary: vi.fn(),
    screenTranslateImportVndbGlossary: vi.fn(),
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
  useAppStore.setState({ toasts: [] });
});

async function setupMocks() {
  const client = await import("@/lib/ipc/client");
  vi.mocked(client.api.listGames).mockResolvedValue([]);
  vi.mocked(client.api.screenTranslateGetGlossary).mockResolvedValue([]);
  vi.mocked(client.api.screenTranslateSaveGlossary).mockImplementation(
    async (_gameId, entries) => entries,
  );
  vi.mocked(client.api.screenTranslateImportVndbGlossary).mockResolvedValue({
    entries: [],
    added: 0,
    skipped: 0,
  });
  vi.mocked(client.api.screenTranslateSnapshot).mockResolvedValue(snapshot);
  vi.mocked(client.api.screenTranslateSaveSettings).mockImplementation(
    async (settings) => ({ ...snapshot, settings }),
  );
  vi.mocked(client.api.screenTranslateTestProvider).mockResolvedValue({
    latencyMs: 123,
  });
  vi.mocked(client.api.screenTranslateListProviderModels).mockResolvedValue([
    "demo-model",
    "gpt-x",
  ]);
  vi.mocked(client.api.screenTranslateSaveApiKey).mockResolvedValue({
    ...snapshot,
    profileKeys: [{ profileId: "default", hasKey: true, keyPreview: "sk-t...7890" }],
  });
  return client.api;
}

async function renderPanel() {
  const api = await setupMocks();
  render(
    <AppContext.Provider
      value={{ t: createTranslator("en"), locale: "en", ready: true, bootError: null }}
    >
      <ScreenTranslatePanel />
    </AppContext.Provider>,
  );
  await screen.findByRole("heading", { name: "Screen Translate" });
  return api;
}

async function renderAiPanel() {
  const api = await setupMocks();
  render(
    <AppContext.Provider
      value={{ t: createTranslator("en"), locale: "en", ready: true, bootError: null }}
    >
      <AiProviderPanel />
    </AppContext.Provider>,
  );
  await screen.findByRole("heading", { name: "AI Provider" });
  return api;
}

describe("ScreenTranslatePanel", () => {
  it("shows the honest unsupported notice on Linux", async () => {
    const client = await import("@/lib/ipc/client");
    vi.mocked(client.api.screenTranslateSnapshot).mockResolvedValue({
      ...snapshot,
      platform: "linux",
      supported: false,
      unsupportedReason: "platform_unsupported",
    });
    render(
      <AppContext.Provider
        value={{ t: createTranslator("en"), locale: "en", ready: true, bootError: null }}
      >
        <ScreenTranslatePanel />
      </AppContext.Provider>,
    );
    expect(await screen.findByText("Not supported on this platform")).toBeInTheDocument();
    expect(screen.queryByLabelText("Base URL")).toBeNull();
  });

  it("saves edited provider settings and tests the saved connection", async () => {
    const user = userEvent.setup();
    const api = await renderAiPanel();
    const baseUrl = screen.getByLabelText("Base URL");
    await user.clear(baseUrl);
    await user.type(baseUrl, "https://api.example.com/v1");
    const model = screen.getByLabelText("Model");
    await user.clear(model);
    await user.type(model, "new-model");
    await user.click(screen.getByRole("button", { name: "Save provider settings" }));
    await waitFor(() =>
      expect(api.screenTranslateSaveSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          activeProfileId: "default",
          profiles: [
            expect.objectContaining({
              id: "default",
              baseUrl: "https://api.example.com/v1",
              model: "new-model",
            }),
          ],
        }),
      ),
    );
    await user.click(screen.getByRole("button", { name: "Test connection" }));
    await waitFor(() => expect(api.screenTranslateTestProvider).toHaveBeenCalledTimes(1));
    await waitFor(() =>
      expect(useAppStore.getState().toasts.at(-1)?.message).toBe(
        "Connection works in 123 ms.",
      ),
    );
  });

  it("fetches the provider model list and picks a model into the field", async () => {
    const user = userEvent.setup();
    const api = await renderAiPanel();
    expect(screen.queryByLabelText("Choose a fetched model…")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Fetch models" }));
    await waitFor(() =>
      expect(api.screenTranslateListProviderModels).toHaveBeenCalledTimes(1),
    );
    const picker = await screen.findByLabelText("Choose a fetched model…");
    expect(screen.getByLabelText("Model")).toHaveValue("demo-model");
    await user.selectOptions(picker, "gpt-x");
    expect(screen.getByLabelText("Model")).toHaveValue("gpt-x");
    await waitFor(() =>
      expect(useAppStore.getState().toasts.at(-1)?.message).toBe("2 models found."),
    );
  });

  it("keeps the free-text field when the provider returns no models", async () => {
    const user = userEvent.setup();
    const api = await renderAiPanel();
    vi.mocked(api.screenTranslateListProviderModels).mockResolvedValue([]);
    await user.click(screen.getByRole("button", { name: "Fetch models" }));
    await waitFor(() =>
      expect(useAppStore.getState().toasts.at(-1)?.message).toBe(
        "The provider returned no models.",
      ),
    );
    expect(screen.queryByLabelText("Choose a fetched model…")).toBeNull();
    const model = screen.getByLabelText("Model");
    await user.type(model, "x");
    expect(model).toHaveValue("demo-modelx");
  });

  it("offers English, Indonesian, and a typed custom target language", async () => {
    const user = userEvent.setup();
    const api = await renderPanel();
    const language = screen.getByLabelText("Target language") as HTMLSelectElement;
    expect(Array.from(language.options).map((option) => option.text)).toEqual([
      "English",
      "Indonesian",
      "Custom…",
    ]);
    expect(screen.queryByLabelText("Custom language")).toBeNull();
    await user.selectOptions(language, "custom");
    expect(language).toHaveValue("custom");
    const custom = screen.getByLabelText("Custom language");
    expect(custom).toHaveValue("");
    expect(custom).toHaveAttribute("maxlength", "48");
    await user.type(custom, "French");
    expect(screen.getByLabelText("Custom language")).toHaveValue("French");
    await user.click(screen.getByRole("button", { name: "Save provider settings" }));
    await waitFor(() =>
      expect(api.screenTranslateSaveSettings).toHaveBeenCalledWith(
        expect.objectContaining({ targetLanguage: "French" }),
      ),
    );
  });

  it("stores a pasted key through the credential command and shows the masked preview", async () => {
    const user = userEvent.setup();
    const api = await renderAiPanel();
    await user.type(screen.getByLabelText("API key"), "sk-live-key-123456");
    await user.click(screen.getByRole("button", { name: "Save key" }));
    await waitFor(() =>
      expect(api.screenTranslateSaveApiKey).toHaveBeenCalledWith(
        "default",
        "sk-live-key-123456",
      ),
    );
    expect(await screen.findByText("Stored key: sk-t...7890")).toBeInTheDocument();
    expect(screen.getByLabelText("API key")).toHaveValue("");
  });

  it("shows session tokens only when the provider reported usage", async () => {
    await renderPanel();
    expect(screen.getByRole("heading", { name: "Session tokens" })).toBeInTheDocument();
    expect(screen.getByText("2 requests · 300 tokens")).toBeInTheDocument();
  });

  it("allows downloading OCR models and offline dictionary without an API key", async () => {
    const client = await import("@/lib/ipc/client");
    const noKeySnapshot = {
      ...snapshot,
      profileKeys: [{ profileId: "default", hasKey: false, keyPreview: null }],
      modelReady: false,
    };
    vi.mocked(client.api.screenTranslateSnapshot).mockResolvedValue(noKeySnapshot);
    vi.mocked(client.api.screenTranslateDownloadModels).mockResolvedValue({
      ...noKeySnapshot,
      modelReady: true,
    });
    vi.mocked(client.api.screenTranslateDownloadLocalData).mockResolvedValue({
      ...noKeySnapshot,
      localDataReady: true,
    });
    render(
      <AppContext.Provider
        value={{ t: createTranslator("en"), locale: "en", ready: true, bootError: null }}
      >
        <ScreenTranslatePanel />
      </AppContext.Provider>,
    );
    const modelBtn = await screen.findByRole("button", { name: "Download OCR model" });
    const dictBtn = screen.getByRole("button", { name: "Download dictionary & pitch" });
    expect(modelBtn).toBeEnabled();
    expect(dictBtn).toBeEnabled();
    await userEvent.click(modelBtn);
    await userEvent.click(dictBtn);
    expect(client.api.screenTranslateDownloadModels).toHaveBeenCalledTimes(1);
    expect(client.api.screenTranslateDownloadLocalData).toHaveBeenCalledTimes(1);
  });

  it("saves display, auto-mode, and Anki settings and probes AnkiConnect", async () => {
    const user = userEvent.setup();
    const api = await renderPanel();
    vi.mocked(api.screenTranslateAnkiStatus).mockResolvedValue({
      available: true,
      version: 6,
      decks: ["VN Asyik"],
      models: ["Basic"],
      androidIntentOnly: false,
      error: null,
    });
    await user.selectOptions(screen.getByLabelText("Furigana script"), "romaji");
    await user.selectOptions(screen.getByLabelText("Translation position"), "nearDialog");
    await user.click(screen.getByRole("button", { name: "Test Anki connection" }));
    await waitFor(() =>
      expect(api.screenTranslateSaveSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          furiganaMode: "romaji",
          translationPosition: "nearDialog",
        }),
      ),
    );
    expect(api.screenTranslateAnkiStatus).toHaveBeenCalledTimes(1);
    expect(
      await screen.findByText("Connected (1 decks, 1 note types)."),
    ).toBeInTheDocument();
  });

  it("shows Anki setup instructions and actionable unreachable message", async () => {
    const user = userEvent.setup();
    const api = await renderPanel();
    expect(screen.getByText(/2055492159/)).toBeInTheDocument();
    vi.mocked(api.screenTranslateAnkiStatus).mockResolvedValue({
      available: false,
      version: null,
      decks: [],
      models: [],
      androidIntentOnly: false,
      error: "raw error",
    });
    await user.click(screen.getByRole("button", { name: "Test Anki connection" }));
    expect(
      await screen.findByText(/Could not reach AnkiConnect\. Open Anki Desktop/),
    ).toBeInTheDocument();
  });

  it("creates a second profile from a preset and stores its key under that profile id", async () => {
    const user = userEvent.setup();
    const api = await renderAiPanel();
    await user.click(screen.getByRole("button", { name: "Add profile" }));
    const profileSelect = screen.getByLabelText("Provider profile") as HTMLSelectElement;
    expect(profileSelect.options).toHaveLength(2);
    const newProfileId = profileSelect.value;
    expect(newProfileId).not.toBe("default");
    await user.selectOptions(screen.getByLabelText("Preset"), "deepseek");
    expect(screen.getByLabelText("Base URL")).toHaveValue("https://api.deepseek.com/v1");
    expect(screen.getByLabelText("Model")).toHaveValue("deepseek-chat");
    const profileNameInput = screen.getByLabelText("Profile name");
    await user.clear(profileNameInput);
    await user.type(profileNameInput, "Nihongo");
    await user.type(screen.getByLabelText("API key"), "sk-second-123456");
    await user.click(screen.getByRole("button", { name: "Save key" }));
    await waitFor(() =>
      expect(api.screenTranslateSaveSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          activeProfileId: newProfileId,
          profiles: [
            expect.objectContaining({ id: "default" }),
            expect.objectContaining({
              id: newProfileId,
              name: "Nihongo",
              baseUrl: "https://api.deepseek.com/v1",
              model: "deepseek-chat",
            }),
          ],
        }),
      ),
    );
    await waitFor(() =>
      expect(api.screenTranslateSaveApiKey).toHaveBeenCalledWith(
        newProfileId,
        "sk-second-123456",
      ),
    );
  });

  it("keeps one profile and selects the remaining profile when deleting", async () => {
    const user = userEvent.setup();
    await renderAiPanel();
    const deleteButton = screen.getByRole("button", { name: "Delete profile" });
    expect(deleteButton).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Add profile" }));
    expect(deleteButton).toBeEnabled();
    await user.click(deleteButton);
    const select = screen.getByLabelText("Provider profile") as HTMLSelectElement;
    expect(select.options).toHaveLength(1);
    expect(select.value).toBe("default");
    expect(deleteButton).toBeDisabled();
  });

  it("edits the text area with stepped fields and a live preview instead of sliders", async () => {
    const user = userEvent.setup();
    const api = await renderPanel();
    expect(screen.queryByRole("slider")).toBeNull();
    const preview = screen.getByRole("img", { name: "Text area preview" });
    const box = () =>
      preview.querySelector<HTMLElement>(".screen-translate-crop-preview__box");
    expect(box()?.style.left).toBe("5%");
    expect(box()?.style.width).toBe("90%");
    const left = screen.getByLabelText("Left");
    expect(left).toHaveAttribute("type", "text");
    expect(left).toHaveValue("5");
    await user.click(screen.getByRole("button", { name: "Increase Left by 1%" }));
    expect(left).toHaveValue("6");
    expect(box()?.style.left).toBe("6%");
    expect(box()?.style.width).toBe("89%");
    await user.clear(left);
    await user.type(left, "12");
    expect(left).toHaveValue("12");
    await user.type(left, "abc");
    expect(left).toHaveValue("12");
    expect(box()?.style.left).toBe("12%");
    expect(box()?.style.width).toBe("83%");
    await user.click(screen.getByRole("button", { name: "Save text area settings" }));
    await waitFor(() =>
      expect(api.screenTranslateSaveSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          crop: { left: 0.12, top: 0.58, right: 0.95, bottom: 0.94 },
        }),
      ),
    );
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Reset to default" })).toBeEnabled(),
    );
    await user.click(screen.getByRole("button", { name: "Reset to default" }));
    expect(left).toHaveValue("5");
    expect(box()?.style.left).toBe("5%");
  });

  it("saves previous context lines including 0 to disable context", async () => {
    const user = userEvent.setup();
    const api = await renderPanel();
    const input = screen.getByLabelText("Previous context lines");
    expect(input).toHaveValue(4);
    await user.clear(input);
    await user.type(input, "0");
    await user.click(screen.getByRole("button", { name: "Save provider settings" }));
    await waitFor(() =>
      expect(api.screenTranslateSaveSettings).toHaveBeenCalledWith(
        expect.objectContaining({ contextLines: 0 }),
      ),
    );
  });
});
