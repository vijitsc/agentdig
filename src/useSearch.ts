import { useEffect, useState } from "react";
import { searchSessions, type AllLabels, type SearchResults, type SessionList } from "./api";

const TYPING_PAUSE_MS = 150;

/**
 * Searches as the user types, and again when the sessions or labels change.
 * Until new results arrive, the previous ones stay. `results` is null without
 * a query.
 */
export function useSearch(
  query: string,
  sessions: SessionList | null,
  labels: AllLabels | null,
) {
  const [results, setResults] = useState<SearchResults | null>(null);
  const [error, setError] = useState<string | null>(null);
  const text = query.trim();

  useEffect(() => {
    if (!text) {
      setResults(null);
      setError(null);
      return;
    }
    let stale = false;
    const timer = setTimeout(async () => {
      try {
        const found = await searchSessions(text);
        if (stale) return;
        setResults(found);
        setError(null);
      } catch (e) {
        if (!stale) setError(String(e));
      }
    }, TYPING_PAUSE_MS);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [text, sessions, labels]);

  return { results, error };
}
