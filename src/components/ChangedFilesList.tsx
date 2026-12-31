import type { Item } from "../api";
import { pathKey, shortPath } from "../paths";

interface ChangedFile {
  path: string;
  edits: number;
}

/** The files changed in a conversation, in order of their first change. */
export function changedIn(items: Item[]): ChangedFile[] {
  const files = new Map<string, ChangedFile>();
  for (const item of items) {
    if (item.kind !== "tool") continue;
    for (const path of item.files) {
      const file = files.get(pathKey(path));
      if (file) file.edits++;
      else files.set(pathKey(path), { path, edits: 1 });
    }
  }
  return [...files.values()];
}

interface Props {
  files: ChangedFile[];
  /** The session's folder. */
  folder: string | null;
  /** How many other sessions changed a file; null while unknown. */
  othersFor: (path: string) => number | null;
  onShowEdits: (path: string) => void;
  onShowSessions: (path: string) => void;
  /** Shows which conversation each of its lines came from. */
  onShowHistory: (path: string) => void;
}

export function ChangedFilesList({
  files,
  folder,
  othersFor,
  onShowEdits,
  onShowSessions,
  onShowHistory,
}: Props) {
  if (files.length === 0) return null;
  return (
    <details className="changed-files">
      <summary title="Changes made by shell commands aren't included">
        {files.length} {files.length === 1 ? "file" : "files"} changed
      </summary>
      <ul>
        {files.map(({ path, edits }) => {
          const others = othersFor(path);
          return (
            <li key={path}>
              <span className="row-path" title={path}>
                {shortPath(path, folder)}
              </span>
              <button title="Go to the first edit" onClick={() => onShowEdits(path)}>
                {edits} {edits === 1 ? "edit" : "edits"}
              </button>
              <button title="See where each of its lines came from" onClick={() => onShowHistory(path)}>
                History
              </button>
              {others !== null && others > 0 && (
                <button
                  title="List every session that changed this file"
                  onClick={() => onShowSessions(path)}
                >
                  {others} other {others === 1 ? "session" : "sessions"}
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </details>
  );
}
