import { CalendarRangePicker } from "../../shared/components/RangePicker";
import { useApp } from "../../shared/state";
import { CalibrationBar } from "./CalibrationBar";
import { DayBar, DayPage } from "./DayPage";
import { Gateway } from "./Gateway";
import { RangePage } from "./RangePage";

export function HistoryPage() {
  const { view: { historyExplored, historySource } } = useApp();
  const gateway = historySource === "Gateway";
  const explored = historyExplored && !gateway;
  return (
    <div className="history-page">
      {explored ? <DayBar /> : <CalibrationBar />}
      {!explored && <div className="hairline" />}
      {!gateway && (
        <div className="line calendar-range">
          <b>Calendar</b>
          <CalendarRangePicker showDates />
        </div>
      )}
      {gateway ? <Gateway /> : explored ? <DayPage /> : <RangePage />}
    </div>
  );
}
