import type { SessionState } from "./types";

const TINTS: Record<string, string[]> = {
  danger: ["Aborted", "Error"],
  mauve: ["Approval", "Decision", "Usage", "Reply"],
  peach: ["Command", "Tool call", "Execution"],
  "secondary-ink": ["Complete"],
};

const STATES: Record<SessionState, string> = {
  Attention: "gold",
  "Ready for input": "aqua",
  Working: "primary-ink",
  Quiet: "secondary-ink",
  "Ended in error": "danger",
};
export const stateTint = ({ state }: { state: SessionState }) => `var(--${STATES[state]})`;

/** The color of a kind of event, or of how a turn ended. */
export function statusTint(status: string): string {
  return `var(--${Object.keys(TINTS).find((tint) => TINTS[tint].includes(status)) ?? "aqua"})`;
}
