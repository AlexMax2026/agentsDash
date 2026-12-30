import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { clockTime, percentages } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { toneColor } from "../../shared/logos";
import type { LiveReport, LiveTimeData } from "../../shared/types";
import { knownFor, type BoardLayout, type TimeAxis } from "./axis";
import { chartReading, laneReading, lineReading, type Reading } from "./reading";
import { SplitBar } from "./SplitBar";
import { TrackSwatch } from "./TrackLegend";
import type { LiveUsage } from "./usage";
import { KNOWN, laneId, lastReport, linesOf, WAITS } from "./words";

/** What the pointer is over, within the board. */
interface Spot {
  lane?: string;
  /** Empty for the row itself, and `charts` for the panel below. */
  line: string;
  x: number;
  /** The row under the pointer. */
  top: number;
  height: number;
}

/** The line at Now, the crosshair and its reading. Only this follows the pointer, so moving it never redraws the rows. */
export function BoardCursor({ board, report, time, usage, axis, layout, top }: {
  board: HTMLElement | null;
  report: LiveReport;
  time: LiveTimeData;
  usage: LiveUsage;
  axis: TimeAxis;
  layout: BoardLayout;
  /** Where the rows begin. */
  top: number;
}) {
  const [spot, setSpot] = useState<Spot | null>(null);
  const tip = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!board) return;
    const move = (event: PointerEvent) => {
      const track = (event.target as Element).closest<HTMLElement>("[data-track]");
      if (!track) return setSpot(null);
      const frame = board.getBoundingClientRect();
      const row = track.getBoundingClientRect();
      setSpot({
        lane: track.closest<HTMLElement>("[data-lane]")?.dataset.lane,
        line: track.dataset.track!,
        x: event.clientX - frame.left,
        top: row.top - frame.top,
        height: row.height,
      });
    };
    const leave = () => setSpot(null);
    board.addEventListener("pointermove", move);
    board.addEventListener("pointerleave", leave);
    board.addEventListener("scroll", leave, true);
    return () => {
      board.removeEventListener("pointermove", move);
      board.removeEventListener("pointerleave", leave);
      board.removeEventListener("scroll", leave, true);
    };
  }, [board]);
  // It sits next to the row and never covers it.
  useLayoutEffect(() => {
    if (!spot || !tip.current) return;
    const { offsetWidth: width, offsetHeight: height, style } = tip.current;
    const { clientWidth, clientHeight } = board!;
    const above = spot.top - height - 6;
    const left = spot.x + 14 + width > clientWidth - 8 ? spot.x - width - 14 : spot.x + 14;
    const below = Math.min(spot.top + spot.height + 6, clientHeight - height - 8);
    style.translate = `${left}px ${above >= 8 ? above : below}px`;
  });

  const lines = { top: top - 2 };
  const edge = <i className="edge" style={{ ...lines, left: layout.left + axis.width }} />;
  if (!spot) return edge;
  const x = Math.min(axis.width, Math.max(0, spot.x - layout.left));
  const moment = axis.time(x);
  const reading = read(spot, moment);
  const span = reading.span?.map(axis.x);
  return (
    <>
      {edge}
      {span && (
        <i
          className="stretch"
          style={{ left: layout.left + span[0], width: Math.max(3, span[1] - span[0]), top: spot.top, height: spot.height }}
        />
      )}
      <i className="cross" style={{ ...lines, left: layout.left + x }} />
      <b className="moment glass-panel digits" style={{ left: layout.left + x, top: top - 13 }}>
        {clockTime(moment, axis.minutes <= 60)}
      </b>
      <div className="reading tip" ref={tip}>
        <ReadingText reading={reading} />
      </div>
    </>
  );

  function read({ lane: id, line }: Spot, at: number): Reading {
    if (at > axis.clock.seen && axis.clock.stale) return { title: "No data", lines: ["The collector was not running"] };
    if (line === "charts") return chartReading(time, usage, at, axis);
    const lane = report.lanes.find((lane) => laneId(lane) === id);
    if (!lane) return { title: "No activity" };
    const known = knownFor(lane, axis);
    if (lane.stale && at > known.clock.seen) return { title: "No data", lines: [lastReport(lane, axis.clock.now)] };
    if (!line) return laneReading(lane, at, known);
    const found = linesOf(lane).find(({ id }) => id === line);
    return found ? lineReading(found, at, known) : { title: "No activity" };
  }
}

function ReadingText({ reading }: { reading: Reading }) {
  const { failures = [], lines = [], parts = [], time, title, turn, usage, wait } = reading;
  const shares = turn && percentages(turn.split);
  return (
    <>
      <b className="label">
        {wait != null && <TrackSwatch mark={wait} />}
        {title}
      </b>
      {time && <span className="secondary">{time}</span>}
      {parts.length > 0 && (
        <table>
          <tbody>
            {parts.map(({ text, wait }) => (
              <tr key={wait}>
                <td><TrackSwatch mark={wait} /></td>
                <td>{WAITS[wait].title}</td>
                <td>{text}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {lines.map((line) => <span key={line} className="secondary lines">{line}</span>)}
      {failures.map((failure, i) => (
        <span key={i} className="label">
          <Icon name="xmark" size={10} weight={2.4} className="danger" />
          <span className="lines">{failure}</span>
        </span>
      ))}
      {usage && (
        <>
          <div className="hairline" />
          <b>{usage.title}</b>
          <table>
            <tbody>
              {usage.models.map(({ name, text, tone }) => (
                <tr key={name}>
                  <td><i className="dot" style={{ background: toneColor(tone) }} /></td>
                  <td>{name}</td>
                  <td>{text}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
      {turn && (
        <>
          <div className="hairline" />
          <span className="lines">{turn.prompt}</span>
          {turn.totals.map((total) => <span key={total} className="secondary">{total}</span>)}
          {shares!.some(Boolean) && (
            <>
              <SplitBar split={turn.split} />
              <span className="secondary lines">
                {KNOWN.flatMap((wait) => (shares![wait] >= 3 ? `${WAITS[wait].title} ${shares![wait]}%` : [])).join(" · ")}
              </span>
            </>
          )}
        </>
      )}
    </>
  );
}
