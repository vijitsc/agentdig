import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

// Mirrors session.rs, labels.rs, transcript.rs, search.rs, usage.rs, file_story.rs, export.rs, archive.rs and sources/mod.rs in src-tauri/src.
export interface Session {
  id: string;
  source: string;
  title: string;
  /** Unix milliseconds, as is `lastActivity`. */
  started: number;
  lastActivity: number;
  path: string | null;
  /** Git branches it was used on, latest first, as far as recorded. */
  branches: string[];
  hasTranscript: boolean;
  /** The tool deleted the original; this is AgentDig's copy. */
  archived: boolean;
}

export interface SourceInfo {
  id: string;
  label: string;
}

export interface SessionList {
  sources: SourceInfo[];
  /** Newest first. */
  sessions: Session[];
  warnings: string[];
}

export const listSessions = () => invoke<SessionList>("list_sessions");

export type Item =
  | { kind: "user"; text: string; time: number | null }
  | { kind: "assistant"; text: string; time: number | null }
  | {
      kind: "tool";
      id: string | null;
      name: string;
      summary: string;
      files: string[];
      /** The subagent this call started, if its conversation can be read. */
      agent: string | null;
    }
  | { kind: "notice"; text: string };

export interface Conversation {
  /** Oldest first. */
  items: Item[];
  folderExists: boolean;
}

export interface ToolDetails {
  input: { name: string; value: string }[];
  output: string | null;
  /** What the call changed or tried to, if it was an edit. */
  diffs: FileDiff[];
  /** Whether the edit went through; null if that isn't clear. */
  applied: boolean | null;
  /** Whether part of the diffs was left out. */
  diffsCut: boolean;
}

export interface FileDiff {
  path: string;
  /** "written": the whole file, and what was there before isn't known. */
  action: "added" | "updated" | "deleted" | "written";
  movedTo: string | null;
  hunks: {
    heading: string | null;
    /** Line numbers of the first line; null if not recorded. */
    oldStart: number | null;
    newStart: number | null;
    /** Each starts with " ", "+" or "-". */
    lines: string[];
  }[];
}

/** Full paths by `keyOf` the session; sessions that changed no files are missing. */
export type ChangedFiles = Record<string, string[]>;

export const changedFiles = () => invoke<ChangedFiles>("changed_files");

/** A file changed in at least one session. */
export interface EditedFile {
  path: string;
  edits: number;
  sessions: number;
  lastEdited: number;
  exists: boolean;
}

/** Latest first. Unlike `changedFiles`, this includes what subagents did. */
export const editedFiles = () => invoke<EditedFile[]>("edited_files");

/** One edit of one file. */
export interface StoryEdit {
  source: string;
  /** The session's ID. */
  session: string;
  time: number;
  /** The subagents that lead to the one that made the edit; empty in the main conversation. */
  agents: { id: string; name: string }[];
  /** Index of the edit in that conversation. */
  item: number;
  callId: string;
  /** Tells the edits of one call apart. */
  part: number;
  request: string | null;
  /** The request before, if the latest one is too short to be clear by itself. */
  earlierRequest: string | null;
  /** What the agent said last before the edit. */
  reason: string | null;
  /** What the file was called then, if not the same. */
  otherPath: string | null;
  action: FileDiff["action"];
  added: number;
  removed: number;
}

/** Successive lines that came from the same edit. */
export interface Part {
  /** Index in `FileStory.edits`; null if no recorded edit wrote these lines. */
  edit: number | null;
  /** The surroundings have changed, or the same lines are also elsewhere. */
  likely: boolean;
  firstLine: number;
  lines: string[];
}

export interface FileStory {
  path: string;
  /** Latest first. */
  edits: StoryEdit[];
  /** The file as it is now. */
  parts: Part[];
  /** Earlier versions that can be recovered, latest first. */
  versions: Version[];
  /** Why the file itself can't be shown. */
  problem: string | null;
}

/** An earlier version of a file. */
export interface Version {
  id: string;
  time: number;
  /** "copied": when the tool kept a copy. */
  moment: "beforeEdit" | "afterEdit" | "copied";
  /** Index in `FileStory.edits` of the edit it was before or after. */
  edit: number | null;
  /** Whether this is what the file contained, rather than worked out from edits. */
  exact: boolean;
  lineCount: number;
}

export interface FoundVersion {
  text: string;
  /** From this version to the file as it is now; null if the file is gone. */
  changes: FileDiff | null;
  /** Whether not all of it is shown. */
  isCut: boolean;
}

export const readFileVersion = (path: string, id: string) =>
  invoke<FoundVersion>("read_file_version", { path, id });

/** Asks the user where to save; returns the new file, or null if they cancel. */
export const saveFileVersion = (path: string, id: string) =>
  invoke<string | null>("save_file_version", { path, id });

/** Whether AgentDig is in Explorer's right-click menu; null without Explorer. */
export const explorerMenu = () => invoke<boolean | null>("explorer_menu");
export const setExplorerMenu = (enabled: boolean) => invoke<void>("set_explorer_menu", { enabled });

/** Calls back with each file whose history the user asks for from outside the app. */
export function onOpenedFile(open: (path: string) => void): () => void {
  let stopped = false;
  const take = async () => {
    const path = stopped ? null : await invoke<string | null>("take_opened_file");
    if (path !== null) open(path);
  };
  const listening = listen("open-file", () => void take());
  // One may have come before anything was listening.
  void listening.then(take);
  return () => {
    stopped = true;
    void listening.then((stop) => stop());
  };
}

/** Only works for files that a session edited. */
export const readFileStory = (path: string) => invoke<FileStory>("read_file_story", { path });

/** What a session used on one day: a row per model, and one for the prompts. */
export interface UsageRow {
  /** `keyOf` the session. */
  session: string;
  /** Local date as `yyyy-mm-dd`. */
  day: string;
  /** Null in the row that counts the prompts. */
  model: string | null;
  prompts: number;
  requests: number;
  /** Tokens neither read from nor written to the cache. */
  input: number;
  cacheRead: number;
  cacheWrite: number;
  output: number;
}

export const readUsage = () => invoke<UsageRow[]>("read_usage");

type SessionRef = Pick<Session, "source" | "id">;

export const readConversation = ({ source, id }: SessionRef) =>
  invoke<Conversation>("read_conversation", { source, id });

/** The conversation of a subagent, oldest first. */
export const readAgent = ({ source, id }: SessionRef, agent: string) =>
  invoke<Item[]>("read_agent", { source, id, agent });

/** `agent` is the subagent that made the call, if it was one. */
export const readToolDetails = ({ source, id }: SessionRef, agent: string | null, callId: string) =>
  invoke<ToolDetails>("read_tool_details", { source, id, agent, callId });

export const resumeSession = ({ source, id }: SessionRef) =>
  invoke<void>("resume_session", { source, id });

/** The note for a new session that continues this one. */
export const prepareHandover = ({ source, id }: SessionRef) =>
  invoke<string>("prepare_handover", { source, id });

/** Starts the tool `target` in a terminal, to continue the session. */
export const handOver = (
  { source, id }: SessionRef,
  target: string,
  note: string,
  next: string,
) => invoke<void>("hand_over", { source, id, target, note, next });

export const openFolder = ({ source, id }: SessionRef) =>
  invoke<void>("open_folder", { source, id });

/** What the user added to a session. */
export interface Labels {
  favourite: boolean;
  /** Shown instead of the session's own title. */
  title: string | null;
  tags: string[];
  note: string;
}

export const NO_LABELS: Labels = { favourite: false, title: null, tags: [], note: "" };

/** By `keyOf` the session; sessions without labels may be missing. */
export type AllLabels = Record<string, Labels>;

/** Only the given fields change. An empty title brings back the session's own. */
export type LabelChange = Partial<Omit<Labels, "title"> & { title: string }>;

export const readLabels = () => invoke<AllLabels>("read_labels");

/** Returns the session's new labels, tidied. */
export const updateLabels = ({ source, id }: SessionRef, change: LabelChange) =>
  invoke<Labels>("update_labels", { source, id, change });

export interface ExportOptions {
  format: "markdown" | "html";
  /** Include what tools were given and returned, not just their names. */
  toolDetails: boolean;
  /** Leave out likely passwords and keys. */
  hideSecrets: boolean;
}

export interface Exported {
  /** The new file, or the new folder when exporting everything. */
  path: string;
  sessions: number;
  /** In how many places a likely password or key was left out. */
  hidden: number;
  problems: string[];
}

/** Asks the user where to save; null if they cancel. */
export const exportSession = ({ source, id }: SessionRef, options: ExportOptions) =>
  invoke<Exported | null>("export_session", { source, id, options });

/** Asks the user for a folder; null if they cancel. */
export const exportAll = (
  options: ExportOptions,
  onProgress: (progress: [done: number, total: number]) => void,
) => {
  const progress = new Channel(onProgress);
  return invoke<Exported | null>("export_all", { options, progress });
};

/** Shows the latest export or saved copy in the file manager. */
export const showExport = () => invoke<void>("show_export");

export interface ArchiveStatus {
  folder: string;
  bytes: number;
  lastRun: { time: number; problems: string[] } | null;
  /** Whether the daily task is set up. */
  daily: boolean;
  /** Whether the user has said if they want it. */
  dailyDecided: boolean;
}

/** Copies new and changed sessions to the archive; returns problems, if any. */
export const updateArchive = () => invoke<string[]>("update_archive");
export const archiveStatus = () => invoke<ArchiveStatus>("archive_status");
export const setDailyArchive = (enabled: boolean) =>
  invoke<void>("set_daily_archive", { enabled });
export const openArchiveFolder = () => invoke<void>("open_archive_folder");

export type AccessMode = "off" | "chosen" | "all";

/** Which sessions coding agents may look up. */
export interface Access {
  mode: AccessMode;
  /** Used in the mode `chosen`; includes the folders inside them. */
  folders: string[];
}

export interface AgentAccess {
  access: Access;
  tools: (SourceInfo & { connected: boolean })[];
}

export const agentAccess = () => invoke<AgentAccess>("agent_access");
export const setAgentAccess = (access: Access) => invoke<void>("set_agent_access", { access });
/** Opens a terminal that adds AgentDig to the tool, or removes it. */
export const connectAgent = (source: string, connect: boolean) =>
  invoke<void>("connect_agent", { source, connect });

/** A session that contains every search term. */
export interface Match {
  source: string;
  id: string;
  /** Indexes of matching conversation items; empty if only the title, path or labels match. */
  items: number[];
  snippet: string | null;
}

export interface SearchResults {
  /** Whitespace in a term matches any whitespace. */
  terms: string[];
  matches: Match[];
}

export const searchSessions = (query: string) =>
  invoke<SearchResults>("search_sessions", { query });
