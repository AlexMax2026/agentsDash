import { createContext, useContext, type ReactNode } from "react";
import { createPortal } from "react-dom";

export const ActionSlot = createContext<HTMLDivElement | null | undefined>(undefined);

/** Keep title-bar controls in the page's state and shortcut context. */
export function PageActions({ children }: { children: ReactNode }) {
  const slot = useContext(ActionSlot);
  if (slot === undefined) return children;
  return slot && createPortal(children, slot);
}
