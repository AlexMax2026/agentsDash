import { Fragment, useLayoutEffect, useRef, type KeyboardEvent } from "react";
import { Icon } from "../icons";
import { usePopup } from "../popup";
import { useApp } from "../state";
import { direction, monitorFields, selectOrder, sortLabel } from "../monitorOrder";

export function MonitorSortPicker() {
  const { view: { monitorOrder: order, monitorUnit }, updateView } = useApp();
  const { open, setOpen, root } = usePopup("monitor-sort");
  const trigger = useRef<HTMLButtonElement>(null);
  const priced = monitorUnit === "cost";
  const grouped = order.field === "status";
  const label = sortLabel(order.field, priced);
  const reverse = selectOrder(order, order.field);
  useLayoutEffect(() => {
    if (open) root.current?.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus();
  }, [open, root]);

  function navigate(event: KeyboardEvent) {
    if (!open) {
      if (event.target === trigger.current && ["ArrowUp", "ArrowDown"].includes(event.key)) {
        event.preventDefault();
        setOpen(true);
      }
      return;
    }
    if (event.key === "Escape" || event.key === "Tab") {
      if (event.key === "Escape") event.preventDefault();
      trigger.current?.focus();
      setOpen(false);
      return;
    }
    const items = [...root.current!.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]')];
    const index = items.indexOf(event.target as HTMLButtonElement);
    const keys: Record<string, number> = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: items.length - 1 };
    if (Object.hasOwn(keys, event.key)) {
      event.preventDefault();
      items[(keys[event.key] + items.length) % items.length].focus();
    }
  }

  return (
    <div className={grouped ? "monitor-sort" : "monitor-sort selected"} ref={root} onKeyDown={navigate}
      onBlur={event => { if (!event.currentTarget.contains(event.relatedTarget)) setOpen(false); }}>
      <button
        className="tool"
        ref={trigger}
        aria-label={`Sort sessions by ${label}, ${direction(order)}`}
        title="Sort sessions"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {grouped && <Icon name="arrow.up.arrow.down" size={13} />}
        {label}<Icon name="chevron.down" size={10} />
      </button>
      {!grouped && (
        <button className="tool reverse" title={"Reverse order · " + direction(reverse)}
          aria-label={"Reverse order · " + direction(reverse)}
          onClick={() => { setOpen(false); updateView({ monitorOrder: reverse }); }}>
          <Icon name={order.ascending ? "arrow.up" : "arrow.down"} size={12} weight={2} />
        </button>
      )}
      {open && (
        <div className="report-popup" role="menu" aria-label="Sort sessions by">
          <div className="hint">Sort sessions by</div>
          {monitorFields.map(field => {
            const active = field === order.field;
            const choice = active ? order : selectOrder(order, field);
            return (
              <Fragment key={field}>
                {["prompt", "project", "running"].includes(field) && <hr />}
                <button role="menuitemradio" aria-checked={active} tabIndex={-1} onClick={() => {
                  trigger.current?.focus();
                  setOpen(false);
                  if (!active) updateView({ monitorOrder: choice });
                }}>
                  <span>{active && <Icon name="checkmark" size={13} weight={2} />}</span>
                  {sortLabel(field, priced)}
                  <span className="secondary">{direction(choice)}</span>
                </button>
              </Fragment>
            );
          })}
        </div>
      )}
    </div>
  );
}

export function MonitorColumn({ field }: { field: "title" | "elapsed" | "context" | "usage" }) {
  const { view: { monitorOrder: order, monitorUnit }, updateView } = useApp();
  const active = field === order.field, next = selectOrder(order, field);
  const label = sortLabel(field, monitorUnit === "cost");
  const name = field === "title" ? "Session" : field === "elapsed" ? "Now" : label;
  const action = (active ? "Reverse order" : "Sort by " + label) + " · " + direction(next);
  const numeric = field === "context" || field === "usage";
  return (
    <button
      className={numeric ? "column-sort numeric" : "column-sort"}
      aria-label={name + ", " + action}
      aria-pressed={active}
      title={action + (field === "usage" ? "\nSince each session started, subagents included" : "")}
      onClick={() => updateView({ monitorOrder: next })}
    >
      {name}
      <Icon name={active ? (order.ascending ? "arrow.up" : "arrow.down") : "chevron.up.chevron.down"}
        size={active ? 12 : 11} weight={active ? 2 : 1.6} />
    </button>
  );
}
