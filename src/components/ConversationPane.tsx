import { useEffect, useMemo, useRef, useState } from "react";
import {
  openFolder,
  resumeSession,
  type LabelChange,
  type Labels,
  type Session,
} from "../api";
import { formatTime } from "../formatTime";
import { pathMatches } from "../paths";
import { highlight } from "../terms";
import { actionFor, placeOf } from "../shortcuts";
import { useConversation } from "../useConversation";
import { focusConversation } from "../useShortcuts";
import { AgentView, type AgentRef } from "./AgentView";
import { ChangedFilesList, changedIn } from "./ChangedFilesList";
import { FavouriteButton } from "./FavouriteButton";
import { LabelEditor } from "./LabelEditor";
import { ItemView } from "./ItemView";
import { TitleEditor } from "./TitleEditor";

interface Props {
  session: Session;
  sourceLabel: string;
}

interface ExportProps {
  onExport: () => void;
  onHandOver: () => void;
}

interface LabelProps {
  labels: Labels;
  /** Whether labels could be loaded, and so can be changed. */
  canLabel: boolean;
  allTags: string[];
  onLabel: (change: LabelChange) => void;
}

interface SearchProps {
  /** Indexes of the items found by the current search. */
  matchingItems?: number[];
  terms: string[];
}

interface FileProps {
  /** The current filter on changed files, if any. */
  fileFilter: string;
  /** How many other sessions changed a file; null while unknown. */
  othersFor: (path: string) => number | null;
  onShowSessions: (path: string) => void;
  onShowHistory: (path: string) => void;
}

/** An item to start at, possibly in a subagent's conversation. */
export interface Target {
  agents: AgentRef[];
  item: number;
}

const NO_MATCHES: number[] = [];

export function ConversationPane({
  session,
  sourceLabel,
  matchingItems: foundItems = NO_MATCHES,
  terms,
  labels,
  canLabel,
  allTags,
  onLabel,
  onExport,
  onHandOver,
  fileFilter,
  othersFor,
  onShowSessions,
  onShowHistory,
  target,
}: Props & LabelProps & SearchProps & ExportProps & FileProps & { target: Target | null }) {
  const { data, error } = useConversation(session);
  const [problem, setProblem] = useState<string | null>(null);
  const pane = useRef<HTMLElement>(null);
  const items = useRef<HTMLDivElement>(null);
  const [current, setCurrent] = useState(0);
  // The subagents opened from here, each from the one before.
  const [agents, setAgents] = useState<AgentRef[]>(target?.agents ?? []);
  const startAt = target?.agents.length === 0 ? target.item : null;
  const started = useRef(false);

  const search = terms.join("\n");
  // A file whose edits the user asked for, until they search for something else.
  const [chosen, setChosen] = useState<{ file: string; search: string } | null>(null);
  const chosenFile = chosen?.search === `${search}\n${fileFilter}` ? chosen.file : null;
  const file = chosenFile ?? (foundItems.length === 0 ? fileFilter.trim() : "");

  const changed = useMemo(() => changedIn(data?.items ?? []), [data]);
  const edits = useMemo(
    () =>
      (data?.items ?? []).flatMap((item, i) =>
        file && item.kind === "tool" && item.files.some((f) => pathMatches(f, file)) ? [i] : [],
      ),
    [data, file],
  );
  const matchingItems = file ? edits : foundItems;

  const goTo = (match: number) => {
    setCurrent(match);
    setAgents([]);
    // Once the main conversation is visible.
    requestAnimationFrame(() =>
      items.current
        ?.querySelector(`[data-item="${matchingItems[match]}"]`)
        ?.scrollIntoView({ block: "start" }),
    );
  };

  /** Goes back to the main conversation, or to the first `depth` subagents. */
  const backTo = (depth: number) => {
    setAgents(agents.slice(0, depth));
    focusConversation();
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (document.querySelector("dialog[open]")) return;
      const action = actionFor(e, placeOf(e.target));
      if (action === "nextMatch" && current < matchingItems.length - 1) goTo(current + 1);
      if (action === "previousMatch" && current > 0) goTo(current - 1);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  // Go to the first match when the search changes, but not when the
  // conversation is merely reloaded.
  const loaded = data !== null;
  useEffect(() => {
    if (!loaded) return;
    const isStart = !started.current;
    started.current = true;
    if (isStart && target) {
      items.current?.querySelector(`[data-item="${startAt}"]`)?.scrollIntoView();
    } else if (matchingItems.length > 0) {
      goTo(0);
    }
  }, [loaded, search, file]);

  useEffect(() => {
    if (items.current) return highlight(items.current, terms);
  }, [data, terms]);

  const run = (action: Promise<void>) =>
    action.then(
      () => setProblem(null),
      (e) => setProblem(String(e)),
    );

  const folderMissing = data !== null && !data.folderExists;
  const cannotResume = !session.hasTranscript
    ? "Can't be resumed: only your prompts remain."
    : folderMissing
      ? "Can't be resumed: its folder no longer exists."
      : null;

  return (
    <section
      className="conversation"
      aria-label="Conversation"
      ref={pane}
      onKeyDown={(e) => {
        const isBack = actionFor(e.nativeEvent, placeOf(e.target)) === "back";
        if (isBack && agents.length > 0) {
          // Otherwise it goes back to the list.
          e.stopPropagation();
          backTo(agents.length - 1);
        }
      }}
    >
      <div className="conversation-head">
        <div className="title">
          {canLabel ? (
            <>
              <FavouriteButton
                favourite={labels.favourite}
                onChange={(favourite) => onLabel({ favourite })}
              />
              <TitleEditor
                title={labels.title ?? session.title}
                original={session.title}
                onRename={(title) => onLabel({ title })}
              />
            </>
          ) : (
            <h1>{session.title}</h1>
          )}
        </div>
        {labels.title && <p>Original title: {session.title}</p>}
        <p>
          {session.path ?? "Unknown path"} ·{" "}
          {session.branches.length > 0 && `${session.branches.join(", ")} · `}
          {formatTime(session.lastActivity)}
        </p>
        <div className="actions">
          <button
            className="primary"
            disabled={!data || cannotResume !== null}
            onClick={() => run(resumeSession(session))}
          >
            {session.archived ? "Restore and resume" : "Resume"} in {sourceLabel}
          </button>
          <button
            disabled={!data?.folderExists}
            title="Continue this work in a new session of either tool"
            onClick={onHandOver}
          >
            Hand over
          </button>
          <button
            disabled={!data?.folderExists}
            onClick={() => run(openFolder(session))}
          >
            Open folder
          </button>
          {session.path && <CopyButton label="Copy path" text={session.path} />}
          <CopyButton label="Copy ID" text={session.id} />
          <button onClick={onExport}>Export</button>
          <span className="navigate">
            {matchingItems.length > 0 && (
              <>
                <button
                  disabled={current === 0}
                  onClick={() => goTo(current - 1)}
                >
                  Previous
                </button>
                <span className="count">
                  {Math.min(current + 1, matchingItems.length)} of {matchingItems.length}
                </span>
                <button
                  disabled={current >= matchingItems.length - 1}
                  onClick={() => goTo(current + 1)}
                >
                  {file ? "Next edit" : "Next match"}
                </button>
              </>
            )}
            <button
              onClick={() => {
                const shown = pane.current?.querySelector(".items:not([hidden])");
                shown?.scrollTo({ top: shown.scrollHeight });
              }}
            >
              Jump to end
            </button>
          </span>
        </div>
        <ChangedFilesList
          files={changed}
          folder={session.path}
          othersFor={othersFor}
          onShowEdits={(path) => {
            setChosen({ file: path, search: `${search}\n${fileFilter}` });
            if (path === file) goTo(0);
          }}
          onShowSessions={onShowSessions}
          onShowHistory={onShowHistory}
        />
        {canLabel && <LabelEditor labels={labels} allTags={allTags} onChange={onLabel} />}
        {(problem ?? cannotResume) && (
          <p className="problem" role="status">
            {problem ?? cannotResume}
          </p>
        )}
      </div>

      {agents.length > 0 && (
        <nav className="agent-path" aria-label="Subagent">
          <button autoFocus onClick={() => backTo(agents.length - 1)}>
            ← Back
          </button>
          <button onClick={() => backTo(0)}>Main conversation</button>
          {agents.map((agent, i) => (
            <span key={i}>
              ›
              <button
                aria-current={i === agents.length - 1 || undefined}
                onClick={() => backTo(i + 1)}
              >
                {agent.name}
              </button>
            </span>
          ))}
        </nav>
      )}

      {/* Hidden rather than removed, so that going back keeps the place. */}
      <div className="items" ref={items} tabIndex={0} hidden={agents.length > 0}>
        {error && <p className="item-notice">{error}</p>}
        {!data && !error && <p className="item-notice">Reading conversation…</p>}
        {data && !session.hasTranscript && (
          <p className="item-notice">
            The full conversation is no longer on disk. These are the prompts you typed.
          </p>
        )}
        {data?.items.map((item, i) => (
          // Items are only ever appended, so the index identifies them.
          <div key={i} data-item={i} data-current={(file ? matchingItems[current] === i : startAt === i) || undefined}>
            <ItemView
              item={item}
              session={session}
              agent={null}
              asker="You"
              answerer={sourceLabel}
              onOpenAgent={(agent) => setAgents([agent])}
            />
          </div>
        ))}
      </div>
      {agents.map((agent, i) => (
        <AgentView
          key={agents.slice(0, i + 1).map((a) => a.id).join("/")}
          session={session}
          agent={agent}
          asker={i === 0 ? sourceLabel : agents[i - 1].name}
          hidden={i < agents.length - 1}
          startAt={agent === target?.agents.at(-1) ? target?.item : undefined}
          onOpenAgent={(next) => setAgents([...agents.slice(0, i + 1), next])}
        />
      ))}
    </section>
  );
}

function CopyButton({ label, text }: { label: string; text: string }) {
  const [result, setResult] = useState<string | null>(null);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setResult("Copied");
    } catch {
      setResult("Couldn't copy");
    }
    setTimeout(() => setResult(null), 1500);
  };

  return <button onClick={copy}>{result ?? label}</button>;
}
