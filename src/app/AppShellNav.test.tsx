import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { createTranslator, type Locale } from "@/i18n";
import { AppContext } from "./AppProvider";
import { useAppStore } from "./store";
import { AppShell } from "./AppShell";

vi.mock("@/lib/ipc/client", () => ({
  api: { uiPrefsSet: vi.fn().mockResolvedValue({ sidebar_compact: false }) },
  IpcError: class extends Error {},
}));
vi.mock("@/lib/ipc/screenshots", () => ({
  listenScreenshotShortcut: vi.fn(async () => () => {}),
}));
vi.mock("@/lib/ipc/screenTranslate", () => ({
  listenScreenTranslateNotice: vi.fn(async () => () => {}),
}));
vi.mock("@/components/Backdrop", () => ({ Backdrop: () => null, focusArt: vi.fn() }));
vi.mock("@/features/tracking/NowPlayingBar", () => ({ NowPlayingBar: () => null }));
vi.mock("@/features/library/AddGameSheet", () => ({ AddGameSheet: () => null }));
vi.mock("@/features/palette/CommandPalette", () => ({ CommandPalette: () => null }));

const t = createTranslator("en");

function PathProbe() {
  const { pathname } = useLocation();
  return <div data-testid="path">{pathname}</div>;
}

function renderShell(initial: string, translator = t, locale: Locale = "en") {
  return render(
    <AppContext.Provider value={{ t: translator, locale, ready: true, bootError: null }}>
      <MemoryRouter initialEntries={[initial]}>
        <Routes>
          <Route element={<AppShell />}>
            <Route path="/" element={<h1>Home screen</h1>} />
            <Route path="/library" element={<h1>Library screen</h1>} />
            <Route path="/stats" element={<h1>Stats screen</h1>} />
          </Route>
        </Routes>
        <PathProbe />
      </MemoryRouter>
    </AppContext.Provider>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  window.localStorage.clear();
  useAppStore.setState({
    paletteOpen: false,
    cards: [],
    toasts: [],
    startupPrefs: null,
    sidebarCompact: false,
  });
});

describe("app shell navigation", () => {
  it("lists Home first and Library at /library in the rail and mobile bar", () => {
    renderShell("/");
    const rail = screen
      .getAllByRole("navigation", { name: "VN Asyik" })
      .find((el) => el.classList.contains("rail"));
    expect(rail).toBeDefined();
    if (!rail) throw new Error("Expected desktop rail");
    const railLinks = within(rail).getAllByRole("link");
    expect(railLinks[0]).toHaveTextContent("Home");
    expect(railLinks[0]).toHaveAttribute("href", "/");
    expect(railLinks[1]).toHaveTextContent("Library");
    expect(railLinks[1]).toHaveAttribute("href", "/library");

    const bottom = screen
      .getAllByRole("navigation", { name: "VN Asyik" })
      .find((el) => el.classList.contains("bottomnav"));
    expect(bottom).toBeDefined();
    if (!bottom) throw new Error("Expected mobile bottom nav");
    const labels = within(bottom)
      .getAllByRole("link")
      .map((link) => link.textContent);
    expect(labels).toEqual(["Home", "Library", "Stats", "Settings"]);
    expect(within(bottom).getByRole("button", { name: "More" })).toBeInTheDocument();
  });

  it("keeps every Indonesian bottom-nav label in one span, including Perpustakaan", () => {
    renderShell("/", createTranslator("id"), "id");
    const bottom = screen
      .getAllByRole("navigation", { name: "VN Asyik" })
      .find((el) => el.classList.contains("bottomnav"));
    if (!bottom) throw new Error("Expected mobile bottom nav");
    const labels = within(bottom)
      .getAllByRole("link")
      .map((link) => {
        const label = link.querySelector(".bottomnav__label");
        expect(label).not.toBeNull();
        return label?.textContent ?? "";
      });
    expect(labels).toEqual(["Beranda", "Perpustakaan", "Statistik", "Pengaturan"]);
    const more = within(bottom).getByRole("button", { name: "Lainnya" });
    expect(more.querySelector(".bottomnav__label")?.textContent).toBe("Lainnya");
    expect(within(bottom).getByText("Perpustakaan")).toHaveClass("bottomnav__label");
  });

  it("navigates between Home and Library routes", async () => {
    renderShell("/");
    expect(screen.getByRole("heading", { name: "Home screen" })).toBeInTheDocument();
    const rail = screen
      .getAllByRole("navigation", { name: "VN Asyik" })
      .find((el) => el.classList.contains("rail"));
    if (!rail) throw new Error("Expected desktop rail");
    fireEvent.click(within(rail).getByRole("link", { name: "Library" }));
    await waitFor(() =>
      expect(screen.getByRole("heading", { name: "Library screen" })).toBeInTheDocument(),
    );
    expect(screen.getByTestId("path")).toHaveTextContent("/library");
  });

  it("does not scroll to top on /library so the library keeps its own restoration", async () => {
    const scrollTo = vi.fn();
    const original = HTMLElement.prototype.scrollTo;
    HTMLElement.prototype.scrollTo = scrollTo;
    try {
      renderShell("/stats");
      await waitFor(() => expect(scrollTo).toHaveBeenCalledWith({ top: 0 }));
      scrollTo.mockClear();
      const rail = screen
        .getAllByRole("navigation", { name: "VN Asyik" })
        .find((el) => el.classList.contains("rail"));
      if (!rail) throw new Error("Expected desktop rail");
      fireEvent.click(within(rail).getByRole("link", { name: "Library" }));
      await waitFor(() =>
        expect(screen.getByRole("heading", { name: "Library screen" })).toBeInTheDocument(),
      );
      expect(scrollTo).not.toHaveBeenCalled();
    } finally {
      HTMLElement.prototype.scrollTo = original;
    }
  });
});
