import { useRef } from "react";
import { act, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useNearViewport } from "./useNearViewport";

function Probe({ force = false }: { force?: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  const near = useNearViewport(ref, "300px", force);
  return <div ref={ref}>{near ? "near" : "far"}</div>;
}

describe("useNearViewport", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("defers until IntersectionObserver reports intersection", () => {
    let callback: IntersectionObserverCallback | null = null;
    const disconnect = vi.fn();
    class StubObserver {
      observe = vi.fn();
      disconnect = disconnect;
      unobserve = vi.fn();
      takeRecords = vi.fn(() => []);
      constructor(cb: IntersectionObserverCallback) {
        callback = cb;
      }
    }
    vi.stubGlobal("IntersectionObserver", StubObserver);

    render(<Probe />);
    expect(screen.getByText("far")).toBeInTheDocument();

    act(() => {
      callback?.(
        [{ isIntersecting: true } as IntersectionObserverEntry],
        {} as IntersectionObserver,
      );
    });
    expect(screen.getByText("near")).toBeInTheDocument();
    expect(disconnect).toHaveBeenCalled();
  });

  it("becomes near immediately when force is true", () => {
    class StubObserver {
      observe = vi.fn();
      disconnect = vi.fn();
      unobserve = vi.fn();
      takeRecords = vi.fn(() => []);
    }
    vi.stubGlobal("IntersectionObserver", StubObserver);

    render(<Probe force />);
    expect(screen.getByText("near")).toBeInTheDocument();
  });
});
