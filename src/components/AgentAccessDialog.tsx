import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  agentAccess,
  connectAgent,
  setAgentAccess,
  type Access,
  type AccessMode,
  type AgentAccess,
  type Session,
} from "../api";
import { pathKey, pathMatches } from "../paths";

interface Props {
  sessions: Session[];
  onClose: () => void;
}

const MODES: { id: AccessMode; label: string }[] = [
  { id: "off", label: "Nothing" },
  { id: "chosen", label: "Only the projects I choose" },
  { id: "all", label: "All sessions" },
];

export function AgentAccessDialog({ sessions, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [state, setState] = useState<AgentAccess | null>(null);
  const [find, setFind] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => agentAccess().then(setState, (e) => setError(String(e))), []);

  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
    void load();
    // Connecting happens in a terminal, so look again when the user comes back.
    const reload = () => void load();
    window.addEventListener("focus", reload);
    return () => window.removeEventListener("focus", reload);
  }, [load]);

  const access = state?.access;
  const projects = useMemo(() => projectsOf(sessions, access?.folders ?? []), [sessions, access]);
  const shown = projects.filter((p) => pathMatches(p.path, find));

  const run = async (action: Promise<void>) => {
    setSaving(true);
    setError(null);
    try {
      await action;
    } catch (e) {
      setError(String(e));
    }
    await load();
    setSaving(false);
  };
  const save = (change: Partial<Access>) => access && void run(setAgentAccess({ ...access, ...change }));

  return (
    <dialog ref={dialog} className="wide" onClose={onClose} aria-labelledby="access-title">
      <h2 id="access-title">Agent access</h2>
      <p>
        Lets Claude Code and Codex search and read your earlier sessions while they work, so you can
        ask things like “how did we fix this before?”. They can't change anything.
      </p>

      <h3>1. Choose what they can see</h3>
      <fieldset disabled={!access || saving}>
        {MODES.map((mode) => (
          <label key={mode.id}>
            <input
              type="radio"
              name="access"
              checked={access?.mode === mode.id}
              onChange={() => save({ mode: mode.id })}
            />
            {mode.label}
          </label>
        ))}
      </fieldset>
      {access?.mode === "chosen" && (
        <>
          <input
            type="search"
            className="find-project"
            placeholder="Find a project"
            aria-label="Find a project"
            value={find}
            onChange={(e) => setFind(e.target.value)}
          />
          <fieldset className="projects" disabled={saving} aria-label="Projects">
            {shown.map(({ path, count }) => {
              const own = access.folders.some((f) => pathKey(f) === pathKey(path));
              // Folders inside a chosen one are included.
              const inside = !own && access.folders.some((f) => pathMatches(path, f));
              return (
                <label key={pathKey(path)}>
                  <input
                    type="checkbox"
                    checked={own || inside}
                    disabled={inside}
                    onChange={(e) =>
                      save({
                        folders: e.target.checked
                          ? [...access.folders, path]
                          : access.folders.filter((f) => pathKey(f) !== pathKey(path)),
                      })
                    }
                  />
                  <span className="project-path">{path}</span>
                  <span className="hint">{count}</span>
                </label>
              );
            })}
            {shown.length === 0 && <p>No projects found.</p>}
          </fieldset>
        </>
      )}

      <h3>2. Connect your tools</h3>
      <ul className="connections">
        {state?.tools.map(({ id, label, connected }) => (
          <li key={id}>
            <span>{label}</span>
            <span className="hint">{connected ? "Connected" : "Not connected"}</span>
            <button disabled={saving} onClick={() => void run(connectAgent(id, !connected))}>
              {connected ? "Disconnect" : "Connect"}
            </button>
          </li>
        ))}
      </ul>
      <p className="hint">
        This opens a terminal and runs the tool's own command to add or remove AgentDig. It works in
        sessions you start afterwards.
      </p>
      <p className="hint">
        What an agent looks up is sent to the provider of the tool it runs in. AgentDig leaves out
        likely passwords and keys, but can miss some.
      </p>
      {error && <p role="alert">{error}</p>}
      <div className="dialog-actions">
        <button onClick={() => dialog.current?.close()}>Close</button>
      </div>
    </dialog>
  );
}

/** Folders with sessions, latest first, plus chosen ones that no longer have any. */
function projectsOf(sessions: Session[], chosen: string[]) {
  const projects = new Map<string, { path: string; count: number }>();
  for (const { path } of sessions) {
    if (!path) continue;
    const project = projects.get(pathKey(path));
    if (project) project.count++;
    else projects.set(pathKey(path), { path, count: 1 });
  }
  for (const path of chosen) {
    if (!projects.has(pathKey(path))) projects.set(pathKey(path), { path, count: 0 });
  }
  return [...projects.values()];
}
