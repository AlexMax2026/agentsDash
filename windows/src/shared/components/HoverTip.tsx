import { useLayoutEffect, useRef, useState } from "react";

export interface TipContent {
  title: string;
  rows: { label: string; value: string; swatch?: string; valueColor?: string }[];
  note?: string;
  compact?: boolean;
}

export function HoverTip({
  content,
  x,
  y,
}: {
  content: TipContent | null;
  x: number;
  y: number;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x + 14, top: y + 14 });

  useLayoutEffect(() => {
    if (!content || !ref.current) return;
    // Measure the final size even while the tip scales in.
    const { offsetWidth: width, offsetHeight: height } = ref.current;
    const w = window.innerWidth;
    const h = window.innerHeight;
    const left = x + 14 + width + 8 <= w ? x + 14 : Math.max(8, x - 14 - width);
    const top = y + 14 + height + 8 <= h ? y + 14 : Math.max(8, y - 14 - height);
    setPos({ left, top });
  }, [content, x, y]);

  if (!content) return null;
  return (
    <div ref={ref} className={content.compact ? "tip compact" : "tip"} style={{ left: pos.left, top: pos.top }}>
      <b>{content.title}</b>
      {content.rows.map((row, idx) => (
        <div className={row.swatch ? "tip-row marked" : "tip-row"} key={idx}>
          <span className="secondary">
            {row.swatch && <i style={{ background: row.swatch }} />}
            {row.label}
          </span>
          <span style={{ color: row.valueColor }}>{row.value}</span>
        </div>
      ))}
      {content.note && <span className="secondary">{content.note}</span>}
    </div>
  );
}
