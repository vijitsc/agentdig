import { useEffect, useRef } from "react";
import { actionFor, placeOf, type Action } from "./shortcuts";

interface Handlers {
  /** Whether another page is shown instead of the sessions. */
  pageShown: boolean;
  closePage: () => void;
  refresh: () => void;
  showHelp: () => void;
}

const rowsInList = () => [...document.querySelectorAll<HTMLElement>(".sessions .row")];

const focusRow = (row: HTMLElement | undefined) => {
  row?.focus({ preventScroll: true });
  row?.scrollIntoView({ block: "nearest" });
};

/** Puts the focus on the conversation, so that the arrow keys scroll it. */
export const focusConversation = () =>
  // Once it is shown.
  requestAnimationFrame(() =>
    document.querySelector<HTMLElement>(".items:not([hidden])")?.focus({ preventScroll: true }),
  );

/** Handles the keys that work everywhere; those within a conversation are its own. */
export function useShortcuts(handlers: Handlers) {
  const latest = useRef(handlers);
  // A session with several tags is listed more than once.
  const lastOpened = useRef<HTMLElement | null>(null);

  useEffect(() => {
    latest.current = handlers;
  });

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const action = e.isComposing ? null : actionFor(e, placeOf(e.target));
      if (!action) return;
      const inDialog = document.querySelector("dialog[open]") !== null;
      // Escape closes a dialog by itself.
      if (inDialog && action === "back") return;
      // The matches are the conversation's business, but the browser has its own F3.
      e.preventDefault();
      if (!inDialog) run(action);
    };

    const run = (action: Action) => {
      const { pageShown, closePage, refresh, showHelp } = latest.current;
      if (action === "refresh") return refresh();
      if (pageShown) {
        if (action === "back") closePage();
        if (action === "search") focusSearch();
        return;
      }
      switch (action) {
        case "help":
          return showHelp();
        case "search":
          return focusSearch();
        case "back":
          return focusRow(openedRow() ?? rowsInList()[0]);
        case "openNext":
          return open(1);
        case "openPrevious":
          return open(-1);
        case "first":
          return focusRow(rowsInList()[0]);
        case "last":
          return focusRow(rowsInList().at(-1));
        case "down":
        case "up":
          return move(action);
      }
    };

    const openedRow = () => {
      const opened = rowsInList().filter((r) => r.getAttribute("aria-current") === "true");
      return opened.find((r) => r === lastOpened.current) ?? opened[0];
    };

    const open = (step: 1 | -1) => {
      const rows = rowsInList();
      const current = openedRow();
      const row = current ? rows[rows.indexOf(current) + step] : rows[0];
      if (!row) return;
      lastOpened.current = row;
      row.click();
      row.scrollIntoView({ block: "nearest" });
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}

function focusSearch() {
  const search = document.querySelector<HTMLInputElement>("input[type=search]");
  search?.focus();
  search?.select();
}

/** Moves the focus from where it is: a row, a button in one, a group or the search. */
function move(direction: "down" | "up") {
  const rows = rowsInList();
  const from = document.activeElement;
  const isAt = (row: HTMLElement) => row.parentElement?.contains(from) ?? false;
  const isBefore = (row: HTMLElement) =>
    from !== null && (from.compareDocumentPosition(row) & Node.DOCUMENT_POSITION_PRECEDING) !== 0;
  if (direction === "down") {
    focusRow(rows.find((row) => !isAt(row) && !isBefore(row)));
    return;
  }
  const previous = rows.findLast((row) => !isAt(row) && isBefore(row));
  if (previous) focusRow(previous);
  else focusSearch();
}
