const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Matches any of the terms the way the backend does; the match is group 1. */
export function termPattern(terms: string[]): RegExp {
  const patterns = terms.map((term) => term.split(/\s+/).map(escape).join("\\s+"));
  return new RegExp(`(${patterns.join("|")})`, "giu");
}

/**
 * Marks the terms inside an element without changing its content.
 * Returns a function that removes the marks.
 */
export function highlight(root: HTMLElement, terms: string[]): () => void {
  if (terms.length === 0) return () => {};
  const pattern = termPattern(terms);
  const marks = new Highlight();
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    for (const match of (node.nodeValue ?? "").matchAll(pattern)) {
      const range = new Range();
      range.setStart(node, match.index);
      range.setEnd(node, match.index + match[0].length);
      marks.add(range);
    }
  }
  CSS.highlights.set("search", marks);
  return () => CSS.highlights.delete("search");
}
