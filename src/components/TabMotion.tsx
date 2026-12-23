import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
  type RefObject,
} from "react";

export type MotionDirection = "forward" | "backward" | "fade";

export interface IndicatorRect {
  x: number;
  y: number;
  width: number;
  height: number;
  visible: boolean;
  animated: boolean;
}

const EMPTY_RECT: IndicatorRect = {
  x: 0,
  y: 0,
  width: 0,
  height: 0,
  visible: false,
  animated: false,
};

/**
 * Measures the active element inside a scrollable or static container and
 * returns GPU-friendly coordinates for a gliding highlight indicator.
 * Falls back cleanly in headless/jsdom environments where layout boxes are 0x0.
 */
export function useSlidingIndicator(
  containerRef: RefObject<HTMLElement | null>,
  activeKey: string,
  selector: string,
): IndicatorRect {
  const [rect, setRect] = useState<IndicatorRect>(EMPTY_RECT);
  const mountedRef = useRef(false);

  useLayoutEffect(() => {
    const container = containerRef.current;
    if (!container) return;

    const measure = (animate: boolean): void => {
      const target = container.querySelector<HTMLElement>(selector);
      if (!target) {
        setRect((prev) => (prev.visible ? { ...prev, visible: false } : prev));
        return;
      }
      const cBox = container.getBoundingClientRect();
      const tBox = target.getBoundingClientRect();
      if (tBox.width === 0 && tBox.height === 0) {
        setRect((prev) => (prev.visible ? { ...prev, visible: false } : prev));
        return;
      }
      const x = tBox.left - cBox.left + container.scrollLeft;
      const y = tBox.top - cBox.top + container.scrollTop;
      const width = tBox.width;
      const height = tBox.height;
      setRect((prev) => {
        if (
          prev.visible &&
          Math.abs(prev.x - x) < 0.5 &&
          Math.abs(prev.y - y) < 0.5 &&
          Math.abs(prev.width - width) < 0.5 &&
          Math.abs(prev.height - height) < 0.5 &&
          prev.animated === animate
        ) {
          return prev;
        }
        return { x, y, width, height, visible: true, animated: animate };
      });
    };

    measure(mountedRef.current);
    mountedRef.current = true;

    let observer: ResizeObserver | undefined;
    if (typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(() => measure(false));
      observer.observe(container);
    }
    const onResize = (): void => measure(false);
    window.addEventListener("resize", onResize);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", onResize);
    };
  }, [containerRef, activeKey, selector]);

  useEffect(() => {
    return () => {
      mountedRef.current = false;
    };
  }, []);

  return rect;
}

export function indicatorStyle(rect: IndicatorRect): CSSProperties {
  return {
    transform: `translate3d(${rect.x}px, ${rect.y}px, 0)`,
    width: `${rect.width}px`,
    height: `${rect.height}px`,
    opacity: rect.visible ? 1 : 0,
  };
}

/**
 * Computes directional transition ("forward" | "backward" | "fade") when the
 * active key moves along an ordered list of keys.
 */
export function useDirectionalKey(
  activeKey: string,
  order: readonly string[],
): MotionDirection {
  const [state, setState] = useState<{ key: string; dir: MotionDirection }>({
    key: activeKey,
    dir: "fade",
  });

  if (state.key !== activeKey) {
    const prevIdx = order.indexOf(state.key);
    const nextIdx = order.indexOf(activeKey);
    const dir: MotionDirection =
      prevIdx !== -1 && nextIdx !== -1 && prevIdx !== nextIdx
        ? nextIdx > prevIdx
          ? "forward"
          : "backward"
        : "fade";
    setState({ key: activeKey, dir });
  }

  return state.dir;
}

interface SlidingTabListProps {
  activeKey: string;
  label: string;
  className?: string;
  children: ReactNode;
}

/**
 * Tablist wrapper that renders a gliding active pill behind the selected
 * `[role="tab"][aria-selected="true"]` button.
 */
export function SlidingTabList({
  activeKey,
  label,
  className = "tabs",
  children,
}: SlidingTabListProps) {
  const listRef = useRef<HTMLDivElement>(null);
  const rect = useSlidingIndicator(
    listRef,
    activeKey,
    '[role="tab"][aria-selected="true"]',
  );

  return (
    <div
      ref={listRef}
      className={`${className} tabs--sliding`}
      role="tablist"
      aria-label={label}
      data-indicator={rect.visible ? "ready" : "idle"}
    >
      <span
        className="tabs__indicator"
        data-animated={rect.animated ? "true" : "false"}
        style={indicatorStyle(rect)}
        aria-hidden="true"
      />
      {children}
    </div>
  );
}

interface AnimatedTabPanelProps {
  activeKey: string;
  direction: MotionDirection;
  className?: string;
  children: ReactNode;
}

/**
 * Keyed tab panel that plays a crisp directional slide + opacity entrance
 * whenever `activeKey` changes. Respects reduced-motion and reduced-effects.
 */
export function AnimatedTabPanel({
  activeKey,
  direction,
  className,
  children,
}: AnimatedTabPanelProps) {
  return (
    <div
      key={activeKey}
      className={className ? `tab-panel ${className}` : "tab-panel"}
      data-dir={direction}
    >
      {children}
    </div>
  );
}
