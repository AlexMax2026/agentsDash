import { Glyph } from "../../shared/components/Controls";
import { addDays, historyRangeStart, midnight } from "../../shared/format";
import { useApp, type ViewSelection } from "../../shared/state";

export function useSelection() {
  const { updateView, view: { historyRange, selectedDayMs } } = useApp();
  const today = midnight(new Date());
  const start = historyRangeStart(historyRange, today);
  const within = (day: number) => new Date(Math.min(Number(today), Math.max(Number(start), day)));
  return {
    start,
    today,
    chosen: within(selectedDayMs ?? Number(today)),
    /** Today is not kept, so that the page follows the date. A day that is explored stays the same. */
    select(day: Date, change: Partial<ViewSelection> & Pick<ViewSelection, "historyExplored">) {
      const chosen = Number(within(Number(day)));
      updateView({ ...change, selectedDayMs: chosen === Number(today) && !change.historyExplored ? null : chosen });
    },
  };
}

/** The filters that every read of the page has. The gateway takes no others. */
export function useFilters() {
  const { filters: { app, model, project }, search } = useApp();
  return { app, model, project, search };
}

export function useStatisticsFilters() {
  const { filters: { computer } } = useApp();
  return { ...useFilters(), computer };
}

export function DayStepper() {
  const { view: { historyExplored } } = useApp();
  const { chosen, select, start, today } = useSelection();
  const step = (days: number) => () => select(addDays(chosen, days), { historyExplored });
  return (
    <span className="stepper">
      {chosen > start && <Glyph name="chevron.left" label="Previous day" onClick={step(-1)} />}
      {chosen < today && <Glyph name="chevron.right" label="Next day" onClick={step(1)} />}
    </span>
  );
}
