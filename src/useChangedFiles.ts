import { useEffect, useState } from "react";
import { changedFiles, type ChangedFiles, type SessionList } from "./api";

/** The files each session changed. Loaded after the list, as it means reading every session. */
export function useChangedFiles(sessions: SessionList | null) {
  const [files, setFiles] = useState<ChangedFiles | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!sessions) return;
    let stale = false;
    changedFiles().then(
      (found) => {
        if (stale) return;
        setFiles(found);
        setError(null);
      },
      (e) => {
        if (!stale) setError(String(e));
      },
    );
    return () => {
      stale = true;
    };
  }, [sessions]);

  return { files, error };
}
