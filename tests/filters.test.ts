import assert from "node:assert/strict";
import { test } from "node:test";
import type { Session } from "../src/api.ts";
import { NO_FILTERS, countActive, passes } from "../src/filters.ts";
import { pathMatches, shortPath } from "../src/paths.ts";

const at = (day: number, hour = 12) => new Date(2026, 11, day, hour).getTime();

const session: Session = {
  id: "a",
  source: "test",
  title: "",
  path: "E:\\code",
  branches: ["dev", "main"],
  started: at(10, 23),
  lastActivity: at(12, 1),
  hasTranscript: true,
  archived: false,
};

test("dates include the whole first and last day", () => {
  const within = (from: string, to: string) =>
    passes(session, { ...NO_FILTERS, from, to }, []);
  assert.ok(within("", ""));
  assert.ok(within("2026-12-12", ""));
  assert.ok(!within("2026-12-13", ""));
  assert.ok(within("", "2026-12-10"));
  assert.ok(!within("", "2026-12-09"));
  // In use before and after the period.
  assert.ok(within("2026-12-11", "2026-12-11"));
});

test("filters combine", () => {
  const files = ["E:\\code\\src\\main.c"];
  assert.ok(passes(session, { ...NO_FILTERS, branch: "main", file: "main.c" }, files));
  assert.ok(!passes(session, { ...NO_FILTERS, branch: "other", file: "main.c" }, files));
  assert.ok(!passes(session, { ...NO_FILTERS, file: "main.c" }, []));
  assert.equal(countActive({ ...NO_FILTERS, branch: "main", file: " " }), 1);
});

test("finds files by part of a path, or exactly by full path", () => {
  const path = "E:\\Code\\src\\main.c";
  for (const query of ["MAIN", "src/main", "src\\main", "e:/code/src/main.c", "E:\\code\\", "e:"]) {
    assert.ok(pathMatches(path, query), query);
  }
  for (const query of ["E:\\Code\\src\\main", "E:\\Cod", "main.cpp"]) {
    assert.ok(!pathMatches(path, query), query);
  }
  assert.ok(pathMatches("/home/me/a.c", "/home/me"));
  assert.ok(!pathMatches("/home/me/a.c", "/home/ME"));
});

test("shortens paths inside the session's folder", () => {
  assert.equal(shortPath("e:\\code\\src\\a.c", "E:/Code/"), "src\\a.c");
  assert.equal(shortPath("E:\\code2\\a.c", "E:\\code"), "E:\\code2\\a.c");
  assert.equal(shortPath("E:\\a.c", "E:\\"), "a.c");
  assert.equal(shortPath("/x/a.c", null), "/x/a.c");
});
