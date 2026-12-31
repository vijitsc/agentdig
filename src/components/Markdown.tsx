import { memo } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import rehypeHighlight from "rehype-highlight";
import remarkGfm from "remark-gfm";

// Conversations can contain text from anywhere, so nothing here loads or
// navigates: links show their address, and images show their description.
const components: Components = {
  a: ({ href, children }) => (
    <span className="link" title={href}>
      {children}
    </span>
  ),
  img: ({ alt }) => <span>[Image{alt ? `: ${alt}` : ""}]</span>,
};

export const Markdown = memo(function Markdown({ text }: { text: string }) {
  return (
    <div className="markdown">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        rehypePlugins={[rehypeHighlight]}
        components={components}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
});
