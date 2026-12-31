import type { Labels, Match, Session } from "../api";
import { formatTime } from "../formatTime";
import { shortPath } from "../paths";
import { termPattern } from "../terms";
import { FavouriteButton } from "./FavouriteButton";

interface Props {
  session: Session;
  labels: Labels;
  sourceLabel: string;
  /** Show when the session started instead of when it was last active. */
  showStarted: boolean;
  selected: boolean;
  onSelect: (byKeyboard: boolean) => void;
  onFavourite: (favourite: boolean) => void;
  /** Set while searching. */
  match?: Match;
  terms: string[];
  /** Files that match the filter; empty without one. */
  files: string[];
}

export function SessionRow({
  session,
  labels,
  sourceLabel,
  showStarted,
  selected,
  onSelect,
  onFavourite,
  match,
  terms,
  files,
}: Props) {
  const time = showStarted ? session.started : session.lastActivity;
  const title = labels.title ?? session.title;
  return (
    <li>
      <button className="row" aria-current={selected} onClick={(e) => onSelect(e.detail === 0)}>
        <span className="row-title" title={title}>
          {title}
        </span>
        <span className="row-path" title={session.path ?? undefined}>
          {session.path ?? "Unknown path"}
        </span>
        {match?.snippet && (
          <span className="row-snippet">
            <Marked text={match.snippet} terms={terms} />
          </span>
        )}
        {files.length > 0 && (
          <span className="row-files" title={files.join("\n")}>
            Changed {shortPath(files[0], session.path)}
            {files.length > 1 && ` and ${files.length - 1} more`}
          </span>
        )}
        <span className="row-meta">
          <span className={`source source-${session.source}`}>{sourceLabel}</span>
          {!session.hasTranscript && (
            <span
              className="row-note"
              title="The full conversation is no longer on disk. Only your prompts remain."
            >
              Prompts only
            </span>
          )}
          {session.archived && (
            <span
              className="row-note"
              title={`${sourceLabel} deleted the original. This is AgentDig's copy.`}
            >
              Archived
            </span>
          )}
          {labels.note && (
            <span className="row-note" title={labels.note}>
              Note
            </span>
          )}
          {labels.tags.map((tag) => (
            <span key={tag} className="tag">
              {tag}
            </span>
          ))}
          {match && match.items.length > 0 && (
            <span className="row-note">
              {match.items.length} {match.items.length === 1 ? "match" : "matches"}
            </span>
          )}
          <time dateTime={new Date(time).toISOString()}>
            {showStarted && "Started "}
            {formatTime(time)}
          </time>
        </span>
      </button>
      <FavouriteButton favourite={labels.favourite} onChange={onFavourite} />
    </li>
  );
}

function Marked({ text, terms }: { text: string; terms: string[] }) {
  // Splitting on a pattern with one group puts the matches at odd positions.
  return text
    .split(termPattern(terms))
    .map((part, i) => (i % 2 === 1 ? <mark key={i}>{part}</mark> : part));
}
