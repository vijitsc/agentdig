import { useEffect, useRef, useState, type FormEvent } from "react";
import type { LabelChange, Labels } from "../api";
import { leftField } from "../leftField";

interface Props {
  labels: Labels;
  /** Tags in use on any session, offered while typing. */
  allTags: string[];
  onChange: (change: LabelChange) => void;
}

export function LabelEditor({ labels, allTags, onChange }: Props) {
  return (
    <div className="labels">
      <Tags tags={labels.tags} allTags={allTags} onChange={(tags) => onChange({ tags })} />
      <Note note={labels.note} onChange={(note) => onChange({ note })} />
    </div>
  );
}

interface TagsProps {
  tags: string[];
  allTags: string[];
  onChange: (tags: string[]) => void;
}

function Tags({ tags, allTags, onChange }: TagsProps) {
  const [draft, setDraft] = useState("");

  const add = (e?: FormEvent) => {
    e?.preventDefault();
    if (draft.trim()) onChange([...tags, ...draft.split(",")]);
    setDraft("");
  };

  return (
    <div className="tags">
      {tags.map((tag) => (
        <span key={tag} className="tag">
          {tag}
          <button
            aria-label={`Remove tag ${tag}`}
            title="Remove tag"
            onClick={() => onChange(tags.filter((t) => t !== tag))}
          >
            ×
          </button>
        </span>
      ))}
      <form onSubmit={add}>
        <input
          list="all-tags"
          placeholder="Add tag"
          aria-label="Add tag"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={(e) => leftField(e) && add()}
        />
        <datalist id="all-tags">
          {allTags
            .filter((t) => !tags.includes(t))
            .map((t) => (
              <option key={t} value={t} />
            ))}
        </datalist>
      </form>
    </div>
  );
}

const TYPING_PAUSE_MS = 600;

/** Saves itself after a pause in typing and when focus leaves it. */
function Note({ note, onChange }: { note: string; onChange: (note: string) => void }) {
  const [draft, setDraft] = useState(note);
  const saved = useRef(note);

  const save = () => {
    if (draft === saved.current) return;
    saved.current = draft;
    onChange(draft);
  };

  useEffect(() => {
    const timer = setTimeout(save, TYPING_PAUSE_MS);
    return () => clearTimeout(timer);
  }, [draft]);

  return (
    <textarea
      className="note"
      rows={1}
      placeholder="Add a note"
      aria-label="Note"
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={save}
    />
  );
}
