import type { FocusEvent } from "react";

/**
 * Whether a blur means the user moved on to something else in AgentDig. When
 * only the window loses focus, the field stays the active element.
 */
export const leftField = (e: FocusEvent) => document.activeElement !== e.target;
