import { useLayoutEffect, useRef, useState } from "react";
import { Blank, FirstRead } from "../../shared/components/Blank";
import { Caption, Segments } from "../../shared/components/Controls";
import { UsageMix } from "../../shared/components/MixRing";
import { ModelTable, tableColumns } from "../../shared/components/ModelTable";
import { Trend, type TrendSeries } from "../../shared/components/Trend";
import { compact, countLabel, dollars, percent, quantity } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { cachedShare, costOf, costShares, COST_NOTE } from "../../shared/models";
import { shortModelName } from "../../shared/rules";
import { useSize } from "../../shared/size";
import { useApp } from "../../shared/state";
import type { Report, SessionRow } from "../../shared/types";
import { partOf, uncachedOf, type Family, type Part } from "./family";

const PARTS: [Part, string][] = [["all", "Whole session"], ["main", "Main agent"], ["subagents", "Subagents"]];

/** With subagents, the chart and mix show the chosen part, while model costs split into Main and Sub. */
export function SessionSummary({ row, family, part, onPart, report, issue, width }: {
  row: SessionRow;
  /** Only for a session with subagents. */
  family?: Family;
  part: Part;
  onPart: (part: Part) => void;
  report: Report | null;
  issue: string | null;
  width: number;
}) {
  const { updateView, view: { modelOrder } } = useApp();
  const models = report?.modelUsage ?? [];
  // A session without subagents and a subagent keep the figures of their list row.
  const chosen = !family ? row.stats : report ? partOf(report, part).total : family.stats;
  const uncached = family ? uncachedOf(chosen) : row.uncached;
  const [mix, { height }] = useSize<HTMLDivElement>();
  const [preference, setPreference] = useState<boolean | null>(null);
  const [fits, setFits] = useState(false);
  const toggle = useRef<HTMLButtonElement>(null);
  const sheet = useRef<HTMLElement>(null);
  const open = preference ?? fits;

  // Keep three full calls visible by default. A manual choice lasts for this session.
  useLayoutEffect(() => {
    const table = sheet.current;
    if (!table || preference !== null) return;
    const content = table.parentElement!;
    const measure = () => {
      const call = content.querySelector<HTMLElement>(".call[data-event]");
      const extra = table.firstElementChild!.getBoundingClientRect().height - table.getBoundingClientRect().height;
      const end = call
        ? call.getBoundingClientRect().top - content.getBoundingClientRect().top + content.scrollTop + call.getBoundingClientRect().height * 3
        : content.lastElementChild!.getBoundingClientRect().bottom - content.getBoundingClientRect().top + content.scrollTop;
      setFits(end + extra <= content.getBoundingClientRect().height);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(content);
    observer.observe(content.lastElementChild!);
    // The trace can arrive after the model report and replace the placeholder.
    const changes = new MutationObserver(() => {
      observer.disconnect();
      observer.observe(content);
      observer.observe(content.lastElementChild!);
    });
    changes.observe(content, { childList: true });
    return () => {
      changes.disconnect();
      observer.disconnect();
    };
  }, [width, height, models.length, preference]);
  return (
    <>
      {models.length > 0 && width > 0 && (
        <>
          <div className="model-controls">
            {family && <Segments label="Scope" items={PARTS} value={part} onChange={onPart} />}
            <button ref={toggle} className="model-summary line" aria-expanded={open} aria-controls="models-table"
              onClick={() => setPreference(!open)}>
              <Icon name="chevron.right" size={12} />
              <b>{countLabel(models.length, "model")}</b>
              <span className="hint cut">{models.map(({ name }) => shortModelName(name)).join(" · ")}</span>
              <span className="model-total digits">{chosen.tokens === null ? "—" : compact(chosen.tokens)} tokens</span>
              <span className="secondary digits" title={COST_NOTE}>
                {family ? dollars(costOf(chosen))
                  : models.some(({ stats }) => stats.estimate) ? dollars(costShares(models).usd) : "Unpriced"}
              </span>
            </button>
            {preference !== null && (
              <button className="command" title="Fit models to available height" onClick={() => {
                setPreference(null);
                toggle.current?.focus({ preventScroll: true });
              }}>Auto</button>
            )}
          </div>
          <section ref={sheet} id="models-table" className="session-models" aria-label="Models in this session" inert={!open}>
            <ModelTable
              models={models}
              columns={tableColumns(width, { session: true })}
              order={modelOrder}
              onOrder={(order) => updateView({ modelOrder: order })}
            />
          </section>
          <div className="hairline" />
        </>
      )}
      <div className="session-usage">
        <div className="session-trend">
          {report ? (
            <UsageTrend report={report} part={part} family={!!family && !!report.subagents} />
          ) : issue ? (
            <Blank icon="exclamationmark.triangle" title="Could not read this session" reason={issue} />
          ) : (
            <FirstRead>Reading the usage…</FirstRead>
          )}
        </div>
        <div className="session-mix">
          <div className="mix-size" ref={mix}>
            <UsageMix stats={chosen} tokens uncached={uncached} height={Math.max(116, height - 35)}>
              <b>Tokens</b>
            </UsageMix>
          </div>
        </div>
      </div>
    </>
  );
}

function UsageTrend({ report, part, family }: { report: Report; part: Part; family: boolean }) {
  const { updateView, view: { sessionChart: { logarithmic } } } = useApp();
  const { points, total } = partOf(report, part);
  const groups: [Part, string, string][] = [["main", "Main agent", "var(--main)"], ["subagents", "Subagents", "var(--sub)"]];
  const series: (TrendSeries & { total: number })[] = family
    ? groups.filter(([key]) => part === "all" || key === part).map(([key, name, color]) => {
        const shown = partOf(report, key);
        return { name, color, values: shown.points.map(({ stats }) => stats.tokens ?? 0), total: shown.total.tokens ?? 0 };
      })
    : ["Input", "Output"].map((name, i) => ({
        name, color: i ? "var(--sub)" : "var(--main)", total: quantity(total, name),
        values: points.map(({ stats }) => quantity(stats, name)),
      }));
  return (
    <>
      <div className="line">
        <Caption icon="chart.xyaxis.line" title="Usage" />
        <span className="hint">tok/min</span>
        {!family && <div className="segments log">
          <button aria-label="Logarithmic Y-axis" aria-pressed={logarithmic} title="Logarithmic token scale"
            onClick={() => updateView({ sessionChart: { logarithmic: !logarithmic } })}>L</button>
        </div>}
        <span className="spacer" />
        <span className="hit-key digits">Cache hit rate {percent(cachedShare(total), 1)}</span>
      </div>
      <div className="line legend digits">
        {series.map(({ name, color, total: sum }) => (
          <span key={name}><i style={{ background: color }} /><span className="secondary">{name}</span>{"  "}{compact(sum, 4)}</span>
        ))}
      </div>
      <Trend key={part} points={points} total={total} series={series} metric="Tokens"
        logarithmic={!family && logarithmic} />
    </>
  );
}
