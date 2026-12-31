import { useEffect, useState } from "react";
import {
  editedFiles,
  readFileStory,
  type EditedFile,
  type FileStory,
  type Session,
  type SessionList,
  type StoryEdit,
  type Version,
} from "../api";
import { formatTime } from "../formatTime";
import { keyOf } from "../keyOf";
import { pathKey, pathMatches, splitPath } from "../paths";
import { ExplorerMenuSetting } from "./ExplorerMenuSetting";
import { EditDetails } from "./EditDetails";
import { FileLines } from "./FileLines";
import { VersionDetails } from "./VersionDetails";

/** What is open on this page. Kept by the app, so that it is still there on return. */
export interface FileChoice {
  path: string | null;
  /** The chosen edit, as `StoryEdit.id`. */
  edit: string | null;
}

interface Props {
  data: SessionList | null;
  toolLabels: Record<string, string>;
  titleOf: (session: Session) => string;
  choice: FileChoice;
  onChoose: (choice: FileChoice) => void;
  /** Opens the conversation at an edit. */
  onOpenEdit: (edit: StoryEdit) => void;
  onClose: () => void;
}

/** Every file edited in a session, and which conversation each line came from. */
export function FilesView(props: Props) {
  const { data, choice, onChoose, onClose } = props;
  const [files, setFiles] = useState<EditedFile[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [menuError, setMenuError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [showGone, setShowGone] = useState(false);

  useEffect(() => {
    if (!data) return;
    let stale = false;
    editedFiles().then(
      (found) => {
        if (stale) return;
        setFiles(found);
        setError(null);
      },
      (e) => {
        if (!stale) setError(String(e));
      },
    );
    return () => {
      stale = true;
    };
  }, [data]);

  const matching = (files ?? []).filter((f) => pathMatches(f.path, query));
  const gone = matching.filter((f) => !f.exists).length;
  const shown = showGone ? matching : matching.filter((f) => f.exists);
  const chosen = choice.path === null ? null : pathKey(choice.path);

  return (
    <div className="files-page">
      <header>
        <button onClick={onClose}>← Sessions</button>
        <input
          type="search"
          placeholder="Find a file by name or path"
          aria-label="Find a file by name or path"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <label className="checkbox">
          <input
            type="checkbox"
            checked={showGone}
            onChange={(e) => setShowGone(e.target.checked)}
          />
          Include files that are gone{files && ` (${gone})`}
        </label>
        <ExplorerMenuSetting onError={setMenuError} />
      </header>
      {menuError && <p className="notice" role="alert">{menuError}</p>}
      <main>
        <nav aria-label="Edited files">
          {error && <p className="notice" role="alert">Could not find edited files: {error}</p>}
          {!files && !error && <p className="empty">Reading sessions…</p>}
          {files && shown.length === 0 && <p className="empty">No edited files match.</p>}
          <ul className="list">
            {shown.map((f) => {
              const [folder, name] = splitPath(f.path);
              return (
                <li key={f.path}>
                  <button
                    className="row"
                    aria-current={pathKey(f.path) === chosen}
                    onClick={() => onChoose({ path: f.path, edit: null })}
                  >
                    <span className="row-title" title={name}>
                      {name}
                    </span>
                    <span className="row-path" title={f.path}>
                      {folder}
                    </span>
                    <span className="row-meta">
                      <span>{count(f.edits, "edit")}</span>
                      {f.sessions > 1 && <span>{count(f.sessions, "session")}</span>}
                      {!f.exists && <span className="row-note">Gone</span>}
                      <time>{formatTime(f.lastEdited)}</time>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </nav>
        {choice.path === null ? (
          <p className="empty story">
            Choose a file to see which conversation each of its lines came from.
          </p>
        ) : (
          <Story key={chosen} {...props} path={choice.path} />
        )}
      </main>
    </div>
  );
}

const count = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;

function Story({ data, toolLabels, titleOf, path, choice, onChoose, onOpenEdit }: Props & { path: string }) {
  const [story, setStory] = useState<FileStory | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<"lines" | "edits" | "versions">("lines");
  const [versionId, setVersionId] = useState<string | null>(null);

  useEffect(() => {
    let stale = false;
    readFileStory(path).then(
      (s) => {
        if (stale) return;
        setStory(s);
        setError(null);
      },
      (e) => {
        if (!stale) setError(String(e));
      },
    );
    return () => {
      stale = true;
    };
    // Reads it again on refresh.
  }, [path, data]);

  if (error) {
    return (
      <div className="empty story">
        <p className="row-path">{path}</p>
        <p>{error}</p>
      </div>
    );
  }
  if (!story) return <p className="empty story">Reading the file…</p>;

  const choose = (edit: StoryEdit) => onChoose({ path, edit: idOf(edit) });
  const chosen = story.edits.find((e) => idOf(e) === choice.edit);
  const shownTab = tab === "lines" && story.problem !== null ? "edits" : tab;
  const version = story.versions.find((v) => v.id === versionId);
  const [folder, name] = splitPath(story.path);
  const sessions = new Map(data?.sessions.map((s) => [keyOf(s), s]));
  const session = chosen && sessions.get(keyOf({ source: chosen.source, id: chosen.session }));

  return (
    <section className="story" aria-label={name}>
      <div className="story-head">
        <h1>{name}</h1>
        <p className="row-path">{folder}</p>
        <div className="actions">
          <button
            aria-pressed={shownTab === "lines"}
            disabled={story.problem !== null}
            onClick={() => setTab("lines")}
          >
            Lines
          </button>
          <button aria-pressed={shownTab === "edits"} onClick={() => setTab("edits")}>
            Edits <span className="count">{story.edits.length}</span>
          </button>
          <button
            aria-pressed={shownTab === "versions"}
            disabled={story.versions.length === 0}
            title={story.versions.length === 0 ? "No earlier version can be recovered" : undefined}
            onClick={() => setTab("versions")}
          >
            Earlier versions <span className="count">{story.versions.length}</span>
          </button>
          <p className="hint">
            {story.problem} {HINTS[shownTab]}
          </p>
        </div>
      </div>
      <div className="story-body">
        {shownTab === "lines" && (
          <FileLines story={story} chosen={chosen} toolLabels={toolLabels} onChoose={choose} />
        )}
        {shownTab === "edits" && (
          <ul className="list story-edits">
            {story.edits.map((edit) => (
              <li key={idOf(edit)}>
                <button className="row" aria-current={edit === chosen} onClick={() => choose(edit)}>
                  <span className="row-title">{edit.request ?? "No request"}</span>
                  <span className="row-meta">
                    <span className={`source source-${edit.source}`}>
                      {toolLabels[edit.source] ?? edit.source}
                    </span>
                    <span>{WHAT[edit.action]}</span>
                    {edit.added > 0 && <span className="diff-added">+{edit.added}</span>}
                    {edit.removed > 0 && <span className="diff-removed">−{edit.removed}</span>}
                    <time>{formatTime(edit.time)}</time>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
        {shownTab === "versions" && (
          <ul className="list story-edits">
            {story.versions.map((v) => (
              <li key={v.id}>
                <button
                  className="row"
                  aria-current={v === version}
                  onClick={() => setVersionId(v.id)}
                >
                  <span className="row-title">{titleOfVersion(v, story)}</span>
                  <span className="row-meta">
                    <span>{v.exact ? "Exact" : "Rebuilt"}</span>
                    <span>{count(v.lineCount, "line")}</span>
                    <time>{formatTime(v.time)}</time>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
        {shownTab === "versions" && version && (
          <VersionDetails
            key={version.id}
            path={story.path}
            version={version}
            title={titleOfVersion(version, story)}
          />
        )}
        {shownTab !== "versions" && chosen && (
          <EditDetails
            key={idOf(chosen)}
            edit={chosen}
            path={story.path}
            session={session}
            title={session ? titleOf(session) : "This session is no longer in the list"}
            toolLabel={toolLabels[chosen.source] ?? chosen.source}
            likely={story.parts.some((p) => p.likely && story.edits[p.edit ?? -1] === chosen)}
            onOpen={() => onOpenEdit(chosen)}
          />
        )}
      </div>
    </section>
  );
}

const HINTS = {
  lines: "Click a coloured line to see where it came from.",
  edits: "Edits by hand or by shell commands aren't recorded.",
  versions: "Saving a copy never changes the file itself.",
};

function titleOfVersion(version: Version, story: FileStory): string {
  const edit = version.edit === null ? null : story.edits[version.edit];
  if (!edit) return "Copy kept by Claude Code";
  const when = version.moment === "beforeEdit" ? "Before" : "After";
  return `${when}: ${edit.request ?? "an edit"}`;
}

const WHAT: Record<StoryEdit["action"], string> = {
  added: "Created",
  updated: "Edited",
  deleted: "Deleted",
  written: "Written",
};

/** Tells the edits of a file apart, also after a refresh added more. */
const idOf = (e: StoryEdit) => `${e.source}:${e.session}:${e.callId}:${e.part}:${e.time}`;
