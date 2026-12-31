import assert from "node:assert/strict";
import { test } from "node:test";
import type { Session, UsageRow } from "../src/api.ts";
import { axis, buckets, byModel, startOf, topProjects, total, withoutTokens } from "../src/usage.ts";

const row = (session: string, day: string, change: Partial<UsageRow> = {}): UsageRow => ({
  session,
  day,
  model: null,
  prompts: 0,
  requests: 0,
  input: 0,
  cacheRead: 0,
  cacheWrite: 0,
  output: 0,
  ...change,
});

const today = new Date(2026, 2, 2, 15);
const rows = [
  row("a:1", "2026-02-27", { prompts: 2 }),
  row("a:1", "2026-02-27", { model: "m", requests: 3, input: 1, cacheRead: 6, cacheWrite: 3, output: 5 }),
  row("a:1", "2026-03-01", { prompts: 1 }),
  row("b:2", "2026-03-01", { prompts: 4 }),
];

test("totals count a session once", () => {
  assert.equal(total(rows, "sessions"), 2);
  assert.equal(total(rows, "prompts"), 7);
  assert.equal(total(rows, "input"), 10);
  assert.equal(withoutTokens(rows), 1);
});

test("periods include today", () => {
  assert.equal(startOf("7", today), "2026-02-24");
  assert.equal(startOf("year", today), "2025-04-01");
  assert.equal(startOf("all", today), "");
});

test("every day has a bucket, also without use", () => {
  const days = buckets(rows, "7", "prompts", ["a", "b"], today);
  assert.deepEqual(days.map((b) => b.total), [0, 0, 0, 2, 0, 5, 0]);
  assert.deepEqual(days[5].bySource, { a: 1, b: 4 });
  assert.equal(days.at(-1)?.key, "2026-03-02");
});

test("long periods use months", () => {
  const months = (period: "year" | "all") => buckets(rows, period, "sessions", ["a", "b"], today);
  assert.equal(months("year").length, 12);
  assert.deepEqual(months("all").map((b) => [b.key, b.total]), [["2026-02", 1], ["2026-03", 2]]);
});

test("smaller projects are added up", () => {
  const session = (id: string, path: string) =>
    [`a:${id}`, { path } as Session] as [string, Session];
  const sessions = new Map([session("1", "E:\\X"), session("2", "e:/x/"), session("3", "E:\\y"), session("4", "E:\\z")]);
  const use = ["1", "2", "3", "4"].map((id, i) => row(`a:${id}`, "2026-03-01", { prompts: 9 - i }));
  assert.deepEqual(
    topProjects(use, sessions, "prompts", 1).map((p) => [p.label, p.value]),
    [["E:\\X", 17], ["2 other projects", 13]],
  );
});

test("models are ordered by output", () => {
  const use = [...rows, row("b:2", "2026-03-01", { model: "n", requests: 1, output: 9 })];
  assert.deepEqual(byModel(use).map((m) => [m.model, m.input, m.output]), [["n", 0, 9], ["m", 10, 5]]);
});

test("the axis ends at a round number above the data", () => {
  assert.deepEqual(axis(0), { top: 4, step: 1 });
  assert.deepEqual(axis(37), { top: 40, step: 10 });
  assert.deepEqual(axis(41), { top: 80, step: 20 });
  assert.deepEqual(axis(93_000), { top: 100_000, step: 25_000 });
});
