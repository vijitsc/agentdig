import type { Item, Session } from "../api";
import { formatTime } from "../formatTime";
import type { AgentRef } from "./AgentView";
import { Markdown } from "./Markdown";
import { ToolCall } from "./ToolCall";

export interface ItemContext {
  session: Session;
  /** The subagent whose conversation this is; null in the main one. */
  agent: string | null;
  asker: string;
  answerer: string;
  onOpenAgent: (agent: AgentRef) => void;
}

/** One message, tool call or notice in a conversation. */
export function ItemView({
  item,
  session,
  agent,
  asker,
  answerer,
  onOpenAgent,
}: ItemContext & { item: Item }) {
  switch (item.kind) {
    case "tool": {
      const { agent: started, summary, name } = item;
      return (
        <>
          <ToolCall session={session} agent={agent} call={item} />
          {started !== null && (
            <button
              className="open-agent"
              onClick={() => onOpenAgent({ id: started, name: summary || name })}
            >
              Open subagent conversation
            </button>
          )}
        </>
      );
    }
    case "notice":
      return <p className="item-notice">{item.text}</p>;
    default:
      return (
        <article className={`message message-${item.kind}`}>
          <h2>
            {item.kind === "user" ? asker : answerer}
            {item.time !== null && <time>{formatTime(item.time)}</time>}
          </h2>
          {item.kind === "user" ? (
            <div className="message-text">{item.text.replace(/\n(\s*\n){2,}/g, "\n\n")}</div>
          ) : (
            <Markdown text={item.text} />
          )}
        </article>
      );
  }
}
