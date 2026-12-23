import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import {
  AnimatedTabPanel,
  SlidingTabList,
  useDirectionalKey,
} from "./TabMotion";

const ORDER = ["first", "second", "third"] as const;

function DemoTabs() {
  const [tab, setTab] = useState<(typeof ORDER)[number]>("first");
  const dir = useDirectionalKey(tab, ORDER);

  return (
    <div>
      <SlidingTabList activeKey={tab} label="Demo">
        {ORDER.map((key) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={tab === key}
            className="tabs__tab"
            onClick={() => setTab(key)}
          >
            {key}
          </button>
        ))}
      </SlidingTabList>
      <AnimatedTabPanel activeKey={tab} direction={dir}>
        <p data-testid="panel">{tab}</p>
      </AnimatedTabPanel>
    </div>
  );
}

describe("TabMotion", () => {
  it("computes forward and backward directions as tabs switch", () => {
    const { container } = render(<DemoTabs />);

    expect(container.querySelector(".tab-panel")?.getAttribute("data-dir")).toBe("fade");

    fireEvent.click(screen.getByRole("tab", { name: "third" }));
    expect(screen.getByTestId("panel").textContent).toBe("third");
    expect(container.querySelector(".tab-panel")?.getAttribute("data-dir")).toBe("forward");

    fireEvent.click(screen.getByRole("tab", { name: "first" }));
    expect(screen.getByTestId("panel").textContent).toBe("first");
    expect(container.querySelector(".tab-panel")?.getAttribute("data-dir")).toBe("backward");
  });

  it("renders a sliding indicator inside the tablist", () => {
    const { container } = render(<DemoTabs />);
    const list = screen.getByRole("tablist", { name: "Demo" });
    expect(list.classList.contains("tabs--sliding")).toBe(true);
    expect(container.querySelector(".tabs__indicator")).not.toBeNull();
  });
});
