import { useState } from "react";
import type { FileStory, Part, StoryEdit } from "../api";
import { formatDay } from "../formatTime";

/** Longer parts that no edit wrote are folded, as nothing can be said about them. */
const FOLD_LINES = 12;
const FOLD_KEEPS = 3;

interface Props {
  story: FileStory;
  chosen?: StoryEdit;
  toolLabels: Record<string, string>;
  onChoose: (edit: StoryEdit) => void;
}

/** The file as it is now, next to when each part was written. */
export function FileLines({ story, chosen, toolLabels, onChoose }: Props) {
  const traced = story.parts.some((p) => p.edit !== null);
  return (
    <div className="file-lines" tabIndex={0} role="region" aria-label="Lines">
      {story.parts.length === 0 && <p className="empty">The file is empty.</p>}
      {story.parts.length > 0 && !traced && (
        <p className="notice">
          None of the lines in this file come from a recorded edit. They were there before, or have been
          changed since. See <b>Edits</b> for what was recorded.
        </p>
      )}
      <div className="file-parts">
        {story.parts.map((part) => {
          const edit = part.edit === null ? null : story.edits[part.edit];
          if (!edit) return <Unknown key={part.firstLine} part={part} />;
          return (
            <div
              key={part.firstLine}
              className="part"
              data-source={edit.source}
              data-chosen={edit === chosen || undefined}
              // Not when the user was selecting text.
              onClick={() => getSelection()?.isCollapsed !== false && onChoose(edit)}
            >
              <button
                title={`${toolLabels[edit.source] ?? edit.source}: ${edit.request ?? "no request"}`}
                aria-pressed={edit === chosen}
              >
                {part.likely && "≈ "}
                {formatDay(edit.time)}
              </button>
              <Code first={part.firstLine} lines={part.lines} />
            </div>
          );
        })}
      </div>
    </div>
  );
}

function Unknown({ part }: { part: Part }) {
  const [open, setOpen] = useState(false);
  const { firstLine, lines } = part;
  if (open || lines.length <= FOLD_LINES) {
    return (
      <div className="part">
        <span />
        <Code first={firstLine} lines={lines} />
      </div>
    );
  }
  const hidden = lines.length - 2 * FOLD_KEEPS;
  return (
    <>
      <div className="part">
        <span />
        <Code first={firstLine} lines={lines.slice(0, FOLD_KEEPS)} />
      </div>
      <button className="unfold" onClick={() => setOpen(true)}>
        Show {hidden.toLocaleString()} more lines that no recorded edit wrote
      </button>
      <div className="part">
        <span />
        <Code first={firstLine + lines.length - FOLD_KEEPS} lines={lines.slice(-FOLD_KEEPS)} />
      </div>
    </>
  );
}

function Code({ first, lines }: { first: number; lines: string[] }) {
  return (
    <>
      <pre className="part-numbers">{lines.map((_, i) => first + i).join("\n")}</pre>
      {/* An empty last line needs its line break to have a height. */}
      <pre>{lines.join("\n") + "\n"}</pre>
    </>
  );
}
