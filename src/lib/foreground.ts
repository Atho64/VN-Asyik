/** Coalesces `window.focus` and `visibilitychange` return events fired together on resume. */
export function onForegroundReturn(callback: () => void, coalesceMs = 250): () => void {
  let lastRun = -Infinity;
  const trigger = (): void => {
    if (document.visibilityState === "hidden") return;
    const now = performance.now();
    if (now - lastRun < coalesceMs) return;
    lastRun = now;
    callback();
  };
  window.addEventListener("focus", trigger);
  document.addEventListener("visibilitychange", trigger);
  return () => {
    window.removeEventListener("focus", trigger);
    document.removeEventListener("visibilitychange", trigger);
  };
}
