/** User-curated collections and their validated Rust boundary. */
import { z } from "zod";
import { call } from "./client";

export const collectionSchema = z.object({
  meta: z.object({
    id: z.string(),
    updated_at: z.number(),
    device_id_device: z.string(),
    deleted: z.boolean(),
  }),
  name: z.string(),
  description: z.string().default(""),
  pinned: z.boolean().default(false),
  position: z.number().default(0),
  created_at: z.number(),
});
export type Collection = z.infer<typeof collectionSchema>;

export const collectionItemSchema = z.object({
  meta: z.object({
    id: z.string(),
    updated_at: z.number(),
    device_id_device: z.string(),
    deleted: z.boolean(),
  }),
  collection_id: z.string(),
  game_id: z.string(),
  position: z.number().default(0),
  created_at: z.number(),
});
export type CollectionItem = z.infer<typeof collectionItemSchema>;

export const collectionViewSchema = z.object({
  collection: collectionSchema,
  itemCount: z.number(),
  /** Live member game ids in manual order. */
  gameIds: z.array(z.string()),
});
export type CollectionView = z.infer<typeof collectionViewSchema>;

export interface UpdateCollectionInput {
  id: string;
  name?: string;
  description?: string;
  pinned?: boolean;
  expectedUpdatedAt?: number | null;
}

export const collectionsApi = {
  list: () => call("collections_list", collectionViewSchema.array()),
  create: (name: string) => call("collection_create", collectionSchema, { name }),
  update: (input: UpdateCollectionInput) =>
    call("collection_update", collectionSchema, { input }),
  remove: (id: string) => call("collection_delete", z.null(), { id }),
  addGame: (collectionId: string, gameId: string) =>
    call("collection_add_game", collectionItemSchema, { collectionId, gameId }),
  removeGame: (collectionId: string, gameId: string) =>
    call("collection_remove_game", z.null(), { collectionId, gameId }),
  reorder: (orderedIds: string[]) =>
    call("collection_reorder", collectionViewSchema.array(), { orderedIds }),
  reorderItems: (collectionId: string, orderedGameIds: string[]) =>
    call("collection_reorder_items", collectionViewSchema, { collectionId, orderedGameIds }),
};
