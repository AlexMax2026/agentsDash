import type { ReactNode } from "react";
import { createPortal } from "react-dom";
import { useEscape } from "../escape";

export function Sheet({ className, label, close, children }: {
  className: string;
  label: string;
  close: () => void;
  children: ReactNode;
}) {
  useEscape(true, close);
  // Escape page and parent-sheet clipping.
  return createPortal(
    <div
      className="modal-backdrop"
      // React also passes the press on to the component that opened the sheet.
      onMouseDown={(event) => {
        event.stopPropagation();
        if (event.target === event.currentTarget) close();
      }}
    >
      <div className={"sheet " + className} role="dialog" aria-modal="true" aria-label={label}>
        {children}
      </div>
    </div>,
    document.body,
  );
}

/** Omitting act shows a dismiss-only message. */
export function Confirm({ title, children, action, danger = false, act, secondary, close }: {
  title: string;
  children: ReactNode;
  action: string;
  danger?: boolean;
  act?: () => void;
  secondary?: { label: string; act: () => void };
  close: () => void;
}) {
  return (
    <Sheet className="confirm" label={title} close={close}>
      <b className="title">{title}</b>
      <p>{children}</p>
      <div className="head">
        <span className="spacer" />
        {act && <button className="command" autoFocus={danger} onClick={() => {
          close();
          secondary?.act();
        }}>{secondary?.label ?? "Cancel"}</button>}
        <button
          className={danger ? "command danger" : "command filled"}
          autoFocus={!danger}
          onClick={() => {
            close();
            act?.();
          }}
        >
          {action}
        </button>
      </div>
    </Sheet>
  );
}
