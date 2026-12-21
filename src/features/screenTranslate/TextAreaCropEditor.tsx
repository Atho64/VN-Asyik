import { useId, useState } from "react";

import { useI18n } from "@/app/useI18n";
import { Button } from "@/components/Button";
import type { CropRect } from "@/lib/ipc/types";
import {
  clampCropField,
  cropFieldBounds,
  cropToNormRect,
  normRectStyle,
} from "./geometry";

const CROP_FIELDS = [
  ["left", "screenTranslate.cropLeft"],
  ["top", "screenTranslate.cropTop"],
  ["right", "screenTranslate.cropRight"],
  ["bottom", "screenTranslate.cropBottom"],
] as const;

function CropPercentField({
  crop,
  field,
  label,
  onChange,
}: {
  crop: CropRect;
  field: keyof CropRect;
  label: string;
  onChange: (crop: CropRect) => void;
}) {
  const { t } = useI18n();
  const inputId = useId();
  const [draft, setDraft] = useState<string | null>(null);
  const value = Math.round(crop[field] * 100);
  const bounds = cropFieldBounds(crop, field);

  const commit = (nextPercent: number) => {
    onChange(clampCropField(crop, field, Math.round(nextPercent)));
  };

  const handleChange = (input: string) => {
    const raw = input.replace(/\D/g, "");
    setDraft(raw);
    if (raw === "") return;
    commit(Number(raw));
  };

  const step = (delta: number) => {
    setDraft(null);
    commit(value + delta);
  };

  return (
    <div className="screen-translate-crop__field">
      <label htmlFor={inputId}>{label}</label>
      <div className="screen-translate-crop__control">
        <Button
          size="icon"
          aria-label={t("screenTranslate.cropDecrease", { label })}
          disabled={value <= bounds.min}
          onClick={() => step(-1)}
        >
          <span aria-hidden="true">−</span>
        </Button>
        <div className="screen-translate-crop__number">
          <input
            id={inputId}
            className="input"
            type="text"
            inputMode="numeric"
            pattern="[0-9]*"
            maxLength={3}
            value={draft ?? String(value)}
            onChange={(event) => handleChange(event.target.value)}
            onBlur={() => setDraft(null)}
            onKeyDown={(event) => {
              if (event.key === "Enter") event.currentTarget.blur();
            }}
          />
          <span className="screen-translate-crop__unit" aria-hidden="true">
            %
          </span>
        </div>
        <Button
          size="icon"
          aria-label={t("screenTranslate.cropIncrease", { label })}
          disabled={value >= bounds.max}
          onClick={() => step(1)}
        >
          <span aria-hidden="true">+</span>
        </Button>
      </div>
    </div>
  );
}

/** Preview and stepped percent fields for a crop rectangle. */
export function TextAreaCropEditor({
  crop,
  onChange,
  variant = "panel",
}: {
  crop: CropRect;
  onChange: (crop: CropRect) => void;
  variant?: "panel" | "overlay";
}) {
  const { t } = useI18n();
  const box = cropToNormRect(crop);
  const boxStyle = normRectStyle(box);

  return (
    <div
      className={`screen-translate-crop-editor screen-translate-crop-editor--${variant}`}
    >
      <div className="screen-translate-crop-editor__preview">
        <div
          className="screen-translate-crop-preview"
          role="img"
          aria-label={t("screenTranslate.cropPreviewLabel")}
        >
          <div className="screen-translate-crop-preview__scene" aria-hidden="true">
            <span className="screen-translate-crop-preview__art" />
            <span className="screen-translate-crop-preview__dialog">
              <span className="screen-translate-crop-preview__name" />
              <span className="screen-translate-crop-preview__line" />
              <span className="screen-translate-crop-preview__line screen-translate-crop-preview__line--short" />
            </span>
            <span
              className="screen-translate-crop-preview__shade"
              style={{ top: 0, left: 0, right: 0, height: boxStyle.top }}
            />
            <span
              className="screen-translate-crop-preview__shade"
              style={{
                top: `calc(${boxStyle.top} + ${boxStyle.height})`,
                left: 0,
                right: 0,
                bottom: 0,
              }}
            />
            <span
              className="screen-translate-crop-preview__shade"
              style={{
                top: boxStyle.top,
                left: 0,
                width: boxStyle.left,
                height: boxStyle.height,
              }}
            />
            <span
              className="screen-translate-crop-preview__shade"
              style={{
                top: boxStyle.top,
                left: `calc(${boxStyle.left} + ${boxStyle.width})`,
                right: 0,
                height: boxStyle.height,
              }}
            />
            <span className="screen-translate-crop-preview__box" style={boxStyle} />
          </div>
        </div>
        <p className="screen-translate-crop-editor__hint">
          {t("screenTranslate.cropPreviewHint")}
        </p>
      </div>
      <div className="screen-translate-crop">
        {CROP_FIELDS.map(([field, labelKey]) => (
          <CropPercentField
            key={field}
            crop={crop}
            field={field}
            label={t(labelKey)}
            onChange={onChange}
          />
        ))}
      </div>
    </div>
  );
}
