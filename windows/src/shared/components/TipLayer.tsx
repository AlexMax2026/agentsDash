import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { HoverTip, type TipContent } from "./HoverTip";

interface TipControls {
  show: (content: TipContent, event: MouseEvent) => void;
  hide: () => void;
}
const Tips = createContext<TipControls>({ show: () => {}, hide: () => {} });

/** Holds the one tip of a page. While the pointer moves, only the tip is drawn again. */
export function TipLayer({ children }: { children: ReactNode }) {
  const [shown, setShown] = useState<{ content: TipContent; x: number; y: number; source: Element } | null>(null);
  const controls = useMemo<TipControls>(
    () => ({
      show: (content, { clientX: x, clientY: y, currentTarget: source }) => setShown({ content, x, y, source }),
      hide: () => setShown(null),
    }),
    [],
  );
  useEffect(() => {
    if (!shown) return;
    // A refresh can remove what the pointer is on, and then no event tells that it left.
    const check = () => {
      if (!shown.source.isConnected) setShown(null);
    };
    window.addEventListener("pointermove", check);
    return () => window.removeEventListener("pointermove", check);
  }, [shown]);
  return (
    <Tips.Provider value={controls}>
      {children}
      <HoverTip content={shown?.content ?? null} x={shown?.x ?? 0} y={shown?.y ?? 0} />
    </Tips.Provider>
  );
}

export const useTips = () => useContext(Tips);

export function useTip() {
  const { hide, show } = useTips();
  return useCallback(
    (content: (event: MouseEvent) => TipContent) => ({
      onMouseMove: (event: MouseEvent) => show(content(event), event),
      onMouseLeave: hide,
    }),
    [hide, show],
  );
}

export function tipOf(title: string, rows: [string, string][], note?: string): TipContent {
  return { title, rows: rows.map(([label, value]) => ({ label, value })), note };
}
