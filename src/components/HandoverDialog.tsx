import { useEffect, useRef, useState } from "react";
import { handOver, prepareHandover, type Session, type SourceInfo } from "../api";

interface Props {
  session: Session;
  title: string;
  /** The tools that can continue the work. */
  sources: SourceInfo[];
  onClose: () => void;
}

export function HandoverDialog({ session, title, sources, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [target, setTarget] = useState(session.source);
  const [next, setNext] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const { source, id } = session;
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
    prepareHandover({ source, id }).then(setNote, (e) => setError(String(e)));
  }, [source, id]);

  const start = async () => {
    if (note === null) return;
    setBusy(true);
    setError(null);
    try {
      await handOver(session, target, note, next);
      dialog.current?.close();
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };

  return (
    <dialog ref={dialog} className="wide" onClose={onClose} aria-labelledby="handover-title">
      <h2 id="handover-title">Hand over to a new session</h2>
      <p>{title}</p>
      <fieldset disabled={busy}>
        <div className="choices" role="radiogroup" aria-label="Continue in">
          Continue in
          {sources.map((s) => (
            <label key={s.id}>
              <input
                type="radio"
                name="target"
                checked={target === s.id}
                onChange={() => setTarget(s.id)}
              />
              {s.label}
            </label>
          ))}
        </div>
        <label className="stacked">
          What should it do next?
          <textarea
            rows={3}
            placeholder="Leave empty to have it say where things stand and ask you"
            value={next}
            onChange={(e) => setNext(e.target.value)}
          />
        </label>
        <details>
          <summary>Review what it will be told</summary>
          <textarea
            className="handover-note"
            aria-label="Handover note"
            rows={14}
            spellCheck={false}
            value={note ?? "Preparing…"}
            readOnly={note === null}
            onChange={(e) => setNote(e.target.value)}
          />
        </details>
      </fieldset>
      <p className="hint">
        This opens a terminal in the session's folder. The new session can read this note and the
        text of the old conversation, so what it reads goes to the provider of the tool you choose.
        Likely
        passwords and keys are marked [hidden], but some can be missed. The old session stays as it is.
      </p>
      {error && <p role="alert">{error}</p>}
      <div className="dialog-actions">
        <button disabled={busy} onClick={() => dialog.current?.close()}>
          Cancel
        </button>
        <button className="primary" disabled={busy || note === null} onClick={() => void start()}>
          Start session
        </button>
      </div>
    </dialog>
  );
}
