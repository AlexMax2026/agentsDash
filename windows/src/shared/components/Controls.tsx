import type { CSSProperties } from "react";
import { number } from "../format";
import { Icon, type IconName } from "../icons";

export function Segments<T extends string>({ label, items, value, onChange }: {
  label: string;
  items: readonly (T | readonly [T, string])[];
  value: T;
  onChange: (value: T) => void;
}) {
  return (
    <div className="segments" role="group" aria-label={label}>
      {items.map((item) => {
        const [key, title] = typeof item === "string" ? [item, item] : item;
        return (
          <button key={key} aria-pressed={key === value} onClick={() => onChange(key)}>
            {title}
          </button>
        );
      })}
    </div>
  );
}

export function Caption({ icon, title, count, size = 15 }: {
  icon: IconName;
  title: string;
  count?: number | null;
  /** A symbol wider than high needs more. */
  size?: number;
}) {
  return (
    <span className="caption title">
      <Icon name={icon} size={size} weight={size > 15 ? 1.1 : undefined} />
      {title}
      {count != null && <span className="count digits">{number(count)}</span>}
    </span>
  );
}

export function Glyph({ name, label, disabled, onClick }: {
  name: IconName;
  label: string;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button className="glyph" title={label} aria-label={label} disabled={disabled} onClick={onClick}>
      <Icon name={name} size={15} />
    </button>
  );
}

const tinted = (tint: string) => ({ "--tint": tint }) as CSSProperties;

export function Tag({ children, tint = "var(--aqua)", title }: { children: string; tint?: string; title?: string }) {
  return (
    <span className="tag" style={tinted(tint)} title={title}>
      {children}
    </span>
  );
}

export function Mark({ children, tint }: { children: string; tint: string }) {
  return (
    <span className="quiet" style={tinted(tint)}>
      {children}
    </span>
  );
}
