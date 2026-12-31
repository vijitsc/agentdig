import { useCallback, useEffect, useRef, useState } from "react";
import { listSessions, updateArchive, type SessionList } from "./api";

/**
 * Loads sessions on start and again whenever the window regains focus,
 * then brings the archive up to date.
 */
export function useSessions() {
  const [data, setData] = useState<SessionList | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [archiveProblems, setArchiveProblems] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const busy = useRef(false);

  const refresh = useCallback(async () => {
    if (busy.current) return;
    busy.current = true;
    setLoading(true);
    try {
      setData(await listSessions());
      setError(null);
    } catch (e) {
      setError(String(e));
    }
    setLoading(false);
    try {
      setArchiveProblems(await updateArchive());
    } catch (e) {
      setArchiveProblems([String(e)]);
    }
    busy.current = false;
  }, []);

  useEffect(() => {
    void refresh();
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, [refresh]);

  return { data, error, archiveProblems, loading, refresh };
}
