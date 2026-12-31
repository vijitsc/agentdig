import { useState, type ReactNode } from "react";
import type { Session } from "../api";
import type { Group } from "../grouping";

interface Props {
  groups: Group[];
  renderRow: (session: Session) => ReactNode;
}

export function SessionGroups({ groups, renderRow }: Props) {
  const [closed, setClosed] = useState<ReadonlySet<string>>(new Set());
  const allClosed = groups.every((g) => closed.has(g.key));

  const toggle = (key: string) => {
    const next = new Set(closed);
    if (!next.delete(key)) next.add(key);
    setClosed(next);
  };

  return (
    <>
      <button
        className="groups-toggle"
        onClick={() => setClosed(new Set(allClosed ? [] : groups.map((g) => g.key)))}
      >
        {allClosed ? "Expand all" : "Collapse all"}
      </button>
      {groups.map(({ key, label, detail, sessions }) => {
        const open = !closed.has(key);
        return (
          <section key={key} className="group">
            <h2>
              <button aria-expanded={open} onClick={() => toggle(key)}>
                <span className="group-label">
                  {label}
                  {detail && (
                    <span className="row-path" title={detail}>
                      {detail}
                    </span>
                  )}
                </span>
                <span className="count">{sessions.length}</span>
              </button>
            </h2>
            {open && <ul className="list">{sessions.map(renderRow)}</ul>}
          </section>
        );
      })}
    </>
  );
}
