/**
 * Movement and gamepad reading for Big Picture, kept out of the component.
 *
 * The grid is a flat list laid out in rows, so every move is arithmetic on an
 * index. Doing it here means the behaviour can be tested without a browser, and
 * the component only has to know which key arrived.
 */

/** What a key press asks the grid to do. */
export type Move =
  | { kind: "step"; delta: number }
  | { kind: "row"; delta: number }
  | { kind: "edge"; to: "first" | "last" }
  | { kind: "page"; direction: 1 | -1 };

/**
 * Translate a key into a move.
 *
 * Arrows and WASD both work: a gamepad-less TV setup usually has a keyboard on the
 * sofa, and the layout is the same either way. PageUp/PageDown jump a screenful,
 * Home/End jump to the ends, which is what a 200-game library needs.
 */
export function moveFor(key: string): Move | null {
  switch (key) {
    case "ArrowLeft":
    case "a":
    case "A":
      return { kind: "step", delta: -1 };
    case "ArrowRight":
    case "d":
    case "D":
      return { kind: "step", delta: 1 };
    case "ArrowUp":
    case "w":
    case "W":
      return { kind: "row", delta: -1 };
    case "ArrowDown":
    case "s":
    case "S":
      return { kind: "row", delta: 1 };
    case "Home":
      return { kind: "edge", to: "first" };
    case "End":
      return { kind: "edge", to: "last" };
    case "PageUp":
      return { kind: "page", direction: -1 };
    case "PageDown":
      return { kind: "page", direction: 1 };
    default:
      return null;
  }
}

/**
 * The index a move lands on.
 *
 * Steps walk the collection and clamp at its ends. Vertical and page moves
 * change cover groups while retaining the column where possible. A short last
 * group always lands on an existing game.
 */
export function nextIndex(
  move: Move,
  index: number,
  count: number,
  columns: number,
): number {
  if (count <= 0) return 0;
  const width = Math.max(1, Math.min(columns, count));
  const rows = Math.ceil(count / width);
  const row = Math.floor(index / width);
  const column = index % width;
  switch (move.kind) {
    case "step":
      return Math.max(0, Math.min(count - 1, index + move.delta));
    case "row": {
      const target = row + move.delta;
      // A short last row (or a column that only exists further up) must not land
      // past the end of the list, so every branch clamps to the last game.
      const last = count - 1;
      if (target < 0) return Math.min(column, last);
      if (target >= rows) return Math.min((rows - 1) * width + column, last);
      return Math.min(target * width + column, last);
    }
    case "edge":
      return move.to === "first" ? 0 : count - 1;
    case "page": {
      // Big Picture shows one row at a time: a page is the next cover group.
      const target = Math.max(0, Math.min(rows - 1, row + move.direction));
      return Math.min(count - 1, target * width + column);
    }
  }
}

/** A direction read from a gamepad, already reduced to a single intent. */
export type PadMove = "left" | "right" | "up" | "down" | null;

/**
 * Reads the first connected gamepad (D-pad buttons 12-15, left stick axes 0-1
 * past 0.5 deadzone); callers debounce edge transitions.
 */
export function readPad(
  pads: (Gamepad | null | undefined)[],
  previous: PadMove = null,
): { move: PadMove; held: PadMove; button: "a" | "b" | null } {
  const pad = pads.find((candidate): candidate is Gamepad =>
    Boolean(candidate?.connected),
  );
  if (!pad) return { move: null, held: null, button: null };
  const pressed = (index: number): boolean => Boolean(pad.buttons[index]?.pressed);
  const axis = (index: number): number => pad.axes[index] ?? 0;
  const held: PadMove =
    pressed(12) || axis(1) < -0.5
      ? "up"
      : pressed(13) || axis(1) > 0.5
        ? "down"
        : pressed(14) || axis(0) < -0.5
          ? "left"
          : pressed(15) || axis(0) > 0.5
            ? "right"
            : null;
  // A direction that is still held is not a new press.
  const move = held === previous ? null : held;
  const button = pressed(0) ? "a" : pressed(1) ? "b" : null;
  return { move, held, button };
}

/** Accumulated wheel gesture state used to debounce trackpad and mouse wheel ticks. */
export interface WheelState {
  accumulated: number;
  lastEventAt: number;
  lastStepAt: number;
}

export const INITIAL_WHEEL_STATE: WheelState = {
  accumulated: 0,
  lastEventAt: 0,
  lastStepAt: -Infinity,
};

export const WHEEL_THRESHOLD_PX = 48;
export const WHEEL_RESET_MS = 220;
export const WHEEL_COOLDOWN_MS = 90;

/**
 * Convert a wheel event delta into a Big Picture step move, debouncing high-frequency
 * trackpad streams while letting a single discrete mouse notch advance immediately.
 */
export function wheelMove(
  input: { deltaX: number; deltaY: number; deltaMode: number; now: number },
  state: WheelState,
): { move: Move | null; state: WheelState } {
  const scale = input.deltaMode === 1 ? 32 : input.deltaMode === 2 ? 100 : 1;
  const primary =
    Math.abs(input.deltaX) > Math.abs(input.deltaY) ? input.deltaX : input.deltaY;
  const delta = primary * scale;
  if (delta === 0) {
    return { move: null, state };
  }

  const stale = input.now - state.lastEventAt > WHEEL_RESET_MS;
  const reversed =
    state.accumulated !== 0 && Math.sign(delta) !== Math.sign(state.accumulated);
  const base = stale || reversed ? 0 : state.accumulated;
  const nextAccumulated = base + delta;

  if (
    Math.abs(nextAccumulated) < WHEEL_THRESHOLD_PX ||
    input.now - state.lastStepAt < WHEEL_COOLDOWN_MS
  ) {
    return {
      move: null,
      state: {
        accumulated: nextAccumulated,
        lastEventAt: input.now,
        lastStepAt: state.lastStepAt,
      },
    };
  }

  return {
    move: { kind: "step", delta: nextAccumulated > 0 ? 1 : -1 },
    state: {
      accumulated: 0,
      lastEventAt: input.now,
      lastStepAt: input.now,
    },
  };
}
