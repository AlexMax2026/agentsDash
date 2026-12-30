import { Blank } from "../../shared/components/Blank";
import { GroupName } from "../../shared/components/SeriesMark";
import { compact, formattedStat, minutes, number, quantity, shortBytes } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { agentName } from "../../shared/rules";
import { useApp, type HistoryOrder } from "../../shared/state";
import type { Breakdown, Stats } from "../../shared/types";
import { hourlyMetric, measureOf, rowColor, selectOrder, sortRows } from "./calendar";

const COLUMNS = [["Bytes", "Content"], ["Tokens", "Tokens"], ["Active time", "Active time"], ["Sessions", "Sessions"]] as const;

/** The agents or models of a period. A row filters the page. Beside the hours of a day, only the metric is listed. */
export function RankList({ total, apps, models, narrow = false }: {
  total: Stats;
  apps: Breakdown[];
  models: Breakdown[];
  narrow?: boolean;
}) {
  const { filters, selectFilter, updateView, view } = useApp();
  const { historyGroup, historyMetric, historyOrder } = view;
  const byApp = historyGroup === "App";
  const group = byApp ? "Agent" : "Model";
  const key = byApp ? "app" : "model";
  const metric = narrow ? hourlyMetric(view) : historyMetric;
  const order = historyOrder ?? { column: historyMetric, ascending: false };
  const groups = byApp ? apps : models;
  const rows = narrow
    ? [...groups].sort((a, b) => quantity(b.stats, metric) - quantity(a.stats, metric))
    : sortRows(groups, order, byApp);
  const whole = Math.max(1, quantity(total, metric));
  const head = (column: HistoryOrder["column"], title: string) => (
    <Head key={column} column={column} title={title} order={order} onOrder={(next) => updateView({ historyOrder: next })} />
  );
  return (
    <section className={narrow ? "ranks narrow" : "ranks"}>
      <div className="bar">
        <b>{narrow ? group + "s" : group + " breakdown"}</b>
        <span className="spacer" />
        <span className="hint">{narrow ? "Select to filter" : "Bars show " + measureOf(historyMetric)}</span>
      </div>
      <div className="hairline" />
      {!narrow && (
        <>
          <div className="rank heads">
            {head("name", group)}
            {COLUMNS.map(([column, title]) => head(column, title))}
          </div>
          <div className="hairline" />
        </>
      )}
      {/* Another order starts at its first row. */}
      <div className="rows digits" key={narrow ? undefined : order.column + order.ascending}>
        {rows.map(({ name, stats }) => (
          <button
            key={name}
            className="rank"
            aria-pressed={name !== "" && filters[key] === name}
            onClick={() => name && selectFilter(key, filters[key] === name ? "" : name)}
          >
            <span className="who" title={agentName(name)}>
              <span>
                <GroupName name={name} byApp={byApp} />
                {narrow && <span>{formattedStat(stats, metric)}</span>}
              </span>
              <span className="track">
                <i
                  style={{
                    width: `${Math.min(100, (100 * quantity(stats, metric)) / whole)}%`,
                    background: rowColor(name, byApp),
                  }}
                />
              </span>
            </span>
            {!narrow && (
              <>
                <span>{shortBytes(stats.bytes)}</span>
                <span>{compact(stats.tokens, 4)}</span>
                <span>{minutes(stats.minutes)}</span>
                <span>{number(stats.threads)}</span>
              </>
            )}
          </button>
        ))}
        {!rows.length && (
          <Blank icon="waveform.path.ecg" title="No indexed events" reason="Try another period or adjust the filters." />
        )}
      </div>
    </section>
  );
}

function Head({ column, title, order, onOrder }: {
  column: HistoryOrder["column"];
  title: string;
  order: HistoryOrder;
  onOrder: (order: HistoryOrder) => void;
}) {
  const sorted = order.column === column;
  const next = selectOrder(order, column);
  return (
    <button
      className={sorted ? "aqua" : undefined}
      aria-pressed={sorted}
      title={`Sort by ${title.toLowerCase()} in ${next.ascending ? "ascending" : "descending"} order`}
      onClick={() => onOrder(next)}
    >
      {title}
      <Icon name={!sorted ? "chevron.up.chevron.down" : order.ascending ? "chevron.up" : "chevron.down"} size={11} />
    </button>
  );
}
