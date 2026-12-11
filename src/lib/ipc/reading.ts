/** Reading checkpoints and their validated Rust boundary. */
import { z } from "zod";
import { call } from "./client";
import { gameSchema } from "./types";

export const readingEntrySchema = z.object({
  meta: z.object({
    id: z.string(),
    updated_at: z.number(),
    device_id_device: z.string(),
    deleted: z.boolean(),
  }),
  game_id: z.string(),
  session_id: z.string().nullable(),
  created_at: z.number(),
  played_at: z.number().nullable(),
  note: z.string(),
  save_slot: z.string(),
  route_name: z.string(),
  chapter_name: z.string(),
  /**
   * Local screenshot or video id (`game_screenshots.id`) pinned to this checkpoint, or empty.
   *
   * Defaulted, not required: a payload written before the column existed has no
   * field, and a missing photo is exactly what that means.
   */
  photo_image_id: z.string().default(""),
  /**
   * Session that was still running when the note was written. Set until that session
   * is saved, after which session_id carries the link. Absent on older payloads.
   */
  live_session_id: z.string().nullish(),
});
export type ReadingEntry = z.infer<typeof readingEntrySchema>;

export const readingSessionSchema = z.object({
  id: z.string(),
  startedAt: z.number(),
  endedAt: z.number(),
  countedMs: z.number(),
  afkMs: z.number().default(0),
  routeName: z.string().nullable(),
  chapterName: z.string().nullable(),
});
export type ReadingSession = z.infer<typeof readingSessionSchema>;

export const readingContextSchema = z.object({
  latestSession: readingSessionSchema.nullable(),
  entries: z.array(readingEntrySchema),
  hasMore: z.boolean(),
});
export type ReadingContext = z.infer<typeof readingContextSchema>;

export const sessionReadingContextSchema = z.object({
  session: readingSessionSchema,
  entries: z.array(readingEntrySchema),
  hasMore: z.boolean(),
});
export type SessionReadingContext = z.infer<typeof sessionReadingContextSchema>;

export interface SaveReadingInput {
  id: string | null;
  expected_updated_at: number | null;
  game_id: string;
  session_id: string | null;
  /** The running session a new note is written in; the backend verifies it is still open. */
  live_session_id?: string | null;
  note: string;
  save_slot: string;
  route_name: string;
  chapter_name: string;
  /** Local screenshot or video id pinned to this checkpoint, or empty for text-only. */
  photo_image_id: string;
}

/** One search hit: the checkpoint and its live parent game, for the row's cover. */
export const journalSearchResultSchema = z.object({
  entry: readingEntrySchema,
  game: gameSchema,
});
export type JournalSearchResult = z.infer<typeof journalSearchResultSchema>;

export const journalSearchPageSchema = z.object({
  results: journalSearchResultSchema.array(),
  hasMore: z.boolean(),
});
export type JournalSearchPage = z.infer<typeof journalSearchPageSchema>;

export const globalNoteSchema = z.object({
  meta: z.object({
    id: z.string(),
    updated_at: z.number(),
    device_id_device: z.string(),
    deleted: z.boolean(),
  }),
  game_id: z.string().nullable().default(null),
  created_at: z.number(),
  title: z.string().default(""),
  body: z.string(),
  pinned: z.boolean().default(false),
});
export type GlobalNote = z.infer<typeof globalNoteSchema>;

export const globalNoteViewSchema = z.object({
  note: globalNoteSchema,
  gameTitle: z.string().nullable(),
});
export type GlobalNoteView = z.infer<typeof globalNoteViewSchema>;

export interface SaveGlobalNoteInput {
  id: string | null;
  expectedUpdatedAt: number | null;
  gameId: string | null;
  title: string;
  body: string;
  pinned: boolean;
}

export const readingApi = {
  session: (gameId: string, sessionId: string, offset = 0) =>
    call("reading_session_context", sessionReadingContextSchema, {
      gameId,
      sessionId,
      offset,
    }),
  context: (gameId: string, offset = 0) =>
    call("reading_context", readingContextSchema, { gameId, offset }),
  save: (input: SaveReadingInput) => call("reading_save", readingEntrySchema, { input }),
  remove: (gameId: string, entry: ReadingEntry) =>
    call("reading_delete", z.null(), {
      gameId,
      id: entry.meta.id,
      expectedUpdatedAt: entry.meta.updated_at,
    }),
  /**
   * Search checkpoints across the library, or within one game, newest first.
   *
   * An empty query returns an empty page: clearing the box returns to the feed
   * without a failure flash. Pages walk the same `(ts, id)` cursor the timeline
   * uses, so results arriving mid-read never shift the older ones.
   */
  search: (query: string, gameId?: string, before?: { ts: number; id: string }) =>
    call("journal_search", journalSearchPageSchema, { query, gameId, before }),
  listGlobalNotes: (input?: {
    query?: string | null | undefined;
    gameId?: string | null | undefined;
    globalOnly?: boolean | undefined;
  }) =>
    call("global_notes_list", globalNoteViewSchema.array(), {
      query: input?.query ?? null,
      gameId: input?.gameId ?? null,
      globalOnly: input?.globalOnly ?? false,
    }),
  saveGlobalNote: (input: SaveGlobalNoteInput) =>
    call("global_note_save", globalNoteViewSchema, { input }),
  setGlobalNotePinned: (id: string, pinned: boolean) =>
    call("global_note_set_pinned", globalNoteViewSchema, { id, pinned }),
  deleteGlobalNote: (id: string, expectedUpdatedAt?: number) =>
    call("global_note_delete", z.null(), {
      id,
      expectedUpdatedAt: expectedUpdatedAt ?? null,
    }),
};
