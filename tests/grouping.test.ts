import assert from "node:assert/strict";
import { test } from "node:test";
import type { Session } from "../src/api.ts";
import {
  groupByDate,
  groupByParentProject,
  groupByProject,
  groupByTag,
  type Group,
} from "../src/grouping.ts";

const session = (id: string, path: string | null, lastActivity = 0): Session => ({
  id,
  path,
  lastActivity,
  started: lastActivity,
  source: "test",
  title: id,
  branches: [],
  hasTranscript: true,
  archived: false,
});

const summary = (groups: Group[]) =>
  Object.fromEntries(groups.map((g) => [g.label, g.sessions.map((s) => s.id).join("")]));

const sessions = [
  session("a", "E:\\work\\code\\app"),
  session("b", "e:/Work/"),
  session("c", "E:\\workshop"),
  session("d", "C:\\Users\\me\\notes"),
  session("e", "C:\\Users\\me"),
  session("f", "C:\\"),
  session("g", null),
  session("h", "E:\\WORK\\code\\App"),
];

test("projects are exact folders, whatever their capitals", () => {
  assert.deepEqual(summary(groupByProject(sessions)), {
    app: "ah",
    Work: "b",
    workshop: "c",
    notes: "d",
    me: "e",
    "C:": "f",
    "Unknown path": "g",
  });
});

test("subfolders join their parent project, but not a drive or home folder", () => {
  const expected = {
    Work: "abh",
    workshop: "c",
    notes: "d",
    me: "e",
    "C:": "f",
    "Unknown path": "g",
  };
  assert.deepEqual(summary(groupByParentProject(sessions, sessions)), expected);
  // Also when the parent's own session is filtered out.
  assert.deepEqual(summary(groupByParentProject(sessions.slice(0, 1), sessions)), { Work: "a" });
});

test("handles Unix paths", () => {
  const unix = [session("a", "/home/me/x/y"), session("b", "/home/me/x"), session("c", "/home/me")];
  assert.deepEqual(summary(groupByParentProject(unix, unix)), { x: "ab", me: "c" });
});

test("sessions are listed under each tag, untagged ones last", () => {
  const tags: Record<string, string[]> = { b: ["bug", "can"], c: ["can"] };
  const groups = groupByTag(sessions.slice(0, 3), (s) => tags[s.id] ?? []);
  assert.deepEqual(summary(groups), { bug: "b", can: "bc", "No tags": "a" });
  assert.equal(groups.at(-1)?.label, "No tags");
});

test("dates fall into days, then months", () => {
  const now = new Date(2026, 11, 22, 9);
  const on = (id: string, month: number, day: number) =>
    session(id, null, new Date(2026, month, day, 23).getTime());
  const groups = groupByDate(
    [on("a", 10, 3), on("b", 11, 22), on("c", 11, 15), on("d", 11, 21), on("e", 11, 14)],
    "lastActivity",
    now,
  );
  assert.deepEqual(
    groups.map((g) => g.sessions[0].id),
    ["b", "d", "c", "e", "a"],
  );
  assert.deepEqual(
    groups.slice(0, 3).map((g) => g.label),
    ["Today", "Yesterday", "Previous 7 days"],
  );
});
