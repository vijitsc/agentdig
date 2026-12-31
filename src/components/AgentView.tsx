import { useEffect, useRef, useState } from "react";
import { readAgent, type Item } from "../api";
import { ItemView, type ItemContext } from "./ItemView";

export interface AgentRef {
  id: string;
  /** What it was asked to do, in a few words. */
  name: string;
}

interface Props extends Pick<ItemContext, "session" | "asker" | "onOpenAgent"> {
  agent: AgentRef;
  hidden: boolean;
  /** Index of the item to start at. */
  startAt?: number;
}

/** The conversation of a subagent. */
export function AgentView({ session, agent, asker, hidden, startAt, onOpenAgent }: Props) {
  const [items, setItems] = useState<Item[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let stale = false;
    readAgent(session, agent.id).then(
      (loaded) => {
        if (stale) return;
        setItems(loaded);
        setError(null);
      },
      (e) => {
        if (!stale) setError(String(e));
      },
    );
    return () => {
      stale = true;
    };
    // Reloads when the session continues.
  }, [session.source, session.id, session.lastActivity, agent.id]);

  const list = useRef<HTMLDivElement>(null);
  const loaded = items !== null;
  useEffect(() => {
    if (loaded && startAt !== undefined) list.current?.querySelector("[data-current]")?.scrollIntoView();
  }, [loaded]);

  return (
    <div className="items" ref={list} tabIndex={0} hidden={hidden}>
      {error && <p className="item-notice">{error}</p>}
      {!items && !error && <p className="item-notice">Reading conversation…</p>}
      {items?.length === 0 && <p className="item-notice">Nothing was said yet.</p>}
      {items?.map((item, i) => (
        <div key={i} data-current={i === startAt || undefined}>
          <ItemView
            item={item}
            session={session}
            agent={agent.id}
            asker={asker}
            answerer="Subagent"
            onOpenAgent={onOpenAgent}
          />
        </div>
      ))}
    </div>
  );
}
