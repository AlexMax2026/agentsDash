import { useState, type ReactNode } from "react";
import { compact, number, percent, shortBytes } from "../format";
import { Icon } from "../icons";
import { useFitting, useSize } from "../size";
import type { Stats } from "../types";

/** Name, color and meaning of each class, in the order of `Stats.mix`. */
export const CONTENT_CLASSES: [string, string, string][] = [
  ["Prompt", "aqua", "Your messages and the model's replies"],
  ["Images", "mauve", "Images in messages and tool results"],
  ["Files", "peach", "Attached files, and files read or edited with tools or commands such as cat"],
  ["Search", "sky", "Output of commands and tools that search or list files, such as rg and ls"],
  ["Git", "gold", "Output of git and gh"],
  ["Commands", "commands", "Other shell commands, such as builds, tests and scripts"],
  ["Tools", "tools", "Other tools, such as web search, MCP and subagents"],
  ["Other", "secondary-ink", "Output without a matching tool call"],
];

interface MixPart {
  name: string;
  tint: string;
  value: number;
  help: string;
}

interface Mix {
  parts: MixPart[];
  total: number | null;
  folds: boolean;
  format: (value: number | null) => string;
  flows: [string, string, string][];
}

const FOLD = "Under 1%";

export function foldSmall(parts: MixPart[], whole: number): { slices: MixPart[]; small: MixPart[] } {
  // The share as shown counts, so a row that reads 1.0% never lands here.
  const small = parts.filter(({ value }) => value > 0 && value / whole < 0.0095);
  if (small.length < 2) return { slices: parts, small: [] };
  const fold: MixPart = {
    name: FOLD,
    tint: "mix-fold",
    value: small.reduce((sum, { value }) => sum + value, 0),
    help: small.map(({ name }) => name).join(", "),
  };
  return { slices: [...parts.filter((part) => !small.includes(part)), fold], small };
}

function contentOf(mix: number[], total: number | null, sent: number | null, received: number | null): Mix {
  const parts = CONTENT_CLASSES.map(([name, tint, text], i) => ({
    name,
    tint,
    value: mix[i],
    help: `${text}. ${number(mix[i])} logged bytes.`,
  }));
  return {
    // An empty mix still names its groups.
    parts: parts.filter(({ value }) => !total || value > 0).sort((a, b) => b.value - a.value),
    total,
    folds: true,
    format: shortBytes,
    flows: [
      ["↑", shortBytes(sent), `Sent to the model · ${number(sent)} bytes`],
      ["↓", shortBytes(received), `Received from the model · ${number(received)} bytes`],
    ],
  };
}

function tokensOf({ cached, input, output, tokens, written }: Stats, uncached: number | null | undefined): Mix {
  const format = (value: number | null) => compact(value, 4);
  const parts: [string, string, number | null][] =
    uncached == null
      ? [["Input", "aqua", input], ["Output", "peach", output]]
      : [["Cached", "aqua", cached], ["Cache write", "mauve", written], ["Uncached", "gold", uncached], ["Output", "peach", output]];
  return {
    parts: parts.map(([name, tint, value]) => ({ name, tint, value: value ?? 0, help: `${number(value)} tokens` })),
    total: tokens,
    folds: false,
    format,
    flows: [
      ["In", format(input), `Input · ${number(input)} tokens`],
      ["Out", format(output), `Output · ${number(output)} tokens`],
    ],
  };
}

interface Frame {
  /** A fixed height keeps the page still while the data changes. Otherwise short lists take less room. */
  height?: number;
  children: ReactNode;
}

export function UsageMix({ stats, tokens = false, uncached, ...frame }: Frame & {
  stats: Stats;
  tokens?: boolean;
  uncached?: number | null;
}) {
  const known = stats.bytes !== null;
  const mix = tokens
    ? tokensOf(stats, uncached)
    : contentOf(stats.mix, stats.bytes, known ? stats.sent : null, known ? stats.received : null);
  return <MixRing mix={mix} {...frame} />;
}

export function ContentMix({ mix, sent, received, ...frame }: Frame & { mix: number[]; sent: number; received: number }) {
  return <MixRing mix={contentOf(mix, sent + received, sent, received)} {...frame} />;
}

function MixRing({ mix: { parts, total, folds, format, flows }, height, children }: Frame & { mix: Mix }) {
  const [root, { width }] = useSize<HTMLDivElement>();
  const [head, fits] = useFitting<HTMLDivElement>(1, flows.join());
  const [selected, setSelected] = useState<string | null>(null);
  const [pointed, setPointed] = useState<string | null>(null);
  const [open, setOpen] = useState(false);

  const whole = Math.max(1, total ?? 0);
  const { slices, small } = folds ? foldSmall(parts, whole) : { slices: parts, small: [] };
  const rows = open ? [...slices, ...small] : slices;
  const body = height ?? Math.max(120, (slices.length + small.length) * 18);
  const part = [...slices, ...small].find(({ name }) => name === (pointed ?? selected));
  const lit = part && small.includes(part) ? FOLD : part?.name;

  // A narrow ring gives way to the longest name in the list.
  const size = Math.max(0, Math.min(160, body, width * 0.42, Math.max(96, width - 155)));
  const diameter = size - 14;
  // Two pixels between slices. The smallest ones stay visible.
  const gap = slices.filter(({ value }) => value > 0).length > 1 ? 2 / (Math.PI * diameter) : 0;
  const circle = { cx: size / 2, cy: size / 2, r: diameter / 2 };
  let start = gap / 2;

  return (
    <div className="mix" ref={root}>
      <div className="mix-head" ref={head}>
        {children}
        <span className="spacer" />
        <div className={fits ? "mix-totals digits" : "mix-totals stacked digits"}>
          {flows.map(([mark, value, help]) => (
            <span key={mark} title={help}>
              <span className="secondary">{mark}</span> {value}
            </span>
          ))}
        </div>
      </div>
      <div className="mix-body" style={{ height: body }}>
        <button
          className="mix-ring digits"
          style={{ width: size, fontSize: size < 110 ? 14 : size < 130 ? 15 : 17 }}
          title={selected ? "Show total" : ""}
          onClick={() => setSelected(null)}
        >
          {diameter > 0 && (
            <svg width={size} height={size} fill="none" strokeWidth={14} aria-hidden="true">
              {!total && <circle {...circle} stroke="var(--line)" />}
              {slices.map(({ name, tint, value }) => {
                if (!value) return null;
                const offset = -start;
                start += value / whole;
                return (
                  <circle
                    key={name}
                    {...circle}
                    stroke={lit && lit !== name ? "var(--line)" : `var(--${tint})`}
                    pathLength={1}
                    strokeDasharray={`${Math.max(0.002, value / whole - gap)} 1`}
                    strokeDashoffset={offset}
                  />
                );
              })}
            </svg>
          )}
          <b>{format(part ? part.value : total)}</b>
          <span className="hint cut">{part?.name ?? "Total"}</span>
        </button>
        <div className="mix-key">
          {rows.map(({ name, tint, value, help }) => {
            const fold = name === FOLD;
            const quiet = fold || small.some((other) => other.name === name);
            return (
              <button
                key={name}
                className={quiet ? "secondary" : undefined}
                style={{ height: Math.min(25, body / rows.length) }}
                title={help}
                aria-pressed={fold ? undefined : selected === name}
                aria-expanded={fold ? open : undefined}
                onMouseEnter={() => setPointed(name)}
                onMouseLeave={() => setPointed(null)}
                onClick={() => (fold ? setOpen(!open) : setSelected(selected === name ? null : name))}
              >
                {fold ? <Icon name="chevron.right" size={9} weight={2.2} /> : <i style={{ background: `var(--${tint})` }} />}
                <span className="cut">{name}</span>
                <span className="digits">{percent(value / whole, 1)}</span>
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
