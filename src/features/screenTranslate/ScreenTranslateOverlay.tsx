import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useMemo,
} from "react";

import { useI18n } from "@/app/useI18n";
import { api, IpcError } from "@/lib/ipc/client";
import { listenScreenTranslateState } from "@/lib/ipc/screenTranslate";
import type {
  CapturePreview,
  CropRect,
  FuriganaMode,
  HitRegion,
  NormRect,
  OcrLine,
  PositionedWord,
  ScreenTranslateSnapshot,
  TranslationPosition,
} from "@/lib/ipc/types";
import { screenTranslateErrorText } from "./errors";
import { DEFAULT_CROP, normRectStyle } from "./geometry";
import { TextAreaCropEditor } from "./TextAreaCropEditor";

const HIT_SELECTOR = "[data-hit]";

function errorCode(error: unknown): string {
  return error instanceof IpcError ? error.code : "screen_translate_ocr_failed";
}

function splitMorae(reading: string): string[] {
  const out: string[] = [];
  for (const ch of reading) {
    const code = ch.codePointAt(0) ?? 0;
    const hira =
      code >= 0x30a1 && code <= 0x30f6 ? String.fromCodePoint(code - 0x60) : ch;
    if ("ゃゅょぁぃぅぇぉゎ".includes(hira) && out.length > 0) {
      out[out.length - 1] += hira;
    } else {
      out.push(hira);
    }
  }
  return out;
}

function parsePitchContour(
  reading: string,
  pitch: string | null | undefined,
): { morae: string[]; high: boolean[]; particleHigh: boolean; label: string } | null {
  if (!pitch || !reading) return null;
  const first = pitch.split(/[,;\s]+/).find((part) => /^\d+$/.test(part));
  if (!first) return null;
  const drop = Number.parseInt(first, 10);
  const morae = splitMorae(reading);
  if (morae.length === 0 || Number.isNaN(drop) || drop > morae.length) return null;
  const high = morae.map((_, idx) => {
    if (drop === 0) return idx > 0;
    if (drop === 1) return idx === 0;
    return idx > 0 && idx < drop;
  });
  return { morae, high, particleHigh: drop === 0, label: pitch };
}

function captionPlacement(
  position: TranslationPosition,
  lines: OcrLine[],
): { dataTop: boolean; style?: React.CSSProperties } {
  const bottomOccupied = lines.some(({ bbox }) => bbox.y + bbox.height > 0.93);
  if (position === "top") {
    return { dataTop: true };
  }
  if (position === "bottom") {
    return { dataTop: false };
  }
  if (position === "nearDialog" && lines.length > 0) {
    const minY = Math.min(...lines.map((line) => line.bbox.y));
    const maxBottom = Math.max(...lines.map((line) => line.bbox.y + line.bbox.height));
    if (maxBottom < 0.78) {
      return {
        dataTop: false,
        style: {
          bottom: "auto",
          top: `calc(${(maxBottom * 100).toFixed(2)}% + var(--space-2))`,
        },
      };
    }
    return {
      dataTop: false,
      style: {
        top: "auto",
        bottom: `calc(${((1 - minY) * 100).toFixed(2)}% + var(--space-2))`,
      },
    };
  }
  return { dataTop: bottomOccupied };
}

function cardAnchorStyle(box: NormRect): React.CSSProperties {
  return {
    left: `clamp(var(--half), ${(box.x + box.width / 2) * 100}%, 100% - var(--half))`,
    ...(box.y > 0.42
      ? { bottom: `calc(${(1 - box.y) * 100}% + var(--space-6))` }
      : { top: `calc(${(box.y + box.height) * 100}% + var(--space-2))` }),
  };
}

// Both webviews share the app origin. Only display data crosses this channel,
// never credentials, settings, captures or a command to execute.
const CHANNEL = "screen-translate-paint";
type OverlayPanelTab = "furigana" | "translation" | "grammar";
type Paint = {
  words: PositionedWord[];
  selected: PositionedWord | null;
  pinned: boolean;
  cardFeedback: { kind: "ok" | "error"; text: string } | null;
  furigana: boolean;
  furiganaMode: FuriganaMode;
  translationPosition: TranslationPosition;
  lines: OcrLine[];
  caption: string;
  captionHidden: boolean;
  error: boolean;
  crop: NormRect | undefined;
};

function usePublishPaint(frame: Paint) {
  const channel = useRef<BroadcastChannel | null>(null);
  useEffect(() => {
    const port = new BroadcastChannel(CHANNEL);
    channel.current = port;
    return () => port.close();
  }, []);
  useEffect(() => {
    const port = channel.current;
    if (!port) return;
    // Either webview may finish booting first.
    port.onmessage = ({ data }) => {
      if (data === "ready") port.postMessage(frame);
    };
    port.postMessage(frame);
  }, [frame]);
}

/** Full-size read-only window. Windows ignores input even on painted pixels. */
export function ScreenTranslatePaint() {
  const { t } = useI18n();
  const [frame, setFrame] = useState<Paint | null>(null);
  useEffect(() => {
    const port = new BroadcastChannel(CHANNEL);
    port.onmessage = ({ data }: MessageEvent<Paint | "ready">) => {
      if (data !== "ready") setFrame(data);
    };
    port.postMessage("ready");
    return () => port.close();
  }, []);
  if (!frame) return null;
  const word = frame.selected;
  const box = word?.bbox;
  const placement = captionPlacement(frame.translationPosition, frame.lines);
  const contour = word ? parsePitchContour(word.reading, word.pitch) : null;
  const wordRomaji = word?.romaji ?? "";

  return (
    <div className="screen-translate-overlay screen-translate-paint">
      {frame.furigana &&
        frame.words.map(({ ruby }, index) => {
          if (!ruby) return null;
          const { bbox } = ruby;
          const label =
            frame.furiganaMode === "romaji" && ruby.romaji ? ruby.romaji : ruby.text;
          const isRomaji = frame.furiganaMode === "romaji" && Boolean(ruby.romaji);
          // Fit within the OCR span so adjacent words cannot share a label.
          const charLen = Math.max(1, Array.from(label).length);
          const fontSize = isRomaji
            ? `min(13px, ${bbox.height * 34}vh, ${(bbox.width * 135) / charLen}vw)`
            : `min(16px, ${bbox.height * 42}vh, ${(bbox.width * 100) / charLen}vw)`;
          return (
            <div
              key={index}
              className="screen-translate-ruby"
              style={normRectStyle(bbox)}
            >
              <span
                lang={isRomaji ? "ja-Latn" : "ja"}
                className="screen-translate-word__reading"
                style={{ fontSize }}
              >
                {label}
              </span>
            </div>
          );
        })}
      {frame.crop && (
        <div
          className="screen-translate-testbox"
          style={normRectStyle(frame.crop)}
          aria-hidden
        />
      )}
      {frame.caption && !frame.captionHidden && (
        <div
          role={frame.error ? "alert" : "status"}
          className="screen-translate-caption"
          data-top={placement.dataTop}
          style={placement.style}
        >
          <p className="screen-translate-caption__main">{frame.caption}</p>
        </div>
      )}
      {word && box && (
        <div
          role={frame.pinned ? "dialog" : "tooltip"}
          aria-label={word.surface}
          className="screen-translate-meaning"
          data-pinned={frame.pinned ? "true" : "false"}
          style={cardAnchorStyle(box)}
        >
          <span className="screen-translate-meaning__surface" lang="ja">
            {word.surface}
          </span>
          {word.reading && (
            <span className="screen-translate-meaning__reading" lang="ja">
              {word.reading}
            </span>
          )}
          {wordRomaji && (
            <span className="screen-translate-meaning__romaji" lang="ja-Latn">
              {wordRomaji}
            </span>
          )}
          {contour && (
            <span
              className="screen-translate-pitch"
              aria-label={t("screenTranslate.overlay.pitchLabel", {
                pitch: contour.label,
              })}
            >
              {contour.morae.map((mora, idx) => {
                const isHigh = contour.high[idx] ?? false;
                const nextHigh =
                  idx + 1 < contour.high.length
                    ? contour.high[idx + 1]
                    : contour.particleHigh;
                const drop = isHigh && !nextHigh;
                return (
                  <span
                    key={idx}
                    className="screen-translate-pitch__mora"
                    data-high={isHigh ? "true" : "false"}
                    data-drop={drop ? "true" : "false"}
                    lang="ja"
                  >
                    {mora}
                  </span>
                );
              })}
              <span className="screen-translate-pitch__badge">[{contour.label}]</span>
            </span>
          )}
          <span className="screen-translate-meaning__body">
            {word.meaning || word.dictionary || t("screenTranslate.overlay.meaningEmpty")}
          </span>
          {word.explanation ? (
            <span className="screen-translate-meaning__explanation">
              {word.explanation}
            </span>
          ) : null}
          {word.dictionary && word.dictionary !== word.meaning ? (
            <span className="screen-translate-meaning__dict">
              {t("screenTranslate.overlay.dictPrefix", { gloss: word.dictionary })}
            </span>
          ) : null}
          {frame.pinned && frame.cardFeedback ? (
            <span
              className="screen-translate-meaning__feedback"
              data-kind={frame.cardFeedback.kind}
            >
              {frame.cardFeedback.text}
            </span>
          ) : null}
          {frame.pinned ? (
            <div className="screen-translate-meaning__spacer" aria-hidden />
          ) : null}
        </div>
      )}
    </div>
  );
}

/** Windows clips this window and all its children to the explicit hit regions. */
export function ScreenTranslateOverlay() {
  const { t } = useI18n();
  const rootRef = useRef<HTMLDivElement>(null);
  const [snapshot, setSnapshot] = useState<ScreenTranslateSnapshot | null>(null);
  const [actionBusy, setActionBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [hoveredWord, setHoveredWord] = useState<PositionedWord | null>(null);
  const [pinnedWord, setPinnedWord] = useState<PositionedWord | null>(null);
  const [cardBusy, setCardBusy] = useState(false);
  const [cardFeedback, setCardFeedback] = useState<{
    kind: "ok" | "error";
    text: string;
  } | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [panelTab, setPanelTab] = useState<OverlayPanelTab | null>(null);
  const [cropOpen, setCropOpen] = useState(false);
  const [cropDraft, setCropDraft] = useState<CropRect>(DEFAULT_CROP);
  const [cropNotice, setCropNotice] = useState<"saved" | "cleared" | null>(null);
  const [debug, setDebug] = useState<CapturePreview | null>(null);
  const [debugBusy, setDebugBusy] = useState(false);
  const [debugError, setDebugError] = useState(false);
  const lastResultIdRef = useRef<string | null>(null);

  useEffect(() => {
    const root = document.documentElement;
    const previous = root.dataset.window;
    root.dataset.window = "screen-translate-overlay";
    return () => {
      if (previous === undefined) delete root.dataset.window;
      else root.dataset.window = previous;
    };
  }, []);

  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    void api
      .screenTranslateSnapshot()
      .then((next) => {
        if (alive) {
          lastResultIdRef.current = next.lastResult?.id ?? null;
          setSnapshot(next);
        }
      })
      .catch(() => undefined);
    void listenScreenTranslateState((next) => {
      if (alive) {
        const nextId = next.lastResult?.id ?? null;
        if (next.busy || !next.settings.enabled) {
          setExpanded(false);
          setPanelTab(null);
          setCropOpen(false);
          setDebug(null);
          setDebugError(false);
          setHoveredWord(null);
          setPinnedWord(null);
          setCardFeedback(null);
        } else if (nextId !== lastResultIdRef.current) {
          setHoveredWord(null);
          setPinnedWord(null);
          setCardFeedback(null);
        }
        lastResultIdRef.current = nextId;
        setSnapshot(next);
        setActionError(null);
      }
    })
      .then((unlisten) => {
        if (alive) stop = unlisten;
        else unlisten();
      })
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, []);

  const trackedGameId = snapshot?.trackedGameId ?? null;
  const result =
    snapshot?.lastResult && trackedGameId === snapshot.lastResult.gameId
      ? snapshot.lastResult
      : null;
  const busy = actionBusy || snapshot?.busy === true;

  const errorMessage =
    actionError !== null
      ? screenTranslateErrorText(t, actionError)
      : snapshot?.lastError
        ? screenTranslateErrorText(t, snapshot.lastError.code, snapshot.lastError.message)
        : null;
  const showFurigana = snapshot?.settings.showFurigana ?? true;
  const showTranslation = snapshot?.settings.showTranslation ?? true;
  const showGrammar = snapshot?.settings.showGrammar ?? true;
  const furiganaMode = snapshot?.settings.furiganaMode ?? "kana";
  const translationPosition = snapshot?.settings.translationPosition ?? "auto";
  const visibleResult =
    snapshot?.settings.enabled && !busy && !errorMessage ? result : null;

  const activePinned =
    pinnedWord && visibleResult?.words.includes(pinnedWord) ? pinnedWord : null;
  const activeHover =
    hoveredWord && visibleResult?.words.includes(hoveredWord) ? hoveredWord : null;
  const selectedWord = activePinned ?? activeHover;
  const activePanelTab: OverlayPanelTab | null =
    panelTab === "grammar" && !showGrammar ? "translation" : panelTab;
  const panelOpen = activePanelTab !== null || cropOpen || Boolean(debug) || debugError;
  const wordCardOpen = Boolean(selectedWord && selectedWord.bbox);

  const captionText = useMemo(() => {
    if (busy) return "";
    if (errorMessage) return errorMessage;
    if (!showTranslation || !visibleResult) return "";
    if (visibleResult.translation) return visibleResult.translation;
    if (visibleResult.offlineOnly) {
      return t("screenTranslate.overlay.offlineBanner");
    }
    return "";
  }, [busy, errorMessage, showTranslation, visibleResult, t]);

  const frame: Paint = useMemo(
    () => ({
      words: visibleResult?.words ?? [],
      selected: selectedWord,
      pinned: Boolean(activePinned),
      cardFeedback,
      furigana: showFurigana,
      furiganaMode,
      translationPosition,
      lines: visibleResult?.lines ?? [],
      caption: captionText,
      captionHidden: panelOpen || wordCardOpen,
      error: Boolean(errorMessage),
      crop: debug?.crop,
    }),
    [
      visibleResult,
      selectedWord,
      activePinned,
      cardFeedback,
      showFurigana,
      furiganaMode,
      translationPosition,
      captionText,
      panelOpen,
      wordCardOpen,
      errorMessage,
      debug,
    ],
  );
  usePublishPaint(frame);

  const history = (snapshot?.history ?? [])
    .filter((item) => item.id !== result?.id)
    .slice(0, 5);
  const currentGame = snapshot?.trackedGameId
    ? (snapshot.trackedGameTitle ?? snapshot.trackedGameId)
    : null;

  const publishHitRegions = useCallback(() => {
    const root = rootRef.current;
    if (!root) return;
    const regions: HitRegion[] = Array.from(
      root.querySelectorAll<HTMLElement>(HIT_SELECTOR),
    )
      .map((element) => {
        const rect = element.getBoundingClientRect();
        const scale = window.devicePixelRatio || 1;
        return {
          x: rect.left * scale,
          y: rect.top * scale,
          width: rect.width * scale,
          height: rect.height * scale,
        };
      })
      .filter((rect) => rect.width > 0 && rect.height > 0);
    void api.screenTranslateSetHitRegions(regions).catch(() => undefined);
  }, []);

  useLayoutEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    publishHitRegions();
    const observer =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(publishHitRegions);
    observer?.observe(root);
    root.querySelectorAll(HIT_SELECTOR).forEach((el) => observer?.observe(el));
    window.addEventListener("resize", publishHitRegions);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", publishHitRegions);
    };
  }, [
    publishHitRegions,
    snapshot,
    visibleResult,
    activePinned,
    activePanelTab,
    cropOpen,
    cropNotice,
    debug,
    debugError,
    busy,
    expanded,
  ]);

  useEffect(() => {
    const clearHover = () => setHoveredWord(null);
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setPinnedWord(null);
        setCardFeedback(null);
      }
    };
    document.addEventListener("visibilitychange", clearHover);
    window.addEventListener("blur", clearHover);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("visibilitychange", clearHover);
      window.removeEventListener("blur", clearHover);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  const analyze = async () => {
    setActionError(null);
    setActionBusy(true);
    setPinnedWord(null);
    setCardFeedback(null);
    try {
      await api.screenTranslateAnalyze();
      const next = await api.screenTranslateSnapshot();
      setSnapshot(next);
    } catch (error) {
      setActionError(errorCode(error));
    } finally {
      setActionBusy(false);
    }
  };

  const toggleAutoPaused = async () => {
    if (!snapshot) return;
    setActionError(null);
    try {
      const next = await api.screenTranslateSetAutoPaused(!snapshot.autoPaused);
      setSnapshot(next);
    } catch (error) {
      setActionError(errorCode(error));
    }
  };

  const speakText = async (text: string) => {
    if (!text.trim() || cardBusy) return;
    setCardBusy(true);
    setCardFeedback(null);
    try {
      await api.screenTranslateSpeak(text);
    } catch (error) {
      setCardFeedback({
        kind: "error",
        text: screenTranslateErrorText(t, errorCode(error)),
      });
    } finally {
      setCardBusy(false);
    }
  };

  const addToAnki = async (word: PositionedWord) => {
    if (!visibleResult || cardBusy) return;
    setCardBusy(true);
    setCardFeedback(null);
    try {
      await api.screenTranslateAnkiAdd({
        expression: word.surface,
        reading: word.reading,
        meaning: word.meaning || word.dictionary,
        sentence: visibleResult.sourceText,
        translation: visibleResult.translation,
        explanation: word.explanation,
      });
      setCardFeedback({
        kind: "ok",
        text: t("screenTranslate.overlay.ankiAddedDetail", {
          word: word.surface,
          deck: snapshot?.settings.anki.deck ?? "VN Asyik",
        }),
      });
    } catch (error) {
      setCardFeedback({
        kind: "error",
        text: screenTranslateErrorText(t, errorCode(error)),
      });
    } finally {
      setCardBusy(false);
    }
  };

  const saveDisplay = async (
    nextFurigana: boolean,
    nextTranslation: boolean,
    nextGrammar: boolean,
  ) => {
    setActionError(null);
    try {
      const next = await api.screenTranslateSaveDisplay(
        nextFurigana,
        nextTranslation,
        nextGrammar,
      );
      setSnapshot(next);
    } catch (error) {
      setActionError(errorCode(error));
    }
  };

  const openCrop = () => {
    if (!snapshot) return;
    setDebug(null);
    setDebugError(false);
    setCropDraft(snapshot.trackedGameCrop ?? snapshot.settings.crop);
    setCropNotice(null);
    setCropOpen(true);
    setPanelTab(null);
    setPinnedWord(null);
    setHoveredWord(null);
    setCardFeedback(null);
  };

  const saveCrop = async () => {
    const gameId = snapshot?.trackedGameId ?? result?.gameId;
    if (!gameId) {
      setActionError("screen_translate_no_game");
      return;
    }
    setActionError(null);
    try {
      const next = await api.screenTranslateSetGameCrop(gameId, cropDraft);
      setSnapshot(next);
      setCropNotice("saved");
    } catch (error) {
      setActionError(errorCode(error));
    }
  };

  const clearCrop = async () => {
    const gameId = snapshot?.trackedGameId ?? result?.gameId;
    if (!gameId) {
      setActionError("screen_translate_no_game");
      return;
    }
    setActionError(null);
    try {
      const next = await api.screenTranslateClearGameCrop(gameId);
      setSnapshot(next);
      setCropDraft(next.settings.crop);
      setCropNotice("cleared");
    } catch (error) {
      setActionError(errorCode(error));
    }
  };

  const capturePreview = async () => {
    setPanelTab(null);
    setCropOpen(false);
    setPinnedWord(null);
    setHoveredWord(null);
    setCardFeedback(null);
    setDebugBusy(true);
    setDebugError(false);
    setActionError(null);
    try {
      const preview = await api.screenTranslateCapturePreview();
      setDebug(preview);
    } catch (error) {
      setDebugError(true);
      setActionError(errorCode(error));
    } finally {
      setDebugBusy(false);
    }
  };

  const hotkey = snapshot?.hotkey;

  return (
    <div className="screen-translate-overlay" ref={rootRef}>
      {snapshot?.settings.enabled ? (
        <>
          <div className="screen-translate-tools">
            <div className="screen-translate-toolbar" data-hit>
              <button
                type="button"
                className="screen-translate-tool screen-translate-tool--primary"
                title={
                  hotkey
                    ? t("screenTranslate.overlay.emptyBody", { hotkey })
                    : t("screenTranslate.overlay.emptyNoHotkey")
                }
                disabled={busy}
                onClick={() => void analyze()}
              >
                {busy
                  ? t("screenTranslate.overlay.analyzing")
                  : t("screenTranslate.overlay.analyze")}
              </button>
              {snapshot.settings.autoMode ? (
                <button
                  type="button"
                  className="screen-translate-tool"
                  aria-pressed={!snapshot.autoPaused && !snapshot.autoBudgetReached}
                  onClick={() => void toggleAutoPaused()}
                >
                  {snapshot.autoBudgetReached
                    ? t("screenTranslate.overlay.autoBudgetReached")
                    : snapshot.autoPaused
                      ? t("screenTranslate.overlay.autoResume")
                      : t("screenTranslate.overlay.autoPause")}
                </button>
              ) : null}
              <button
                type="button"
                className="screen-translate-tool"
                aria-label={t("screenTranslate.overlay.tools")}
                aria-expanded={expanded}
                onClick={() => {
                  setExpanded(!expanded);
                  setPanelTab(null);
                  setCropOpen(false);
                  setDebug(null);
                  setDebugError(false);
                }}
              >
                ⋯
              </button>
              {expanded && (
                <>
                  <button
                    type="button"
                    className="screen-translate-tool"
                    aria-pressed={showFurigana}
                    onClick={() =>
                      void saveDisplay(!showFurigana, showTranslation, showGrammar)
                    }
                  >
                    {t("screenTranslate.overlay.furigana")}
                  </button>
                  <button
                    type="button"
                    className="screen-translate-tool"
                    aria-pressed={showTranslation}
                    onClick={() =>
                      void saveDisplay(showFurigana, !showTranslation, showGrammar)
                    }
                  >
                    {t("screenTranslate.overlay.translation")}
                  </button>
                  {showGrammar ? (
                    <button
                      type="button"
                      className="screen-translate-tool"
                      aria-pressed={activePanelTab === "grammar"}
                      onClick={() => {
                        setDebug(null);
                        setDebugError(false);
                        setCropOpen(false);
                        setPinnedWord(null);
                        setHoveredWord(null);
                        setCardFeedback(null);
                        setPanelTab((current) =>
                          current === "grammar" ? null : "grammar",
                        );
                      }}
                    >
                      {t("screenTranslate.overlay.grammar")}
                    </button>
                  ) : null}
                  <button
                    type="button"
                    className="screen-translate-tool"
                    aria-pressed={
                      activePanelTab === "translation" || activePanelTab === "furigana"
                    }
                    onClick={() => {
                      setDebug(null);
                      setDebugError(false);
                      setCropOpen(false);
                      setPinnedWord(null);
                      setHoveredWord(null);
                      setCardFeedback(null);
                      setPanelTab((current) =>
                        current === "translation" || current === "furigana"
                          ? null
                          : "translation",
                      );
                    }}
                  >
                    {t("screenTranslate.overlay.history")}
                  </button>
                  <button
                    type="button"
                    className="screen-translate-tool"
                    aria-pressed={cropOpen}
                    disabled={!snapshot.trackedGameId}
                    onClick={() => (cropOpen ? setCropOpen(false) : openCrop())}
                  >
                    {t("screenTranslate.overlay.crop")}
                  </button>
                  <button
                    type="button"
                    className="screen-translate-tool"
                    disabled={debugBusy}
                    onClick={() => void capturePreview()}
                  >
                    {t("screenTranslate.overlay.debug")}
                  </button>
                </>
              )}
            </div>

            {panelOpen && (
              <div className="screen-translate-stack" data-hit>
                {activePanelTab !== null ? (
                  <section className="screen-translate-card">
                    <header className="screen-translate-card__head">
                      <h2 className="screen-translate-card__title">
                        {t("screenTranslate.overlay.panelTitle")}
                      </h2>
                      <button
                        type="button"
                        className="screen-translate-card__close"
                        onClick={() => setPanelTab(null)}
                      >
                        {t("screenTranslate.overlay.close")}
                      </button>
                    </header>

                    <div
                      className="screen-translate-tabs"
                      role="tablist"
                      aria-label={t("screenTranslate.overlay.panelTitle")}
                    >
                      <button
                        type="button"
                        role="tab"
                        aria-selected={activePanelTab === "furigana"}
                        className="screen-translate-tab"
                        onClick={() => setPanelTab("furigana")}
                      >
                        {t("screenTranslate.overlay.furigana")}
                      </button>
                      <button
                        type="button"
                        role="tab"
                        aria-selected={activePanelTab === "translation"}
                        className="screen-translate-tab"
                        onClick={() => setPanelTab("translation")}
                      >
                        {t("screenTranslate.overlay.translation")}
                      </button>
                      {showGrammar ? (
                        <button
                          type="button"
                          role="tab"
                          aria-selected={activePanelTab === "grammar"}
                          className="screen-translate-tab"
                          onClick={() => setPanelTab("grammar")}
                        >
                          {t("screenTranslate.overlay.grammar")}
                        </button>
                      ) : null}
                    </div>

                    <div role="tabpanel">
                      {activePanelTab === "furigana" ? (
                        <>
                          {result?.sourceText ? (
                            <p className="screen-translate-history__source" lang="ja">
                              {result.sourceText}
                            </p>
                          ) : null}
                          {result && result.words.length > 0 ? (
                            <ul className="screen-translate-panel-words">
                              {result.words.map((item, idx) => (
                                <li key={idx}>
                                  <div className="screen-translate-panel-words__head">
                                    <strong lang="ja">{item.surface}</strong>
                                    {item.reading && item.reading !== item.surface ? (
                                      <span lang="ja">{item.reading}</span>
                                    ) : null}
                                    {item.romaji ? (
                                      <span lang="ja-Latn">{item.romaji}</span>
                                    ) : null}
                                    {item.pitch ? <span>[{item.pitch}]</span> : null}
                                  </div>
                                  {item.meaning || item.dictionary ? (
                                    <span>{item.meaning || item.dictionary}</span>
                                  ) : null}
                                </li>
                              ))}
                            </ul>
                          ) : (
                            <p className="screen-translate-card__hint">
                              {t("screenTranslate.overlay.noWords")}
                            </p>
                          )}
                        </>
                      ) : activePanelTab === "grammar" ? (
                        result && result.grammar.length > 0 ? (
                          <ul className="screen-translate-grammar-list">
                            {result.grammar.map((point, idx) => (
                              <li key={idx}>
                                <strong>{point.pattern}</strong>: {point.explanation}
                              </li>
                            ))}
                          </ul>
                        ) : (
                          <p className="screen-translate-card__hint">
                            {t("screenTranslate.overlay.grammarEmpty")}
                          </p>
                        )
                      ) : (
                        <>
                          {result && (
                            <>
                              <p className="screen-translate-card__meta">
                                {t("screenTranslate.overlay.latency", {
                                  ocr: result.ocrMs,
                                  ai: result.analysisMs,
                                })}
                              </p>
                              <p className="screen-translate-history__source">
                                {result.sourceText}
                              </p>
                              {result.translation ? <p>{result.translation}</p> : null}
                              {result.sentenceNote ? (
                                <p className="screen-translate-card__hint">
                                  {result.sentenceNote}
                                </p>
                              ) : null}
                              {snapshot.usage.reported && (
                                <p className="screen-translate-card__meta">
                                  {t("screenTranslate.overlay.tokens", {
                                    total: snapshot.usage.totalTokens,
                                    requests: snapshot.usage.requests,
                                  })}
                                </p>
                              )}
                            </>
                          )}
                          <p className="screen-translate-card__meta">
                            {t("screenTranslate.overlay.historyTitle")}
                          </p>
                          {history.length === 0 ? (
                            <p className="screen-translate-card__hint">
                              {t("screenTranslate.overlay.historyEmpty")}
                            </p>
                          ) : (
                            <ul className="screen-translate-history">
                              {history.map((item) => (
                                <li key={item.id}>
                                  <span className="screen-translate-history__source">
                                    {item.sourceText}
                                  </span>
                                  <span>{item.translation}</span>
                                </li>
                              ))}
                            </ul>
                          )}
                        </>
                      )}
                    </div>
                  </section>
                ) : null}

                {cropOpen ? (
                  <section className="screen-translate-card">
                    <header className="screen-translate-card__head">
                      <h2 className="screen-translate-card__title">
                        {t("screenTranslate.overlay.cropTitle", {
                          game:
                            currentGame ?? t("screenTranslate.overlay.cropGameFallback"),
                        })}
                      </h2>
                      <button
                        type="button"
                        className="screen-translate-card__close"
                        onClick={() => setCropOpen(false)}
                      >
                        {t("screenTranslate.overlay.close")}
                      </button>
                    </header>
                    {!snapshot.trackedGameId ? (
                      <p className="screen-translate-card__hint">
                        {t("screenTranslate.overlay.cropNeedsGame")}
                      </p>
                    ) : (
                      <>
                        <TextAreaCropEditor
                          variant="overlay"
                          crop={cropDraft}
                          onChange={(crop) => {
                            setCropNotice(null);
                            setCropDraft(crop);
                          }}
                        />
                        {cropNotice ? (
                          <p className="screen-translate-card__hint" role="status">
                            {cropNotice === "saved"
                              ? t("screenTranslate.overlay.cropSaved")
                              : t("screenTranslate.overlay.cropCleared")}
                          </p>
                        ) : null}
                        <div className="screen-translate-card__actions">
                          <button
                            type="button"
                            className="screen-translate-tool screen-translate-tool--primary"
                            onClick={() => void saveCrop()}
                          >
                            {t("screenTranslate.overlay.saveCrop")}
                          </button>
                          <button
                            type="button"
                            className="screen-translate-tool"
                            onClick={() => void clearCrop()}
                          >
                            {t("screenTranslate.overlay.useDefaultCrop")}
                          </button>
                        </div>
                      </>
                    )}
                  </section>
                ) : null}

                {debug || debugError ? (
                  <section className="screen-translate-card">
                    <header className="screen-translate-card__head">
                      <h2 className="screen-translate-card__title">
                        {t("screenTranslate.overlay.debugTitle")}
                      </h2>
                      <button
                        type="button"
                        className="screen-translate-card__close"
                        onClick={() => {
                          setDebug(null);
                          setDebugError(false);
                        }}
                      >
                        {t("screenTranslate.overlay.close")}
                      </button>
                    </header>
                    {debug ? (
                      <>
                        <p className="screen-translate-card__hint">
                          {t("screenTranslate.overlay.debugMeta", {
                            width: debug.width,
                            height: debug.height,
                            source: debug.source,
                          })}
                        </p>
                        <div
                          className="screen-translate-preview"
                          style={{ aspectRatio: `${debug.width} / ${debug.height}` }}
                        >
                          <img
                            src={debug.previewDataUrl}
                            alt={t("screenTranslate.overlay.previewAlt")}
                            width={debug.width}
                            height={debug.height}
                          />
                          <div
                            className="screen-translate-preview__crop"
                            style={normRectStyle(debug.crop)}
                            aria-hidden
                          />
                        </div>
                      </>
                    ) : (
                      <p className="screen-translate-card__error" role="alert">
                        {t("screenTranslate.overlay.debugError")}
                      </p>
                    )}
                  </section>
                ) : null}
              </div>
            )}
          </div>

          {visibleResult?.words.map(
            (word, index) =>
              word.bbox && (
                <button
                  key={visibleResult.id + "-" + index}
                  type="button"
                  className="screen-translate-word"
                  data-hit
                  aria-label={
                    word.reading ? word.surface + " " + word.reading : word.surface
                  }
                  style={normRectStyle(word.bbox)}
                  onMouseEnter={() => setHoveredWord(word)}
                  onMouseLeave={() => setHoveredWord(null)}
                  onFocus={() => setHoveredWord(word)}
                  onBlur={() => setHoveredWord(null)}
                  onClick={() => {
                    setCardFeedback(null);
                    setPanelTab(null);
                    setCropOpen(false);
                    setDebug(null);
                    setDebugError(false);
                    setPinnedWord(word);
                  }}
                />
              ),
          )}

          {activePinned && activePinned.bbox && visibleResult && (
            <div
              className="screen-translate-pinned-anchor"
              style={cardAnchorStyle(activePinned.bbox)}
            >
              <div className="screen-translate-pinned-actions" data-hit>
                <button
                  type="button"
                  className="screen-translate-tool"
                  disabled={cardBusy}
                  onClick={() =>
                    void speakText(activePinned.reading || activePinned.surface)
                  }
                >
                  {t("screenTranslate.overlay.speakWord")}
                </button>
                <button
                  type="button"
                  className="screen-translate-tool"
                  disabled={cardBusy}
                  onClick={() => void speakText(visibleResult.sourceText)}
                >
                  {t("screenTranslate.overlay.speakSentence")}
                </button>
                <button
                  type="button"
                  className="screen-translate-tool"
                  disabled={cardBusy}
                  onClick={() => void addToAnki(activePinned)}
                >
                  {t("screenTranslate.overlay.addAnki")}
                </button>
                <button
                  type="button"
                  className="screen-translate-card__close"
                  aria-label={t("screenTranslate.overlay.close")}
                  onClick={() => {
                    setPinnedWord(null);
                    setCardFeedback(null);
                  }}
                >
                  ×
                </button>
              </div>
            </div>
          )}
        </>
      ) : null}
    </div>
  );
}
