import { useCallback, useEffect, useRef, useState } from "react";
import {
  NO_LABELS,
  readLabels,
  updateLabels,
  type AllLabels,
  type LabelChange,
  type Session,
} from "./api";
import { keyOf } from "./keyOf";

/** The user's favourites, titles, tags and notes. `labels` is null until loaded. */
export function useLabels() {
  const [labels, setLabels] = useState<AllLabels | null>(null);
  const [error, setError] = useState<string | null>(null);
  // One at a time, so that an older answer can't arrive after a newer one.
  const queue = useRef<Promise<void>>(Promise.resolve());

  useEffect(() => {
    queue.current = queue.current.then(async () => {
      try {
        setLabels(await readLabels());
      } catch (e) {
        setError(String(e));
      }
    });
  }, []);

  const change = useCallback((session: Session, change: LabelChange) => {
    queue.current = queue.current.then(async () => {
      try {
        const updated = await updateLabels(session, change);
        setLabels((all) => ({ ...all, [keyOf(session)]: updated }));
        setError(null);
      } catch (e) {
        setError(String(e));
      }
    });
  }, []);

  const labelsOf = (session: Session) => labels?.[keyOf(session)] ?? NO_LABELS;

  return { labels, labelsOf, change, error };
}
