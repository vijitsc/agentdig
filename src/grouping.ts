import type { Session } from "./api";
import { pathKey } from "./paths.ts";

export const GROUPINGS = [
  { id: "none", label: "None" },
  { id: "project", label: "Project" },
  { id: "tag", label: "Tag" },
  { id: "started", label: "Date started" },
  { id: "lastActivity", label: "Last active" },
] as const;

export type Grouping = (typeof GROUPINGS)[number]["id"];

export interface Group {
  key: string;
  label: string;
  /** Shown under the label. */
  detail?: string;
  sessions: Session[];
}

type GroupInfo = Omit<Group, "sessions">;

/** Groups by the folder sessions were started in. */
export function groupByProject(sessions: Session[]): Group[] {
  return collect(sessions, (s) => [projectOf(s.path)]);
}

/**
 * Like `groupByProject`, but a folder inside another project's folder counts
 * as part of that project. `all` is every session, so that groups don't change
 * while filtering.
 */
export function groupByParentProject(sessions: Session[], all: Session[]): Group[] {
  const projects = new Map(all.map((s) => projectOf(s.path)).map((p) => [p.key, p]));
  const outermost = (project: GroupInfo) => {
    let found = project;
    for (let key = parentOf(project.key); key; key = parentOf(key)) {
      const parent = projects.get(key);
      if (parent && !holdsUnrelatedProjects(key)) found = parent;
    }
    return found;
  };
  return collect(sessions, (s) => [outermost(projectOf(s.path))]);
}

/** A session is in the group of each of its tags. Untagged sessions come last. */
export function groupByTag(sessions: Session[], tagsOf: (session: Session) => string[]): Group[] {
  const tagged = sessions.filter((s) => tagsOf(s).length > 0);
  const untagged = sessions.filter((s) => tagsOf(s).length === 0);
  const groups = collect(tagged, (s) => tagsOf(s).map((t) => ({ key: `tag:${t}`, label: t })));
  if (untagged.length > 0) groups.push({ key: "", label: "No tags", sessions: untagged });
  return groups;
}

export function groupByDate(
  sessions: Session[],
  field: "started" | "lastActivity",
  now = new Date(),
): Group[] {
  const sorted = [...sessions].sort((a, b) => b[field] - a[field]);
  return collect(sorted, (s) => [periodOf(new Date(s[field]), now)]);
}

/** Keeps the order of sessions; groups are in order of their first session. */
function collect(sessions: Session[], groupsOf: (session: Session) => GroupInfo[]): Group[] {
  const groups = new Map<string, Group>();
  for (const session of sessions) {
    for (const group of groupsOf(session)) {
      const existing = groups.get(group.key);
      if (existing) existing.sessions.push(session);
      else groups.set(group.key, { ...group, sessions: [session] });
    }
  }
  return [...groups.values()];
}

function projectOf(path: string | null): GroupInfo {
  if (!path) return { key: "", label: "Unknown path" };
  const trimmed = path.replace(/[\\/]+$/, "") || path;
  return {
    key: pathKey(path),
    label: trimmed.split(/[\\/]/).pop() || trimmed,
    detail: path,
  };
}

/** The key of the folder that contains a project's folder; empty if none. */
const parentOf = (key: string) => key.replace(/(^|[\\/])[^\\/]*$/, "");

/** Drives and home folders contain projects without being one. */
const holdsUnrelatedProjects = (key: string) =>
  /^([a-z]:(\\users(\\[^\\]+)?)?|\/(home|Users)(\/[^/]+)?|\/root)$/.test(key);

const month = new Intl.DateTimeFormat(undefined, { month: "long", year: "numeric" });

function periodOf(date: Date, now: Date): GroupInfo {
  const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  // Rounded because days can be 23 or 25 hours long.
  const daysAgo = Math.round((midnight(now) - midnight(date)) / 86_400_000);
  const label =
    daysAgo <= 0
      ? "Today"
      : daysAgo === 1
        ? "Yesterday"
        : daysAgo <= 7
          ? "Previous 7 days"
          : month.format(date);
  return { key: label, label };
}
