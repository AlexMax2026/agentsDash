import { useEffect, useRef, useState } from "react";
import { useEscape } from "./escape";

/** A popup closes with a press outside of it, with Escape, and when `context` changes. */
export function usePopup(context: string) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => setOpen(false), [context]);
  useEscape(open, () => setOpen(false));
  useEffect(() => {
    if (!open) return;
    const press = (event: MouseEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", press, true);
    return () => window.removeEventListener("mousedown", press, true);
  }, [open]);
  return { open, setOpen, root };
}
