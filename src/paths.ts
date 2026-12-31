/** Equal for paths to the same place; Windows ignores capitals and the slash used. */
export function pathKey(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, "") || path;
  return isWindowsPath(trimmed) ? trimmed.replace(/\//g, "\\").toLowerCase() : trimmed;
}

const isWindowsPath = (path: string) => /^([a-z]:|\\\\)/i.test(path);

/** The folder and the file's name. */
export function splitPath(path: string): [folder: string, name: string] {
  const end = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return [path.slice(0, Math.max(end, 0)), path.slice(end + 1)];
}

/** The path as seen from a folder that contains it, or else in full. */
export function shortPath(path: string, folder: string | null): string {
  if (!folder) return path;
  const base = folder.replace(/[\\/]+$/, "");
  const inside = /[\\/]/.test(path.charAt(base.length)) && pathKey(path.slice(0, base.length)) === pathKey(base);
  return inside ? path.slice(base.length + 1) : path;
}

/** A full path finds that file, or everything in that folder; other text finds any part. */
export function pathMatches(path: string, query: string): boolean {
  const text = query.trim();
  if (isWindowsPath(text) || text.startsWith("/")) {
    const key = pathKey(path);
    const wanted = pathKey(text);
    return key === wanted || (key.startsWith(wanted) && /[\\/]/.test(key.charAt(wanted.length)));
  }
  const loose = (s: string) => s.replace(/\\/g, "/").toLowerCase();
  return loose(path).includes(loose(text));
}
