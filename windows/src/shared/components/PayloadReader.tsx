import { useEffect, useState } from "react";
import { readBody } from "../bridge";
import { number } from "../format";
import type { BodyChunk, EventId } from "../types";
import { Caption } from "./Controls";
import { Sheet } from "./Sheet";

const TITLES = { Up: "Request body", Down: "Response body", Event: "Saved local event" };

export function PayloadReader({ id, side, close }: { id: EventId; side: keyof typeof TITLES; close: () => void }) {
  // Where each page so far begins, since only a page tells where the next one does.
  const [starts, setStarts] = useState([0]);
  const [chunk, setChunk] = useState<BodyChunk | null>(null);
  const [missing, setMissing] = useState(false);
  const start = starts[starts.length - 1];
  useEffect(() => {
    let active = true;
    readBody(id, side, start)
      .then((found) => {
        if (active) setChunk(found);
      })
      .catch(() => {
        if (active) setMissing(true);
      });
    return () => {
      active = false;
      setChunk(null);
    };
  }, [id, side, start]);
  return (
    <Sheet className="payload" label={TITLES[side]} close={close}>
      <div className="head">
        <Caption icon="doc.text" title={TITLES[side]} />
        <span className="spacer" />
        {chunk && (
          <>
            <span className="hint digits">
              {number(start)} – {number(chunk.next)} of {number(chunk.size)} B
            </span>
            <button className="command" disabled={starts.length === 1} onClick={() => setStarts(starts.slice(0, -1))}>
              Previous
            </button>
            <button className="command" disabled={chunk.next >= chunk.size} onClick={() => setStarts([...starts, chunk.next])}>
              Next
            </button>
          </>
        )}
        <button className="command" onClick={close}>Done</button>
      </div>
      <div className="hairline" />
      {chunk ? (
        <pre key={start}>{chunk.text}</pre>
      ) : missing ? (
        <span>Body unavailable. Dev may have been off, the review ended, or retention expired.</span>
      ) : (
        <span className="spinner" />
      )}
    </Sheet>
  );
}
