import { useRef, useState } from "react";
import { leftField } from "../leftField";

interface Props {
  title: string;
  /** The title the tool gave the session. */
  original: string;
  /** Called with an empty title to go back to the original. */
  onRename: (title: string) => void;
}

const focusAndSelect = (input: HTMLInputElement | null) => {
  input?.focus();
  input?.select();
};

export function TitleEditor({ title, original, onRename }: Props) {
  const [editing, setEditing] = useState(false);
  const cancelled = useRef(false);

  if (!editing) {
    return (
      <>
        <h1>{title}</h1>
        <button
          className="rename"
          onClick={() => {
            cancelled.current = false;
            setEditing(true);
          }}
        >
          Rename
        </button>
      </>
    );
  }
  return (
    <input
      className="title-input"
      aria-label="Title"
      placeholder={original}
      defaultValue={title}
      ref={focusAndSelect}
      onKeyDown={(e) => {
        // Enter also confirms text composed with an input method.
        if (e.nativeEvent.isComposing) return;
        if (e.key === "Escape") cancelled.current = true;
        if (e.key === "Escape" || e.key === "Enter") e.currentTarget.blur();
      }}
      onBlur={(e) => {
        if (!leftField(e)) return;
        setEditing(false);
        const next = e.target.value.trim();
        if (!cancelled.current && next !== title) onRename(next === original ? "" : next);
      }}
    />
  );
}
