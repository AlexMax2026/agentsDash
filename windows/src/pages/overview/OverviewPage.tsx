import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { getPcReadings } from "../../shared/bridge";
import { FirstRead, UnreadIndex } from "../../shared/components/Blank";
import { METRICS, useSelection } from "./selection";
import { TipLayer } from "../../shared/components/TipLayer";
import { rangeEdges } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { useLimitsRefresh } from "../../shared/limits";
import { useEmptyFooter, useRead } from "../../shared/read";
import { useApp } from "../../shared/state";
import type { OverviewReport, PcReading } from "../../shared/types";
import { POINTS, READINGS } from "./hour";
import { HourCursor } from "./HourPlot";
import { OverviewCharts } from "./OverviewCharts";
import { OverviewLimits } from "./OverviewLimits";
import { OverviewLive, paceTime } from "./OverviewLive";
import { OverviewModels } from "./OverviewModels";
import { OverviewPc } from "./OverviewPc";
import { OverviewSessions } from "./OverviewSessions";

export function OverviewPage() {
  const { navigate, updateView } = useApp();
  const { answer, issue, previous } = useReport();
  const readings = usePcReadings();
  const [{ grouping, metric }] = useSelection();
  useLimitsRefresh();
  // Keep the picker available while withholding figures for the previous computer.
  useEmptyFooter(previous);
  if (!answer || previous) {
    return (
      <div className="overview-page awaiting">
        {issue ? <UnreadIndex reason={issue} /> : <FirstRead>Reading the local index…</FirstRead>}
      </div>
    );
  }
  const { report: { limits, now, pace, seen, usage }, days, hours } = answer;
  // A missing heartbeat alone says nothing about imported usage or existing sessions.
  const first = !seen && !usage.sessions.length && !pace.lines.length && !Object.keys(limits).length &&
    !usage.ranges.some(({ total }) =>
      total.tokens || total.responses || total.usd || total.messages.some(Boolean) || total.bytes.some(Boolean),
    );
  const focus = first ? null : answer.report.activity[grouping === "App" ? "apps" : "models"][METRICS[metric].key];
  const hour = (
    <LastHour>
      {focus && (
        <>
          <OverviewLive pace={focus.pace} seen={seen} behind={answer.report.behind} />
          <div className="hairline vertical" />
        </>
      )}
      <OverviewPc readings={readings} end={paceTime(pace, POINTS - 1)} />
    </LastHour>
  );
  if (!focus) {
    return (
      <TipLayer>
        <div className="overview-page">
          <div className="overview first">
            {hour}
            <div className="hairline" />
            <div className="blank">
              <Icon name="chart.xyaxis.line" size={24} />
              <b className="title">No activity recorded yet</b>
              <span className="hint">Sessions, model usage and trends appear after the collector indexes your first session.</span>
              <button className="command" onClick={() => {
                navigate("settings");
                updateView({ settingsSection: "sources" });
              }}>
                Review log sources <Icon name="arrow.up.right" size={11} />
              </button>
            </div>
          </div>
        </div>
      </TipLayer>
    );
  }
  return (
    <TipLayer>
      <div className="overview-page">
        <div className="overview">
          <div className="left">
            {hour}
            <div className="hairline" />
            <div className="middle">
              <OverviewModels ranges={usage.ranges} distributions={focus.ranges} />
              <div className="hairline vertical" />
              <OverviewLimits limits={limits} now={now} others={answer.report.otherAccounts} />
            </div>
            <div className="hairline" />
            <OverviewCharts charts={usage.charts} days={days} hours={hours} />
          </div>
          <div className="hairline vertical" />
          <OverviewSessions sessions={usage.sessions} now={now} span={{ start: days[0], end: days[days.length - 1] }} />
        </div>
      </div>
    </TipLayer>
  );
}

function LastHour({ children }: { children: ReactNode }) {
  const [point, mark] = useState<number | null>(null);
  const cursor = useMemo(() => ({ point, mark }), [point]);
  return (
    <HourCursor.Provider value={cursor}>
      <div className="top">{children}</div>
    </HourCursor.Provider>
  );
}

function useReport() {
  const { filters: { computer }, followPricing, readStatistics, reportFooter } = useApp();
  return useRead(
    computer,
    async () => {
      const at = new Date();
      const [days, hours, month] = [rangeEdges("7d", at), rangeEdges("24h", at), rangeEdges("30d", at)];
      const scope = { computer, prices: true, ranges: [hours[0], days[0], month[0]], days, hours, month };
      return { report: await readStatistics<OverviewReport>("overview", scope), days, hours };
    },
    ({ report }) => {
      followPricing(report.pricing);
      reportFooter({ updated: report.now, summary: "", lost: report.lost ?? null, scope: report.scope });
    },
  );
}

/** The resident buffers the last hour before the window opens. */
function usePcReadings(): PcReading[] {
  const { autoRefresh } = useApp();
  const [readings, setReadings] = useState<PcReading[]>([]);
  const kept = useRef(readings);
  useEffect(() => {
    if (!autoRefresh) return;
    let active = true;
    let timer = 0;
    const follow = async () => {
      const added = await getPcReadings(kept.current.at(-1)?.time ?? 0).catch(() => []);
      if (!active) return;
      if (added.length) {
        kept.current = [...kept.current, ...added].slice(-READINGS);
        setReadings(kept.current);
      }
      timer = window.setTimeout(follow, kept.current.length ? 5000 : 1000);
    };
    void follow();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [autoRefresh]);
  return readings;
}
