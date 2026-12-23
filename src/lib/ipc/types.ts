/** Typed mirror of the Rust command surface, validated at the IPC boundary with zod. */

import { z } from "zod";

export const androidAppSchema = z.object({ package: z.string(), label: z.string() });
export type AndroidApp = z.infer<typeof androidAppSchema>;
export const androidSessionViewSchema = z.object({
  active: z.boolean(),
  gameId: z.string().nullable(),
  gameTitle: z.string().nullable().optional(),
  package: z.string().nullable(),
  runnerKind: z.string().nullable().optional(),
  routeId: z.string().nullable().optional(),
  chapterId: z.string().nullable().optional(),
  targetName: z.string().nullable().optional(),
  startedAtMs: z.number().nullable(),
  countedMs: z.number(),
  elapsedMs: z.number().optional(),
  lastImportedAtMs: z.number().nullable(),
  reason: z.string().nullable(),
});
export type AndroidSessionView = z.infer<typeof androidSessionViewSchema>;

export const gameStatusSchema = z.enum([
  "wishlist",
  "playing",
  "completed",
  "on_hold",
  "dropped",
]);
export type GameStatus = z.infer<typeof gameStatusSchema>;

export const sessionSourceSchema = z.enum([
  "desktop",
  "android_usage",
  "manual",
  "import",
]);
export type SessionSource = z.infer<typeof sessionSourceSchema>;

export const nsfwModeSchema = z.enum(["show", "blur", "hide"]);
export type NsfwMode = z.infer<typeof nsfwModeSchema>;

export const themeModeSchema = z.enum(["dark", "light", "system"]);
export type ThemeMode = z.infer<typeof themeModeSchema>;

export const syncMetaSchema = z.object({
  id: z.string(),
  updated_at: z.number(),
  device_id_device: z.string(),
  deleted: z.boolean(),
});
export type SyncMeta = z.infer<typeof syncMetaSchema>;

export const gameSchema = z.object({
  meta: syncMetaSchema,
  title: z.string(),
  title_original: z.string().nullable(),
  vndb_id: z.string().nullable(),
  status: gameStatusSchema,
  rating: z.number().nullable(),
  notes: z.string().nullable(),
  length_minutes: z.number().nullable(),
  manual_playtime_ms: z.number(),
  accent_color: z.string().nullable(),
  cover_url: z.string().nullable(),
  cover_sexual: z.number().nullable(),
  cover_violence: z.number().nullable(),
  /** App-data-relative path to a user-chosen cover, or null for none. */
  custom_cover_path: z.string().nullable(),
  /** True when the custom cover came from VNDB rather than the user's disk. */
  custom_cover_source_vndb: z.boolean(),
  started_at: z.number().nullable(),
  finished_at: z.number().nullable(),
});
export type Game = z.infer<typeof gameSchema>;

export const gameCardSchema = z.object({
  game: gameSchema,
  /** Active time only. The headline number everywhere in the UI. */
  tracked_ms: z.number(),
  /** Away time recorded separately, never folded into tracked_ms. */
  afk_ms: z.number(),
  /** Unfocused time inside session spans, never folded into tracked_ms. */
  unfocused_ms: z.number(),
  total_ms: z.number(),
});
export type GameCard = z.infer<typeof gameCardSchema>;

export const chapterSchema = z.object({
  meta: syncMetaSchema,
  game_id: z.string(),
  name: z.string(),
  sort_index: z.number(),
  reached: z.boolean(),
  first_seen_at: z.number().nullable(),
});
export type Chapter = z.infer<typeof chapterSchema>;

export const playSessionSchema = z.object({
  meta: syncMetaSchema,
  game_id: z.string(),
  chapter_id: z.string().nullable(),
  started_at: z.number(),
  ended_at: z.number(),
  counted_ms: z.number(),
  afk_ms: z.number(),
  source: sessionSourceSchema,
});
export type PlaySession = z.infer<typeof playSessionSchema>;

/**
 * A page of sessions, newest first, with totals over the whole history.
 *
 * The list is bounded (50 rows); the totals are not, so the figure beside the
 * heading still covers every session the game has.
 */
export const gameSessionsPageSchema = z.object({
  sessions: playSessionSchema.array(),
  notePreviews: z.record(z.string(), z.string()).default({}),
  totalSessions: z.number(),
  countedMs: z.number(),
  afkMs: z.number(),
});
export type GameSessionsPage = z.infer<typeof gameSessionsPageSchema>;

/**
 * One cross-game event on the Timeline: a reading sitting, a journal entry, an
 * achieved ending, or a game's finish. Which fields carry a value follows
 * `kind`; the rest arrive as null.
 */
export const timelineEventSchema = z.object({
  kind: z.enum(["session", "journal", "ending", "finished"]),
  /** Session start / entry creation / ending date / finish date, UTC ms. */
  ts: z.number(),
  /** Row id of the event, unique per source table. */
  id: z.string(),
  /** The live game the event belongs to; rows render its cover and link it. */
  game: gameSchema,
  countedMs: z.number().nullable(),
  /** Away time (idle plus unfocused) for session events. */
  awayMs: z.number().nullable(),
  source: sessionSourceSchema.nullable(),
  /** Journal note (or a session's latest note preview), 240 chars + ellipsis. */
  note: z.string().nullable(),
  routeName: z.string().nullable(),
  chapterName: z.string().nullable(),
  endingName: z.string().nullable(),
});
export type TimelineEvent = z.infer<typeof timelineEventSchema>;

export const timelinePageSchema = z.object({
  events: timelineEventSchema.array(),
  /** True when older events exist; the last event is the next cursor. */
  hasMore: z.boolean(),
});
export type TimelinePage = z.infer<typeof timelinePageSchema>;

/** One game inside a Year in Review's top list. */
export const yearReviewGameSchema = z.object({
  gameId: z.string(),
  title: z.string(),
  countedMs: z.number(),
});
export type YearReviewGame = z.infer<typeof yearReviewGameSchema>;

/** The busiest month of a Year in Review. */
export const yearReviewMonthSchema = z.object({
  /** Calendar month, 1 to 12. */
  month: z.number(),
  countedMs: z.number(),
});
export type YearReviewMonth = z.infer<typeof yearReviewMonthSchema>;

/** The busiest local day, using the heatmap's as-if-UTC day index. */
export const yearReviewDaySchema = z.object({
  day: z.number(),
  countedMs: z.number(),
});
export type YearReviewDay = z.infer<typeof yearReviewDaySchema>;

/** The route with the most time in a Year in Review. */
export const yearReviewRouteSchema = z.object({
  name: z.string(),
  countedMs: z.number(),
});
export type YearReviewRoute = z.infer<typeof yearReviewRouteSchema>;

/** The year with the most reading time across the whole library. */
export const yearMomentSchema = z.object({
  year: z.number(),
  countedMs: z.number(),
});
export type YearMoment = z.infer<typeof yearMomentSchema>;

/** The Rust DTO renames to camelCase, unlike the plain domain types. */
export const yearReviewSchema = z.object({
  year: z.number(),
  totalMs: z.number(),
  /** Away time: idle plus unfocused. */
  awayMs: z.number(),
  sessionCount: z.number(),
  /** Distinct local days with recorded time. */
  activeDays: z.number(),
  endingsReached: z.number(),
  journalEntries: z.number(),
  /** Games whose first-ever session falls in the year. */
  gamesStarted: z.number(),
  /** Games finished in the year (`finished_at`, else first achieved ending). */
  gamesFinished: z.number(),
  /** Mean decivote rating of games finished in the year, when any has one. */
  avgRatingDecivotes: z.number().nullable(),
  longestSession: z
    .object({
      gameId: z.string(),
      title: z.string(),
      countedMs: z.number(),
    })
    .nullable(),
  firstGame: z
    .object({
      gameId: z.string(),
      title: z.string(),
      startedAt: z.number(),
    })
    .nullable(),
  topGames: yearReviewGameSchema.array(),
  /** The busiest calendar month, when the year has counted time. */
  busiestMonth: yearReviewMonthSchema.nullable(),
  /** The busiest local day, using the heatmap's day-index encoding. */
  busiestDay: yearReviewDaySchema.nullable(),
  /** Mean counted time per non-empty session in the year. */
  averageSessionMs: z.number().nullable(),
  /** Longest run of consecutive local reading days inside the year. */
  longestStreakDays: z.number(),
  /** The route with the most time in the year, when sessions name one. */
  topRoute: yearReviewRouteSchema.nullable(),
  /** Games read in the year whose first-ever session was earlier. */
  gamesContinued: z.number(),
  /** Reading time per local weekday, Monday first (index 0..6). */
  weekdayMs: z.array(z.number()).length(7),
  /** Reading time per local hour of day (index 0..23). */
  hourMs: z.array(z.number()).length(24),
});
export type YearReview = z.infer<typeof yearReviewSchema>;

/** Library-wide aggregates for the all-time wrapped card. */
export const libraryWrappedSchema = z.object({
  totalMs: z.number(),
  /** Away time: idle plus unfocused. */
  awayMs: z.number(),
  sessionCount: z.number(),
  /** Distinct local days with recorded time, across every year. */
  activeDays: z.number(),
  /** Games with at least one session. */
  gamesTracked: z.number(),
  /** Games whose status is `completed`. */
  gamesFinished: z.number(),
  /** Every live game in the library, played or not. */
  gamesInLibrary: z.number(),
  endingsReached: z.number(),
  journalEntries: z.number(),
  /** Mean rating of every rated live game, in decivotes. */
  averageRatingDecivotes: z.number().nullable(),
  averageSessionMs: z.number().nullable(),
  longestSession: z
    .object({
      gameId: z.string(),
      title: z.string(),
      countedMs: z.number(),
    })
    .nullable(),
  longestStreakDays: z.number(),
  firstGame: z
    .object({
      gameId: z.string(),
      title: z.string(),
      startedAt: z.number(),
    })
    .nullable(),
  /** Local year of the first session, for the "since" line. */
  firstYear: z.number().nullable(),
  /** Top 5 games by tracked time across the whole library. */
  topGames: yearReviewGameSchema.array(),
  topRoute: yearReviewRouteSchema.nullable(),
  busiestMonth: yearReviewMonthSchema.nullable(),
  busiestDay: yearReviewDaySchema.nullable(),
  mostReadYear: yearMomentSchema.nullable(),
  /** Reading time per local weekday, Monday first (index 0..6). */
  weekdayMs: z.array(z.number()).length(7),
  /** Reading time per local hour of day (index 0..23). */
  hourMs: z.array(z.number()).length(24),
});
export type LibraryWrapped = z.infer<typeof libraryWrappedSchema>;

/**
 * Past journal checkpoint or achieved ending on this calendar day (raw playtime sessions excluded).
 */
export const memoryEventSchema = z.object({
  kind: z.enum(["journal", "ending"]),
  /** Event timestamp, UTC ms. */
  ts: z.number(),
  /** Row id of the event, unique per source table. */
  id: z.string(),
  game: gameSchema,
  /** Journal note, 240 chars + ellipsis. */
  note: z.string().nullable(),
  routeName: z.string().nullable(),
  chapterName: z.string().nullable(),
  endingName: z.string().nullable(),
  /** Whole calendar years between the moment and today, at least 1. */
  yearsAgo: z.number(),
});
export type MemoryEvent = z.infer<typeof memoryEventSchema>;

/** What a journal export wrote, or that the picker was cancelled. */
export const journalExportOutcomeSchema = z.object({
  saved: z.boolean(),
  filename: z.string(),
  entries: z.number(),
  /** Pinned photos embedded in the document. */
  photos: z.number(),
  /** Pinned photos left out because the content setting conceals them. */
  concealed: z.number(),
});
export type JournalExportOutcome = z.infer<typeof journalExportOutcomeSchema>;

export const endingSchema = z.object({
  meta: syncMetaSchema,
  game_id: z.string(),
  name: z.string(),
  route: z.string().nullable(),
  /* Linked route. Optional because an ending saved before routes existed has no
   * link, and a payload that predates the field must still decode. */
  route_id: z.string().nullable().optional(),
  achieved: z.boolean(),
  achieved_at: z.number().nullable(),
});
export type Ending = z.infer<typeof endingSchema>;

/** Ending mutation payload; `gameId` applies only on create, and `null` `achievedAt` means now (create) or keep existing (edit). */
export interface EndingInput {
  gameId: string;
  name: string;
  route: string | null;
  achieved: boolean;
  achievedAt: number | null;
}

export const statusBreakdownSchema = z.object({
  playing: z.number(),
  wishlist: z.number(),
  completed: z.number(),
  on_hold: z.number(),
  dropped: z.number(),
});
export type StatusBreakdown = z.infer<typeof statusBreakdownSchema>;

export const searchHitSchema = z.object({
  vn_id: z.string(),
  title: z.string(),
  alttitle: z.string().nullable(),
  released: z.string().nullable(),
  image_url: z.string().nullable(),
  sexual: z.number().nullable(),
  violence: z.number().nullable(),
  length_minutes: z.number().nullable(),
  length: z.number().nullable(),
  votecount: z.number().nullable(),
  in_library: z.boolean(),
});
export type SearchHit = z.infer<typeof searchHitSchema>;

export const searchResponseSchema = z.object({
  hits: searchHitSchema.array(),
  more: z.boolean(),
  from_cache: z.boolean(),
});
export type SearchResponse = z.infer<typeof searchResponseSchema>;

export const vndbTagSchema = z.object({
  id: z.string().nullable(),
  name: z.string().nullable(),
  category: z.string().nullable(),
  rating: z.number().nullable(),
  spoiler: z.number().nullable(),
  lie: z.boolean().nullable(),
});
export type VndbTag = z.infer<typeof vndbTagSchema>;

/** One title VNDB publishes for a VN, in one language and script. */
export const titleVariantSchema = z.object({
  lang: z.string().nullable(),
  title: z.string().nullable(),
  latin: z.string().nullable(),
  official: z.boolean().nullable(),
  main: z.boolean().nullable(),
});
export type TitleVariant = z.infer<typeof titleVariantSchema>;

/**
 * A VNDB image: the cover, a screenshot or a character portrait.
 *
 * Ratings arrive as hundredths of VNDB's 0..2 average (`sexual`, `violence`) so a
 * fractional vote survives the wire as an integer. `null` means VNDB does not know,
 * which is not the same as zero and must never be treated as consent.
 */
export const vndbImageSchema = z.object({
  id: z.string().nullable().default(null),
  url: z.string().nullable().default(null),
  dims: z.number().array().nullable().default(null),
  sexual: z.number().nullable().default(null),
  violence: z.number().nullable().default(null),
  votecount: z.number().nullable().default(null),
  thumbnail: z.string().nullable().default(null),
  thumbnail_dims: z.number().array().nullable().default(null),
});
export type VndbImage = z.infer<typeof vndbImageSchema>;

/** A developer or publisher, as VNDB lists it on the entry. */
export const vndbProducerSchema = z.object({
  id: z.string().nullable().default(null),
  name: z.string().nullable().default(null),
  original: z.string().nullable().default(null),
  type: z.string().nullable().default(null),
});
export type VndbProducer = z.infer<typeof vndbProducerSchema>;

/** A link from the VN's VNDB page to somewhere else: official site, wiki, shop. */
export const vndbExtLinkSchema = z.object({
  url: z.string().nullable().default(null),
  label: z.string().nullable().default(null),
  name: z.string().nullable().default(null),
});
export type VndbExtLink = z.infer<typeof vndbExtLinkSchema>;

/** One trait on a character, grouped by `group_name` (Hair, Eyes, ...). */
export const characterTraitSchema = z.object({
  id: z.string().nullable().default(null),
  name: z.string().nullable().default(null),
  group_name: z.string().nullable().default(null),
  /** 0 safe, 1 mild, 2 major. Absent means 0. */
  spoiler: z.number().nullable().default(null),
  sexual: z.boolean().nullable().default(null),
  lie: z.boolean().nullable().default(null),
});
export type CharacterTrait = z.infer<typeof characterTraitSchema>;

/** One character on a VN's cast list. */
export const vndbCharacterSchema = z.object({
  id: z.string().nullable().default(null),
  name: z.string().nullable().default(null),
  original: z.string().nullable().default(null),
  /** `main`, `primary`, `side` or `appears`. */
  role: z.string().nullable().default(null),
  /** VNDB spoiler level for this VN's entry: 0 safe, 1 mild, 2 major. Rows
   * cached before the field existed decode as null and stay safe. */
  spoiler: z.number().nullable().default(null),
  image: vndbImageSchema.nullable().default(null),
  traits: characterTraitSchema.array().default([]),
  /** `[month, day]`, when known. */
  birthday: z.number().array().nullable().default(null),
  height: z.number().nullable().default(null),
  weight: z.number().nullable().default(null),
  blood_type: z.string().nullable().default(null),
  voiced_by: z.string().nullable().default(null),
});
export type VndbCharacter = z.infer<typeof vndbCharacterSchema>;

export const detailPayloadSchema = z.object({
  vn_id: z.string(),
  title: z.string(),
  alttitle: z.string().nullable(),
  /** Original, romanised and English titles. Empty for rows cached before 0016. */
  titles: titleVariantSchema.array().default([]),
  /** Short names VNDB lists separately from titles. Empty before 0017. */
  aliases: z.string().array().default([]),
  length_minutes: z.number().nullable(),
  length: z.number().nullable(),
  /** How many people the average playtime is based on. Empty before 0018. */
  length_votes: z.number().nullable().default(null),
  description: z.string().nullable(),
  rating: z.number().nullable(),
  /** Raw vote average before the Bayesian correction. */
  average: z.number().nullable().default(null),
  votecount: z.number().nullable(),
  released: z.string().nullable(),
  olang: z.string().nullable(),
  /** 0 finished, 1 in development, 2 cancelled. */
  devstatus: z.number().nullable().default(null),
  languages: z.string().array().default([]),
  platforms: z.string().array().default([]),
  tags: vndbTagSchema.array(),
  screenshots: vndbImageSchema.array().default([]),
  developers: vndbProducerSchema.array().default([]),
  extlinks: vndbExtLinkSchema.array().default([]),
  characters: vndbCharacterSchema.array().default([]),
});
export type DetailPayload = z.infer<typeof detailPayloadSchema>;

/** One screenshot, resolved to paintable data URLs. */
export const screenshotViewSchema = z.object({
  image_id: z.string(),
  vndb_url: z.string(),
  /** Cached sharp/pre-blurred image data URL (`blurred_src` is used when `sharp` is false). */
  src: z.string(),
  /** The pre-blurred copy, when one is cached. */
  blurred_src: z.string().nullable().default(null),
  /** True when `src` is the sharp image and not the pre-blurred copy. */
  sharp: z.boolean(),
  /** True when VNDB's community rated this image explicit. */
  explicit: z.boolean(),
  width: z.number().nullable(),
  height: z.number().nullable(),
});
export type ScreenshotView = z.infer<typeof screenshotViewSchema>;

export const screenshotGallerySchema = z.object({
  shots: screenshotViewSchema.array(),
  /** How many VNDB reported, so a partial cache can say so. */
  reported: z.number(),
  /** False when some images could not be fetched. */
  complete: z.boolean(),
  /** Remaining screenshots queued for progressive batch fetching. */
  pending: z.number().default(0),
});
export type ScreenshotGallery = z.infer<typeof screenshotGallerySchema>;

export const importOutcomeSchema = z.object({
  game_id: z.string(),
  cover_cached: z.boolean(),
  cover_error: z.string().nullable(),
  already_owned: z.boolean(),
});
export type ImportOutcome = z.infer<typeof importOutcomeSchema>;

export const localArtSchema = z.object({
  cover_data_url: z.string().nullable(),
  backdrop_data_url: z.string().nullable(),
});
export type LocalArt = z.infer<typeof localArtSchema>;

/** Android usage-access state. `applicable` is false off Android. */
export const usageAccessViewSchema = z.object({
  applicable: z.boolean(),
  granted: z.boolean(),
  settingsAction: z.string().nullable(),
  reason: z.string().nullable(),
});

export type UsageAccessView = z.infer<typeof usageAccessViewSchema>;

/** The tokens a theme owns. Mirrors `ThemeTokens` in `src/lib/theme.ts`. */
export const themeTokensSchema = z.object({
  bg: z.string(),
  bgElevated: z.string(),
  surfaceSolid: z.string(),
  text: z.string(),
  textMuted: z.string(),
  textFaint: z.string(),
  radius: z.enum(["sharp", "soft", "round"]),
  density: z.enum(["compact", "comfortable"]),
  glass: z.number(),
});
export type ThemeTokensView = z.infer<typeof themeTokensSchema>;

/** A named set of token overrides. `base` decides the mode it runs in. */
export const themeSchema = z.object({
  id: z.string(),
  name: z.string(),
  base: z.enum(["dark", "light"]),
  tokens: themeTokensSchema,
});
export type ThemeView = z.infer<typeof themeSchema>;

/** One screenshot the reader captured. */
export const screenshotCardSchema = z.object({
  id: z.string(),
  gameId: z.string(),
  width: z.number(),
  height: z.number(),
  capturedAt: z.number(),
  /** `windows_window` or `android_screen`. */
  source: z.string(),
  caption: z.string(),
});
export type ScreenshotCard = z.infer<typeof screenshotCardSchema>;

/** A capture with the game it belongs to, for the cross-game library. */
export const screenshotFeedCardSchema = screenshotCardSchema.extend({
  gameTitle: z.string(),
});
export type ScreenshotFeedCard = z.infer<typeof screenshotFeedCardSchema>;

/** One capture's metadata together with its data URL for journal attachments. */
export const screenshotMediaSchema = z.object({
  shot: screenshotCardSchema,
  dataUrl: z.string(),
});
export type ScreenshotMedia = z.infer<typeof screenshotMediaSchema>;

/** Whether the capture button can act right now, and why not. */
export const captureStatusSchema = z.object({
  supported: z.boolean(),
  gameId: z.string().nullable(),
  reason: z.string().nullable(),
});
export type CaptureStatus = z.infer<typeof captureStatusSchema>;

/** Accent colour, background image and theme. */
export const appearanceViewSchema = z.object({
  accent: z.string().nullable(),
  backgroundName: z.string().nullable(),
  background: z.string().nullable(),
  backgroundDim: z.number(),
  theme: themeSchema.nullable(),
  gameTint: z.boolean(),
});
export type AppearanceView = z.infer<typeof appearanceViewSchema>;

/** One downloadable file attached to a release. */
export const updateAssetSchema = z.object({
  name: z.string(),
  url: z.string(),
  size: z.number().nullable(),
});
export type UpdateAsset = z.infer<typeof updateAssetSchema>;

/** Whether this build is behind the newest published release. */
export const updateViewSchema = z.object({
  current: z.string(),
  latest: z.string().nullable(),
  available: z.boolean(),
  url: z.string().nullable(),
  asset: updateAssetSchema.nullable(),
  checkedAt: z.number().nullable(),
  error: z.string().nullable(),
  canInstall: z.boolean(),
});
export type UpdateView = z.infer<typeof updateViewSchema>;

/**
 * One recurring signal in the library's taste: a tag, a studio, a staff
 * member or a voice actor the user's games share. The For-you header shows
 * the name and count; the taste panel also names the games behind the count.
 */
export const forYouSignalSchema = z.object({
  id: z.string(),
  name: z.string(),
  count: z.number(),
  /** Titles of the games carrying the signal, capped at three. */
  examples: z.array(z.string()).default([]),
});
export type ForYouSignal = z.infer<typeof forYouSignalSchema>;

/** The rating-weighted seeds the For-you recommendations rank with: the same
 * categories and ordering the taste panel renders. */
export const tasteSeedsSchema = z.object({
  /** Whether the library is large enough to query VNDB at all. */
  ready: z.boolean(),
  /** Distinct works that contributed at least one signal. */
  considered: z.number(),
  tags: z.array(forYouSignalSchema),
  developers: z.array(forYouSignalSchema),
  staff: z.array(forYouSignalSchema),
  voices: z.array(forYouSignalSchema),
  /** Strongest seed games, titles only. */
  topGames: z.array(z.string()),
});
export type TasteSeeds = z.infer<typeof tasteSeedsSchema>;

/** One tag the library carries, with the games behind it. */
export const tasteThemeSchema = z.object({
  name: z.string(),
  count: z.number(),
  examples: z.array(z.string()),
  share: z.number(),
});

/** The library's taste: the plain tag count plus the weighted seeds. */
export const tasteViewSchema = z.object({
  profile: z.object({
    considered: z.number(),
    undetermined: z.array(z.string()),
    themes: z.array(tasteThemeSchema),
  }),
  seeds: tasteSeedsSchema,
});
export type TasteView = z.infer<typeof tasteViewSchema>;

export const syncStatusSchema = z.object({
  deviceId: z.string(),
  folder: z.string().nullable(),
  lastSyncAtMs: z.number().nullable(),
  games: z.number(),
  chapters: z.number(),
  sessions: z.number(),
});
export type SyncStatus = z.infer<typeof syncStatusSchema>;

/** A conflict that last-write-wins resolved. */
export const conflictViewSchema = z.object({
  table: z.string(),
  recordId: z.string(),
  kept: z.string(),
  reason: z.string(),
  discardedUpdatedAtMs: z.number(),
  createdAtMs: z.number(),
});
export type ConflictView = z.infer<typeof conflictViewSchema>;

/** What one sync run did. */
export const syncOutcomeSchema = z.object({
  peers: z.number(),
  pulled: z.number(),
  pushed: z.number(),
  conflicts: z.array(
    z.object({
      table: z.string(),
      recordId: z.string(),
      kept: z.string(),
      reason: z.string(),
      discardedUpdatedAtMs: z.number(),
    }),
  ),
  skipped: z.array(z.object({ file: z.string(), reason: z.string() })),
});
export type SyncOutcome = z.infer<typeof syncOutcomeSchema>;

export const trackerCapabilitySchema = z.object({
  available: z.boolean(),
  reason: z.string().nullable(),
  enabled: z.boolean(),
  /* `auto` counts only while the game window is in front; `always` counts every
     second the game process runs, away time included. */
  mode: z.string(),
  auto_resume_route: z.boolean().default(true),
  poll_interval_ms: z.number(),
});
export type TrackerCapability = z.infer<typeof trackerCapabilitySchema>;

export const autoRouteStatusSchema = z.object({
  enabled: z.boolean(),
  routeId: z.string().nullable(),
  chapterId: z.string().nullable(),
  targetName: z.string().nullable(),
});
export type AutoRouteStatus = z.infer<typeof autoRouteStatusSchema>;

export const processCandidateSchema = z.object({
  pid: z.number(),
  exe_name: z.string(),
  game_id: z.string(),
  focused: z.boolean(),
});
export type ProcessCandidate = z.infer<typeof processCandidateSchema>;

export const detectCapabilitySchema = z.object({
  available: z.boolean(),
  reason: z.string().nullable(),
});
export type DetectCapability = z.infer<typeof detectCapabilitySchema>;

export const trackingStatusSchema = z.object({
  available: z.boolean(),
  unavailable_reason: z.string().nullable(),
  phase: z.string(),
  game_id: z.string().nullable(),
  exe_path: z.string().nullable(),
  pid: z.number().nullable(),
  active_ms: z.number(),
  afk_ms: z.number(),
  /** Unfocused time in the open run; Away is afk_ms + unfocused_ms. */
  unfocused_ms: z.number().default(0),
  /** Probe circuit breaker tripped: polling paused until the probe recovers. */
  probe_paused: z.boolean().default(false),
  chapter_id: z.string().nullable(),
  /** Session the open run will be saved as; lets the journal link notes before it ends. */
  session_id: z.string().nullish(),
  candidates: processCandidateSchema.array(),
});
export type TrackingStatus = z.infer<typeof trackingStatusSchema>;

export const gameExecutableSchema = z.object({
  id: z.string(),
  game_id: z.string(),
  exe_name: z.string(),
  exe_path: z.string().nullable(),
  enabled: z.boolean(),
  runner_kind: z.string().default("native"),
  launch_target: z.string().nullable().optional(),
  title_match: z.string().nullable().optional(),
  extra_args: z.string().nullable().optional(),
});
export type GameExecutable = z.infer<typeof gameExecutableSchema>;

export type RunnerKind =
  | "vita3k"
  | "rpcs3"
  | "pcsx2"
  | "eden"
  | "citron"
  | "shadps4"
  | "ppsspp"
  | "wine"
  | "winlator"
  | "gamehub"
  | "kirikiroid2"
  | "tyranor"
  | "native_apk"
  | "custom";

export interface MapRunnerTargetInput {
  gameId: string;
  runnerKind: string;
  exePath?: string | null;
  package?: string | null;
  launchTarget?: string | null;
  titleMatch?: string | null;
  extraArgs?: string | null;
}

export const executableCandidateSchema = z.object({
  path: z.string(),
  exe_name: z.string(),
  size_bytes: z.number(),
  mapped_game_id: z.string().nullable(),
});
export type ExecutableCandidate = z.infer<typeof executableCandidateSchema>;

/* The Rust command serialises with `rename_all = "camelCase"`, which is the
 * project convention for view types. The schema must match the wire shape, not
 * the Rust field names. */
export const chapterViewSchema = z.object({
  id: z.string(),
  rawName: z.string(),
  displayName: z.string(),
  renamed: z.boolean(),
  /* Set by the user, not inferred from the name: a manual chapter whose name
   * happens to match its detected spelling is still manual. */
  manual: z.boolean(),
  order: z.number().nullable(),
  routeKey: z.string().nullable(),
  routeName: z.string().nullable(),
  /* Resolved by Rust: an engine route with an unrecorded name is labelled by its
   * code rather than falling back to the "no route" text. */
  routeLabel: z.string(),
  reached: z.boolean(),
  playtimeMs: z.number(),
  /* The route this chapter is linked to, when it has one. Distinct from
   * `routeKey`: that is the engine's detection key and changes with a game
   * build, while this is the user-visible route the Routes card groups on. */
  routeId: z.string().nullable(),
});
export type ChapterView = z.infer<typeof chapterViewSchema>;

/** One route with its chapters and endings nested, as `game_routes` returns it. */
export const routeViewSchema = z.object({
  /** `null` for the unrouted bucket so orphaned chapters stay visible. */
  id: z.string().nullable(),
  name: z.string(),
  /** Source provenance (`engine`, `ending`, or `manual`) to explain duplicate stories prior to merging. */
  origin: z.string(),
  chapters: chapterViewSchema.array(),
  endings: endingSchema.array(),
  chaptersReached: z.number(),
  chaptersTotal: z.number(),
  endingsReached: z.number(),
  endingsTotal: z.number(),
  playtimeMs: z.number(),
  mergeCandidates: z.string().array(),
});
export type RouteView = z.infer<typeof routeViewSchema>;

/* Capability metadata controlling whether chapter UI offers auto-detection or directs users to the manual timer. */
export const chapterCapabilityViewSchema = z.object({
  platform: z.string(),
  sources: z.array(z.string()),
  automatic: z.boolean(),
  engine: z.string().nullable(),
  unavailableReason: z.string().nullable(),
});

export type ChapterCapabilityView = z.infer<typeof chapterCapabilityViewSchema>;

export const manualTimerViewSchema = z.object({
  active: z.boolean(),
  chapterId: z.string().nullable(),
  /* Set instead of `chapterId` when the user timed a route with no chapter. */
  routeId: z.string().nullable(),
  chapterName: z.string().nullable(),
  elapsedMs: z.number(),
  /* Counted play, and the away part the timer filed, mirroring a detected session. */
  activeMs: z.number(),
  afkMs: z.number(),
  running: z.boolean(),
  phase: z.enum(["idle", "tracking", "unfocused", "paused"]),
});
export type ManualTimerView = z.infer<typeof manualTimerViewSchema>;

export const vndbConflictSchema = z.object({
  field: z.string(),
  local: z.string().nullable(),
  remote: z.string().nullable(),
});
export type VndbConflict = z.infer<typeof vndbConflictSchema>;

export const vndbAccountSchema = z.object({
  user_id: z.string(),
  username: z.string(),
  permissions: z.string().array(),
  connected_at: z.number(),
  last_pull_at: z.number().nullable(),
  last_push_at: z.number().nullable(),
});
export type VndbAccount = z.infer<typeof vndbAccountSchema>;

export const vndbStatusSchema = z.object({
  storage_supported: z.boolean(),
  account: vndbAccountSchema.nullable(),
  pending: z.number(),
});
export type VndbStatus = z.infer<typeof vndbStatusSchema>;

export const labelMappingSchema = z.object({
  playing: z.number(),
  completed: z.number(),
  on_hold: z.number(),
  dropped: z.number(),
  wishlist: z.number(),
});
export type LabelMapping = z.infer<typeof labelMappingSchema>;

export const conflictPolicySchema = z.enum([
  "ask",
  "prefer_local",
  "prefer_remote",
  "newest",
]);
export type ConflictPolicy = z.infer<typeof conflictPolicySchema>;

export const syncSettingsSchema = z.object({
  mapping: labelMappingSchema,
  policy: conflictPolicySchema,
});
export type SyncSettings = z.infer<typeof syncSettingsSchema>;

export const syncRowSchema = z.object({
  vn_id: z.string(),
  game_id: z.string().nullable(),
  title: z.string(),
  conflicts: vndbConflictSchema.array(),
});
export type SyncRow = z.infer<typeof syncRowSchema>;

/** One VNDB list entry to import, with the user's own state. */
export const missingEntrySchema = z.object({
  vnId: z.string(),
  status: z.string().nullable(),
  rating: z.number().nullable(),
  notes: z.string().nullable(),
  startedAt: z.number().nullable(),
  finishedAt: z.number().nullable(),
});
export type MissingEntry = z.infer<typeof missingEntrySchema>;

export const pullResultSchema = z.object({
  entries: z.number(),
  // Each entry carries the state the user already has on VNDB, so importing it
  // does not create a row that the next pull reports as a conflict.
  not_imported: missingEntrySchema.array(),
  conflicts: syncRowSchema.array(),
  in_sync: z.number(),
});
export type PullResult = z.infer<typeof pullResultSchema>;

export const applyResultSchema = z.object({
  updated: z.number(),
  queued: z.string().array(),
  remaining: z.number(),
});
export type ApplyResult = z.infer<typeof applyResultSchema>;

export const pushResultSchema = z.object({
  pushed: z.number(),
  failed: z.number(),
  remaining: z.number(),
});
export type PushResult = z.infer<typeof pushResultSchema>;

export const queueEntrySchema = z.object({
  vn_id: z.string(),
  game_id: z.string(),
  created_at: z.number(),
  attempts: z.number(),
  last_error: z.string().nullable(),
});
export type QueueEntry = z.infer<typeof queueEntrySchema>;

export const logEntrySchema = z.object({
  id: z.number(),
  at: z.number(),
  kind: z.string(),
  vn_id: z.string().nullable(),
  message: z.string(),
});
export type LogEntry = z.infer<typeof logEntrySchema>;

export const ulistLabelInfoSchema = z.object({
  id: z.number(),
  private: z.boolean().nullable(),
  label: z.string().nullable(),
  count: z.number().nullable(),
});
export type UlistLabelInfo = z.infer<typeof ulistLabelInfoSchema>;

export const verificationSchema = z.enum(["keep_local", "keep_remote", "skip"]);
export type VndbResolution = z.infer<typeof verificationSchema>;

export const afkConfigSchema = z.object({
  threshold_ms: z.number(),
  exclude_afk: z.boolean(),
});
export type AfkConfig = z.infer<typeof afkConfigSchema>;

export const prefsSchema = z.object({
  theme: z.string(),
  language: z.string(),
  nsfw: z.string(),
  reduce_effects: z.boolean(),
});
export type Prefs = z.infer<typeof prefsSchema>;

export const supportSchema = z.enum(["supported", "experimental", "unavailable"]);
export type Support = z.infer<typeof supportSchema>;

export const platformInfoSchema = z.object({
  os: z.string(),
  kind: z.string(),
  first_class: z.boolean(),
  process_tracking: supportSchema,
  chapter_detection: supportSchema,
  discord_presence: supportSchema,
  cloud_sync: supportSchema,
});
export type PlatformInfo = z.infer<typeof platformInfoSchema>;

export const importSummarySchema = z.object({
  reading_entries: z.number().optional(),
  global_notes: z.number().optional(),
  reading_goals: z.number().optional(),
  achievement_unlocks: z.number().optional(),
  collections: z.number().optional(),
  collection_items: z.number().optional(),
  games: z.number(),
  chapters: z.number(),
  sessions: z.number(),
  endings: z.number(),
  sessions_skipped: z.number(),
});
export type ImportSummary = z.infer<typeof importSummarySchema>;

/** A native file remains in Rust until this short-lived preview is confirmed. */
export const dataImportPreviewSchema = z.object({
  readingEntries: z.number().int().nonnegative().optional(),
  globalNotes: z.number().int().nonnegative().optional(),
  readingGoals: z.number().int().nonnegative().optional(),
  collections: z.number().int().nonnegative().optional(),
  collectionItems: z.number().int().nonnegative().optional(),
  id: z.string(),
  kind: z.enum(["library", "backup", "transfer"]),
  createdAtMs: z.number(),
  games: z.number().int().nonnegative(),
  chapters: z.number().int().nonnegative(),
  sessions: z.number().int().nonnegative(),
  endings: z.number().int().nonnegative(),
  sameDevice: z.boolean(),
  canRestore: z.boolean(),
});
export type DataImportPreview = z.infer<typeof dataImportPreviewSchema>;

export const dataImportResultSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("backup"), summary: importSummarySchema }),
  z.object({ kind: z.literal("transfer"), outcome: syncOutcomeSchema }),
]);
export type DataImportResult = z.infer<typeof dataImportResultSchema>;

/** Error shape returned by every command failure. */
export interface CommandError {
  code: string;
  message: string;
}

/** The library's taste seeds, computed locally and shown before any query. */
export const forYouProfileSchema = z.object({
  considered: z.number(),
  ready: z.boolean(),
  tags: z.array(forYouSignalSchema),
  developers: z.array(forYouSignalSchema),
  staff: z.array(forYouSignalSchema),
  voices: z.array(forYouSignalSchema),
  topGames: z.array(z.string()),
  /** Local tag catalogue from cached VNDB details, for the tag search filter. */
  availableTags: z.array(forYouSignalSchema).default([]),
});
export type ForYouProfile = z.infer<typeof forYouProfileSchema>;

/** One For-you result card: the entry plus the overlap a user can check. */
export const forYouCardSchema = z.object({
  vnId: z.string(),
  title: z.string(),
  alttitle: z.string().nullable(),
  released: z.string().nullable(),
  imageUrl: z.string().nullable(),
  /** Cover sexual rating in hundredths, same units as `SearchHit`. */
  sexual: z.number().nullable(),
  /** Cover violence rating in hundredths. */
  violence: z.number().nullable(),
  length: z.number().nullable(),
  lengthMinutes: z.number().nullable(),
  rating: z.number().nullable(),
  votecount: z.number().nullable(),
  /** 0 finished, 1 in development, 2 cancelled. */
  devstatus: z.number().nullable(),
  developers: z.array(z.string()),
  score: z.number(),
  because: z.string().nullable(),
  themes: z.array(z.string()),
  creators: z.array(z.string()),
  voices: z.array(z.string()),
});
export type ForYouCard = z.infer<typeof forYouCardSchema>;

/** Which seed category drives the query. */
export const forYouSourceSchema = z.enum([
  "combined",
  "tags",
  "studios",
  "staff",
  "voices",
]);
export type ForYouSource = z.infer<typeof forYouSourceSchema>;

export const forYouSortSchema = z.enum(["taste", "rating", "votes", "released", "title"]);
export type ForYouSort = z.infer<typeof forYouSortSchema>;

/** A For-you search request. All filters optional except the source. */
export interface ForYouRequest {
  source: ForYouSource;
  length?: number;
  ratingMin?: number;
  votesMin?: number;
  releasedAfter?: string;
  language?: string;
  sort?: ForYouSort;
  /** Optional VNDB tag id narrowing every result to VNs carrying that tag. */
  tagId?: string;
  page?: number;
}

/** One page of For-you results. */
export const forYouPageSchema = z.object({
  items: z.array(forYouCardSchema),
  more: z.boolean(),
  fromCache: z.boolean(),
  /** Stable code explaining an empty page: `seeds` or `source`. */
  note: z.string().nullable(),
});
export type ForYouPage = z.infer<typeof forYouPageSchema>;

/** One selectable Locale Emulator profile. */
export const launchProfileSchema = z.object({
  name: z.string(),
  guid: z.string(),
  location: z.string(),
  selected: z.boolean(),
});
export type LaunchProfile = z.infer<typeof launchProfileSchema>;

/** Single exclusive Locale Emulator readiness state (`ready` launches in Japanese). */
export const emulatorStateSchema = z.enum([
  "notInstalled",
  "noProfile",
  "ready",
  "disabled",
]);
export type EmulatorState = z.infer<typeof emulatorStateSchema>;

/** What the launch screen can do. */
export const launchCapabilitySchema = z.object({
  canLaunch: z.boolean(),
  emulator: emulatorStateSchema,
  emulatorPath: z.string().nullable(),
  configuredDir: z.string().nullable(),
  guid: z.string().nullable(),
  profiles: z.array(launchProfileSchema),
  note: z.string().nullable(),
});
export type LaunchCapability = z.infer<typeof launchCapabilitySchema>;

/** Result of starting a game. */
export const launchOutcomeSchema = z.object({
  started: z.boolean(),
  localized: z.boolean(),
  command: z.string(),
  explanation: z.string(),
});
export type LaunchOutcome = z.infer<typeof launchOutcomeSchema>;

/** What a bulk metadata refresh did. */
export const refreshAllSchema = z.object({
  attempted: z.number(),
  lastIndex: z.number(),
  updated: z.number(),
  cancelled: z.boolean(),
  failed: z.string().array(),
});
export type RefreshAllOutcome = z.infer<typeof refreshAllSchema>;

/** What a bulk VNDB import did. */
export const bulkImportSchema = z.object({
  requested: z.number(),
  imported: z.number(),
  refreshed: z.number(),
  failed: z.string().array(),
  stoppedEarly: z.boolean(),
});
export type BulkImportOutcome = z.infer<typeof bulkImportSchema>;

/** Window-title parsing configuration. */
export const titleConfigSchema = z.object({
  format: z.string(),
  pattern: z.string().nullable(),
  sample: z.string().nullable(),
});
export type TitleConfig = z.infer<typeof titleConfigSchema>;

/** One tested caption. */
export const patternTestSchema = z.object({
  title: z.string(),
  matched: z.boolean(),
  route: z.string().nullable(),
  position: z.string().nullable(),
});
export type PatternTest = z.infer<typeof patternTestSchema>;

/** One bar in the time series. */
export const timeBucketSchema = z.object({
  startMs: z.number(),
  endMs: z.number(),
  playtimeMs: z.number(),
  sessions: z.number(),
});
export type TimeBucket = z.infer<typeof timeBucketSchema>;

/** Derived library statistics. */
export const derivedStatsSchema = z.object({
  completionRate: z.number().nullable(),
  averageRating: z.number().nullable(),
  longestSessionMs: z.number().nullable(),
  averageSessionMs: z.number().nullable(),
  sessionCount: z.number(),
  favouriteRoute: z.object({ name: z.string(), playtimeMs: z.number() }).nullable(),
  ratingSpread: z.number().array(),
  finishedThisYear: z.number().nullable(),
  longestStreakDays: z.number().nullable(),
});
export type DerivedStats = z.infer<typeof derivedStatsSchema>;

/** Statistics plus the series for the chosen period. */
export const statsPayloadSchema = z.object({
  summary: derivedStatsSchema,
  series: timeBucketSchema.array(),
});
export type StatsPayload = z.infer<typeof statsPayloadSchema>;

export const presenceDetailsModeSchema = z.enum(["vndb", "custom", "manual"]);
export type PresenceDetailsMode = z.infer<typeof presenceDetailsModeSchema>;

export const presenceTitleLanguageSchema = z.enum([
  "default",
  "english",
  "romaji",
  "japanese",
]);
export type PresenceTitleLanguage = z.infer<typeof presenceTitleLanguageSchema>;

/** Where a cover Discord cannot fetch directly may be uploaded, so the card can
 * still show it. `none` keeps every image off the network. */
export const rpcImageHostSchema = z.enum(["none", "catbox", "imgbb"]);
export type RpcImageHost = z.infer<typeof rpcImageHostSchema>;

/** One `old` → `new` literal replacement in a field transform. */
export const replaceRuleSchema = z.object({
  old: z.string(),
  new: z.string(),
});
export type ReplaceRule = z.infer<typeof replaceRuleSchema>;

/** Per-field post-processing applied after template substitution. */
export const textTransformSchema = z.object({
  prefix: z.string(),
  suffix: z.string(),
  remove: z.string().array(),
  replace: replaceRuleSchema.array(),
  trim: z.boolean(),
});
export type TextTransform = z.infer<typeof textTransformSchema>;

export const presenceSettingsSchema = z.object({
  enabled: z.boolean(),
  client_id: z.string(),
  details_mode: presenceDetailsModeSchema,
  manual_details: z.string(),
  manual_state: z.string(),
  custom_details: z.string(),
  custom_state: z.string(),
  /** Templates the details line rotates through; empty falls back to the single template. */
  custom_details_items: z.string().array(),
  custom_state_items: z.string().array(),
  custom_details_rotate: z.boolean(),
  custom_state_rotate: z.boolean(),
  custom_details_cycle_seconds: z.number(),
  custom_state_cycle_seconds: z.number(),
  /** Templates the VNDB details line rotates through; empty uses the built-in facts. */
  vndb_details_items: z.string().array(),
  /** Empty keeps the built-in route/chapter/status state line. */
  vndb_state_template: z.string(),
  vndb_swap_details_state: z.boolean(),
  custom_details_transform: textTransformSchema,
  custom_state_transform: textTransformSchema,
  vndb_details_transform: textTransformSchema,
  vndb_state_transform: textTransformSchema,
  show_cover: z.boolean(),
  show_buttons: z.boolean(),
  show_list_button: z.boolean(),
  /** The user's own VNDB profile page, for the second button. */
  my_vndb_link: z.string(),
  show_timestamps: z.boolean(),
  /** Keep the card on Discord while the game runs but another window has focus. */
  show_when_unfocused: z.boolean(),
  activity_name: z.string().nullable().optional(),
  title_language: presenceTitleLanguageSchema.optional(),
  cycle_vndb_details: z.boolean(),
  cycle_seconds: z.number(),
  vndb_loading_details: z.string(),
  vndb_loading_state: z.string(),
  rpc_image_host: rpcImageHostSchema,
  large_image: z.string().optional(),
  large_text: z.string().optional(),
  small_image: z.string().optional(),
  small_text: z.string().optional(),
  use_exe_icon: z.boolean().optional(),
  use_custom_buttons: z.boolean().optional(),
  custom_buttons: z.object({ label: z.string(), url: z.string() }).array().optional(),
});
export type PresenceSettings = z.infer<typeof presenceSettingsSchema>;

export const presenceStatusSchema = z.discriminatedUnion("status", [
  z.object({ status: z.literal("disabled") }),
  z.object({ status: z.literal("disconnected") }),
  z.object({ status: z.literal("connecting") }),
  z.object({ status: z.literal("connected") }),
  z.object({ status: z.literal("discord_not_running") }),
  z.object({ status: z.literal("error"), message: z.string() }),
  z.object({ status: z.literal("unsupported_platform") }),
]);
export type PresenceStatus = z.infer<typeof presenceStatusSchema>;

export const presenceButtonSchema = z.object({
  label: z.string(),
  url: z.string(),
});
export type PresenceButton = z.infer<typeof presenceButtonSchema>;

export const presenceActivitySchema = z.object({
  /** The card title Discord renders, above the details line. */
  name: z.string().nullable().optional(),
  details: z.string().nullable().optional(),
  state: z.string().nullable().optional(),
  large_image: z.string().nullable().optional(),
  large_text: z.string().nullable().optional(),
  small_image: z.string().nullable().optional(),
  small_text: z.string().nullable().optional(),
  start_timestamp: z.number().nullable().optional(),
  buttons: presenceButtonSchema.array(),
});
export type PresenceActivity = z.infer<typeof presenceActivitySchema>;

export const itemKindSchema = z.enum([
  "choice",
  "save",
  "date",
  "action",
  "ending",
  "note",
]);
export type ItemKind = z.infer<typeof itemKindSchema>;

export const executableWindowSchema = z.object({
  key: z.string(),
  title: z.string(),
  exePath: z.string().nullable(),
});
export type ExecutableWindow = z.infer<typeof executableWindowSchema>;

export const walkthroughItemSchema = z.object({
  id: z.string(),
  kind: itemKindSchema,
  text: z.string(),
  note: z.string().optional(),
});
export type WalkthroughItem = z.infer<typeof walkthroughItemSchema>;

export const walkthroughRouteSchema = z.object({
  id: z.string(),
  title: z.string(),
  items: walkthroughItemSchema.array(),
});
export type WalkthroughRoute = z.infer<typeof walkthroughRouteSchema>;

export const walkthroughIndexEntrySchema = z.object({
  title: z.string(),
  url: z.string(),
});
export type WalkthroughIndexEntry = z.infer<typeof walkthroughIndexEntrySchema>;

export const walkthroughViewSchema = z.object({
  gameId: z.string(),
  title: z.string(),
  sourceUrl: z.string(),
  notes: z.string().nullable().optional(),
  routes: walkthroughRouteSchema.array(),
  checkedItems: z.string().array(),
  translations: z.record(z.string(), walkthroughRouteSchema.array()),
  characterGlossary: z.record(z.string(), z.string()),
});
export type WalkthroughView = z.infer<typeof walkthroughViewSchema>;

export const librarySortKeySchema = z.enum([
  "recent",
  "title",
  "rating",
  "playtime",
  "started",
]);
export type LibrarySortKey = z.infer<typeof librarySortKeySchema>;

export const libraryViewModeSchema = z.enum(["grid", "list", "shelf"]);
export type LibraryViewMode = z.infer<typeof libraryViewModeSchema>;

export const savedLibraryBrowseSchema = z.object({
  statuses: gameStatusSchema.array(),
  rated_only: z.boolean(),
  view: libraryViewModeSchema,
  sort: librarySortKeySchema,
});
export type SavedLibraryBrowse = z.infer<typeof savedLibraryBrowseSchema>;

export const uiPrefsSchema = z.object({
  sidebar_compact: z.boolean().default(false),
  library_remember_browse: z.boolean().default(false),
  library_default_sort: librarySortKeySchema.default("recent"),
  library_saved_browse: savedLibraryBrowseSchema.nullable().default(null),
});
export type UiPrefs = z.infer<typeof uiPrefsSchema>;

export interface UiPrefsPatch {
  sidebar_compact?: boolean;
  library_remember_browse?: boolean;
  library_default_sort?: LibrarySortKey;
  library_saved_browse?: SavedLibraryBrowse;
}

/** How the app's window presents on every launch, however it was started. */
export const startupModeSchema = z.enum(["manual", "big_picture", "tray"]);
export type StartupMode = z.infer<typeof startupModeSchema>;

/** Device-local window behaviour. Autostart itself is OS state, reported
 * separately, never stored here. */
export const startupPrefsSchema = z.object({
  startup_mode: startupModeSchema.default("manual"),
  close_to_tray: z.boolean().default(true),
});
export type StartupPrefs = z.infer<typeof startupPrefsSchema>;

/** The prefs plus whether this platform acts on them, and the OS autostart
 * registration state when it can be read. */
export const startupPrefsViewSchema = z.object({
  prefs: startupPrefsSchema,
  supported: z.boolean(),
  autostart: z.boolean().nullable(),
});
export type StartupPrefsView = z.infer<typeof startupPrefsViewSchema>;

export interface StartupPrefsPatch {
  startup_mode?: StartupMode;
  close_to_tray?: boolean;
  autostart?: boolean;
}

export const windowLaunchModeSchema = z.enum(["centered", "customized"]);
export type WindowLaunchMode = z.infer<typeof windowLaunchModeSchema>;

export const windowLaunchViewSchema = z.object({
  mode: windowLaunchModeSchema,
  x: z.number().nullable(),
  y: z.number().nullable(),
  current_x: z.number().nullable(),
  current_y: z.number().nullable(),
  supported: z.boolean(),
});
export type WindowLaunchView = z.infer<typeof windowLaunchViewSchema>;

export interface WindowLaunchInput {
  mode: WindowLaunchMode;
  x?: number | null;
  y?: number | null;
  apply_now?: boolean;
}

/** Effort tier of an achievement. The wire uses lowercase strings (`Tier` serde). */
export const achievementTierSchema = z.enum(["bronze", "silver", "gold"]);
export type AchievementTier = z.infer<typeof achievementTierSchema>;

/** Catalog group A..F, as the backend labels it. */
export const achievementGroupSchema = z.enum(["A", "B", "C", "D", "E", "F"]);
export type AchievementGroup = z.infer<typeof achievementGroupSchema>;

/**
 * One catalog item hydrated with its live progress and unlock state.
 *
 * `rename_all = "camelCase"` on the Rust `AchievementView`, so the schema matches
 * the wire shape, not the Rust field names. Locked items still carry progress;
 * `unlockedAt` is null until the achievement is unlocked.
 */
export const achievementViewSchema = z.object({
  slug: z.string(),
  tier: achievementTierSchema,
  group: achievementGroupSchema,
  unlocked: z.boolean(),
  progress: z.number(),
  target: z.number(),
  unlockedAt: z.number().nullable(),
});
export type AchievementView = z.infer<typeof achievementViewSchema>;

/** `achievements_evaluate` returns the bare list of slugs unlocked by that call. */
export const achievementsEvaluateSchema = z.array(z.string());

/** Payload of the `vn:achievements-unlocked` event emitted after a refresh. */
export const achievementsUnlockedSchema = z.object({
  slugs: z.array(z.string()),
});
export type AchievementsUnlocked = z.infer<typeof achievementsUnlockedSchema>;

/** Normalized crop edges as fractions of the captured frame. */
export const cropRectSchema = z.object({
  left: z.number(),
  top: z.number(),
  right: z.number(),
  bottom: z.number(),
});
export type CropRect = z.infer<typeof cropRectSchema>;

/** Normalized OCR box, relative to the full captured frame. */
export const normRectSchema = z.object({
  x: z.number(),
  y: z.number(),
  width: z.number(),
  height: z.number(),
});
export type NormRect = z.infer<typeof normRectSchema>;

export const ocrCharSchema = z.object({
  ch: z.string(),
  bbox: normRectSchema,
  confidence: z.number(),
});
export type OcrChar = z.infer<typeof ocrCharSchema>;

export const ocrLineSchema = z.object({
  text: z.string(),
  bbox: normRectSchema,
  chars: ocrCharSchema.array(),
  vertical: z.boolean(),
});
export type OcrLine = z.infer<typeof ocrLineSchema>;

export const positionedWordSchema = z.object({
  ruby: z
    .object({
      text: z.string(),
      romaji: z.string().default(""),
      bbox: normRectSchema,
    })
    .optional(),
  surface: z.string(),
  reading: z.string(),
  meaning: z.string(),
  pitch: z.string().nullable().optional(),
  explanation: z.string().default(""),
  dictionary: z.string().default(""),
  romaji: z.string().default(""),
  bbox: normRectSchema.nullable(),
});
export type PositionedWord = z.infer<typeof positionedWordSchema>;

export const tokenUsageSchema = z.object({
  promptTokens: z.number(),
  completionTokens: z.number(),
  totalTokens: z.number(),
});
export type TokenUsage = z.infer<typeof tokenUsageSchema>;

export const furiganaModeSchema = z.enum(["kana", "romaji"]);
export type FuriganaMode = z.infer<typeof furiganaModeSchema>;

export const translationPositionSchema = z.enum(["auto", "bottom", "top", "nearDialog"]);
export type TranslationPosition = z.infer<typeof translationPositionSchema>;

export const ankiSettingsSchema = z.object({
  url: z.string().default("http://127.0.0.1:8765"),
  deck: z.string().default("VN Asyik"),
  model: z.string().default("Basic"),
  fieldExpression: z.string().default("Expression"),
  fieldReading: z.string().default("Reading"),
  fieldMeaning: z.string().default("Meaning"),
  fieldSentence: z.string().default("Sentence"),
  fieldTranslation: z.string().default("Translation"),
  fieldExplanation: z.string().default("Explanation"),
});
export type AnkiSettings = z.infer<typeof ankiSettingsSchema>;

export const grammarPointSchema = z.object({
  pattern: z.string(),
  explanation: z.string(),
});
export type GrammarPoint = z.infer<typeof grammarPointSchema>;

export const providerProfileSchema = z.object({
  id: z.string(),
  name: z.string().default(""),
  baseUrl: z.string().default(""),
  model: z.string().default(""),
});
export type ProviderProfile = z.infer<typeof providerProfileSchema>;

export const profileKeyStatusSchema = z.object({
  profileId: z.string(),
  hasKey: z.boolean(),
  keyPreview: z.string().nullable(),
});
export type ProfileKeyStatus = z.infer<typeof profileKeyStatusSchema>;

export const screenTranslateSettingsSchema = z.object({
  enabled: z.boolean(),
  activeProfileId: z.string(),
  profiles: providerProfileSchema.array(),
  targetLanguage: z.string(),
  contextLines: z.number().default(4),
  crop: cropRectSchema,
  showFurigana: z.boolean(),
  showTranslation: z.boolean(),
  showGrammar: z.boolean().default(true),
  furiganaMode: furiganaModeSchema.default("kana"),
  translationPosition: translationPositionSchema.default("auto"),
  anki: ankiSettingsSchema.default({
    url: "http://127.0.0.1:8765",
    deck: "VN Asyik",
    model: "Basic",
    fieldExpression: "Expression",
    fieldReading: "Reading",
    fieldMeaning: "Meaning",
    fieldSentence: "Sentence",
    fieldTranslation: "Translation",
    fieldExplanation: "Explanation",
  }),
  autoMode: z.boolean().default(false),
  autoIntervalMs: z.number().default(400),
  autoSettleMs: z.number().default(700),
  autoMinCooldownMs: z.number().default(2000),
  autoMaxRequests: z.number().default(60),
  autoMaxTokens: z.number().default(50000),
});
export type ScreenTranslateSettings = z.infer<typeof screenTranslateSettingsSchema>;

export const screenTranslateResultSchema = z.object({
  id: z.string(),
  gameId: z.string(),
  gameTitle: z.string().nullable(),
  sourceText: z.string(),
  lines: ocrLineSchema.array(),
  words: positionedWordSchema.array(),
  translation: z.string(),
  sentenceNote: z.string().default(""),
  grammar: grammarPointSchema.array().default([]),
  offlineOnly: z.boolean().default(false),
  targetLanguage: z.string(),
  ocrMs: z.number(),
  analysisMs: z.number(),
  captureMs: z.number(),
  usage: tokenUsageSchema.nullable(),
  createdAtMs: z.number(),
});
export type ScreenTranslateResult = z.infer<typeof screenTranslateResultSchema>;

export const screenTranslateHistoryItemSchema = z.object({
  id: z.string(),
  gameId: z.string(),
  gameTitle: z.string().nullable(),
  sourceText: z.string(),
  translation: z.string(),
  ocrMs: z.number(),
  analysisMs: z.number(),
  captureMs: z.number(),
  createdAtMs: z.number(),
});
export type ScreenTranslateHistoryItem = z.infer<
  typeof screenTranslateHistoryItemSchema
>;

export const sessionUsageSchema = z.object({
  reported: z.boolean(),
  requests: z.number(),
  promptTokens: z.number(),
  completionTokens: z.number(),
  totalTokens: z.number(),
});
export type SessionUsage = z.infer<typeof sessionUsageSchema>;

export const screenTranslateErrorSchema = z.object({
  code: z.string(),
  message: z.string(),
});
export type ScreenTranslateError = z.infer<typeof screenTranslateErrorSchema>;

export const androidSessionStatusSchema = z.object({
  running: z.boolean(),
  overlayPermission: z.boolean(),
  notifications: z.boolean(),
  error: z.string().nullable(),
});
export type AndroidSessionStatus = z.infer<typeof androidSessionStatusSchema>;

export const screenTranslateSnapshotSchema = z.object({
  settings: screenTranslateSettingsSchema,
  profileKeys: profileKeyStatusSchema.array().default([]),
  platform: z.string(),
  supported: z.boolean(),
  unsupportedReason: z.string().nullable(),
  hotkey: z.string().nullable(),
  modelReady: z.boolean(),
  modelDownloading: z.boolean(),
  modelBytes: z.number(),
  modelError: z.string().nullable(),
  localDataReady: z.boolean().default(false),
  localDataDownloading: z.boolean().default(false),
  localDataBytes: z.number().default(0),
  localDataError: z.string().nullable().default(null),
  trackedGameId: z.string().nullable(),
  trackedGameTitle: z.string().nullable(),
  trackedGameCrop: cropRectSchema.nullable(),
  lastResult: screenTranslateResultSchema.nullable(),
  history: screenTranslateHistoryItemSchema.array(),
  usage: sessionUsageSchema,
  busy: z.boolean(),
  autoPaused: z.boolean().default(false),
  autoBudgetReached: z.boolean().default(false),
  lastError: screenTranslateErrorSchema.nullable(),
  android: androidSessionStatusSchema.nullable(),
});
export type ScreenTranslateSnapshot = z.infer<typeof screenTranslateSnapshotSchema>;

export const ankiStatusSchema = z.object({
  available: z.boolean(),
  version: z.number().nullable(),
  decks: z.string().array(),
  models: z.string().array(),
  androidIntentOnly: z.boolean(),
  error: z.string().nullable(),
});
export type AnkiStatus = z.infer<typeof ankiStatusSchema>;

export interface AnkiCardInput {
  expression: string;
  reading: string;
  meaning: string;
  sentence: string;
  translation: string;
  explanation: string;
}

export const capturePreviewSchema = z.object({
  gameId: z.string(),
  gameTitle: z.string().nullable(),
  width: z.number(),
  height: z.number(),
  source: z.string(),
  crop: normRectSchema,
  previewDataUrl: z.string(),
  overlayScale: z.number().nullable(),
});
export type CapturePreview = z.infer<typeof capturePreviewSchema>;

export const providerTestResultSchema = z.object({
  latencyMs: z.number(),
});
export type ProviderTestResult = z.infer<typeof providerTestResultSchema>;

export const providerModelListSchema = z.array(z.string());
export type ProviderModelList = z.infer<typeof providerModelListSchema>;

export const screenTranslateGlossaryEntrySchema = z.object({
  source: z.string(),
  target: z.string(),
  reading: z.string().default(""),
});
export type ScreenTranslateGlossaryEntry = z.infer<
  typeof screenTranslateGlossaryEntrySchema
>;

export const screenTranslateGlossaryImportSchema = z.object({
  entries: screenTranslateGlossaryEntrySchema.array(),
  added: z.number(),
  skipped: z.number(),
});
export type ScreenTranslateGlossaryImport = z.infer<
  typeof screenTranslateGlossaryImportSchema
>;

export const screenTranslateNoticeSchema = z.object({
  kind: z.string(),
  code: z.string(),
  message: z.string(),
});
export type ScreenTranslateNotice = z.infer<typeof screenTranslateNoticeSchema>;

/** One interactive rectangle in overlay physical pixels. */
export interface HitRegion {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Reading goal kind. Shared by the goals screen and the Home summary. */
export const goalKindSchema = z.enum(["playtime_minutes", "vns_completed", "manual"]);
export type GoalKind = z.infer<typeof goalKindSchema>;

/** Reading goal period. */
export const goalPeriodSchema = z.enum(["daily", "weekly", "monthly", "yearly", "all_time"]);
export type GoalPeriod = z.infer<typeof goalPeriodSchema>;

export const readingGoalSchema = z.object({
  meta: z.object({
    id: z.string(),
    updated_at: z.number(),
    device_id_device: z.string(),
    deleted: z.boolean(),
  }),
  title: z.string(),
  kind: goalKindSchema,
  period: goalPeriodSchema,
  target_value: z.number(),
  manual_progress: z.number().default(0),
  unit: z.string().nullable().default(null),
  pinned: z.boolean().default(false),
  created_at: z.number(),
});
export type ReadingGoal = z.infer<typeof readingGoalSchema>;

export const readingGoalViewSchema = z.object({
  goal: readingGoalSchema,
  currentValue: z.number(),
});
export type ReadingGoalView = z.infer<typeof readingGoalViewSchema>;

/** One recently played game with its latest counted session. */
export const homeContinueItemSchema = z.object({
  card: gameCardSchema,
  /** Start of the latest counted session, UTC ms. */
  lastPlayedAt: z.number(),
  /** Counted time of that session, ms. */
  lastSessionMs: z.number(),
});
export type HomeContinueItem = z.infer<typeof homeContinueItemSchema>;

export const homeStatsSchema = z.object({
  totalMs: z.number(),
  weekMs: z.number(),
  currentStreakDays: z.number(),
  statuses: statusBreakdownSchema,
});
export type HomeStats = z.infer<typeof homeStatsSchema>;

export const recentAchievementSchema = z.object({
  slug: z.string(),
  unlockedAt: z.number(),
});
export type RecentAchievement = z.infer<typeof recentAchievementSchema>;

/** Everything the Home screen renders in one bounded call. */
export const homeSummarySchema = z.object({
  continueReading: homeContinueItemSchema.array(),
  todayGoals: readingGoalViewSchema.array(),
  stats: homeStatsSchema,
  recentAchievements: recentAchievementSchema.array(),
  nextUp: gameCardSchema.array(),
});
export type HomeSummary = z.infer<typeof homeSummarySchema>;

export const storageUsageSummarySchema = z.object({
  totalBytes: z.number(),
  databaseBytes: z.number(),
  vndbCacheImagesBytes: z.number(),
  vndbCacheImageFiles: z.number(),
  userMediaBytes: z.number(),
  userMediaFiles: z.number(),
  screenTranslateBytes: z.number(),
  tempCacheBytes: z.number(),
  legacyAiBytes: z.number(),
  legacyAiPresent: z.boolean(),
  expiredVndbCacheRows: z.number(),
});
export type StorageUsageSummary = z.infer<typeof storageUsageSummarySchema>;

export const storageCleanupResultSchema = z.object({
  freedBytes: z.number(),
  removedFiles: z.number(),
  summary: storageUsageSummarySchema,
});
export type StorageCleanupResult = z.infer<typeof storageCleanupResultSchema>;
