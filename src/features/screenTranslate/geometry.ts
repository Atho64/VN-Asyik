import type { CropRect, NormRect } from "@/lib/ipc/types";

export const DEFAULT_CROP: CropRect = {
  left: 0.05,
  top: 0.58,
  right: 0.95,
  bottom: 0.94,
};

const MIN_CROP_WIDTH = 0.05;
const MIN_CROP_HEIGHT = 0.03;

/** Round a crop to millesimal precision, matching the Rust validator. */
export function roundCrop(crop: CropRect): CropRect {
  const round = (value: number) => Math.round(value * 1000) / 1000;
  return {
    left: round(crop.left),
    top: round(crop.top),
    right: round(crop.right),
    bottom: round(crop.bottom),
  };
}

/** Convert a crop rectangle into a normalized overlay box. */
export function cropToNormRect(crop: CropRect): NormRect {
  const round = (value: number) => Math.round(value * 1000) / 1000;
  return {
    x: crop.left,
    y: crop.top,
    width: round(Math.max(0, crop.right - crop.left)),
    height: round(Math.max(0, crop.bottom - crop.top)),
  };
}

/**
 * Position a normalized OCR box inside an overlay of the given size.
 * Rounded to two decimals so CSS and test expectations stay stable.
 */
export function overlayRectPx(
  rect: NormRect,
  overlayWidth: number,
  overlayHeight: number,
) {
  const round = (value: number) => Math.round(value * 100) / 100;
  return {
    left: round(rect.x * overlayWidth),
    top: round(rect.y * overlayHeight),
    width: round(rect.width * overlayWidth),
    height: round(rect.height * overlayHeight),
  };
}

/** CSS percentage style for an absolutely positioned OCR word or crop box. */
export function normRectStyle(rect: NormRect): {
  left: string;
  top: string;
  width: string;
  height: string;
} {
  const percent = (value: number) =>
    `${(Math.max(0, Math.min(1, value)) * 100).toFixed(3)}%`;
  return {
    left: percent(rect.x),
    top: percent(rect.y),
    width: percent(rect.width),
    height: percent(rect.height),
  };
}

/** Clamp one crop edge while keeping the minimum crop size. */
export function clampCropField(
  crop: CropRect,
  field: keyof CropRect,
  percent: number,
): CropRect {
  const value = Math.max(0, Math.min(100, percent)) / 100;
  const next = { ...crop };
  switch (field) {
    case "left":
      next.left = Math.max(0, Math.min(value, crop.right - MIN_CROP_WIDTH));
      break;
    case "right":
      next.right = Math.min(1, Math.max(value, crop.left + MIN_CROP_WIDTH));
      break;
    case "top":
      next.top = Math.max(0, Math.min(value, crop.bottom - MIN_CROP_HEIGHT));
      break;
    case "bottom":
      next.bottom = Math.min(1, Math.max(value, crop.top + MIN_CROP_HEIGHT));
      break;
  }
  return roundCrop(next);
}

/** Integer percent bounds for one crop edge, keeping the minimum crop size. */
export function cropFieldBounds(
  crop: CropRect,
  field: keyof CropRect,
): { min: number; max: number } {
  const percent = (value: number) => Math.round(value * 100);
  switch (field) {
    case "left":
      return { min: 0, max: Math.max(0, percent(crop.right - MIN_CROP_WIDTH)) };
    case "right":
      return { min: Math.min(100, percent(crop.left + MIN_CROP_WIDTH)), max: 100 };
    case "top":
      return { min: 0, max: Math.max(0, percent(crop.bottom - MIN_CROP_HEIGHT)) };
    case "bottom":
      return { min: Math.min(100, percent(crop.top + MIN_CROP_HEIGHT)), max: 100 };
  }
}
