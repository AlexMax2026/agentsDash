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
  // A sheet can open from inside of a page or of another sheet, whose containers would hold it.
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

/** A question before something that cannot be undone. A message has no `act`, and its only button closes it. */
export function Confirm({ title, children, action, danger = false, act, close }: {
  title: string;
  children: ReactNode;
  action: string;
  danger?: boolean;
  act?: () => void;
  close: () => void;
}) {
  return (
    <Sheet className="confirm" label={title} close={close}>
      <b className="title">{title}</b>
      <p>{children}</p>
      <div className="head">
        <span className="spacer" />
        {act && <button className="command" autoFocus={danger} onClick={close}>Cancel</button>}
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
