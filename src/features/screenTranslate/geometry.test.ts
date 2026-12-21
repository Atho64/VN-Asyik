import { describe, expect, it } from "vitest";

import {
  DEFAULT_CROP,
  clampCropField,
  cropFieldBounds,
  cropToNormRect,
  normRectStyle,
  overlayRectPx,
} from "./geometry";

describe("Terjemah Layar overlay geometry", () => {
  it("maps a normalized OCR box onto the overlay at desktop and HiDPI sizes", () => {
    const box = { x: 0.15, y: 0.45, width: 0.1, height: 0.1 };
    const normal = overlayRectPx(box, 1920, 1080);
    expect(normal).toEqual({ left: 288, top: 486, width: 192, height: 108 });

    // 150% DPI: the same normalized box maps to the same relative position.
    const hidpi = overlayRectPx(box, 2880, 1620);
    expect(hidpi).toEqual({ left: 432, top: 729, width: 288, height: 162 });
    expect(hidpi.left / 2880).toBeCloseTo(normal.left / 1920, 6);
    expect(hidpi.top / 1620).toBeCloseTo(normal.top / 1080, 6);
  });

  it("renders a normalized box as CSS percentages clamped to the frame", () => {
    expect(normRectStyle({ x: 0.15, y: 0.45, width: 0.1, height: 0.1 })).toEqual({
      left: "15.000%",
      top: "45.000%",
      width: "10.000%",
      height: "10.000%",
    });
    expect(normRectStyle({ x: -1, y: 2, width: 3, height: 0 }).left).toBe("0.000%");
    expect(normRectStyle({ x: -1, y: 2, width: 3, height: 0 }).top).toBe("100.000%");
  });

  it("converts the default crop into the test box rectangle", () => {
    expect(cropToNormRect(DEFAULT_CROP)).toEqual({
      x: 0.05,
      y: 0.58,
      width: 0.9,
      height: 0.36,
    });
  });

  it("keeps crop edges ordered while crop fields move", () => {
    const left = clampCropField(DEFAULT_CROP, "left", 98);
    expect(left.left).toBeCloseTo(0.9, 6);
    expect(left.right - left.left).toBeCloseTo(0.05, 6);

    const right = clampCropField(DEFAULT_CROP, "right", 2);
    expect(right.right).toBeCloseTo(0.1, 6);
    expect(right.right - right.left).toBeCloseTo(0.05, 6);

    const top = clampCropField(DEFAULT_CROP, "top", 99);
    expect(top.top).toBeCloseTo(0.91, 6);
    expect(top.bottom - top.top).toBeCloseTo(0.03, 6);

    const bottom = clampCropField(DEFAULT_CROP, "bottom", 1);
    expect(bottom.bottom).toBeCloseTo(0.61, 6);
    expect(bottom.bottom - bottom.top).toBeCloseTo(0.03, 6);
  });

  it("reports integer percent bounds for each crop edge", () => {
    expect(cropFieldBounds(DEFAULT_CROP, "left")).toEqual({ min: 0, max: 90 });
    expect(cropFieldBounds(DEFAULT_CROP, "right")).toEqual({ min: 10, max: 100 });
    expect(cropFieldBounds(DEFAULT_CROP, "top")).toEqual({ min: 0, max: 91 });
    expect(cropFieldBounds(DEFAULT_CROP, "bottom")).toEqual({ min: 61, max: 100 });
  });
});
