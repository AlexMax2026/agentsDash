import { createContext, useContext, type ReactNode } from "react";
import { createPortal } from "react-dom";

export const ActionSlot = createContext<HTMLDivElement | null | undefined>(undefined);

/** Keep the state, commands and shortcuts of a page together, even when its controls live in the title bar. */
export function PageActions({ children }: { children: ReactNode }) {
  const slot = useContext(ActionSlot);
  if (slot === undefined) return children;
  return slot && createPortal(children, slot);
}
