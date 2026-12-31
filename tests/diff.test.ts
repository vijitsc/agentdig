import assert from "node:assert/strict";
import { test } from "node:test";
import type { FileDiff } from "../src/api.ts";
import { countLines, rowsOf } from "../src/diff.ts";

const lines = [" a", "-b", "+x", "+y", " c", "\\ No newline at end of file"];
const hunk = { heading: null, oldStart: 10, newStart: 20, lines };

test("numbers lines before and after the edit", () => {
  assert.deepEqual(
    rowsOf(hunk).map((r) => [r.kind, r.before, r.after, r.text]),
    [
      ["same", 10, 20, "a"],
      ["removed", 11, null, "b"],
      ["added", null, 21, "x"],
      ["added", null, 22, "y"],
      ["same", 12, 23, "c"],
      ["note", null, null, "No newline at end of file"],
    ],
  );
});

test("leaves numbers out when they weren't recorded", () => {
  const rows = rowsOf({ ...hunk, oldStart: null, newStart: null });
  assert.ok(rows.every((r) => r.before === null && r.after === null));
});

test("counts added and removed lines", () => {
  const diff: FileDiff = { path: "a", action: "updated", movedTo: null, hunks: [hunk, hunk] };
  assert.deepEqual(countLines(diff), { added: 4, removed: 2 });
});
