/** Native event listeners for Terjemah Layar. */

import { listen } from "@tauri-apps/api/event";

import {
  screenTranslateNoticeSchema,
  screenTranslateSnapshotSchema,
  type ScreenTranslateNotice,
  type ScreenTranslateSnapshot,
} from "./types";

export const listenScreenTranslateState = (
  onState: (snapshot: ScreenTranslateSnapshot) => void,
) =>
  listen<unknown>("screen-translate://state", ({ payload }) => {
    const parsed = screenTranslateSnapshotSchema.safeParse(payload);
    if (parsed.success) onState(parsed.data);
  });

export const listenScreenTranslateNotice = (
  onNotice: (notice: ScreenTranslateNotice) => void,
) =>
  listen<unknown>("screen-translate://notice", ({ payload }) => {
    const parsed = screenTranslateNoticeSchema.safeParse(payload);
    if (parsed.success) onNotice(parsed.data);
  });
