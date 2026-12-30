// SVG icons (redrawn after SF Symbols for Windows).
import type { CSSProperties } from "react";

const TRIANGLE =
  "M8 2.2c.45 0 .8.24 1.02.62l5 8.9c.5.9-.1 1.98-1.1 1.98H3.08c-1 0-1.6-1.08-1.1-1.98l5-8.9C7.2 2.44 7.55 2.2 8 2.2z";

const PATHS = {
  "sun.max": `<circle cx="8" cy="8" r="3.3"/><path d="M8 1v1m0 12v1M1 8h1m12 0h1M3 3l.8.8m8.4 8.4.8.8M3 13l.8-.8m8.4-8.4L13 3"/>`,
  "moon": `<path d="M14.3 9.6A6.5 6.5 0 0 1 6.4 1.7a6.5 6.5 0 1 0 7.9 7.9Z"/>`,
  "sidebar.left": `<rect x="1" y="2" width="14" height="12" rx="2.3"/><path d="M6 2.5v11M3.3 5h.4m-.4 3h.4m-.4 3h.4"/>`,
  "square.grid.2x2": `<rect x="1.5" y="1.5" width="5" height="5" rx="1.3"/><rect x="9.5" y="1.5" width="5" height="5" rx="1.3"/><rect x="1.5" y="9.5" width="5" height="5" rx="1.3"/><rect x="9.5" y="9.5" width="5" height="5" rx="1.3"/>`,
  "sparkles": `<path d="M6 3c.8 4.3 1.5 5 5.5 6-4 .9-4.7 1.6-5.5 6-.9-4.4-1.6-5.1-5.4-6C4.4 8 5.1 7.3 6 3ZM12.3 1v4.6M10 3.3h4.6M13 11.5v3m-1.5-1.5h3"/>`,
  "calendar": `<rect x="1.5" y="3" width="13" height="11.5" rx="2"/><path d="M5 1.4v3m6-3v3M2 6.5h12M5 9h.2m2.7 0h.2m2.7 0h.2M5 12h.2m2.7 0h.2"/>`,
  "memorychip": `<rect x="1" y="4" width="14" height="8" rx="1.5"/><path d="M4 7v2m4-2v2m4-2v2M4 12v2m4-2v2m4-2v2"/>`,
  "window.minimize": `<path d="M3 8h10"/>`,
  "window.maximize": `<rect x="3.5" y="3.5" width="9" height="9" rx="1.2"/>`,
  "window.restore": `<rect x="3.5" y="5.5" width="7" height="7" rx="1.2"/><path d="M5.5 5.3c0-1 .8-1.8 1.8-1.8h3.4c1 0 1.8.8 1.8 1.8v3.4c0 1-.8 1.8-1.8 1.8"/>`,
  "window.close": `<path d="m3.5 3.5 9 9m0-9-9 9"/>`,
  "line.3.horizontal.decrease": `<path d="M1 4h14M3.5 8h9M6 12h4"/>`,
  "slider.horizontal.3": `<path d="M1 3.5h8m4 0h2M1 8h2m4 0h8M1 12.5h6m4 0h4"/><circle cx="11" cy="3.5" r="1.8"/><circle cx="5" cy="8" r="1.8"/><circle cx="9" cy="12.5" r="1.8"/>`,
  "doc.on.doc": `<path d="M5 5V1h6l3 3v8h-4M11 1v3h3M2 5h5l3 3v7H2zM7 5v3h3"/>`,
  shield: `<path d="M8 1 2.3 3v4.2Q2.3 12 8 15q5.7-3 5.7-7.8V3zM5.6 7.6l1.8 1.9 3.2-3.6"/>`,
  "shield.lefthalf.filled": `<path d="M8 1 2 3v5q0 4 6 7 6-3 6-7V3Z"/><path fill="currentColor" d="M8 1 2 3v5q0 4 6 7Z"/>`,
  macwindow: `<rect x="1.5" y="3" width="13" height="10" rx="1.5"/><path d="M3.6 5h.2m1.3 0h.2m1.3 0h.2"/>`,
  power: `<path d="M8 1.5v6M4.7 3.6a5.6 5.6 0 1 0 6.6 0"/>`,
  "arrow.triangle.2.circlepath": `<path d="M2.1 8a5.9 5.9 0 0 0 11 3M13.9 8a5.9 5.9 0 0 0-11-3M.6 9.3l1.5-2 1.5 2m9-2.6 1.4 2 1.4-2"/>`,
  externaldrive: `<path d="M1 9 3 3h10l2 6M1 9h14v4H1zM12 11h1"/>`,
  folder: `<path d="M1.5 13V3h4.2l1.6 2h7.2v8z"/>`,
  trash: `<path d="M2 4h12M6 3V1h4v2M4 4v10h8V4M7 6v6M9 6v6"/>`,
  plus: `<path d="M8 2v12M2 8h12"/>`,
  globe: `<circle cx="8" cy="8" r="6.5"/><path d="M1.5 8h13M8 1.5c4 3.6 4 9.4 0 13-4-3.6-4-9.4 0-13z"/>`,
  "chevron.up": `<path d="m2 11 6-6 6 6"/>`,
  "chevron.down": `<path d="m2 5 6 6 6-6"/>`,
  "chevron.left": `<path d="M11 2 5 8l6 6"/>`,
  "chevron.right": `<path d="m5 2 6 6-6 6"/>`,
  "chevron.up.chevron.down": `<path d="m3 6 5-4.5L13 6m-10 4 5 4.5 5-4.5"/>`,
  "arrow.up.arrow.down": `<path d="M5 14V1.5L1.5 5M5 1.5 8 5m3-3v12.5L7.5 11m3.5 3.5 3.5-3.5"/>`,
  "arrow.turn.down.right": `<path d="M2 2v6q0 2 2 2h10m-4-4 4 4-4 4"/>`,
  return: `<path d="M14 3v5q0 2-2 2H2m4-4-4 4 4 4"/>`,
  xmark: `<path d="m3 3 10 10m0-10L3 13"/>`,
  shippingbox: `<path d="m1.5 4 6.5-3 6.5 3v8L8 15l-6.5-3zM8 15V7L1.5 4M8 7l6.5-3M5 2.5l6 3v2"/>`,
  "point.3.connected.trianglepath.dotted": `<circle cx="8" cy="3" r="2"/><circle cx="3" cy="13" r="2"/><circle cx="13" cy="13" r="2"/><path stroke-dasharray="1 3" d="m6 6-2 4m3 3h3m2-3-2-4"/>`,
  "square.stack.3d.up": `<path d="m1 5 7-4 7 4-7 4zM1 8l7 4 7-4M1 11l7 4 7-4"/>`,
  gauge: `<circle cx="8" cy="8" r="7"/><path d="M8 9l4-5M3 8h1m4-5v1m-4 8h8"/>`,
  cpu: `<rect x="2.7" y="2.7" width="10.6" height="10.6" rx="2"/><rect x="5.4" y="5.4" width="5.2" height="5.2" rx=".7"/><path d="M5.4.8v1.9M8 .8v1.9M10.6.8v1.9M5.4 13.3v1.9M8 13.3v1.9M10.6 13.3v1.9M.8 5.4h1.9M.8 8h1.9M.8 10.6h1.9M13.3 5.4h1.9M13.3 8h1.9M13.3 10.6h1.9"/>`,
  minus: `<path d="M3 8h10"/>`,
  "arrow.down.and.line.horizontal.and.arrow.up": `<path d="M8 1v4.6M5.8 3.6 8 5.8l2.2-2.2M8 15v-4.6m-2.2 2L8 10.2l2.2 2.2M2 8h12"/>`,
  "text.alignleft": `<path d="M2 3.5h12M2 6.5h8M2 9.5h12M2 12.5h8"/>`,
  "minus.circle": `<circle cx="8" cy="8" r="6.7"/><path d="M5 8h6"/>`,
  terminal: `<rect x="1" y="2" width="14" height="12" rx="1"/><path d="M3 5l2 2-2 2m4 0h3"/>`,
  sparkle: `<path d="M8 1Q8 8 15 8Q8 8 8 15Q8 8 1 8Q8 8 8 1Z"/>`,
  "questionmark.bubble.fill": `<path d="M4 12H2V2h12v10H8l-3 3v-3zM6 5a2 1.5 0 1 1 2 1.5V8m0 2v.1"/>`,
  "xmark.octagon.fill": `<path d="M5 1h6l4 4v6l-4 4H5l-4-4V5zM5 5l6 6M5 11l6-6"/>`,
  speedometer: `<path d="M3 13a6.8 6.8 0 1 1 10 0M8 10l4-5M8 4V3M3 8h1m8 0h1"/><circle cx="8" cy="10" r="1"/>`,
  "chart.line.downtrend.xyaxis": `<path d="M1 1v13h14M4 4l3 4 3-2 5 5M12 11h3V8"/>`,
  "chart.xyaxis.line": `<path d="M1 1v13h14M4 10l3-4 3 2 5-6"/>`,
  "waveform.path.ecg": `<path d="M.5 8h4l2-6 3 12 2-6h4"/>`,
  cube: `<path d="m1.5 4 6.5-3 6.5 3v8L8 15l-6.5-3zM8 15V7L1.5 4M8 7l6.5-3"/>`,
  "text.bubble": `<path d="M3 2h10q2 0 2 2v6q0 2-2 2H8l-4 3v-3H3q-2 0-2-2V4q0-2 2-2ZM4.5 5.5h7m-7 3h4"/>`,
  person: `<circle cx="8" cy="4.5" r="3.2"/><path d="M2 14c0-6 12-6 12 0z"/>`,
  "arrow.triangle.branch": `<path d="M7 14V3m0 7q6 0 6-6m-9 2 3-4 3 4"/>`,
  "wrench.and.screwdriver": `<path d="m2 2 12 12M3 4l-2-2 1-1 2 2M2 14l7-7c-1-3 1-6 4-6l-2 3 1 1 3-2c0 3-2 5-6 4"/>`,
  "doc.text": `<path d="M3 1h6l4 4v10H3ZM9 1v4h4M6 8h4m-4 3h4"/>`,
  magnifyingglass: `<circle cx="6.7" cy="6.7" r="5.1"/><path d="M10.5 10.5l4 4"/>`,
  "xmark.circle.fill": `<circle cx="8" cy="8" r="7" fill="currentColor" stroke="none"/><path stroke="var(--pane)" d="M5.5 5.5l5 5m0-5-5 5"/>`,
  "arrow.up.right": `<path d="M3 13 13 3M5 3h8v8"/>`,
  "arrow.up": `<path d="M8 13.5v-11M3.8 6.7 8 2.5l4.2 4.2"/>`,
  "arrow.down": `<path d="M8 2.5v11M3.8 9.3 8 13.5l4.2-4.2"/>`,
  "arrow.clockwise": `<path d="M13.3 9A5.4 5.4 0 1 1 8 3.5h2.2M8.2 1.2l2.3 2.3-2.3 2.3"/>`,
  ellipsis: `<g fill="currentColor" stroke="none"><circle cx="2.6" cy="8" r="1.5"/><circle cx="8" cy="8" r="1.5"/><circle cx="13.4" cy="8" r="1.5"/></g>`,
  "exclamationmark.triangle": `<path d="${TRIANGLE}"/><path d="M8 6.3v3.2M8 11.5v.05"/>`,
  "exclamationmark.triangle.fill": `<path fill="currentColor" stroke="none" fill-rule="evenodd" d="${TRIANGLE}M7.2 5.9h1.6l-.2 4H7.4zM8 10.6a.9.9 0 1 1 0 1.8.9.9 0 0 1 0-1.8z"/>`,
  "hand.raised.fill": `<path fill="none" stroke-width="1.75" d="M4.1 8.6V4.3M6.4 7.5V2.3M8.7 7.5V2M11 8V3.4"/><path fill="currentColor" stroke="none" d="M3.22 7h8.66v2.2l1.5-2.3c.6-.9 1.9-.2 1.4.8l-2.1 4.6c-.9 1.9-2.3 2.9-4.5 2.9-3.1 0-4.96-1.9-4.96-4.9z"/>`,
  clock: `<circle cx="8" cy="8" r="6"/><path d="M8 4.4V8H5.2"/>`,
  "stop.circle": `<circle cx="8" cy="8" r="6"/><rect x="5.9" y="5.9" width="4.2" height="4.2" rx=".6" fill="currentColor" stroke="none"/>`,
  checkmark: `<path d="M3.3 8.7l3.1 3.8 6.3-9"/>`,
  ticket: `<path d="M1 3.5h14v3a1.5 1.5 0 0 0 0 3v3H1v-3a1.5 1.5 0 0 0 0-3zM5 6h6v4H5z"/>`,
  "stop.fill": `<rect x="1.8" y="1.8" width="12.4" height="12.4" rx="1.8" fill="currentColor" stroke="none"/>`,
  "play.fill": `<path fill="currentColor" stroke="none" d="M4 3.2c0-.8.8-1.2 1.5-.8l7.3 4.5c.7.4.7 1.4 0 1.8l-7.3 4.6c-.7.4-1.5 0-1.5-.8z"/>`,
  "pause.circle.fill": `<path fill="currentColor" stroke="none" fill-rule="evenodd" d="M8 1.5a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13zM5.7 5.2v5.6h1.5V5.2zm3.1 0v5.6h1.5V5.2z"/>`,
  "info.circle": `<circle cx="8" cy="8" r="6"/><path d="M8 7.3v3.7M8 4.9v.05"/>`,
  desktopcomputer: `<rect x="1.1" y="2" width="13.8" height="10" rx="1.3" fill="currentColor" fill-opacity=".25"/><path fill="currentColor" stroke="none" d="M.6 9.6h14.8v1.3c0 .9-.7 1.6-1.6 1.6H10l.4 1.5c.1.5-.1.8-.6.8H6.2c-.5 0-.7-.3-.6-.8L6 12.5H2.2c-.9 0-1.6-.7-1.6-1.6z"/>`,
  gearshape: `<circle cx="8" cy="8" r="2"/><path d="M6.9 1.8h2.2l.4 1.7 1.1.5 1.5-.9 1.6 1.6-.9 1.5.5 1.1 1.7.4v2.2l-1.7.4-.5 1.1.9 1.5-1.6 1.6-1.5-.9-1.1.5-.4 1.7H6.9l-.4-1.7-1.1-.5-1.5.9-1.6-1.6.9-1.5-.5-1.1L1 9.1V6.9l1.7-.4.5-1.1-.9-1.5 1.6-1.6 1.5.9 1.1-.5z" transform="translate(.8 .8) scale(.9)"/>`,
};

export type IconName = keyof typeof PATHS;

export function Icon({
  name,
  size = 14,
  weight = 1.6,
  className,
  style,
}: {
  name: IconName;
  size?: number;
  weight?: number;
  className?: string;
  style?: CSSProperties;
}) {
  return (
    <svg
      className={className ? `icon ${className}` : "icon"}
      width={size}
      height={size}
      viewBox="0 0 16 16"
      strokeWidth={weight}
      style={style}
      aria-hidden="true"
      dangerouslySetInnerHTML={{ __html: PATHS[name] }}
    />
  );
}
