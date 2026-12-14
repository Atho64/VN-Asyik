import { memo, useEffect, useRef, useState } from "react";

import { useNearViewport } from "@/lib/useNearViewport";
import { loadScreenshotImage, peekScreenshotImage } from "./mediaCache";

/** Tile preview deferred until near the viewport and served from `mediaCache`. */
export const ScreenshotThumbnail = memo(function ScreenshotThumbnail({
  id,
  video,
  alt = "",
}: {
  id: string;
  video: boolean;
  alt?: string;
}) {
  const ref = useRef<HTMLSpanElement>(null);
  const near = useNearViewport(ref, "250px");
  const [loaded, setLoaded] = useState<{ id: string; src: string | null } | null>(null);
  const cached = peekScreenshotImage(id);
  const src = cached ?? (loaded?.id === id ? loaded.src : null);

  useEffect(() => {
    if (!near || cached !== null) return undefined;
    let active = true;
    void loadScreenshotImage(id)
      .then((next) => {
        if (active) setLoaded({ id, src: next });
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [id, near, cached]);

  if (!src) return <span ref={ref} className="shots__placeholder" aria-hidden="true" />;
  if (video) {
    return (
      <video
        className="shots__img"
        src={src}
        muted
        playsInline
        preload="metadata"
        aria-hidden="true"
      />
    );
  }
  return (
    <img
      className="shots__img"
      src={src}
      alt={alt}
      loading="lazy"
      data-screenshot-filename={`screenshot-${id}.png`}
    />
  );
});
