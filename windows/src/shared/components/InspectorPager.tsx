import type { Trace } from "../trace";
import { Glyph } from "./Controls";

/** The latest calls are the first page and count the highest. */
export function InspectorPager({ trace: { data, pageTo, raw } }: { trace: Trace }) {
  const { count, offset, rows, stats } = data!;
  const end = offset + rows.length;
  const unit = raw ? "events" : count === stats?.responses ? "model calls" : "groups";
  return (
    <div className="call-pager digits">
      <Glyph name="chevron.left" label="Older page" disabled={end >= count} onClick={() => pageTo(end)} />
      {count > 0 && <span className="hint">{`${count - end + 1}–${count - offset} of ${count} ${unit}`}</span>}
      <Glyph
        name="chevron.right"
        label="Newer page"
        disabled={offset === 0}
        onClick={() => pageTo(Math.max(0, offset - (raw ? 100 : 6)))}
      />
    </div>
  );
}
