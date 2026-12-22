import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { AppContext } from "@/app/AppProvider";
import { useAppStore } from "@/app/store";
import { StoragePanel } from "@/features/settings/StoragePanel";
import { createTranslator } from "@/i18n";
import { api } from "@/lib/ipc/client";
import type { StorageUsageSummary } from "@/lib/ipc/types";

const sampleSummary: StorageUsageSummary = {
  totalBytes: 120 * 1024 * 1024,
  databaseBytes: 12 * 1024 * 1024,
  vndbCacheImagesBytes: 64 * 1024 * 1024,
  vndbCacheImageFiles: 420,
  userMediaBytes: 10 * 1024 * 1024,
  userMediaFiles: 18,
  screenTranslateBytes: 30 * 1024 * 1024,
  tempCacheBytes: 2 * 1024 * 1024,
  legacyAiBytes: 2 * 1024 * 1024,
  legacyAiPresent: true,
  expiredVndbCacheRows: 12,
};

function renderPanel() {
  return render(
    <AppContext.Provider
      value={{
        t: createTranslator("en"),
        locale: "en",
        refreshGames: vi.fn().mockResolvedValue(undefined),
        refreshPrefs: vi.fn().mockResolvedValue(undefined),
        refreshAppearance: vi.fn().mockResolvedValue(undefined),
      }}
    >
      <StoragePanel />
    </AppContext.Provider>,
  );
}

describe("StoragePanel", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    useAppStore.setState({ toasts: [] });
  });

  it("shows per-category usage and protects user media from cleanup", async () => {
    vi.spyOn(api, "storageUsageSummary").mockResolvedValue(sampleSummary);
    renderPanel();

    expect(await screen.findByText("120.0 MB")).toBeInTheDocument();
    expect(screen.getByText("Protected")).toBeInTheDocument();
    expect(screen.getByText(/Archived AI data/)).toBeInTheDocument();
  });

  it("requires confirmation before clearing VNDB cache", async () => {
    vi.spyOn(api, "storageUsageSummary").mockResolvedValue(sampleSummary);
    const clearSpy = vi.spyOn(api, "storageClearVndbCache").mockResolvedValue({
      freedBytes: 64 * 1024 * 1024,
      removedFiles: 420,
      summary: {
        ...sampleSummary,
        vndbCacheImagesBytes: 0,
        vndbCacheImageFiles: 0,
        totalBytes: 56 * 1024 * 1024,
      },
    });

    renderPanel();
    const clearBtn = await screen.findByRole("button", { name: "Clear cache" });
    fireEvent.click(clearBtn);
    expect(clearSpy).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await waitFor(() => {
      expect(clearSpy).toHaveBeenCalledTimes(1);
    });
    expect(await screen.findByText("56.0 MB")).toBeInTheDocument();
  });
});
