import { useEffect, useState } from "react";
import { explorerMenu, setExplorerMenu } from "../api";

/** Turns the entry in Explorer's right-click menu on and off. */
export function ExplorerMenuSetting({ onError }: { onError: (error: string | null) => void }) {
  // Null where there is no such menu.
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    explorerMenu().then(setEnabled, (e) => onError(String(e)));
  }, []);

  const change = async (wanted: boolean) => {
    setSaving(true);
    try {
      await setExplorerMenu(wanted);
      onError(null);
    } catch (e) {
      onError(String(e));
    }
    await explorerMenu().then(setEnabled, () => {});
    setSaving(false);
  };

  if (enabled === null) return null;
  return (
    <label
      className="checkbox"
      title="Right-click a file in Explorer and choose “Show history in AgentDig”. On Windows 11, look under “Show more options”."
    >
      <input
        type="checkbox"
        checked={enabled}
        disabled={saving}
        onChange={(e) => void change(e.target.checked)}
      />
      Show in Explorer's right-click menu
    </label>
  );
}
