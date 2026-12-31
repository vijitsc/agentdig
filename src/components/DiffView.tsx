import type { FileDiff } from "../api";
import { countLines, rowsOf, type Row } from "../diff";
import { shortPath } from "../paths";

const ACTIONS: Record<FileDiff["action"], string> = {
  added: "New file",
  updated: "",
  deleted: "Deleted",
  written: "Whole file written",
};

const MARKS: Record<Row["kind"], string> = { added: "+", removed: "−", same: "", note: "" };

interface Props {
  diff: FileDiff;
  /** The session's folder. */
  folder: string | null;
}

/** One file's changes, with removed lines in red and added ones in green. */
export function DiffView({ diff, folder }: Props) {
  const { added, removed } = countLines(diff);
  const numbered = diff.hunks.some((h) => h.oldStart !== null || h.newStart !== null);
  return (
    <section className="diff">
      <h3>
        <span className="diff-path" title={diff.path}>
          {shortPath(diff.path, folder)}
          {diff.movedTo && ` → ${shortPath(diff.movedTo, folder)}`}
        </span>
        {ACTIONS[diff.action] && <span className="diff-action">{ACTIONS[diff.action]}</span>}
        {added > 0 && <span className="diff-added">+{added}</span>}
        {removed > 0 && <span className="diff-removed">−{removed}</span>}
      </h3>
      {diff.hunks.length > 0 && (
        <div className="diff-lines" tabIndex={0} role="region" aria-label={`Changes to ${diff.path}`}>
          <table>
            {diff.hunks.map((hunk, i) => (
              <tbody key={i}>
                {(i > 0 || hunk.heading) && (
                  <tr className="diff-gap">
                    <td colSpan={numbered ? 4 : 2}>{hunk.heading ?? "⋯"}</td>
                  </tr>
                )}
                {rowsOf(hunk).map((row, j) => (
                  <tr key={j} className={`diff-${row.kind}`}>
                    {numbered && <td className="diff-number">{row.before}</td>}
                    {numbered && <td className="diff-number">{row.after}</td>}
                    <td className="diff-mark">{MARKS[row.kind]}</td>
                    <td className="diff-text">{row.text}</td>
                  </tr>
                ))}
              </tbody>
            ))}
          </table>
        </div>
      )}
    </section>
  );
}
