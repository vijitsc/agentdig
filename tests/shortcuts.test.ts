import assert from "node:assert/strict";
import { test } from "node:test";
import { actionFor, type Place } from "../src/shortcuts.ts";

const press = (keys: string, place: Place) => {
  const parts = keys.split("+");
  return actionFor(
    {
      key: parts.at(-1)!,
      ctrlKey: parts.includes("Ctrl"),
      altKey: parts.includes("Alt"),
      shiftKey: parts.includes("Shift"),
      metaKey: false,
    },
    place,
  );
};

test("typing is left alone", () => {
  for (const place of ["search", "typing", "select"] as const) {
    for (const key of ["/", "?", "Shift+?", "Escape", "Home", "f"]) {
      assert.equal(press(key, place), null, `${key} in ${place}`);
    }
  }
  assert.equal(press("ArrowDown", "typing"), null);
  assert.equal(press("Ctrl+a", "other"), null);
});

test("arrows move in the list and leave the search box downwards", () => {
  assert.equal(press("ArrowDown", "list"), "down");
  assert.equal(press("ArrowUp", "list"), "up");
  assert.equal(press("ArrowDown", "search"), "down");
  assert.equal(press("ArrowUp", "search"), null);
  // They scroll the conversation.
  assert.equal(press("ArrowDown", "other"), null);
});

test("some keys work from anywhere", () => {
  for (const place of ["search", "typing", "list", "other"] as const) {
    assert.equal(press("Ctrl+f", place), "search");
    assert.equal(press("Ctrl+F", place), "search");
    assert.equal(press("Alt+ArrowDown", place), "openNext");
    assert.equal(press("Shift+F3", place), "previousMatch");
    assert.equal(press("F5", place), "refresh");
  }
  assert.equal(press("Alt+ArrowDown", "select"), null);
});

test("single keys work outside text fields", () => {
  assert.equal(press("/", "list"), "search");
  assert.equal(press("Shift+?", "other"), "help");
  assert.equal(press("Escape", "other"), "back");
});
