import { type Ref, useCallback, useEffect, useLayoutEffect, useRef } from "react";
import {
  clockTime,
  countLabel,
  historyRangeTitle,
  isToday,
  number,
  shortDay,
} from "../format";
import { SHARED } from "../computers";
import { pressTitleBar } from "../frame";
import { Icon } from "../icons";
import { usePopup } from "../popup";
import { agentName } from "../rules";
import { OVERVIEW_LABELS, useApp, type DrillDown, type OverviewSelection } from "../state";
import { monitorRanges, rangeTitle, shortRange } from "../timeline";
import type { PageId } from "../types";
import { Segments } from "./Controls";
import { titleOf } from "./Sidebar";
import { ComputerPicker } from "./ComputerPicker";
import { FilterPanel } from "./FilterPanel";
import { PageSearch } from "./PageSearch";
import { CalendarRangePicker, Fits, RangePicker } from "./RangePicker";
import { WindowButtons } from "./WindowButtons";

const LIVE_RANGES = [60, 120, 240, 1440, 4320, 0];
const OWN_CONTROLS: PageId[] = ["overview", "monitor", "usage", "annual", "resources", "settings"];

// A full toolbar gives way in this order. The styles say how.
const STEPS = ["tight-filter", "tight-computer", "tight-approval", "tight-back", "tight-range", "icon-back"];

export function Toolbar({ exportScope, actionsRef }: {
  exportScope: string | null;
  actionsRef: Ref<HTMLDivElement>;
}) {
  const { page, view, back, computers, drillDown, updateView } = useApp();
  const bar = useRef<HTMLElement>(null);
  const fit = useCallback(() => {
    const { classList } = bar.current!;
    classList.remove(...STEPS);
    for (const step of STEPS) {
      if (bar.current!.scrollWidth <= bar.current!.clientWidth) break;
      classList.add(step);
    }
    const filter = bar.current!.querySelector<HTMLElement>(".report-filter");
    if (filter) {
      // Leave space for the catalog next to the filters at the narrowest window size.
      const edge = filter.getBoundingClientRect().right - bar.current!.getBoundingClientRect().left;
      filter.style.setProperty("--filter-edge", edge + "px");
    }
  }, []);
  // The content decides too, so this runs after each render.
  useLayoutEffect(fit);
  useEffect(() => {
    const observer = new ResizeObserver(fit);
    observer.observe(bar.current!);
    for (const section of bar.current!.querySelectorAll(".page-actions, .toolbar-end")) observer.observe(section);
    return () => observer.disconnect();
  }, [fit]);

  const filterable = !OWN_CONTROLS.includes(page);
  const choosesComputer = computers.length > 1 && SHARED.includes(page) && page !== "usage" && back !== "monitor";
  const prompt =
    page !== "network"
      ? "Project, model, session or call"
      : view.networkTab === "Gateway traffic"
        ? "Host, IP, model or session"
        : "Process, IP or port";
  return (
    <header className="toolbar" ref={bar} onMouseDown={pressTitleBar}>
      <h1 className="page-heading">{titleOf(page)}</h1>
      <div className="page-actions" ref={actionsRef}>
        {page === "network" && (
          <Segments
            label="Traffic"
            items={[["Gateway traffic", "Gateway"], ["Process sockets", "Sockets"]]}
            value={view.networkTab}
            onChange={(networkTab) => updateView({ networkTab })}
          />
        )}
      </div>
      <div className="toolbar-end">
        <Approvals />
        {filterable && (
          <div className="report-tools">
            {page !== "model" && <PageSearch prompt={prompt} immediate={page === "network"} />}
            <FilterPanel />
          </div>
        )}
        {back && <Origin back={back} limit={limitOf(drillDown!, view.modelRange)} />}
        {choosesComputer && <ComputerPicker />}
        {page === "overview" && <OverviewControls />}
        <Range />
        <MoreMenu exportScope={exportScope} />
        <WindowButtons />
      </div>
    </header>
  );
}

function OverviewControls() {
  const { view: { overview }, updateView } = useApp();
  const select = (change: Partial<OverviewSelection>) =>
    updateView((prev) => ({ ...prev, overview: { ...prev.overview, ...change } }));
  return (
    <div className="overview-controls">
      <Segments
        label="Metric"
        items={(Object.keys(OVERVIEW_LABELS) as OverviewSelection["metric"][]).map(key => [key, OVERVIEW_LABELS[key]] as const)}
        value={overview.metric}
        onChange={(metric) => select({ metric })}
      />
      <span className="hint">by</span>
      <Segments label="Color by" items={[["Model", "Model"], ["App", "Agent"]]} value={overview.grouping}
        onChange={(grouping) => select({ grouping })} />
    </div>
  );
}

function Approvals() {
  const { hostState, openCapture } = useApp();
  const pending = hostState?.gateway?.pending ?? [];
  if (!pending.length) return null;
  const [first] = pending;
  const label = countLabel(pending.length, "approval");
  return (
    <button
      className="tool tinted approval"
      style={{ ["--tint" as string]: "var(--gold)" }}
      aria-label={"Review " + label}
      title={["Review", agentName(first.app), first.side, first.host].filter(Boolean).join("  ·  ")}
      onClick={() => openCapture("Approvals")}
    >
      <Icon name="hand.raised.fill" size={14} />
      <Fits wide={label} narrow={number(pending.length)} />
    </button>
  );
}

/** What Sessions is limited to besides the filters, when another page opened it. */
function limitOf({ from, span }: DrillDown, modelRange: Parameters<typeof historyRangeTitle>[0]): string | null {
  if (from === "model") return historyRangeTitle(modelRange);
  if (!span) return null;
  const seconds = span.start % 60_000 !== 0 || span.end % 60_000 !== 0;
  const times = [span.start, span.end].map((time) => clockTime(time, seconds)).join(" – ");
  return (isToday(span.start) ? "" : shortDay(new Date(span.start)) + ", ") + times;
}

function Origin({ back, limit }: { back: PageId; limit: string | null }) {
  const { returnFromDrillDown } = useApp();
  const label = "Back to " + titleOf(back);
  return (
    <button
      className="tool tinted back"
      style={{ ["--tint" as string]: "var(--aqua)" }}
      title={label}
      aria-label={limit ? `${label}, ${limit}` : label}
      onClick={returnFromDrillDown}
    >
      <Icon name="chevron.left" size={11} />
      <span className="digits">
        {limit ? <span className="origin">{titleOf(back)} · </span> : titleOf(back)}
        {limit}
      </span>
      <Icon name="xmark" size={11} />
    </button>
  );
}

function Range() {
  const { page, view, updateView, timeline, filters, selectFilter, back, drillDown } = useApp();
  if (page === "monitor" || (page === "sessions" && !drillDown?.span)) {
    const sessions = page === "sessions";
    const minutes = sessions ? filters.minutes : timeline.minutes;
    const ranges = !sessions ? monitorRanges : back === "monitor" ? [...monitorRanges, 4320, 0] : LIVE_RANGES;
    return (
      <RangePicker
        title={rangeTitle(minutes)}
        short={minutes ? shortRange(minutes) : "All"}
        items={ranges.map((value) => ({ value, title: rangeTitle(value) }))}
        value={minutes}
        context={page}
        onChoose={(value) => (sessions ? selectFilter("minutes", value) : timeline.choose(value))}
      />
    );
  }
  if (page === "model" || (page === "history" && view.historySource === "Gateway")) {
    return <CalendarRangePicker />;
  }
  if (page === "network" && view.networkTab === "Gateway traffic") {
    return (
      <Segments
        label="Period"
        items={["Today", "7 days", "Retained"]}
        value={view.networkPeriod}
        onChange={(networkPeriod) => updateView({ networkPeriod })}
      />
    );
  }
  return null;
}

function MoreMenu({ exportScope }: { exportScope: string | null }) {
  const { exporting, page, view, updateView, refresh, openCapture, quit, startExport } = useApp();
  const { open, setOpen, root } = usePopup(page);
  const other = view.theme === "Light" ? "Dark" : "Light";
  const item = (title: string, run: () => void, keys?: string, disabled = false) => (
    <button
      disabled={disabled}
      onClick={() => {
        setOpen(false);
        run();
      }}
    >
      <span>{title}</span>
      {keys && <kbd>{keys}</kbd>}
    </button>
  );
  return (
    <div className="more" ref={root}>
      <button
        className="tool"
        title="More"
        aria-label="More"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon name="ellipsis" size={17} />
      </button>
      {open && (
        <div className="menu">
          {item("Refresh now", refresh, "Ctrl+R")}
          {page === "sessions" &&
            item("Export requests as JSON…", () => startExport(exportScope!), undefined, !exportScope || exporting !== null)}
          <hr />
          {item("Capture and approvals", () => openCapture("Capture"))}
          {item(other + " appearance", () => updateView({ theme: other }))}
          <hr />
          {item("Quit agentsDash", quit, "Ctrl+Q")}
        </div>
      )}
    </div>
  );
}
