import { useEffect, useState, type RefObject } from "react";

/**
 * Defers heavy below-the-fold work until `ref` approaches the viewport.
 * Falls back to `true` immediately when `force` is set or `IntersectionObserver` is absent.
 */
export function useNearViewport(
  ref: RefObject<Element | null>,
  rootMargin = "300px",
  force = false,
): boolean {
  const unsupported = typeof IntersectionObserver === "undefined";
  const [near, setNear] = useState(() => force || unsupported);

  useEffect(() => {
    if (force || unsupported || near) return undefined;
    const node = ref.current;
    if (!node) return undefined;

    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setNear(true);
          observer.disconnect();
        }
      },
      { rootMargin },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [ref, rootMargin, force, unsupported, near]);

  return force || unsupported || near;
}
