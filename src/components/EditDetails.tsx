import { useEffect, useState } from "react";
import { readToolDetails, type Session, type StoryEdit, type ToolDetails } from "../api";
import { formatTime } from "../formatTime";
import { pathKey } from "../paths";
import { DiffView } from "./DiffView";
import { Markdown } from "./Markdown";

interface Props {
  edit: StoryEdit;
  /** The file's current path. */
  path: string;
  session?: Session;
  title: string;
  toolLabel: string;
  /** Whether some lines were matched to this edit by a guess. */
  likely: boolean;
  onOpen: () => void;
}

/** Why an edit was made: what was asked, what the agent said, and what it changed. */
export function EditDetails({ edit, path, session, title, toolLabel, likely, onOpen }: Props) {
  const [details, setDetails] = useState<ToolDetails | null>(null);
  const [error, setError] = useState<string | null>(null);
  const agent = edit.agents.at(-1);

  useEffect(() => {
    let stale = false;
    readToolDetails({ source: edit.source, id: edit.session }, agent?.id ?? null, edit.callId).then(
      (d) => !stale && setDetails(d),
      (e) => !stale && setError(String(e)),
    );
    return () => {
      stale = true;
    };
    // An edit in the past doesn't change.
  }, []);

  const names = [path, edit.otherPath ?? path].map(pathKey);
  const diffs = details?.diffs.filter(
    (d) => names.includes(pathKey(d.path)) || (d.movedTo && names.includes(pathKey(d.movedTo))),
  );

  return (
    <aside className="edit-details" aria-label="Where this came from">
      <h2>{title}</h2>
      <p className="edit-meta">
        <span className={`source source-${edit.source}`}>{toolLabel}</span>
        <time>{formatTime(edit.time)}</time>
        {agent && <span>By a subagent: {agent.name}</span>}
      </p>
      <button className="primary" disabled={!session} onClick={onOpen}>
        Open conversation here
      </button>
      {likely && (
        <p className="hint">
          Lines marked ≈ probably came from this edit. The lines around them have changed since, or the
          same lines are in the file more than once.
        </p>
      )}
      {edit.earlierRequest && <Said by="You asked earlier" text={edit.earlierRequest} />}
      {edit.request && <Said by={edit.earlierRequest ? "Then you said" : "You asked"} text={edit.request} />}
      {edit.reason && (
        <>
          <h3>{agent ? "The subagent" : toolLabel} said</h3>
          <Markdown text={edit.reason} />
        </>
      )}
      <h3>What changed</h3>
      {error && <p>{error}</p>}
      {!details && !error && <p>Loading…</p>}
      {diffs?.map((diff, i) => <DiffView key={i} diff={diff} folder={session?.path ?? null} />)}
      {diffs?.length === 0 && <p>The change itself wasn't recorded in a form that can be shown.</p>}
      {details?.diffsCut && <p>The rest is too long to show.</p>}
    </aside>
  );
}

function Said({ by, text }: { by: string; text: string }) {
  return (
    <>
      <h3>{by}</h3>
      <p className="edit-said">{text}</p>
    </>
  );
}
