// What the calendar, the bars and the working hours of History share. They stand in one row of the page, so each has the
// same parts at the same heights. Parity with WeekGrid.swift and ActivityKey.swift in mac/Pages/History.
import { useState, type MouseEvent, type ReactNode } from "react";
import { SeriesMark } from "../../shared/components/SeriesMark";
import { useHeat } from "../../shared/heat";
import { Icon } from "../../shared/icons";
import { toneColor } from "../../shared/logos";
import { usePopup } from "../../shared/popup";
import { useFitting, useSize } from "../../shared/size";
import type { SeriesTone } from "../../shared/types";
import type { AxisLabel, KeyItem } from "./calendar";

export const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

export interface Cell {
  column: number;
  row: number;
}

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

export const gapOf = (step: number) => Math.min(2.4, step * 0.18);
export const radiusOf = (step: number) => Math.min(4, step * 0.22);
export function boxOf(step: number, rowHeight: number, { column, row }: Cell): Box {
  const gap = gapOf(step);
  return { x: column * step + gap / 2, y: row * rowHeight + 1.5, width: step - gap, height: rowHeight - 3 };
}

/** A box with a radius of its own at each corner, clockwise from the top left. */
export function boxPath({ x, y, width, height }: Box, radii: [number, number, number, number]): string {
  const [a, b, c, d] = radii.map((radius) => Math.min(radius, width / 2, height));
  const turn = (radius: number, dx: number, dy: number) => `a${radius} ${radius} 0 0 1 ${dx * radius} ${dy * radius}`;
  return (
    `M${x + a} ${y}h${width - a - b}${turn(b, 1, 1)}v${height - b - c}${turn(c, -1, 1)}` +
    `h${c + d - width}${turn(d, -1, -1)}v${d + a - height}${turn(a, 1, -1)}z`
  );
}

export function Ring({ path, step }: { path: string; step: number }) {
  return (
    path && (
      <g fill="none">
        <path d={path} stroke="var(--pane)" strokeWidth={Math.min(3, step * 0.45)} />
        <path d={path} stroke="var(--primary-ink)" strokeWidth={Math.min(1.5, step * 0.24)} />
      </g>
    )
  );
}

/** Labels that would touch the previous one or the end of the plot are omitted. */
export function Axis({ labels, step, width }: { labels: AxisLabel[]; step: number; width: number }) {
  let last = -Infinity;
  return (
    <div className="axis" aria-hidden="true">
      {labels.map(({ column, text }) => {
        const x = column * step;
        if (x - last < 32 || x + 30 > width) return null;
        last = x;
        return <span key={column} style={{ left: x + 1 }}>{text}</span>;
      })}
    </div>
  );
}

/** Cells for the weekdays below each other. The calendar has a column for each week, the working hours for each hour. */
export function WeekGrid({ name, columns, labels, ringed, onPoint, onPick, children }: {
  /** For a screen reader. */
  name: string;
  columns: number;
  labels: AxisLabel[];
  ringed: Cell[];
  onPoint: (cell: Cell | null) => void;
  onPick?: (cell: Cell) => void;
  children: (step: number, rowHeight: number) => ReactNode;
}) {
  const [ref, { width, height }] = useSize<HTMLDivElement>();
  const rowHeight = height / 7;
  const step = width / columns;
  const hit = ({ clientX, clientY, currentTarget }: MouseEvent): Cell | null => {
    const { left, top } = currentTarget.getBoundingClientRect();
    const [column, row] = [Math.floor((clientX - left) / step), Math.floor((clientY - top) / rowHeight)];
    return column >= 0 && column < columns && row >= 0 && row < 7 ? { column, row } : null;
  };
  const radius = radiusOf(step);
  const outline = (cell: Cell) => boxPath(boxOf(step, rowHeight, cell), [radius, radius, radius, radius]);
  return (
    <div className="plot" ref={ref}>
      <Axis labels={labels} step={step} width={width} />
      <div className="weekdays" aria-hidden="true">
        {WEEKDAYS.map((day) => <span key={day}>{day}</span>)}
      </div>
      <svg
        role="img"
        aria-label={name}
        height={height}
        onMouseMove={(event) => onPoint(hit(event))}
        onMouseLeave={() => onPoint(null)}
        onClick={(event) => {
          const cell = hit(event);
          if (cell) onPick?.(cell);
        }}
      >
        <rect width="100%" height="100%" fill="transparent" />
        {width > 0 && (
          <>
            {children(step, rowHeight)}
            <Ring path={ringed.map(outline).join("")} step={step} />
          </>
        )}
      </svg>
    </div>
  );
}

/** The key of a plot, then its facts. Under the pointer, the reading of one mark takes the place of the facts. */
export function PlotFooter({ children, facts, reading }: { children: ReactNode; facts: ReactNode; reading: ReactNode }) {
  return (
    <div className="plot-footer digits">
      {children}
      <div className="facts">
        <div className="line" style={{ visibility: reading ? "hidden" : undefined }}>{facts}</div>
        {reading && <div className="line reading">{reading}</div>}
      </div>
    </div>
  );
}

/** The first of the texts that fits into the rest of a row. */
export function FittingText({ texts, help }: { texts: string[]; help?: string }) {
  const [ref, fitting] = useFitting<HTMLSpanElement>(texts.length, texts.join());
  return <span className="fitting hint" ref={ref} title={help}>{texts[texts.length - Math.max(1, fitting)]}</span>;
}

/** As many entries as the row has room for. A list opens with the others. */
export function FittingKey({ items, most, entry, children }: {
  items: KeyItem[];
  most: number;
  entry: (item: KeyItem, index: number, before: KeyItem | null) => ReactNode;
  /** Stands behind the entries. */
  children?: ReactNode;
}) {
  const { open, setOpen, root } = usePopup(items.map(({ name }) => name).join());
  const [left, setLeft] = useState(0);
  const texts = items.map(({ name, value, share }) => name + value + share).join();
  const [row, count] = useFitting<HTMLDivElement>(Math.min(most, items.length), texts);
  const ranked = [...items].sort((a, b) => b.amount - a.amount);
  const shown = ranked.slice(0, count);
  const rest = ranked.slice(count);
  let before: KeyItem | null = null;
  return (
    <div className="plot-key" ref={root}>
      <div className="line" ref={row}>
        {items.map((item, i) => {
          if (!shown.includes(item)) return null;
          const drawn = entry(item, i, before);
          before = item;
          return drawn;
        })}
        {rest.length > 0 && (
          <button
            className="aqua line others"
            aria-expanded={open}
            onClick={({ currentTarget }) => {
              setLeft(currentTarget.offsetLeft);
              setOpen(!open);
            }}
          >
            +{rest.length} more
            <Icon name="chevron.down" size={11} />
          </button>
        )}
        {children}
      </div>
      {open && rest.length > 0 && (
        <div className="report-popup others-list digits" style={{ left: `min(${left}px, calc(100% - 240px))` }}>
          {rest.map(({ logo, name, share, tone, value }) => (
            <span key={name} className="line">
              <SeriesMark logo={logo} color={toneColor(tone)} />
              <span className="secondary">{name}</span>
              <span className="spacer" />
              {[value, share].filter(Boolean).join("  ")}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

/** The colors of a chart. The pointer on one dims the marks of the others. */
export function ColorKey({ items, values = false, lit, focus, onFocus, children }: {
  items: KeyItem[];
  values?: boolean;
  /** Whether the mark under the pointer has a color. */
  lit?: (index: number) => boolean;
  focus: number | null;
  onFocus: (index: number | null) => void;
  children?: ReactNode;
}) {
  return (
    <FittingKey
      items={items}
      most={8}
      entry={({ family, help, name, share, tone, value }, i, before) => (
        <span
          key={name}
          // Models from one maker sit closer together than makers do.
          className={"chip line" + (before && !values && before.family === family ? " close" : "")}
          title={help}
          onMouseEnter={() => onFocus(i)}
          onMouseLeave={() => onFocus(null)}
        >
          <i className={lit?.(i) ? "lit" : undefined} style={{ background: toneColor(tone) }} />
          <span className={focus === null || focus === i ? undefined : "secondary"}>
            {name.length > 24 ? name.slice(0, 12) + "…" + name.slice(-11) : name}
          </span>
          {values && <span>{value}</span>}
          {values && share && <span className="secondary">{share}</span>}
        </span>
      )}
    >
      {children}
    </FittingKey>
  );
}

export function HeatScale({ tone, level, top, help }: {
  tone: SeriesTone | "work";
  /** The shade of the mark under the pointer. */
  level: number | null;
  top: string;
  help: string;
}) {
  const heat = useHeat();
  return (
    <span className="heat-scale line" title={help}>
      0
      <span className="line">
        {[0, 1, 2, 3, 4, 5, 6].map((shade) => (
          <i key={shade} className={shade === level ? "lit" : undefined} style={{ background: heat(tone, shade) }} />
        ))}
      </span>
      {top}
    </span>
  );
}
