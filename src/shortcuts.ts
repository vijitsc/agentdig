/** Shown in the help. The keys themselves are handled below. */
export const SHORTCUTS = [
  { keys: ["Ctrl+F", "/"], what: "Search" },
  { keys: ["↓", "↑"], what: "Move through the list, also from the search box" },
  { keys: ["Home", "End"], what: "First or last session in the list" },
  { keys: ["Enter"], what: "Open the session and go to its conversation" },
  { keys: ["Alt+↓", "Alt+↑"], what: "Open the next or previous session, from anywhere" },
  { keys: ["F3", "Shift+F3"], what: "Next or previous match or edit in the conversation" },
  { keys: ["Esc"], what: "Go back: from a subagent, the conversation or another page" },
  { keys: ["F5"], what: "Refresh" },
  { keys: ["?"], what: "Show this list" },
] as const;

export type Action =
  | "search"
  | "down"
  | "up"
  | "first"
  | "last"
  | "openNext"
  | "openPrevious"
  | "nextMatch"
  | "previousMatch"
  | "back"
  | "refresh"
  | "help";

/** Where the focus is, as far as shortcuts care. */
export type Place = "search" | "list" | "typing" | "select" | "other";

type Key = Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

export function actionFor(e: Key, place: Place): Action | null {
  if (e.metaKey) return null;
  if (e.ctrlKey) {
    return e.key.toLowerCase() === "f" && !e.altKey && !e.shiftKey ? "search" : null;
  }
  if (e.altKey) {
    // Opens the menu of a select.
    if (place === "select" || e.shiftKey) return null;
    return e.key === "ArrowDown" ? "openNext" : e.key === "ArrowUp" ? "openPrevious" : null;
  }
  if (e.key === "F3") return e.shiftKey ? "previousMatch" : "nextMatch";
  if (e.key === "F5") return "refresh";

  if (!e.shiftKey && (place === "list" || place === "search")) {
    if (e.key === "ArrowDown") return "down";
    if (e.key === "ArrowUp" && place === "list") return "up";
  }
  if (!e.shiftKey && place === "list") {
    if (e.key === "Home") return "first";
    if (e.key === "End") return "last";
  }
  if (place === "search" || place === "typing" || place === "select") return null;
  // Which keys these need Shift for depends on the keyboard.
  if (e.key === "/") return "search";
  if (e.key === "?") return "help";
  if (e.key === "Escape") return "back";
  return null;
}

export function placeOf(target: EventTarget | null): Place {
  if (!(target instanceof HTMLElement)) return "other";
  if (target.matches("input[type=search]")) return "search";
  if (target.matches("select")) return "select";
  if (target.matches("input:not([type=checkbox], [type=radio]), textarea")) return "typing";
  return target.closest(".sessions") ? "list" : "other";
}
