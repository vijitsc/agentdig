import { useEffect, useState } from "react";
import { archiveStatus, setDailyArchive } from "../api";

/** Asks once whether to set up the daily task. */
export function DailyArchivePrompt() {
  const [ask, setAsk] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    // The archive panel reports it if the status can't be read.
    archiveStatus().then(
      (status) => setAsk(!status.dailyDecided),
      () => {},
    );
  }, []);

  const answer = async (enabled: boolean) => {
    setSaving(true);
    try {
      await setDailyArchive(enabled);
      setAsk(false);
    } catch (e) {
      setError(String(e));
    }
    setSaving(false);
  };

  if (!ask) return null;
  return (
    <div className="notice prompt" role="region" aria-label="Daily archive">
      <p>
        Claude Code deletes old conversations, after 30 days by default. AgentDig copies them to its
        own folder on this computer whenever it is open. Should it also do that once a day in the
        background?
      </p>
      <button className="primary" disabled={saving} onClick={() => void answer(true)}>
        Yes, once a day
      </button>
      <button disabled={saving} onClick={() => void answer(false)}>
        Only while open
      </button>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
