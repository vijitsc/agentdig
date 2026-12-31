import type { FileDiff } from "./api";

export interface Row {
  kind: "added" | "removed" | "same" | "note";
  text: string;
  /** Line numbers before and after the edit; null where there is none or it isn't known. */
  before: number | null;
  after: number | null;
}

export function rowsOf(hunk: FileDiff["hunks"][number]): Row[] {
  let before = hunk.oldStart;
  let after = hunk.newStart;
  return hunk.lines.map((line) => {
    const text = line.slice(1);
    switch (line[0]) {
      case "+":
        return { kind: "added", text, before: null, after: after === null ? null : after++ };
      case "-":
        return { kind: "removed", text, before: before === null ? null : before++, after: null };
      case "\\":
        return { kind: "note", text: text.trim(), before: null, after: null };
      default:
        return {
          kind: "same",
          text,
          before: before === null ? null : before++,
          after: after === null ? null : after++,
        };
    }
  });
}

export function countLines(diff: FileDiff): { added: number; removed: number } {
  const lines = diff.hunks.flatMap((h) => h.lines);
  return {
    added: lines.filter((l) => l.startsWith("+")).length,
    removed: lines.filter((l) => l.startsWith("-")).length,
  };
}
