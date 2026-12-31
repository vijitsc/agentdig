import { useState } from "react";
import { readToolDetails, type Item, type Session, type ToolDetails } from "../api";
import { DiffView } from "./DiffView";

interface Props {
  session: Session;
  /** The subagent that made the call; null in the main conversation. */
  agent: string | null;
  call: Extract<Item, { kind: "tool" }>;
}

export function ToolCall({ session, agent, call }: Props) {
  const [details, setDetails] = useState<ToolDetails | null>(null);
  const [error, setError] = useState<string | null>(null);

  const line = (
    <>
      {call.name} <code>{call.summary}</code>
    </>
  );
  const { id } = call;
  if (id === null) return <div className="tool tool-line">{line}</div>;

  const load = () =>
    readToolDetails(session, agent, id).then(
      (d) => {
        setDetails(d);
        setError(null);
      },
      (e) => setError(String(e)),
    );

  return (
    <details
      className="tool"
      // Reloads each time it is opened: a running call may have finished since.
      onToggle={(e) => e.currentTarget.open && void load()}
    >
      <summary title={call.summary}>{line}</summary>
      <div className="tool-details">
        {error && <p>{error}</p>}
        {!details && !error && <p>Loading…</p>}
        {details && details.diffs.length > 0 && (
          <>
            {details.applied !== true && (
              <p className="diff-status">
                {details.applied === false ? "Not applied" : "Not confirmed as applied"}
              </p>
            )}
            {details.diffs.map((diff, i) => (
              <DiffView key={i} diff={diff} folder={session.path} />
            ))}
            {details.diffsCut && <p>The rest is too long to show.</p>}
            <details>
              <summary>Original input</summary>
              <Input fields={details.input} />
            </details>
          </>
        )}
        {details?.diffs.length === 0 && <Input fields={details.input} />}
        {details && (
          <section>
            <h3>Result</h3>
            {details.output ? (
              <pre>{details.output}</pre>
            ) : (
              <p>{details.output === null ? "No result was recorded." : "Empty"}</p>
            )}
          </section>
        )}
      </div>
    </details>
  );
}

function Input({ fields }: { fields: ToolDetails["input"] }) {
  return fields.map((field) => (
    <section key={field.name}>
      <h3>{field.name}</h3>
      <pre>{field.value}</pre>
    </section>
  ));
}
