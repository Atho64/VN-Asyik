/**
 * The only place the frontend talks to Rust.
 *
 * Every response is parsed by its zod schema before it reaches a component, so a
 * contract drift fails here with a readable error instead of rendering garbage.
 * Calls require the Tauri shell; tests mock the command boundary explicitly.
 */

import { invoke } from "@tauri-apps/api/core";
import { z } from "zod";

import {
  walkthroughViewSchema,
  walkthroughIndexEntrySchema,
  executableWindowSchema,
  type ExecutableWindow,
  type WalkthroughView,
  type WalkthroughRoute,
  type WalkthroughIndexEntry,
  uiPrefsSchema,
  windowLaunchViewSchema,
  startupPrefsViewSchema,
  type UiPrefs,
  type UiPrefsPatch,
  type WindowLaunchView,
  type WindowLaunchInput,
  type StartupPrefsView,
  type StartupPrefsPatch,
  androidAppSchema,
  androidSessionViewSchema,
  type AndroidApp,
  type AndroidSessionView,
  afkConfigSchema,
  applyResultSchema,
  timelinePageSchema,
  yearReviewSchema,
  libraryWrappedSchema,
  memoryEventSchema,
  journalExportOutcomeSchema,
  chapterSchema,
  chapterCapabilityViewSchema,
  routeViewSchema,
  type RouteView,
  usageAccessViewSchema,
  syncStatusSchema,
  syncOutcomeSchema,
  conflictViewSchema,
  tasteViewSchema,
  appearanceViewSchema,
  updateViewSchema,
  forYouProfileSchema,
  forYouPageSchema,
  type ForYouProfile,
  type ForYouPage,
  type ForYouRequest,
  launchCapabilitySchema,
  launchOutcomeSchema,
  titleConfigSchema,
  statsPayloadSchema,
  homeSummarySchema,
  storageCleanupResultSchema,
  storageUsageSummarySchema,
  type StorageCleanupResult,
  type StorageUsageSummary,
  patternTestSchema,
  bulkImportSchema,
  refreshAllSchema,
  searchResponseSchema,
  chapterViewSchema,
  detailPayloadSchema,
  importOutcomeSchema,
  localArtSchema,
  manualTimerViewSchema,
  logEntrySchema,
  pullResultSchema,
  pushResultSchema,
  queueEntrySchema,
  screenshotGallerySchema,
  screenshotViewSchema,
  syncSettingsSchema,
  executableCandidateSchema,
  gameExecutableSchema,
  trackerCapabilitySchema,
  autoRouteStatusSchema,
  type AutoRouteStatus,
  trackingStatusSchema,
  ulistLabelInfoSchema,
  vndbAccountSchema,
  vndbStatusSchema,
  endingSchema,
  gameCardSchema,
  gameSchema,
  importSummarySchema,
  dataImportPreviewSchema,
  dataImportResultSchema,
  platformInfoSchema,
  gameSessionsPageSchema,
  playSessionSchema,
  prefsSchema,
  statusBreakdownSchema,
  type AfkConfig,
  type Chapter,
  type ChapterCapabilityView,
  type GameSessionsPage,
  type UsageAccessView,
  type SyncStatus,
  type SyncOutcome,
  type ConflictView,
  type TasteView,
  type AppearanceView,
  type UpdateView,
  type LaunchCapability,
  type LaunchOutcome,
  type TitleConfig,
  type StatsPayload,
  type HomeSummary,
  type PatternTest,
  type BulkImportOutcome,
  type MissingEntry,
  type DetailPayload,
  type ScreenshotGallery,
  type ScreenshotView,
  type SearchResponse,
  type ImportOutcome,
  type RefreshAllOutcome,
  type EndingInput,
  type ApplyResult,
  type ConflictPolicy,
  type LabelMapping,
  type LocalArt,
  type LogEntry,
  type PullResult,
  type PushResult,
  type QueueEntry,
  type SyncSettings,
  type ChapterView,
  type ExecutableCandidate,
  type GameExecutable,
  type MapRunnerTargetInput,
  type ManualTimerView,
  type TrackerCapability,
  type TrackingStatus,
  type UlistLabelInfo,
  type VndbAccount,
  type VndbStatus,
  type Ending,
  type Game,
  type GameCard,
  type ImportSummary,
  type DataImportPreview,
  type DataImportResult,
  type PlatformInfo,
  type PlaySession,
  type Prefs,
  type StatusBreakdown,
  type TimelinePage,
  type YearReview,
  type LibraryWrapped,
  type MemoryEvent,
  type JournalExportOutcome,
  presenceActivitySchema,
  presenceSettingsSchema,
  presenceStatusSchema,
  type PresenceActivity,
  type PresenceSettings,
  type PresenceStatus,
  themeSchema,
  type ThemeView,
  screenshotCardSchema,
  screenshotFeedCardSchema,
  screenshotMediaSchema,
  type ScreenshotFeedCard,
  type ScreenshotMedia,
  captureStatusSchema,
  type ScreenshotCard,
  type CaptureStatus,
  screenTranslateSnapshotSchema,
  screenTranslateResultSchema,
  screenTranslateGlossaryEntrySchema,
  screenTranslateGlossaryImportSchema,
  capturePreviewSchema,
  providerTestResultSchema,
  providerModelListSchema,
  ankiStatusSchema,
  type ScreenTranslateSnapshot,
  type ScreenTranslateSettings,
  type ScreenTranslateResult,
  type ScreenTranslateGlossaryEntry,
  type ScreenTranslateGlossaryImport,
  type CapturePreview,
  type ProviderTestResult,
  type AnkiStatus,
  type AnkiCardInput,
  type CropRect,
  type HitRegion,
} from "./types";

/** A command failure the UI can display directly. */
export class IpcError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "IpcError";
    this.code = code;
  }
}

const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export async function call<T>(
  command: string,
  schema: z.ZodType<T>,
  args?: Record<string, unknown>,
): Promise<T> {
  try {
    const raw = await invoke<unknown>(command, args);
    const parsed = schema.safeParse(raw);
    if (!parsed.success) {
      throw new IpcError(
        "contract",
        `Unexpected response from ${command}: ${parsed.error.message}`,
      );
    }
    return parsed.data;
  } catch (error) {
    if (error instanceof IpcError) throw error;
    if (error && typeof error === "object" && "code" in error && "message" in error) {
      const shaped = error as { code: unknown; message: unknown };
      throw new IpcError(String(shaped.code), String(shaped.message));
    }
    throw new IpcError("ipc", error instanceof Error ? error.message : String(error));
  }
}

/** Requests already on the wire, keyed by command. */
const inFlight = new Map<string, Promise<unknown>>();

/** Deduplicates concurrent identical no-arg IPC requests until the in-flight call settles. */
function shared<T>(key: string, run: () => Promise<T>): Promise<T> {
  const pending = inFlight.get(key);
  if (pending) return pending as Promise<T>;
  const request = run().finally(() => inFlight.delete(key));
  inFlight.set(key, request);
  return request;
}

/** Result of a filtered, sorted library query. */
export interface LibraryPayload {
  games: GameCard[];
  prefs: Prefs;
}

export interface CreateGameInput {
  title: string;
  status?: string;
}

export interface UpdateGameInput {
  id: string;
  title?: string;
  status?: string;
  rating?: number | null;
  notes?: string | null;
  manual_playtime_ms?: number;
  vndb_id?: string;
}

export interface ManualSessionInput {
  gameId: string;
  startedAtMs: number;
  endedAtMs: number;
}

/** The command surface, one method per Rust command. */
export interface Api {
  listGames(): Promise<GameCard[]>;
  getGame(id: string): Promise<GameCard | null>;
  createGame(input: CreateGameInput): Promise<Game>;
  updateGame(input: UpdateGameInput): Promise<Game>;
  deleteGame(id: string): Promise<void>;
  listChapters(gameId: string): Promise<Chapter[]>;
  listSessions(gameId: string): Promise<PlaySession[]>;
  /** A bounded session page plus exact totals over all sessions. */
  listGameSessions(
    gameId: string,
    before?: { startedAt: number; id: string },
  ): Promise<GameSessionsPage>;
  /** A bounded page of cross-game Timeline events, newest first. */
  timelinePage(before?: { ts: number; id: string }): Promise<TimelinePage>;
  /** Yearly aggregates for the review card on the Stats page. */
  yearReview(year: number): Promise<YearReview>;
  /** Library-wide aggregates for the all-time wrapped card. */
  libraryWrapped(): Promise<LibraryWrapped>;
  /** Save the Year in Review share card as a PNG. */
  saveShareCard(dataUrl: string, filename: string): Promise<boolean>;
  /** Share the Year in Review card through the Android share sheet. */
  shareShareCard(dataUrl: string, filename: string): Promise<void>;
  /**
   * Moments from earlier years that share today's month and day.
   *
   * Empty is a normal answer, not an error: most days have no anniversary, and
   * the card that shows this is hidden rather than rendered as "nothing".
   */
  onThisDay(): Promise<MemoryEvent[]>;
  /**
   * Write one game's journal as a readable Markdown or HTML document.
   *
   * Distinct from the library export, which carries sync rows so another device
   * can restore them. This is the same journal as prose a person can keep.
   */
  journalExport(
    gameId: string,
    format: "markdown" | "html",
  ): Promise<JournalExportOutcome>;
  listEndings(gameId: string): Promise<Ending[]>;
  gameRoutes(gameId: string): Promise<RouteView[]>;
  createRoute(gameId: string, name: string): Promise<string>;
  renameRoute(routeId: string, name: string): Promise<void>;
  mergeRoutes(sourceId: string, targetId: string): Promise<void>;
  deleteRoute(routeId: string): Promise<void>;
  deleteChapter(chapterId: string): Promise<void>;
  setChapterRoute(chapterId: string, routeId: string | null): Promise<void>;
  setEndingRoute(endingId: string, routeId: string | null): Promise<void>;
  createEnding(input: EndingInput): Promise<Ending>;
  updateEnding(endingId: string, input: EndingInput): Promise<Ending>;
  deleteEnding(endingId: string): Promise<void>;
  addManualSession(input: ManualSessionInput): Promise<PlaySession>;
  statusBreakdown(): Promise<StatusBreakdown>;
  /** One bounded payload for the Home landing screen. */
  homeSummary(): Promise<HomeSummary>;
  playtimeTotals(): Promise<[number, number]>;
  playtimeByDay(): Promise<Array<[number, number]>>;
  /** Local-day buckets of finished games, for the heatmap's finished marks. */
  finishedByDay(): Promise<Array<[number, number]>>;
  startedByDay(): Promise<Array<[number, number]>>;
  getPrefs(): Promise<Prefs>;
  setTheme(value: string): Promise<Prefs>;
  setLanguage(value: string): Promise<Prefs>;
  setNsfwMode(value: string): Promise<Prefs>;
  setReduceEffects(value: boolean): Promise<Prefs>;
  getAfkConfig(): Promise<AfkConfig>;
  setAfkConfig(thresholdMs: number, excludeAfk: boolean): Promise<AfkConfig>;
  getCountUnfocused(): Promise<boolean>;
  setCountUnfocused(value: boolean): Promise<boolean>;
  vndbSearch(query: string, page?: number): Promise<SearchResponse>;
  /** The library's taste seeds for the For-you recommendations. */
  forYouProfile(): Promise<ForYouProfile>;
  /** One page of VNDB entries matching the library's taste. */
  forYouSearch(request: ForYouRequest): Promise<ForYouPage>;
  vndbPreview(vnId: string): Promise<DetailPayload>;
  vndbRefreshDetail(gameId: string): Promise<DetailPayload>;
  vndbRefreshAll(startAt?: number): Promise<RefreshAllOutcome>;
  vndbImport(vnId: string): Promise<ImportOutcome>;
  vndbImportMany(entries: MissingEntry[]): Promise<BulkImportOutcome>;
  vndbDetail(vnId: string): Promise<DetailPayload | null>;
  vndbLocalArt(vnId: string): Promise<LocalArt>;
  /** A game's user-chosen cover art, keyed by game id rather than VN id. */
  gameCustomArt(id: string): Promise<LocalArt>;
  /** Import an image file as this game's cover. */
  setGameCustomCover(id: string, path: string): Promise<Game>;
  /** Remove the custom cover and fall back to the previous artwork. */
  clearGameCustomCover(id: string): Promise<Game>;
  /** Cached VNDB screenshot gallery carrying both sharp and pre-blurred URLs per tile for policy switching. */
  vndbScreenshots(vnId: string): Promise<ScreenshotGallery>;
  /** One screenshot at full cached size, for the lightbox. */
  vndbScreenshotFetch(vnId: string, imageId: string): Promise<ScreenshotView>;
  /**
   * One screenshot at tile size, for a surface that is not the lightbox.
   *
   * A journal card paints at ~320 px; asking for the full copy would ship a
   * 1920 px image into a slot a sixth of that.
   */
  vndbScreenshotTile(vnId: string, imageId: string): Promise<ScreenshotView>;
  setGameAccent(id: string, accent: string): Promise<Game>;
  vndbStatus(): Promise<VndbStatus>;
  vndbConnect(token: string): Promise<VndbAccount>;
  vndbDisconnect(): Promise<void>;
  vndbTokenHint(): Promise<string | null>;
  vndbSyncSettings(): Promise<SyncSettings>;
  vndbSaveSyncSettings(
    mapping: LabelMapping,
    policy: ConflictPolicy,
  ): Promise<SyncSettings>;
  vndbPull(): Promise<PullResult>;
  vndbApplySync(input: {
    decisions: Array<{
      vn_id: string;
      fields: Array<{ field: string; resolution: string }>;
    }>;
    push_all_local: boolean;
  }): Promise<ApplyResult>;
  vndbPushPending(): Promise<PushResult>;
  vndbQueue(): Promise<QueueEntry[]>;
  vndbLog(): Promise<LogEntry[]>;
  vndbLabels(): Promise<UlistLabelInfo[]>;
  trackingCapability(): Promise<TrackerCapability>;
  trackingStatus(): Promise<TrackingStatus>;
  trackingSetEnabled(enabled: boolean): Promise<TrackerCapability>;
  trackingSetMode(mode: string): Promise<TrackerCapability>;
  trackingSetAutoResumeRoute(enabled: boolean): Promise<TrackerCapability>;
  trackingAutoRouteStatus(gameId: string): Promise<AutoRouteStatus>;
  trackingClearAutoRoute(gameId: string): Promise<AutoRouteStatus>;
  trackingMapExecutable(gameId: string, exePath: string): Promise<GameExecutable>;
  trackingExecutableWindows(): Promise<ExecutableWindow[]>;
  trackingMapWindow(gameId: string, windowKey: string): Promise<GameExecutable>;
  trackingMapRunnerTarget(input: MapRunnerTargetInput): Promise<GameExecutable>;
  trackingListExecutables(): Promise<GameExecutable[]>;
  trackingRemoveExecutable(id: string): Promise<void>;
  trackingListChapters(gameId: string): Promise<ChapterView[]>;
  trackingChapterCapability(gameId?: string): Promise<ChapterCapabilityView>;
  trackingUsageAccess(): Promise<UsageAccessView>;
  syncStatus(): Promise<SyncStatus>;
  syncRun(folder: string): Promise<SyncOutcome>;
  syncConflicts(limit: number): Promise<ConflictView[]>;
  tasteProfile(): Promise<TasteView>;
  appearanceGet(): Promise<AppearanceView>;
  appearanceSet(input: {
    accent: string | null;
    backgroundPath: string | null;
    clearBackground: boolean;
    backgroundDim: number;
    theme: ThemeView | null;
    clearTheme: boolean;
    gameTint: boolean;
  }): Promise<AppearanceView>;
  screenshotStatus(): Promise<CaptureStatus>;
  screenshotCapture(gameId?: string): Promise<ScreenshotCard>;
  screenshotImport(gameId: string, paths: string[]): Promise<ScreenshotCard[]>;
  screenshotUpdateCaption(id: string, caption: string): Promise<void>;
  screenshotOpenFile(id: string): Promise<void>;
  screenshotList(gameId: string): Promise<ScreenshotCard[]>;
  screenshotListAll(): Promise<ScreenshotFeedCard[]>;
  screenshotImage(id: string): Promise<string>;
  screenshotMedia(id: string): Promise<ScreenshotMedia>;
  screenshotDelete(id: string): Promise<void>;
  screenshotCopy(dataUrl: string): Promise<void>;
  screenshotSave(dataUrl: string, filename: string): Promise<boolean>;
  themeExportFile(theme: ThemeView): Promise<boolean>;
  themeImportFile(): Promise<ThemeView | null>;
  updateCheck(force: boolean): Promise<UpdateView>;
  updateInstall(): Promise<string>;
  launchCapability(): Promise<LaunchCapability>;
  launchSaveSettings(input: {
    launcherDir?: string | null;
    guid?: string | null;
    /** Omit to leave the current on/off state untouched. */
    emulatorEnabled?: boolean;
  }): Promise<LaunchCapability>;
  launchGame(gameId: string): Promise<LaunchOutcome>;
  statsDerived(period: string): Promise<StatsPayload>;
  trackingTitleConfig(): Promise<TitleConfig>;
  trackingSaveTitleConfig(format: string, pattern: string | null): Promise<TitleConfig>;
  trackingTestTitlePattern(pattern: string, titles: string[]): Promise<PatternTest[]>;
  trackingOpenUsageSettings(): Promise<void>;
  trackingAndroidApps(): Promise<AndroidApp[]>;
  trackingAndroidStatus(): Promise<AndroidSessionView>;
  trackingAndroidSession(): Promise<AndroidSessionView>;
  trackingAndroidStop(): Promise<AndroidSessionView>;
  syncExportFile(): Promise<boolean>;
  syncImportFile(): Promise<SyncOutcome | null>;
  syncShareFile(): Promise<void>;
  trackingRenameChapter(chapterId: string, displayName: string | null): Promise<void>;
  trackingCreateChapter(
    gameId: string,
    name: string,
    routeName: string | null,
    routeId?: string | null,
  ): Promise<string>;
  trackingManualStatus(): Promise<ManualTimerView>;
  trackingManualStart(chapterId: string, gameId: string): Promise<ManualTimerView>;
  trackingManualStartRoute(routeId: string, gameId: string): Promise<ManualTimerView>;
  trackingManualPause(): Promise<ManualTimerView>;
  trackingManualResume(): Promise<ManualTimerView>;
  trackingManualStop(): Promise<ManualTimerView>;
  trackingPause(): Promise<void>;
  trackingResume(): Promise<void>;
  trackingStop(): Promise<void>;
  trackingListScanFolders(): Promise<string[]>;
  trackingAddScanFolder(path: string): Promise<void>;
  trackingRemoveScanFolder(path: string): Promise<void>;
  trackingScanFolder(path: string): Promise<ExecutableCandidate[]>;
  exportBackup(): Promise<unknown>;
  importBackup(payload: unknown): Promise<ImportSummary>;
  exportBackupFile(): Promise<boolean>;
  importBackupFile(): Promise<ImportSummary | null>;
  shareBackupFile(): Promise<void>;
  dataOpenFile(): Promise<DataImportPreview | null>;
  dataExportFile(): Promise<boolean>;
  dataShareFile(): Promise<void>;
  dataApplyImport(id: string, mode?: "merge" | "restore"): Promise<DataImportResult>;
  dataCancelImport(id: string): Promise<void>;
  platformInfo(): Promise<PlatformInfo>;
  presenceStatus(): Promise<PresenceStatus>;
  presenceGetSettings(): Promise<PresenceSettings>;
  presenceSaveSettings(settings: PresenceSettings, gameId?: string): Promise<void>;
  presenceEffectiveSettings(gameId?: string): Promise<PresenceSettings>;
  presenceResetGameSettings(gameId: string): Promise<PresenceSettings>;
  presenceSetEnabled(enabled: boolean): Promise<PresenceSettings>;
  presenceClear(): Promise<void>;
  /**
   * Render the activity the given settings would produce.
   *
   * `cycleIndex` / `stateCycleIndex` step the preview through a rotation list, so
   * a user can check entry 3 of a template list without saving first.
   */
  presencePreview(
    settings: PresenceSettings,
    gameId?: string,
    cycleIndex?: number,
    stateCycleIndex?: number,
  ): Promise<PresenceActivity>;
  presenceHasToken(): Promise<boolean>;
  presenceSaveToken(token: string): Promise<void>;
  presenceClearToken(): Promise<void>;
  presenceTokenPreview(): Promise<string | null>;
  /** imgbb API key for the presence image host, in the OS credential store. */
  presenceImageKeySave(key: string): Promise<void>;
  presenceImageKeyClear(): Promise<void>;
  presenceImageKeyPreview(): Promise<string | null>;
  /** Open a URL in the OS default browser. Validated on the Rust side. */
  openExternal(url: string): Promise<void>;
  walkthroughGet(gameId: string, vnId?: string | null): Promise<WalkthroughView | null>;
  walkthroughSearchCandidate(
    gameId: string,
    vnId?: string | null,
  ): Promise<WalkthroughIndexEntry[]>;
  walkthroughSearch(query: string): Promise<WalkthroughIndexEntry[]>;
  walkthroughFetch(
    gameId: string,
    vnId?: string | null,
    url?: string | null,
  ): Promise<WalkthroughView>;
  walkthroughTranslate(
    gameId: string,
    provider: "google" | "ai",
    targetLang: "en" | "id",
    vnId?: string | null,
  ): Promise<WalkthroughView>;
  walkthroughToggleItem(gameId: string, itemId: string): Promise<string[]>;
  walkthroughSaveManual(
    gameId: string,
    targetLang: "en" | "id",
    sourceUrl: string,
    sourceRoutes: WalkthroughRoute[],
    texts: string[],
    vnId?: string | null,
  ): Promise<WalkthroughView>;
  walkthroughClearProgress(gameId: string): Promise<void>;
  hideWindow(): Promise<void>;
  minimizeWindow(): Promise<void>;
  showWindow(): Promise<void>;
  toggleWindow(): Promise<boolean>;
  quitApp(): Promise<void>;
  traySetLabels(show: string, hide: string, quit: string): Promise<void>;
  uiPrefsGet(): Promise<UiPrefs>;
  uiPrefsSet(patch: UiPrefsPatch): Promise<UiPrefs>;
  windowLaunchGet(): Promise<WindowLaunchView>;
  windowLaunchSet(input: WindowLaunchInput): Promise<WindowLaunchView>;
  windowLaunchCapture(): Promise<WindowLaunchView>;
  startupPrefsGet(): Promise<StartupPrefsView>;
  startupPrefsSet(patch: StartupPrefsPatch): Promise<StartupPrefsView>;
  windowSetFullscreen(fullscreen: boolean): Promise<void>;
  screenTranslateSnapshot(): Promise<ScreenTranslateSnapshot>;
  screenTranslateSaveSettings(
    settings: ScreenTranslateSettings,
  ): Promise<ScreenTranslateSnapshot>;
  screenTranslateSetEnabled(enabled: boolean): Promise<ScreenTranslateSnapshot>;
  screenTranslateSaveApiKey(
    profileId: string,
    key: string,
  ): Promise<ScreenTranslateSnapshot>;
  screenTranslateClearApiKey(profileId: string): Promise<ScreenTranslateSnapshot>;
  screenTranslateSaveDisplay(
    showFurigana: boolean,
    showTranslation: boolean,
    showGrammar?: boolean,
  ): Promise<ScreenTranslateSnapshot>;
  screenTranslateTestProvider(): Promise<ProviderTestResult>;
  screenTranslateListProviderModels(): Promise<string[]>;
  screenTranslateDownloadModels(): Promise<ScreenTranslateSnapshot>;
  screenTranslateDownloadLocalData(): Promise<ScreenTranslateSnapshot>;
  screenTranslateSetAutoPaused(paused: boolean): Promise<ScreenTranslateSnapshot>;
  screenTranslateSpeak(text: string): Promise<void>;
  screenTranslateAnkiStatus(): Promise<AnkiStatus>;
  screenTranslateAnkiAdd(card: AnkiCardInput): Promise<void>;
  screenTranslateAnalyze(): Promise<ScreenTranslateResult>;
  screenTranslateCapturePreview(): Promise<CapturePreview>;
  screenTranslateSetGameCrop(
    gameId: string,
    crop: CropRect,
  ): Promise<ScreenTranslateSnapshot>;
  screenTranslateClearGameCrop(gameId: string): Promise<ScreenTranslateSnapshot>;
  screenTranslateSetHitRegions(regions: HitRegion[]): Promise<void>;
  screenTranslateAndroidStart(): Promise<ScreenTranslateSnapshot>;
  screenTranslateAndroidStop(): Promise<ScreenTranslateSnapshot>;
  screenTranslateGetGlossary(gameId: string): Promise<ScreenTranslateGlossaryEntry[]>;
  screenTranslateSaveGlossary(
    gameId: string,
    entries: ScreenTranslateGlossaryEntry[],
  ): Promise<ScreenTranslateGlossaryEntry[]>;
  screenTranslateImportVndbGlossary(
    gameId: string,
  ): Promise<ScreenTranslateGlossaryImport>;
  storageUsageSummary(): Promise<StorageUsageSummary>;
  storageClearVndbCache(): Promise<StorageCleanupResult>;
  storageClearScreenTranslate(): Promise<StorageCleanupResult>;
  storageClearLegacyAi(): Promise<StorageCleanupResult>;
  storageVacuumDatabase(): Promise<StorageCleanupResult>;
  storageClearTempCache(): Promise<StorageCleanupResult>;
}

/** `void` commands still resolve to `null` over IPC. */
const voidSchema = z.unknown().transform(() => undefined as void);

/** Runs `run` immediately and reschedules after `intervalMs` once settled so slow calls never overlap. */
export function startPolling(run: () => Promise<void>, intervalMs: number): () => void {
  let stopped = false;
  let timer = 0;
  const tick = async (): Promise<void> => {
    if (stopped) return;
    try {
      await run();
    } catch {
      // The caller decides how to report a failure; polling continues.
    } finally {
      if (!stopped) timer = window.setTimeout(() => void tick(), intervalMs);
    }
  };
  void tick();
  return () => {
    stopped = true;
    window.clearTimeout(timer);
  };
}

/** Reschedules polling only while mounted so slow IPC round trips never pile up. */
export function polled<T>(
  promise: Promise<T>,
  apply: (value: T) => void,
  isActive: () => boolean,
): Promise<void> {
  return promise.then(
    (value) => {
      if (isActive()) apply(value);
    },
    () => undefined,
  );
}

export const api: Api = {
  // The library totals are recomputed by `list_games` on every call, so a second
  // concurrent request (boot, focus refresh, screen reload) would pay a full
  // session aggregate again. Callers share one in-flight answer instead.
  listGames: () => shared("list_games", () => call("list_games", gameCardSchema.array())),
  getGame: (id) => call("get_game", gameCardSchema.nullable(), { id }),
  createGame: (input) => call("create_game", gameSchema, { input }),
  updateGame: (input) => call("update_game", gameSchema, { input }),
  deleteGame: (id) => call("delete_game", voidSchema, { id }),
  listChapters: (gameId) => call("list_chapters", chapterSchema.array(), { gameId }),
  listSessions: (gameId) => call("list_sessions", playSessionSchema.array(), { gameId }),
  listGameSessions: (gameId, before) =>
    call("list_game_sessions", gameSessionsPageSchema, {
      gameId,
      before: before ?? null,
    }),
  timelinePage: (before) =>
    call("timeline_page", timelinePageSchema, { before: before ?? null }),
  yearReview: (year) => call("year_review", yearReviewSchema, { year }),
  libraryWrapped: () => call("library_wrapped", libraryWrappedSchema),
  saveShareCard: (dataUrl, filename) =>
    call("save_share_card", z.boolean(), { filename, dataUrl }),
  shareShareCard: (dataUrl, filename) =>
    call("share_share_card", voidSchema, { filename, dataUrl }),
  listEndings: (gameId) => call("list_endings", endingSchema.array(), { gameId }),
  gameRoutes: (gameId) => call("game_routes", routeViewSchema.array(), { gameId }),
  createRoute: (gameId, name) => call("create_route", z.string(), { gameId, name }),
  renameRoute: (routeId, name) => call("rename_route", voidSchema, { routeId, name }),
  mergeRoutes: (sourceId, targetId) =>
    call("merge_routes", voidSchema, { sourceId, targetId }),
  deleteRoute: (routeId) => call("delete_route", voidSchema, { routeId }),
  deleteChapter: (chapterId) => call("delete_chapter", voidSchema, { chapterId }),
  setChapterRoute: (chapterId, routeId) =>
    call("set_chapter_route", voidSchema, { chapterId, routeId }),
  setEndingRoute: (endingId, routeId) =>
    call("set_ending_route", voidSchema, { endingId, routeId }),
  createEnding: (input) =>
    call("create_ending", endingSchema, {
      gameId: input.gameId,
      name: input.name,
      route: input.route,
      achieved: input.achieved,
      achievedAtMs: input.achievedAt,
    }),
  updateEnding: (endingId, input) =>
    call("update_ending", endingSchema, {
      endingId,
      name: input.name,
      route: input.route,
      achieved: input.achieved,
      achievedAtMs: input.achievedAt,
    }),
  deleteEnding: (endingId) => call("delete_ending", voidSchema, { endingId }),
  addManualSession: (input) =>
    call("add_manual_session", playSessionSchema, {
      input: {
        game_id: input.gameId,
        started_at_ms: input.startedAtMs,
        ended_at_ms: input.endedAtMs,
      },
    }),
  statusBreakdown: () => call("status_breakdown", statusBreakdownSchema),
  homeSummary: () => call("home_summary", homeSummarySchema),
  /** Moments from earlier years that share today's month and day. */
  onThisDay: () => call("on_this_day", memoryEventSchema.array()),
  /** Write one game's journal as a readable Markdown or HTML document. */
  journalExport: (gameId, format) =>
    call("journal_export_file", journalExportOutcomeSchema, { gameId, format }),
  playtimeTotals: () => call("playtime_totals", z.tuple([z.number(), z.number()])),
  playtimeByDay: () =>
    call("playtime_by_day", z.array(z.tuple([z.number(), z.number()]))),
  /** Local-day buckets of finished games, for the heatmap's finished marks. */
  finishedByDay: () =>
    call("finished_by_day", z.array(z.tuple([z.number(), z.number()]))),
  startedByDay: () => call("started_by_day", z.array(z.tuple([z.number(), z.number()]))),
  getPrefs: () => call("get_prefs", prefsSchema),
  setTheme: (value) => call("set_theme", prefsSchema, { value }),
  setLanguage: (value) => call("set_language", prefsSchema, { value }),
  setNsfwMode: (value) => call("set_nsfw_mode", prefsSchema, { value }),
  setReduceEffects: (value) => call("set_reduce_effects", prefsSchema, { value }),
  getAfkConfig: () => call("get_afk_config", afkConfigSchema),
  setAfkConfig: (thresholdMs, excludeAfk) =>
    call("set_afk_config", afkConfigSchema, {
      thresholdMs,
      excludeAfk,
    }),
  getCountUnfocused: () => call("get_count_unfocused", z.boolean()),
  setCountUnfocused: (value) => call("set_count_unfocused", z.boolean(), { value }),
  vndbSearch: (query, page) => call("vndb_search", searchResponseSchema, { query, page }),
  forYouProfile: () => call("for_you_profile", forYouProfileSchema),
  forYouSearch: (request) => call("for_you_search", forYouPageSchema, { request }),
  vndbPreview: (vnId) => call("vndb_preview", detailPayloadSchema, { vnId }),
  vndbRefreshDetail: (gameId) =>
    call("vndb_refresh_detail", detailPayloadSchema, { gameId }),
  vndbRefreshAll: (startAt) =>
    call("vndb_refresh_all", refreshAllSchema, { startAt: startAt ?? null }),
  vndbImport: (vnId) => call("vndb_import", importOutcomeSchema, { vnId }),
  vndbImportMany: (entries) => call("vndb_import_many", bulkImportSchema, { entries }),
  vndbDetail: (vnId) => call("vndb_detail", detailPayloadSchema.nullable(), { vnId }),
  vndbLocalArt: (vnId) => call("vndb_local_art", localArtSchema, { vnId }),
  gameCustomArt: (id) => call("game_custom_art", localArtSchema, { id }),
  setGameCustomCover: (id, path) =>
    call("set_game_custom_cover", gameSchema, { id, path }),
  clearGameCustomCover: (id) => call("clear_game_custom_cover", gameSchema, { id }),
  vndbScreenshots: (vnId) => call("vndb_screenshots", screenshotGallerySchema, { vnId }),
  vndbScreenshotFetch: (vnId, imageId) =>
    call("vndb_screenshot_fetch", screenshotViewSchema, { vnId, imageId }),
  /** One screenshot at tile size, for a surface that is not the lightbox. */
  vndbScreenshotTile: (vnId, imageId) =>
    call("vndb_screenshot_tile", screenshotViewSchema, { vnId, imageId }),
  setGameAccent: (id, accent) => call("set_game_accent", gameSchema, { id, accent }),
  vndbStatus: () => call("vndb_status", vndbStatusSchema),
  vndbConnect: (token) => call("vndb_connect", vndbAccountSchema, { token }),
  vndbDisconnect: () => call("vndb_disconnect", voidSchema),
  vndbTokenHint: () => call("vndb_token_hint", z.string().nullable()),
  vndbSyncSettings: () => call("vndb_sync_settings", syncSettingsSchema),
  vndbSaveSyncSettings: (mapping, policy) =>
    call("vndb_save_sync_settings", syncSettingsSchema, { mapping, policy }),
  vndbPull: () => call("vndb_pull", pullResultSchema),
  vndbApplySync: (input) => call("vndb_apply_sync", applyResultSchema, { input }),
  vndbPushPending: () => call("vndb_push_pending", pushResultSchema),
  vndbQueue: () => call("vndb_queue", queueEntrySchema.array()),
  vndbLog: () => call("vndb_log", logEntrySchema.array()),
  vndbLabels: () => call("vndb_labels", ulistLabelInfoSchema.array()),
  trackingCapability: () => call("tracking_capability", trackerCapabilitySchema),
  // Polled every few seconds; coalesce so a slow tick cannot queue more work.
  trackingStatus: () =>
    shared("tracking_status", () => call("tracking_status", trackingStatusSchema)),
  trackingSetEnabled: (enabled) =>
    call("tracking_set_enabled", trackerCapabilitySchema, { enabled }),
  trackingSetMode: (mode) => call("tracking_set_mode", trackerCapabilitySchema, { mode }),
  trackingSetAutoResumeRoute: (enabled) =>
    call("tracking_set_auto_resume_route", trackerCapabilitySchema, { enabled }),
  trackingAutoRouteStatus: (gameId) =>
    call("tracking_auto_route_status", autoRouteStatusSchema, { gameId }),
  trackingClearAutoRoute: (gameId) =>
    call("tracking_clear_auto_route", autoRouteStatusSchema, { gameId }),
  trackingMapExecutable: (gameId, exePath) =>
    call("tracking_map_executable", gameExecutableSchema, {
      input: { game_id: gameId, exe_path: exePath },
    }),
  trackingMapRunnerTarget: (input) =>
    call("tracking_map_runner_target", gameExecutableSchema, { input }),
  trackingExecutableWindows: () =>
    call("tracking_executable_windows", executableWindowSchema.array()),
  trackingMapWindow: (gameId, windowKey) =>
    call("tracking_map_window", gameExecutableSchema, { gameId, windowKey }),
  trackingListExecutables: () =>
    call("tracking_list_executables", gameExecutableSchema.array()),
  trackingRemoveExecutable: (id) =>
    call("tracking_remove_executable", voidSchema, { id }),
  trackingListChapters: (gameId) =>
    call("tracking_list_chapters", chapterViewSchema.array(), { gameId }),
  trackingChapterCapability: (gameId) =>
    call("tracking_chapter_capability", chapterCapabilityViewSchema, { gameId }),
  trackingUsageAccess: () => call("tracking_usage_access", usageAccessViewSchema),
  syncStatus: () => call("sync_status", syncStatusSchema),
  syncRun: (folder) => call("sync_run", syncOutcomeSchema, { folder }),
  syncConflicts: (limit) => call("sync_conflicts", conflictViewSchema.array(), { limit }),
  syncExportFile: () => call("sync_export_file", z.boolean()),
  syncImportFile: () => call("sync_import_file", syncOutcomeSchema.nullable()),
  syncShareFile: () => call("sync_share_file", voidSchema),
  trackingAndroidApps: () => call("tracking_android_apps", androidAppSchema.array()),
  trackingAndroidStatus: () => call("tracking_android_status", androidSessionViewSchema),
  trackingAndroidSession: () =>
    shared("tracking_android_session", () =>
      call("tracking_android_session", androidSessionViewSchema),
    ),
  trackingAndroidStop: () => call("tracking_android_stop", androidSessionViewSchema),
  tasteProfile: () => call("taste_profile", tasteViewSchema),
  appearanceGet: () => call("appearance_get", appearanceViewSchema),
  appearanceSet: (input) => call("appearance_set", appearanceViewSchema, { input }),
  screenshotStatus: () => call("screenshot_status", captureStatusSchema),
  screenshotCapture: (gameId) =>
    call("screenshot_capture", screenshotCardSchema, { gameId: gameId ?? null }),
  screenshotImport: (gameId, paths) =>
    call("screenshot_import", z.array(screenshotCardSchema), { gameId, paths }),
  screenshotUpdateCaption: (id, caption) =>
    call("screenshot_update_caption", voidSchema, { id, caption }),
  screenshotOpenFile: (id) => call("screenshot_open_file", voidSchema, { id }),
  screenshotList: (gameId) =>
    call("screenshot_list", z.array(screenshotCardSchema), { gameId }),
  screenshotListAll: () => call("screenshot_list_all", z.array(screenshotFeedCardSchema)),
  screenshotImage: (id) => call("screenshot_image", z.string(), { id }),
  screenshotMedia: (id) => call("screenshot_media", screenshotMediaSchema, { id }),
  screenshotDelete: (id) => call("screenshot_delete", voidSchema, { id }),
  screenshotCopy: (dataUrl) => call("screenshot_copy", voidSchema, { dataUrl }),
  screenshotSave: (dataUrl, filename) =>
    call("screenshot_save", z.boolean(), { dataUrl, filename }),
  themeExportFile: (theme) => call("theme_export_file", z.boolean(), { theme }),
  themeImportFile: () => call("theme_import_file", themeSchema.nullable()),
  updateCheck: (force) => call("update_check", updateViewSchema, { force }),
  updateInstall: () => call("update_install", z.string()),
  launchCapability: () => call("launch_capability", launchCapabilitySchema),
  launchSaveSettings: (input) =>
    call("launch_save_settings", launchCapabilitySchema, { input }),
  launchGame: (gameId) => call("launch_game", launchOutcomeSchema, { gameId }),
  statsDerived: (period) => call("stats_derived", statsPayloadSchema, { period }),
  trackingTitleConfig: () => call("tracking_title_config", titleConfigSchema),
  trackingSaveTitleConfig: (format, pattern) =>
    call("tracking_save_title_config", titleConfigSchema, { format, pattern }),
  trackingTestTitlePattern: (pattern, titles) =>
    call("tracking_test_title_pattern", patternTestSchema.array(), { pattern, titles }),
  trackingOpenUsageSettings: () => call("tracking_open_usage_settings", voidSchema),
  trackingRenameChapter: (chapterId, displayName) =>
    call("tracking_rename_chapter", voidSchema, { chapterId, displayName }),
  trackingCreateChapter: (gameId, name, routeName, routeId = null) =>
    call("tracking_create_chapter", z.string(), { gameId, name, routeName, routeId }),
  trackingManualStatus: () => call("tracking_manual_status", manualTimerViewSchema),
  trackingManualStart: (chapterId, gameId) =>
    call("tracking_manual_start", manualTimerViewSchema, { chapterId, gameId }),
  trackingManualStartRoute: (routeId, gameId) =>
    call("tracking_manual_start_route", manualTimerViewSchema, { routeId, gameId }),
  trackingManualPause: () => call("tracking_manual_pause", manualTimerViewSchema),
  trackingManualResume: () => call("tracking_manual_resume", manualTimerViewSchema),
  trackingManualStop: () => call("tracking_manual_stop", manualTimerViewSchema),
  trackingPause: () => call("tracking_pause", voidSchema),
  trackingResume: () => call("tracking_resume", voidSchema),
  trackingStop: () => call("tracking_stop", voidSchema),
  trackingListScanFolders: () => call("tracking_list_scan_folders", z.string().array()),
  trackingAddScanFolder: (path) => call("tracking_add_scan_folder", voidSchema, { path }),
  trackingRemoveScanFolder: (path) =>
    call("tracking_remove_scan_folder", voidSchema, { path }),
  trackingScanFolder: (path) =>
    call("tracking_scan_folder", executableCandidateSchema.array(), { path }),
  exportBackup: () => call("export_backup", z.unknown()),
  exportBackupFile: () => call("export_backup_file", z.boolean()),
  importBackupFile: () => call("import_backup_file", importSummarySchema.nullable()),
  shareBackupFile: () => call("share_backup_file", voidSchema),
  dataOpenFile: () => call("data_open_file", dataImportPreviewSchema.nullable()),
  dataExportFile: () => call("data_export_file", z.boolean()),
  dataShareFile: () => call("data_share_file", voidSchema),
  dataApplyImport: (id, mode = "merge") =>
    call("data_apply_import", dataImportResultSchema, { id, mode }),
  dataCancelImport: (id) => call("data_cancel_import", voidSchema, { id }),
  importBackup: (payload) => call("import_backup", importSummarySchema, { payload }),
  platformInfo: () => call("platform_info", platformInfoSchema),
  presenceStatus: () => call("presence_status", presenceStatusSchema),
  presenceGetSettings: () => call("presence_get_settings", presenceSettingsSchema),
  presenceSaveSettings: (settings, gameId) =>
    call("presence_save_settings", voidSchema, { settings, gameId }),
  presenceEffectiveSettings: (gameId) =>
    call("presence_effective_settings", presenceSettingsSchema, { gameId }),
  presenceResetGameSettings: (gameId) =>
    call("presence_reset_game_settings", presenceSettingsSchema, { gameId }),
  presenceSetEnabled: (enabled) =>
    call("presence_set_enabled", presenceSettingsSchema, { enabled }),
  presenceClear: () => call("presence_clear", voidSchema),
  presencePreview: (settings, gameId, cycleIndex, stateCycleIndex) =>
    call("presence_preview", presenceActivitySchema, {
      settings,
      gameId,
      cycleIndex,
      stateCycleIndex,
    }),
  presenceHasToken: () => call("presence_has_token", z.boolean()),
  presenceSaveToken: (token) => call("presence_save_token", voidSchema, { token }),
  presenceClearToken: () => call("presence_clear_token", voidSchema),
  presenceTokenPreview: () => call("presence_token_preview", z.string().nullable()),
  presenceImageKeySave: (key) => call("presence_image_key_save", voidSchema, { key }),
  presenceImageKeyClear: () => call("presence_image_key_clear", voidSchema),
  presenceImageKeyPreview: () =>
    call("presence_image_key_preview", z.string().nullable()),
  walkthroughGet: (gameId: string, vnId?: string | null) =>
    call("walkthrough_get", walkthroughViewSchema.nullable(), {
      gameId,
      vnId: vnId ?? null,
    }),
  walkthroughSearchCandidate: (gameId: string, vnId?: string | null) =>
    call("walkthrough_search_candidate", walkthroughIndexEntrySchema.array(), {
      gameId,
      vnId: vnId ?? null,
    }),
  walkthroughSearch: (query: string) =>
    call("walkthrough_search", walkthroughIndexEntrySchema.array(), { query }),
  walkthroughFetch: (gameId: string, vnId?: string | null, url?: string | null) =>
    call("walkthrough_fetch", walkthroughViewSchema, {
      gameId,
      vnId: vnId ?? null,
      url: url ?? null,
    }),
  walkthroughTranslate: (
    gameId: string,
    provider: "google" | "ai",
    targetLang: "en" | "id",
    vnId?: string | null,
  ) =>
    call("walkthrough_translate", walkthroughViewSchema, {
      gameId,
      provider,
      targetLang,
      vnId: vnId ?? null,
    }),
  walkthroughToggleItem: (gameId: string, itemId: string) =>
    call("walkthrough_toggle_item", z.string().array(), { gameId, itemId }),
  walkthroughSaveManual: (gameId, targetLang, sourceUrl, sourceRoutes, texts, vnId) =>
    call("walkthrough_save_manual", walkthroughViewSchema, {
      gameId,
      targetLang,
      sourceUrl,
      sourceRoutes,
      texts,
      vnId: vnId ?? null,
    }),
  walkthroughClearProgress: (gameId: string) =>
    call("walkthrough_clear_progress", voidSchema, { gameId }),
  openExternal: (url) => call("open_external", voidSchema, { url }),
  hideWindow: () => call("hide_window", voidSchema),
  minimizeWindow: () => call("minimize_window", voidSchema),
  showWindow: () => call("show_window", voidSchema),
  toggleWindow: () => call("toggle_window", z.boolean()),
  quitApp: () => call("quit_app", voidSchema),
  traySetLabels: (show, hide, quit) =>
    call("tray_set_labels", voidSchema, { show, hide, quit }),
  uiPrefsGet: () => call("ui_prefs_get", uiPrefsSchema),
  uiPrefsSet: (patch) => call("ui_prefs_set", uiPrefsSchema, { patch }),
  windowLaunchGet: () => call("window_launch_get", windowLaunchViewSchema),
  windowLaunchSet: (input) =>
    call("window_launch_set", windowLaunchViewSchema, { input }),
  windowLaunchCapture: () => call("window_launch_capture", windowLaunchViewSchema),
  startupPrefsGet: () => call("startup_prefs_get", startupPrefsViewSchema),
  startupPrefsSet: (patch) =>
    call("startup_prefs_set", startupPrefsViewSchema, { input: patch }),
  windowSetFullscreen: (fullscreen) =>
    call("window_set_fullscreen", voidSchema, { fullscreen }),
  screenTranslateSnapshot: () =>
    call("screen_translate_snapshot", screenTranslateSnapshotSchema),
  screenTranslateSaveSettings: (settings) =>
    call("screen_translate_save_settings", screenTranslateSnapshotSchema, {
      settings,
    }),
  screenTranslateSetEnabled: (enabled) =>
    call("screen_translate_set_enabled", screenTranslateSnapshotSchema, {
      enabled,
    }),
  screenTranslateSaveApiKey: (profileId, key) =>
    call("screen_translate_save_api_key", screenTranslateSnapshotSchema, {
      profileId,
      key,
    }),
  screenTranslateClearApiKey: (profileId) =>
    call("screen_translate_clear_api_key", screenTranslateSnapshotSchema, {
      profileId,
    }),
  screenTranslateSaveDisplay: (showFurigana, showTranslation, showGrammar) =>
    call("screen_translate_save_display", screenTranslateSnapshotSchema, {
      showFurigana,
      showTranslation,
      showGrammar,
    }),
  screenTranslateTestProvider: () =>
    call("screen_translate_test_provider", providerTestResultSchema),
  screenTranslateListProviderModels: () =>
    call("screen_translate_list_provider_models", providerModelListSchema),
  screenTranslateDownloadModels: () =>
    call("screen_translate_download_models", screenTranslateSnapshotSchema),
  screenTranslateDownloadLocalData: () =>
    call("screen_translate_download_local_data", screenTranslateSnapshotSchema),
  screenTranslateSetAutoPaused: (paused) =>
    call("screen_translate_set_auto_paused", screenTranslateSnapshotSchema, { paused }),
  screenTranslateSpeak: (text) =>
    call("screen_translate_speak", voidSchema, { text }),
  screenTranslateAnkiStatus: () =>
    call("screen_translate_anki_status", ankiStatusSchema),
  screenTranslateAnkiAdd: (card) =>
    call("screen_translate_anki_add", voidSchema, { card }),
  screenTranslateAnalyze: () =>
    call("screen_translate_analyze", screenTranslateResultSchema),
  screenTranslateCapturePreview: () =>
    call("screen_translate_capture_preview", capturePreviewSchema),
  screenTranslateSetGameCrop: (gameId, crop) =>
    call("screen_translate_set_game_crop", screenTranslateSnapshotSchema, {
      gameId,
      crop,
    }),
  screenTranslateClearGameCrop: (gameId) =>
    call("screen_translate_clear_game_crop", screenTranslateSnapshotSchema, {
      gameId,
    }),
  screenTranslateSetHitRegions: (regions) =>
    call("screen_translate_set_hit_regions", voidSchema, { regions }),
  screenTranslateAndroidStart: () =>
    call("screen_translate_android_start", screenTranslateSnapshotSchema),
  screenTranslateAndroidStop: () =>
    call("screen_translate_android_stop", screenTranslateSnapshotSchema),
  screenTranslateGetGlossary: (gameId) =>
    call("screen_translate_get_glossary", screenTranslateGlossaryEntrySchema.array(), {
      gameId,
    }),
  screenTranslateSaveGlossary: (gameId, entries) =>
    call("screen_translate_save_glossary", screenTranslateGlossaryEntrySchema.array(), {
      gameId,
      entries,
    }),
  screenTranslateImportVndbGlossary: (gameId) =>
    call("screen_translate_import_vndb_glossary", screenTranslateGlossaryImportSchema, {
      gameId,
    }),
  storageUsageSummary: () => call("storage_usage_summary", storageUsageSummarySchema),
  storageClearVndbCache: () =>
    call("storage_clear_vndb_cache", storageCleanupResultSchema),
  storageClearScreenTranslate: () =>
    call("storage_clear_screen_translate", storageCleanupResultSchema),
  storageClearLegacyAi: () =>
    call("storage_clear_legacy_ai", storageCleanupResultSchema),
  storageVacuumDatabase: () =>
    call("storage_vacuum_database", storageCleanupResultSchema),
  storageClearTempCache: () =>
    call("storage_clear_temp_cache", storageCleanupResultSchema),
};

/** True when running inside the Tauri shell. */
export const runningInTauri = isTauri;
