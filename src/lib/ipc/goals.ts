/** Custom reading goals and their validated Rust boundary. */
import { z } from "zod";
import { call } from "./client";
import {
  readingGoalViewSchema,
  type GoalKind,
  type GoalPeriod,
} from "./types";

export {
  goalKindSchema,
  goalPeriodSchema,
  readingGoalSchema,
  readingGoalViewSchema,
} from "./types";
export type { GoalKind, GoalPeriod, ReadingGoal, ReadingGoalView } from "./types";

export interface SaveReadingGoalInput {
  id: string | null;
  title: string;
  kind: GoalKind;
  period: GoalPeriod;
  targetValue: number;
  manualProgress: number;
  unit: string | null;
  pinned: boolean;
  expectedUpdatedAt: number | null;
}

export const goalsApi = {
  list: () => call("reading_goals_list", readingGoalViewSchema.array()),
  save: (input: SaveReadingGoalInput) =>
    call("reading_goal_save", readingGoalViewSchema, { input }),
  setPinned: (id: string, pinned: boolean) =>
    call("reading_goal_set_pinned", readingGoalViewSchema, { id, pinned }),
  setProgress: (id: string, progress: number) =>
    call("reading_goal_set_progress", readingGoalViewSchema, { id, progress }),
  remove: (id: string) => call("reading_goal_delete", z.null(), { id }),
};
