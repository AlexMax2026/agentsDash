export interface Part {
  name: string;
  value: number;
  color: string;
  title?: string;
}

export function PartsBar({ parts, least = 4 }: { parts: Part[]; least?: number }) {
  const shown = parts.filter(({ value }) => value > 0);
  const total = shown.reduce((sum, { value }) => sum + value, 0);
  return (
    <span className="parts-bar" role="img" aria-label={shown.map(({ name, title }) => title ?? name).join(", ")}>
      {shown.map(({ name, value, color, title }) => (
        <i key={name} title={title} style={{ flex: `${(100 * value) / total} 0 ${least}px`, background: color }} />
      ))}
    </span>
  );
}
