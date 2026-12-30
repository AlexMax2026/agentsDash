import { useEffect, useLayoutEffect, useRef } from "react";

const closers: (() => void)[] = [];

function press(event: KeyboardEvent) {
  if (event.key !== "Escape" || event.defaultPrevented) return;
  event.preventDefault();
  closers.at(-1)!();
}

/** Escape closes what opened last, and nothing below it. */
export function useEscape(open: boolean, close: () => void) {
  const latest = useRef(close);
  useLayoutEffect(() => {
    latest.current = close;
  });
  useEffect(() => {
    if (!open) return;
    const closer = () => latest.current();
    closers.push(closer);
    window.addEventListener("keydown", press);
    return () => {
      closers.splice(closers.indexOf(closer), 1);
      if (!closers.length) window.removeEventListener("keydown", press);
    };
  }, [open]);
}
