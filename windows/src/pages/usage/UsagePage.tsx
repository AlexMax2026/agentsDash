import { PageActions } from "../../shared/components/PageActions";
import { Fragment, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { readUsage } from "../../shared/bridge";
import { Blank, FirstRead } from "../../shared/components/Blank";
import { RangePicker } from "../../shared/components/RangePicker";
import { rangeTitle, shortRange, usageRanges } from "../../shared/timeline";
import { Segments } from "../../shared/components/Controls";
import { TipLayer } from "../../shared/components/TipLayer";
import { useLimitsRefresh } from "../../shared/limits";
import { useRead } from "../../shared/read";
import { Icon } from "../../shared/icons";
import { useSize } from "../../shared/size";
import { useApp } from "../../shared/state";
import type { LimitsReport } from "../../shared/types";
import { usageAxis } from "./axis";
import { LimitChart } from "./LimitChart";
import { LimitEstimate } from "./LimitEstimate";
import { LimitSummary } from "./LimitSummary";
import { LimitTable } from "./LimitTable";
import type { Unit } from "./limits";

const ELSEWHERE = "Usage on computers without agentsDash makes the full limit look smaller.";

export function UsagePage() {
  const { updateView, view: { usageUnit: unit } } = useApp();
  const { answer: report, issue } = useReport();
  useLimitsRefresh();
  return (
    <>
      <PageActions>
        <Segments
          label="Unit"
          items={[["tokens", "Tokens"], ["cost", "API value"]]}
          value={unit}
          onChange={(usageUnit) => updateView({ usageUnit })}
        />
        <span className="usage-trend-key" title="7-day limit estimated from the preceding 72 hours">
          <svg aria-hidden="true" width="18" height="14" viewBox="0 0 18 14">
            <path d="M1 11L6 6L10 8L16 2" fill="none" stroke="currentColor" strokeWidth={1.8} strokeLinejoin="round" />
            <circle cx={16} cy={2} r={2} fill="currentColor" />
          </svg>
          7d estimate
        </span>
      </PageActions>
      <Limits report={report} issue={issue} unit={unit} />
    </>
  );
}

function Limits({ report, issue, unit }: { report: LimitsReport | null; issue: string | null; unit: Unit }) {
  if (!report) {
    return issue ? (
      <Blank icon="exclamationmark.triangle" title="Could not read the limits" reason={issue} />
    ) : (
      <FirstRead>Reading the limits…</FirstRead>
    );
  }
  if (!report.agents.length) {
    return (
      <Blank
        icon="chart.line.downtrend.xyaxis"
        title="No limits yet"
        reason="The agents are asked every few minutes while they work. Their answers appear here."
      />
    );
  }
  return <UsageRows report={report} unit={unit} />;
}

function UsageRows({ report, unit }: { report: LimitsReport; unit: Unit }) {
  const { computers, timeline, usageFocus, setUsageFocus } = useApp();
  const [page, { height }] = useSize<HTMLDivElement>();
  const history = useRef<HTMLElement>(null);
  const target = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!usageFocus) return;
    target.current?.focus({ preventScroll: true });
    target.current?.scrollIntoView({ block: "nearest" });
    setUsageFocus(null);
  }, [usageFocus, setUsageFocus]);
  const toggled = useRef<string | null>(null);
  const [all, setAll] = useState(false);
  const [expanded, setExpanded] = useState<string[]>([]);
  const axis = useMemo(() => usageAxis(report, timeline.minutes), [report, timeline.minutes]);
  const rows = all ? report.past : report.past.filter((row) => row.current || row.comparable);
  const count = report.agents.length;
  // Reserve the heading and history once. In short windows the plots stay readable and the history scrolls.
  const available = Math.floor((height - 34 - (rows.length + 1) * 28 - 52 - count - 1) / count);
  const compact = available < 196;
  const inset = compact ? 5 : 12;
  const chart = Math.min(314, Math.max(compact ? 166 : 172, available - inset * 2));
  const layout = { "--chart-height": chart + "px", "--row-inset": inset + "px" } as CSSProperties;
  return (
    <TipLayer>
      <div className={compact ? "usage-page compact" : "usage-page"} ref={page} style={layout}>
        <div ref={timeline.attach}>
          <div className="usage-head">
            <div className="limit-range">
              <b className="hint">Limits</b>
              <RangePicker
                title={rangeTitle(timeline.minutes, true)}
                short={shortRange(timeline.minutes)}
                items={usageRanges.map((value) => ({ value, title: rangeTitle(value, true) }))}
                value={timeline.minutes}
                context="usage"
                onChoose={timeline.choose}
              />
            </div>
            <LimitKey unit={unit} bar={axis.bar} />
            <span />
            <b className="estimate-head">
              Estimated 7-day limit
              <button aria-controls="limit-history" onClick={() => {
                history.current?.focus({ preventScroll: true });
                history.current?.scrollIntoView({ block: "nearest" });
              }}>
                History <Icon name="chevron.down" size={11} />
              </button>
            </b>
          </div>
          {report.agents.map((agent) => {
            const id = agent.app + "|" + agent.key;
            const missing = !agent.left.some((limit) => limit.main);
            const folded = missing && !expanded.includes(id);
            const toggle = missing && (
              <button
                className="show-chart"
                aria-expanded={!folded}
                ref={(button) => {
                  // The toggle moves between columns when the plot opens or closes.
                  if (button && toggled.current === id) {
                    toggled.current = null;
                    button.focus({ preventScroll: true });
                  }
                }}
                onClick={() => {
                  toggled.current = id;
                  setExpanded((prev) => folded ? [...prev, id] : prev.filter((key) => key !== id));
                }}
              >
                <Icon name={folded ? "chevron.right" : "chevron.down"} size={11} />
                {folded ? "Show" : "Hide"} previous usage
              </button>
            );
            return (
              <Fragment key={id}>
                <div className="hairline" />
                <section className={folded ? "usage-row folded" : "usage-row"} tabIndex={-1}
                  ref={usageFocus === id ? target : undefined}>
                  <LimitSummary agent={agent} axis={axis} />
                  {folded ? toggle : <LimitChart agent={agent} axis={axis} unit={unit} />}
                  <div className="hairline vertical" />
                  <div className="estimate-box">
                    <LimitEstimate agent={agent} unit={unit} computers={computers} noMatch={report.noMatch} />
                    {!folded && toggle}
                  </div>
                </section>
              </Fragment>
            );
          })}
          <div className="hairline" />
        </div>
        <section id="limit-history" ref={history} tabIndex={-1} aria-label="7d limit history">
          <LimitTable report={report} unit={unit} rows={rows} all={all} toggle={() => setAll(!all)} />
        </section>
      </div>
    </TipLayer>
  );
}

function LimitKey({ unit, bar }: { unit: Unit; bar: number }) {
  const line = (name: string, width: number, dash?: string, title?: string) => (
    <span title={title}>
      <svg width={18} height={8} aria-hidden="true">
        <path d="M0 4h18" stroke="currentColor" strokeWidth={width} strokeDasharray={dash} />
      </svg>
      {name}
    </span>
  );
  return (
    <div className="limit-key hint">
      {line("Reported", 2)}
      {line("Estimated", 2, "5 3", "Filled in from the tokens used between two reports")}
      {line("Even pace", 1.3, "1.5 3.5")}
      <span>
        <svg width={18} height={10} aria-hidden="true">
          <path fill="var(--aqua)" d="M1 10V6h4v4M6.5 10V0h4v10M12 10V4h4v6" />
        </svg>
        {unit === "tokens" ? "Tokens" : "API value"} per {bar === 15 ? "15 min" : bar === 60 ? "hour" : "3 hours"}
      </span>
    </div>
  );
}

function useReport() {
  const { followPricing, keepComputers, reportFooter } = useApp();
  return useRead(
    "limits",
    readUsage,
    (report) => {
      followPricing(report.pricing);
      keepComputers(report.computers);
      const together = (report.scope?.computers.length ?? 0) > 1;
      reportFooter({ updated: report.now, summary: together ? "" : ELSEWHERE, lost: null, scope: report.scope });
    },
    30,
  );
}
