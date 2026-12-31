import type { Session, UsageRow } from "./api";
import { pathKey } from "./paths.ts";

export const PERIODS = [
  { id: "7", label: "Last 7 days" },
  { id: "30", label: "Last 30 days" },
  { id: "90", label: "Last 90 days" },
  { id: "year", label: "Last 12 months" },
  { id: "all", label: "All time" },
] as const;

export type Period = (typeof PERIODS)[number]["id"];

export const MEASURES = [
  { id: "prompts", label: "Prompts" },
  { id: "sessions", label: "Sessions" },
  { id: "output", label: "Output tokens" },
  { id: "input", label: "Input tokens" },
] as const;

export type Measure = (typeof MEASURES)[number]["id"];

const allInput = (r: UsageRow) => r.input + r.cacheRead + r.cacheWrite;

export function total(rows: UsageRow[], measure: Measure): number {
  if (measure === "sessions") return new Set(rows.map((r) => r.session)).size;
  const value = measure === "input" ? allInput : (r: UsageRow) => r[measure];
  return rows.reduce((sum, r) => sum + value(r), 0);
}

/** The tool of a row; keys are `tool:session`. */
export const sourceOf = (row: UsageRow) => row.session.slice(0, row.session.indexOf(":"));

const dayKey = (d: Date) =>
  [d.getFullYear(), d.getMonth() + 1, d.getDate()].map((n) => `${n}`.padStart(2, "0")).join("-");

const byMonth = (period: Period) => period === "year" || period === "all";

/** The first day of the period, or "" for all time. */
export function startOf(period: Period, today: Date): string {
  const [y, m, d] = [today.getFullYear(), today.getMonth(), today.getDate()];
  if (period === "all") return "";
  return dayKey(period === "year" ? new Date(y, m - 11, 1) : new Date(y, m, d - Number(period) + 1));
}

export interface Bucket {
  key: string;
  /** Short, for the axis. */
  label: string;
  /** In full. */
  name: string;
  total: number;
  bySource: Record<string, number>;
}

const format = (options: Intl.DateTimeFormatOptions) => {
  const formatter = new Intl.DateTimeFormat(undefined, options);
  return (date: Date) => formatter.format(date);
};
const shortDay = format({ day: "numeric", month: "short" });
const fullDay = format({ weekday: "short", day: "numeric", month: "long", year: "numeric" });
const shortMonth = format({ month: "short", year: "2-digit" });
const fullMonth = format({ month: "long", year: "numeric" });

/** One bucket per day, or per month in long periods, including those without use. */
export function buckets(
  rows: UsageRow[],
  period: Period,
  measure: Measure,
  sources: string[],
  today: Date,
): Bucket[] {
  const monthly = byMonth(period);
  const keyLength = monthly ? 7 : 10;
  const groups = groupBy(rows, (r) => r.day.slice(0, keyLength));

  const first = startOf(period, today) || rows.map((r) => r.day).sort()[0] || dayKey(today);
  const [y, m, d] = first.split("-").map(Number);
  const result: Bucket[] = [];
  for (let i = 0; ; i++) {
    const date = monthly ? new Date(y, m - 1 + i, 1) : new Date(y, m - 1, d + i);
    if (date > today) return result;
    const key = dayKey(date).slice(0, keyLength);
    const found = groups.get(key) ?? [];
    result.push({
      key,
      label: (monthly ? shortMonth : shortDay)(date),
      name: (monthly ? fullMonth : fullDay)(date),
      total: total(found, measure),
      bySource: Object.fromEntries(
        sources.map((s) => [s, total(found.filter((r) => sourceOf(r) === s), measure)]),
      ),
    });
  }
}

export interface Share {
  key: string;
  label: string;
  value: number;
}

/** The projects used most; the rest are added up in a last entry. */
export function topProjects(
  rows: UsageRow[],
  sessions: Map<string, Session>,
  measure: Measure,
  limit: number,
): Share[] {
  const pathOf = (r: UsageRow) => sessions.get(r.session)?.path ?? "Unknown path";
  const all = [...groupBy(rows, (r) => pathKey(pathOf(r)))]
    .map(([key, group]) => ({ key, label: pathOf(group[0]), value: total(group, measure) }))
    .filter((p) => p.value > 0)
    .sort((a, b) => b.value - a.value);
  if (all.length <= limit) return all;
  // Every session is in one project, so these add up for any measure.
  const rest = all.slice(limit).reduce((sum, p) => sum + p.value, 0);
  return [
    ...all.slice(0, limit),
    { key: "other", label: `${all.length - limit} other projects`, value: rest },
  ];
}

export interface ModelUse {
  model: string;
  requests: number;
  input: number;
  cacheRead: number;
  output: number;
}

export function byModel(rows: UsageRow[]): ModelUse[] {
  const requests = rows.filter((r) => r.model !== null);
  return [...groupBy(requests, (r) => r.model ?? "")]
    .map(([model, group]) => ({
      model,
      requests: group.reduce((sum, r) => sum + r.requests, 0),
      input: total(group, "input"),
      cacheRead: group.reduce((sum, r) => sum + r.cacheRead, 0),
      output: total(group, "output"),
    }))
    .sort((a, b) => b.output - a.output);
}

/** Sessions in use whose tokens aren't known. */
export function withoutTokens(rows: UsageRow[]): number {
  const known = new Set(rows.filter((r) => r.model !== null).map((r) => r.session));
  return new Set(rows.map((r) => r.session).filter((s) => !known.has(s))).size;
}

/** A round number to end the axis at, and the size of its steps. */
export function axis(max: number): { top: number; step: number } {
  if (max <= 4) return { top: 4, step: 1 };
  const power = 10 ** Math.floor(Math.log10(max / 4));
  const step = [1, 2, 2.5, 5, 10].map((n) => n * power).find((s) => s * 4 >= max && s % 1 === 0);
  return step ? { top: step * 4, step } : { top: max, step: max };
}

function groupBy<T>(values: T[], keyOf: (value: T) => string): Map<string, T[]> {
  const groups = new Map<string, T[]>();
  for (const value of values) {
    const key = keyOf(value);
    const group = groups.get(key);
    if (group) group.push(value);
    else groups.set(key, [value]);
  }
  return groups;
}
