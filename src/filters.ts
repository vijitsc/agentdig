import type { Session } from "./api";
import { pathMatches } from "./paths.ts";

/** Empty strings filter nothing. */
export interface Filters {
  /** As `yyyy-mm-dd`, inclusive. */
  from: string;
  to: string;
  branch: string;
  /** A changed file: part of its path, or a full path. */
  file: string;
}

export const NO_FILTERS: Filters = { from: "", to: "", branch: "", file: "" };

export const countActive = (filters: Filters) =>
  Object.values(filters).filter((v) => v.trim() !== "").length;

/** `files` are the ones the session changed. */
export function passes(session: Session, filters: Filters, files: string[]): boolean {
  const { from, to, branch, file } = filters;
  return (
    (!from || session.lastActivity >= startOfDay(from)) &&
    (!to || session.started < startOfDay(to, 1)) &&
    (!branch || session.branches.includes(branch)) &&
    (!file.trim() || files.some((f) => pathMatches(f, file)))
  );
}

/** Local midnight, `later` days after the given one. */
function startOfDay(date: string, later = 0): number {
  const [year, month, day] = date.split("-").map(Number);
  return new Date(year, month - 1, day + later).getTime();
}
