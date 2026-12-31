import { useCallback, useEffect, useRef, useState } from "react";
import {
  archiveStatus,
  openArchiveFolder,
  setDailyArchive,
  type ArchiveStatus,
} from "../api";
import { formatTime } from "../formatTime";

export function ArchiveDialog({ onClose }: { onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [status, setStatus] = useState<ArchiveStatus | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(
    () => archiveStatus().then(setStatus, (e) => setError(String(e))),
    [],
  );

  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
    void load();
  }, [load]);

  const setDaily = async (enabled: boolean) => {
    setSaving(true);
    setError(null);
    try {
      await setDailyArchive(enabled);
    } catch (e) {
      setError(String(e));
    }
    await load();
    setSaving(false);
  };

  const problems = status?.lastRun?.problems.length ?? 0;

  return (
    <dialog ref={dialog} onClose={onClose} aria-labelledby="archive-title">
      <h2 id="archive-title">Archive</h2>
      <p>
        Claude Code deletes old conversations. AgentDig keeps a copy, so you can still read and
        restore them.
      </p>
      <dl>
        <dt>Last updated</dt>
        <dd>
          {!status ? "…" : status.lastRun ? formatTime(status.lastRun.time) : "Not yet"}
          {problems > 0 && ` (${problems} ${problems === 1 ? "problem" : "problems"})`}
        </dd>
        <dt>Size</dt>
        <dd>{status ? `${(status.bytes / 1e6).toFixed(1)} MB` : "…"}</dd>
        <dt>Folder</dt>
        <dd>{status?.folder ?? "…"}</dd>
      </dl>
      <label>
        <input
          type="checkbox"
          checked={status?.daily ?? false}
          disabled={!status || saving}
          onChange={(e) => void setDaily(e.target.checked)}
        />
        Also update once a day while AgentDig is closed
      </label>
      {error && <p role="alert">{error}</p>}
      <div className="dialog-actions">
        <button
          disabled={!status?.lastRun}
          onClick={() => openArchiveFolder().catch((e) => setError(String(e)))}
        >
          Open folder
        </button>
        <button onClick={() => dialog.current?.close()}>Close</button>
      </div>
    </dialog>
  );
}
