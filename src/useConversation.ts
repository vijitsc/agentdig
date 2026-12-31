import { useEffect, useState } from "react";
import { readConversation, type Conversation, type Session } from "./api";

/** Loads a session's conversation, and reloads it when the session continues. */
export function useConversation({ source, id, lastActivity }: Session) {
  const [data, setData] = useState<Conversation | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let stale = false;
    readConversation({ source, id }).then(
      (conversation) => {
        if (stale) return;
        setData(conversation);
        setError(null);
      },
      (e) => {
        if (!stale) setError(String(e));
      },
    );
    return () => {
      stale = true;
    };
  }, [source, id, lastActivity]);

  return { data, error };
}
