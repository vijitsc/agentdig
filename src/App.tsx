import { useEffect, useState } from "react";
import { onOpenedFile, type Session, type StoryEdit } from "./api";
import { AgentAccessDialog } from "./components/AgentAccessDialog";
import { ArchiveDialog } from "./components/ArchiveDialog";
import { ConversationPane, type Target } from "./components/ConversationPane";
import { DailyArchivePrompt } from "./components/DailyArchivePrompt";
import { ExportDialog } from "./components/ExportDialog";
import { FilesView, type FileChoice } from "./components/FilesView";
import { FilterBar } from "./components/FilterBar";
import { HandoverDialog } from "./components/HandoverDialog";
import { SessionGroups } from "./components/SessionGroups";
import { SessionRow } from "./components/SessionRow";
import { ShortcutsDialog } from "./components/ShortcutsDialog";
import { UsageView } from "./components/UsageView";
import { NO_FILTERS, countActive, passes } from "./filters";
import {
  GROUPINGS,
  groupByDate,
  groupByParentProject,
  groupByProject,
  groupByTag,
  type Grouping,
} from "./grouping";
import { keyOf } from "./keyOf";
import { pathMatches } from "./paths";
import { useChangedFiles } from "./useChangedFiles";
import { useLabels } from "./useLabels";
import { useSearch } from "./useSearch";
import { useSessions } from "./useSessions";
import { focusConversation, useShortcuts } from "./useShortcuts";
import { useStored } from "./useStored";

const ALL = "all";

const NO_TERMS: string[] = [];
const NO_FILES: string[] = [];

export default function App() {
  const { data, error, archiveProblems, loading, refresh } = useSessions();
  const { labels, labelsOf, change, error: labelsError } = useLabels();
  const [source, setSource] = useState(ALL);
  const [query, setQuery] = useState("");
  const { files: changedFiles, error: filesError } = useChangedFiles(data);
  const [filters, setFilters] = useState(NO_FILTERS);
  const [showFilters, setShowFilters] = useState(false);
  const [favouritesOnly, setFavouritesOnly] = useState(false);
  const [chosenTag, setChosenTag] = useState("");
  const [grouping, setGrouping] = useStored<Grouping>(
    "grouping",
    "none",
    GROUPINGS.map((g) => g.id),
  );
  const [subfolders, setSubfolders] = useStored("subfolders", "separate", ["separate", "combined"]);
  const [page, setPage] = useState<"sessions" | "usage" | "files">("sessions");
  const [fileChoice, setFileChoice] = useState<FileChoice>({ path: null, edit: null });
  // Where to start in the selected session, if it was opened from an edit.
  const [target, setTarget] = useState<Target | null>(null);
  const [showArchive, setShowArchive] = useState(false);
  const [showAccess, setShowAccess] = useState(false);
  const [showShortcuts, setShowShortcuts] = useState(false);
  const [exporting, setExporting] = useState<Session | "all" | null>(null);
  const [handingOver, setHandingOver] = useState<Session | null>(null);
  const [selectedKey, setSelectedKey] = useState<string | null>(null);

  useShortcuts({
    pageShown: page !== "sessions",
    closePage: () => setPage("sessions"),
    refresh,
    showHelp: () => setShowShortcuts(true),
  });

  useEffect(
    () =>
      onOpenedFile((path) => {
        setFileChoice({ path, edit: null });
        setPage("files");
      }),
    [],
  );

  const sessions = data?.sessions ?? [];
  const sources = data?.sources ?? [];
  const toolLabels = Object.fromEntries(sources.map((s) => [s.id, s.label]));

  const { results, error: searchError } = useSearch(query, data, labels);
  // A lone quotation mark, for example, has no terms and filters nothing.
  const found = results?.terms.length
    ? new Map(results.matches.map((m) => [keyOf(m), m]))
    : null;
  const terms = results?.terms ?? NO_TERMS;
  const filterFile = filters.file.trim();
  const filesOf = (s: Session) => changedFiles?.[keyOf(s)] ?? NO_FILES;
  const waiting =
    (query.trim() !== "" && !results && !searchError) ||
    (filterFile !== "" && !changedFiles && !filesError);
  const allTags = [...new Set(sessions.flatMap((s) => labelsOf(s).tags))].sort((a, b) =>
    a.localeCompare(b),
  );
  // The last session with the chosen tag may have lost it.
  const tag = allTags.includes(chosenTag) ? chosenTag : "";
  const allBranches = [...new Set(sessions.flatMap((s) => s.branches))].sort((a, b) =>
    a.localeCompare(b),
  );
  const matches = sessions.filter(
    (s) =>
      (!found || found.has(keyOf(s))) &&
      (!favouritesOnly || labelsOf(s).favourite) &&
      (!tag || labelsOf(s).tags.includes(tag)) &&
      passes(s, filters, filesOf(s)),
  );

  const countFor = (id: string) =>
    id === ALL ? matches.length : matches.filter((s) => s.source === id).length;
  const visible = source === ALL ? matches : matches.filter((s) => s.source === source);
  const selected = sessions.find((s) => keyOf(s) === selectedKey);

  const renderRow = (s: Session) => (
    <SessionRow
      key={keyOf(s)}
      session={s}
      labels={labelsOf(s)}
      sourceLabel={toolLabels[s.source] ?? s.source}
      showStarted={grouping === "started"}
      selected={keyOf(s) === selectedKey}
      match={found?.get(keyOf(s))}
      terms={terms}
      files={filterFile ? filesOf(s).filter((f) => pathMatches(f, filterFile)) : NO_FILES}
      onSelect={(byKeyboard) => {
        setSelectedKey(keyOf(s));
        setTarget(null);
        if (byKeyboard) focusConversation();
      }}
      onFavourite={(favourite) => change(s, { favourite })}
    />
  );

  const othersFor = (path: string) =>
    changedFiles &&
    sessions.filter(
      (s) => keyOf(s) !== selectedKey && filesOf(s).some((f) => pathMatches(f, path)),
    ).length;

  /** Lists every session that changed the file, whatever was filtered before. */
  const showSessionsFor = (file: string) => {
    setQuery("");
    setSource(ALL);
    setFavouritesOnly(false);
    setChosenTag("");
    setFilters({ ...NO_FILTERS, file });
    setShowFilters(true);
  };

  const groups = () => {
    switch (grouping) {
      case "none":
        return [];
      case "project":
        return subfolders === "combined"
          ? groupByParentProject(visible, sessions)
          : groupByProject(visible);
      case "tag":
        return groupByTag(visible, (s) => labelsOf(s).tags);
      default:
        return groupByDate(visible, grouping);
    }
  };

  const openEdit = ({ source, session, agents, item }: StoryEdit) => {
    setSelectedKey(keyOf({ source, id: session }));
    setTarget({ agents, item });
    setPage("sessions");
    focusConversation();
  };

  if (page === "usage") return <UsageView data={data} onClose={() => setPage("sessions")} />;
  if (page === "files") {
    return (
      <FilesView
        data={data}
        toolLabels={toolLabels}
        titleOf={(s) => labelsOf(s).title ?? s.title}
        choice={fileChoice}
        onChoose={setFileChoice}
        onOpenEdit={openEdit}
        onClose={() => setPage("sessions")}
      />
    );
  }

  return (
    <>
      <header>
        <div className="filters" role="group" aria-label="Filter">
          {[{ id: ALL, label: "All" }, ...sources].map((s) => (
            <button key={s.id} aria-pressed={source === s.id} onClick={() => setSource(s.id)}>
              {s.label} <span className="count">{countFor(s.id)}</span>
            </button>
          ))}
          <button
            aria-pressed={favouritesOnly}
            onClick={() => setFavouritesOnly(!favouritesOnly)}
          >
            ★ Favourites
          </button>
          {allTags.length > 0 && (
            <select
              aria-label="Filter by tag"
              value={tag}
              onChange={(e) => setChosenTag(e.target.value)}
            >
              <option value="">All tags</option>
              {allTags.map((t) => (
                <option key={t}>{t}</option>
              ))}
            </select>
          )}
          <button aria-expanded={showFilters} onClick={() => setShowFilters(!showFilters)}>
            Filters {countActive(filters) > 0 && <strong>({countActive(filters)})</strong>}
          </button>
        </div>
        <input
          type="search"
          placeholder="Search conversations, titles, paths, tags and notes"
          aria-label="Search conversations, titles, paths, tags and notes"
          title={'Finds sessions containing every word. Use "quotes" for an exact phrase.'}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <label className="group-by">
          Group by
          <select value={grouping} onChange={(e) => setGrouping(e.target.value as Grouping)}>
            {GROUPINGS.map((g) => (
              <option key={g.id} value={g.id}>
                {g.label}
              </option>
            ))}
          </select>
        </label>
        {grouping === "project" && (
          <label className="checkbox" title="Count folders inside a project's folder as that project">
            <input
              type="checkbox"
              checked={subfolders === "combined"}
              onChange={(e) => setSubfolders(e.target.checked ? "combined" : "separate")}
            />
            Combine subfolders
          </label>
        )}
        <button onClick={refresh} disabled={loading}>
          Refresh
        </button>
        <button onClick={() => setPage("files")}>Files</button>
        <button onClick={() => setPage("usage")}>Usage</button>
        <button onClick={() => setShowArchive(true)}>Archive</button>
        <button onClick={() => setShowAccess(true)}>Agent access</button>
        <button disabled={sessions.length === 0} onClick={() => setExporting("all")}>
          Export all
        </button>
      </header>
      {showFilters && (
        <FilterBar filters={filters} branches={allBranches} onChange={setFilters} />
      )}

      <DailyArchivePrompt />
      {error && <p className="notice" role="alert">Could not load sessions: {error}</p>}
      {searchError && <p className="notice" role="alert">Could not search: {searchError}</p>}
      {filesError && <p className="notice" role="alert">Could not find changed files: {filesError}</p>}
      {labelsError && <p className="notice" role="alert">Favourites, tags and notes: {labelsError}</p>}
      <Problems title="Some sessions may be missing" problems={data?.warnings ?? []} />
      <Problems title="Some sessions could not be archived" problems={archiveProblems} />
      {showShortcuts && <ShortcutsDialog onClose={() => setShowShortcuts(false)} />}
      {showArchive && <ArchiveDialog onClose={() => setShowArchive(false)} />}
      {showAccess && (
        <AgentAccessDialog sessions={sessions} onClose={() => setShowAccess(false)} />
      )}
      {exporting && (
        <ExportDialog
          session={exporting === "all" ? null : exporting}
          title={exporting === "all" ? "" : (labelsOf(exporting).title ?? exporting.title)}
          total={sessions.length}
          onClose={() => setExporting(null)}
        />
      )}

      {handingOver && (
        <HandoverDialog
          session={handingOver}
          title={labelsOf(handingOver).title ?? handingOver.title}
          sources={sources}
          onClose={() => setHandingOver(null)}
        />
      )}

      <main>
        <nav className="sessions" aria-label="Sessions">
          {waiting ? (
            <p className="empty">Searching…</p>
          ) : visible.length > 0 ? (
            grouping === "none" ? (
              <ul className="list">{visible.map(renderRow)}</ul>
            ) : (
              <SessionGroups
                // Starts with every group open, also when a search begins or ends.
                key={`${grouping} ${subfolders} ${found !== null}`}
                groups={groups()}
                renderRow={renderRow}
              />
            )
          ) : (
            !error && (
              <p className="empty">
                {!data
                  ? "Reading sessions…"
                  : sessions.length > 0
                    ? "No sessions match."
                    : "No Claude Code or Codex sessions found on this computer."}
              </p>
            )
          )}
        </nav>
        {selected ? (
          <ConversationPane
            key={selectedKey}
            session={selected}
            labels={labelsOf(selected)}
            canLabel={labels !== null}
            allTags={allTags}
            onLabel={(c) => change(selected, c)}
            onExport={() => setExporting(selected)}
            onHandOver={() => setHandingOver(selected)}
            fileFilter={filters.file}
            othersFor={othersFor}
            onShowSessions={showSessionsFor}
            onShowHistory={(path) => {
              setFileChoice({ path, edit: null });
              setPage("files");
            }}
            target={target}
            matchingItems={found?.get(keyOf(selected))?.items}
            terms={terms}
            sourceLabel={toolLabels[selected.source] ?? selected.source}
          />
        ) : (
          <div className="empty conversation">
            <p>Select a session to read it.</p>
            <p>
              Press <kbd>?</kbd> for keyboard shortcuts.
            </p>
          </div>
        )}
      </main>
    </>
  );
}

function Problems({ title, problems }: { title: string; problems: string[] }) {
  if (problems.length === 0) return null;
  return (
    <details className="notice">
      <summary>
        {title} ({problems.length})
      </summary>
      <ul>
        {problems.map((p) => (
          <li key={p}>{p}</li>
        ))}
      </ul>
    </details>
  );
}
