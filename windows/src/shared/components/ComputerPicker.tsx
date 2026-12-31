import { compactComputerName, HERE, nameOf } from "../computers";
import { Icon } from "../icons";
import { usePopup } from "../popup";
import { useApp } from "../state";

export function ComputerPicker() {
  const { computers, filters: { computer: chosen }, page, selectFilter } = useApp();
  const { open, setOpen, root } = usePopup(page);
  if (computers.length < 2) return null;
  const selected = chosen && computers.some(c => c.here && c.id === chosen) ? HERE : chosen;
  const title = selected ? nameOf(computers, selected) : "All computers";
  const items = [["", "All computers"], ...computers.map(({ here, id, name }) => [here ? HERE : id, name])];
  return (
    <div className="range-picker computers" ref={root}>
      <button
        className={chosen ? "tool aqua" : "tool"}
        title={page === "sessions" ? `${title} · Open calls and steps on either computer. Original text stays on the computer that recorded it.`
          : page === "overview" ? "Computer for Live, breakdown, trends and sessions · " + title : title}
        data-short={page === "overview" ? compactComputerName(computers, selected) : selected ? title?.slice(0, 4) : "All"}
        aria-label="Computer"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon name="desktopcomputer" size={14} weight={1.3} />
        <span className={chosen ? "cut" : "all"}>{title}</span>
        <Icon name="chevron.down" size={11} />
      </button>
      {open && (
        <div className="report-popup">
          {items.map(([id, name]) => (
            <button
              key={id}
              onClick={() => {
                selectFilter("computer", id);
                setOpen(false);
              }}
            >
              <span>{name}</span>
              {id === selected && <Icon name="checkmark" size={13} />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
