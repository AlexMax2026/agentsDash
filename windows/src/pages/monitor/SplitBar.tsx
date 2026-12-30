import { WAITS } from "./words";

export const SplitBar = ({ split }: { split: number[] }) => (
  <div className="split" aria-hidden="true">
    {split.map((time, wait) => time > 0 && <i key={wait} style={{ flex: time, background: `var(--${WAITS[wait].key})` }} />)}
  </div>
);
