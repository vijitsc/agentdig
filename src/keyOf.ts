import type { Session } from "./api";

/** Identifies a session across tools, the same way as labels.rs. */
export const keyOf = ({ source, id }: Pick<Session, "source" | "id">) => `${source}:${id}`;
