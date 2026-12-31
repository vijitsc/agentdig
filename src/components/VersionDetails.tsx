import { useEffect, useState } from "react";
import { readFileVersion, saveFileVersion, showExport, type FoundVersion, type Version } from "../api";
import { formatTime } from "../formatTime";
import { splitPath } from "../paths";
import { DiffView } from "./DiffView";

interface Props {
  /** The file's current path. */
  path: string;
  version: Version;
  title: string;
}

/** An earlier version of a file, which can be saved as a separate copy. */
export function VersionDetails({ path, version, title }: Props) {
  const [found, setFound] = useState<FoundVersion | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [whole, setWhole] = useState(false);

  useEffect(() => {
    let stale = false;
    readFileVersion(path, version.id).then(
      (v) => !stale && setFound(v),
      (e) => !stale && setError(String(e)),
    );
    return () => {
      stale = true;
    };
    // A version in the past doesn't change.
  }, []);

  const save = () =>
    saveFileVersion(path, version.id).then(
      (file) => {
        setError(null);
        if (file !== null) setSaved(file);
      },
      (e) => setError(String(e)),
    );

  const changes = found?.changes ?? null;
  const showWhole = whole || (found !== null && changes === null);
  return (
    <aside className="edit-details" aria-label="Earlier version">
      <h2>{title}</h2>
      <p className="edit-meta">
        <time>{formatTime(version.time)}</time>
        <span>{version.lineCount.toLocaleString()} lines</span>
      </p>
      <p className="hint">
        {version.exact
          ? "Exact: this is what the file contained."
          : "Rebuilt by repeating or undoing recorded edits. Changes made by hand or by shell commands around that time may be missing, or already included."}
      </p>
      <div className="actions">
        <button className="primary" disabled={!found} onClick={() => void save()}>
          Save a copy…
        </button>
        {changes && (
          <>
            <button aria-pressed={!showWhole} onClick={() => setWhole(false)}>
              Changes since
            </button>
            <button aria-pressed={showWhole} onClick={() => setWhole(true)}>
              Whole file
            </button>
          </>
        )}
      </div>
      {saved && (
        <p role="status">
          Saved to {saved}.{" "}
          <button className="link" onClick={() => showExport().catch((e) => setError(String(e)))}>
            Show in folder
          </button>
        </p>
      )}
      {error && <p role="alert">{error}</p>}
      {!found && !error && <p>Loading…</p>}
      {found && showWhole && <pre className="version-text">{found.text}</pre>}
      {changes && !showWhole && (
        <>
          <p className="hint">Red lines were in this version. Green ones are in the file now.</p>
          <DiffView diff={changes} folder={splitPath(path)[0]} />
        </>
      )}
      {found?.isCut && <p>The rest is too long to show. The saved copy has all of it.</p>}
    </aside>
  );
}
