import { CALENDAR_RANGES, HISTORY_RANGES, historyDate, historyRangeStart, historyRangeTitle } from "../format";
import { useApp } from "../state";
import { Icon } from "../icons";
import { usePopup } from "../popup";

export interface RangeItem<T> {
  value: T;
  title: string;
}

export function Fits({ wide, narrow }: { wide: string; narrow: string }) {
  return (
    <span className="fits" data-narrow={narrow}>
      <span>{wide}</span>
    </span>
  );
}

export function RangePicker<T extends string | number>({
  title,
  short,
  dates,
  items,
  value,
  context,
  onChoose,
}: {
  title: string;
  short: string;
  dates?: string;
  items: RangeItem<T>[];
  value: T;
  /** The picker closes when this changes. */
  context: string;
  onChoose: (value: T) => void;
}) {
  const { open, setOpen, root } = usePopup(context);
  return (
    <div className="range-picker range" ref={root}>
      <button
        className="tool"
        title={dates ?? "Time range"}
        aria-label={"Time range, " + title}
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Fits wide={title} narrow={short} />
        <Icon name="chevron.down" size={11} />
      </button>
      {open && (
        <div className="report-popup">
          {items.map((item) => (
            <button
              key={item.value}
              onClick={() => {
                onChoose(item.value);
                setOpen(false);
              }}
            >
              <span>{item.title}</span>
              {item.value === value && <Icon name="checkmark" size={13} />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** Activity shares its calendar dates with the metrics, independently of working hours. */
export function CalendarRangePicker({ showDates = false }: { showDates?: boolean }) {
  const { page, view, updateView } = useApp();
  const history = page === "history";
  const value = history ? view.historyRange : view.modelRange;
  const today = new Date();
  const dates = historyDate(historyRangeStart(value, today)) + " – " + historyDate(today);
  const picker = (
    <RangePicker
      title={historyRangeTitle(value)}
      short={value}
      dates={dates}
      items={HISTORY_RANGES.filter(({ key }) => !history || CALENDAR_RANGES.includes(key)).map(
        ({ key, title }) => ({ value: key, title }),
      )}
      value={value}
      context={page}
      onChoose={(key) =>
        updateView(
          history
            ? { historyRange: key, historyExplored: false, historyScope: "Full range", selectedDayMs: null }
            : { modelRange: key },
        )
      }
    />
  );
  return showDates ? <>{picker}<span className="hint digits">{dates}</span></> : picker;
}
