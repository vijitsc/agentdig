import { useEffect, useRef, useState } from "react";
import { exportAll, exportSession, showExport, type Exported, type Session } from "../api";
import { useStored } from "../useStored";

interface Props {
  /** The session to export, or null for all of them. */
  session: Session | null;
  title: string;
  total: number;
  onClose: () => void;
}

export function ExportDialog({ session, title, total, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [format, setFormat] = useStored("exportFormat", "html", ["html", "markdown"]);
  const [details, setDetails] = useStored("exportToolDetails", "yes", ["yes", "no"]);
  const [secrets, setSecrets] = useStored("exportSecrets", "hide", ["hide", "keep"]);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<[number, number] | null>(null);
  const [result, setResult] = useState<Exported | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
  }, []);

  const start = async () => {
    setBusy(true);
    setError(null);
    setResult(null);
    const options = { format, toolDetails: details === "yes", hideSecrets: secrets === "hide" };
    try {
      setResult(
        await (session ? exportSession(session, options) : exportAll(options, setProgress)),
      );
    } catch (e) {
      setError(String(e));
    }
    setProgress(null);
    setBusy(false);
  };

  return (
    <dialog
      ref={dialog}
      onClose={onClose}
      onCancel={(e) => busy && e.preventDefault()}
      aria-labelledby="export-title"
    >
      <h2 id="export-title">{session ? "Export conversation" : "Export everything"}</h2>
      <p>
        {session
          ? title
          : `Saves all ${total} sessions to a new folder, with a folder for each project and an index.`}
      </p>
      <fieldset disabled={busy}>
        <label>
          <input
            type="radio"
            name="format"
            checked={format === "html"}
            onChange={() => setFormat("html")}
          />
          HTML, to read in a browser
        </label>
        <label>
          <input
            type="radio"
            name="format"
            checked={format === "markdown"}
            onChange={() => setFormat("markdown")}
          />
          Markdown, for notes and editors
        </label>
        <label className="separate">
          <input
            type="checkbox"
            checked={details === "yes"}
            onChange={(e) => setDetails(e.target.checked ? "yes" : "no")}
          />
          Include what tools were given and returned
        </label>
        <label>
          <input
            type="checkbox"
            checked={secrets === "hide"}
            onChange={(e) => setSecrets(e.target.checked ? "hide" : "keep")}
          />
          Hide likely passwords and keys
        </label>
      </fieldset>
      <p className="hint">
        Exported files aren't encrypted. They can contain code, logs and personal details, and hiding
        passwords can miss some, so check them before sharing.
      </p>
      {progress && (
        <p role="status">
          <progress value={progress[0]} max={progress[1]} /> {progress[0]} of {progress[1]}
        </p>
      )}
      {error && <p role="alert">{error}</p>}
      {result && (
        <div role="status">
          <p>
            Exported {session ? "to" : `${result.sessions} sessions to`} {result.path}
          </p>
          {result.hidden > 0 && (
            <p>
              Hid likely passwords or keys in {result.hidden}{" "}
              {result.hidden === 1 ? "place" : "places"}, marked [hidden].
            </p>
          )}
          {result.problems.length > 0 && (
            <details>
              <summary>Problems ({result.problems.length})</summary>
              <ul>
                {result.problems.map((p, i) => (
                  <li key={i}>{p}</li>
                ))}
              </ul>
            </details>
          )}
        </div>
      )}
      <div className="dialog-actions">
        {result && (
          <button onClick={() => showExport().catch((e) => setError(String(e)))}>
            {session ? "Show file" : "Open folder"}
          </button>
        )}
        <button disabled={busy} onClick={() => dialog.current?.close()}>
          Close
        </button>
        <button className="primary" disabled={busy} onClick={() => void start()}>
          {busy ? "Exporting…" : "Export…"}
        </button>
      </div>
    </dialog>
  );
}
