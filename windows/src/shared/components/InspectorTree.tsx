import { useEffect, useRef, type CSSProperties } from "react";
import {
  elapsedTime,
  eventDetail,
  eventIcon,
  eventName,
  exactBytes,
  isFailure,
  seconds,
  sourceLabel,
  turnTitle,
  type Inspector,
} from "../detail";
import { clockTime, countLabel, number } from "../format";
import { Icon } from "../icons";
import { statusTint } from "../status";
import type { Trace } from "../trace";
import type { ActivityEvent } from "../types";
import { Glyph } from "./Controls";
import { InspectorPager } from "./InspectorPager";

export function InspectorTree({ data, trace }: { data: Inspector; trace: Trace }) {
  const { event, expanded, pick, raw, scoped, showAll, toggle, turnTo } = trace;
  const { count, newer, older, partial, source, terminal } = data;
  const stats = data.stats!;
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    list.current!.querySelector(".active")?.scrollIntoView({ block: "nearest" });
  }, [event?.id]);

  const entry = (item: ActivityEvent, depth: number) => {
    const { bytes, duration, id, kind, time, usage } = item;
    const below = depth || raw ? [] : data.children(item);
    const open = expanded.has(id);
    const took = data.node(item).elapsed ?? duration;
    const measure = took != null ? seconds(took) : bytes != null ? exactBytes(bytes) : "";
    const tint = isFailure(item) ? "var(--danger)" : statusTint(kind);
    const detail = raw ? sourceLabel(item) : kind === "Usage" ? number(usage.total) + " tokens" : eventDetail(item);
    return (
      <div
        key={id}
        className={`entry${depth ? " below" : ""}${id === event?.id ? " active" : ""}`}
        style={{ "--tint": tint } as CSSProperties}
      >
        {!depth && !raw && (
          <button
            className="expand"
            aria-label={open ? "Collapse" : "Expand"}
            aria-expanded={open}
            hidden={!below.length}
            onClick={() => toggle(id)}
          >
            <Icon name={open ? "chevron.down" : "chevron.right"} size={11} />
          </button>
        )}
        {!depth && !raw && !below.length && <span className="expand" />}
        {depth > 0 && <span className="hairline vertical" style={{ marginLeft: depth * 16 }} />}
        <button className="event" data-event={id} aria-pressed={id === event?.id} onClick={() => pick(item)}>
          <Icon name={eventIcon(item)} size={15} style={{ color: tint }} />
          <span className="names">
            <span>
              <span className="cut">{raw && kind !== "Source" ? kind : eventName(item)}</span>
              <span className="hint">{depth ? measure : clockTime(time)}</span>
            </span>
            {!depth && <span className="hint cut">{detail}</span>}
          </span>
        </button>
      </div>
    );
  };

  return (
    <div className="tree digits">
      <div className="tree-bar">
        <Glyph name="chevron.left" label="Older turn" disabled={older == null} onClick={() => turnTo(older!)} />
        <Glyph name="chevron.right" label="Newer turn" disabled={newer == null} onClick={() => turnTo(newer!)} />
        <span className="spacer" />
        {scoped && <button className="aqua" onClick={showAll}>Show all</button>}
      </div>
      <button className="turn-info" aria-pressed={!event} onClick={() => pick(null)}>
        <span>
          <Icon name="arrow.triangle.branch" size={14} className="aqua" />
          <strong>{turnTitle(data)}</strong>
          <span className="spacer" />
          {partial ? (
            <span className="gold">Partial</span>
          ) : (
            terminal?.duration != null && <span className="hint">{elapsedTime(terminal.duration)}</span>
          )}
        </span>
        <span className="hint">
          {raw
            ? countLabel(count, source ? "source event" : "indexed event")
            : `${countLabel(stats.responses, "model call")}  ·  ${countLabel(stats.tools, "tool call")}`}
        </span>
      </button>
      <div className="hairline" />
      <div className="tree-list" ref={list}>
        {data.rows.map((id) => {
          const item = data.event(id);
          if (!item) return null;
          return (
            <div key={id} className="entries">
              {entry(item, 0)}
              {!raw &&
                expanded.has(id) &&
                data.children(item).map((child) => [entry(child, 1), ...data.children(child).map((below) => entry(below, 2))])}
            </div>
          );
        })}
      </div>
      <div className="hairline" />
      <InspectorPager trace={trace} />
    </div>
  );
}
