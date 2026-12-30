import { PageActions } from "../../shared/components/PageActions";
import { useState } from "react";
import { Segments } from "../../shared/components/Controls";
import { MonitorSortPicker } from "../../shared/components/MonitorSort";
import { PageSearch } from "../../shared/components/PageSearch";
import { Blank, FirstRead } from "../../shared/components/Blank";
import { useSize } from "../../shared/size";
import { useApp } from "../../shared/state";
import { boardLayout } from "./axis";
import { useLive } from "./live";
import { MonitorBoard } from "./MonitorBoard";
import { usageOf } from "./usage";

export function MonitorPage() {
  const { updateView, view: { monitorUnit } } = useApp();
  const [page, { width, height }] = useSize<HTMLDivElement>();
  const [opened, setOpened] = useState<string | null>(null);
  const layout = boardLayout(width, height);
  const { report, issue } = useLive(opened, width && layout.track);
  const usage = report && usageOf(report, monitorUnit === "cost");
  return (
    <div className="monitor-page">
      <PageActions>
        <Segments
          label="Usage"
          items={[["tokens", "Tokens"], ["cost", "API value"]]}
          value={monitorUnit}
          onChange={(monitorUnit) => updateView({ monitorUnit })}
        />
      </PageActions>
      <div className="session-tools">
        <b>Sessions</b>
        <PageSearch prompt="Filter sessions" immediate fixed />
        <span className="spacer" />
        <MonitorSortPicker />
      </div>
      <div className="board-area" ref={page}>
        {report?.time && usage ? (
          <MonitorBoard
            report={report}
            time={report.time}
            usage={usage}
            issue={issue}
            layout={layout}
            opened={opened}
            setOpened={setOpened}
          />
        ) : issue ? (
          <Blank icon="exclamationmark.triangle" title="Could not read the sessions" reason={issue} />
        ) : (
          <FirstRead>Reading sessions…</FirstRead>
        )}
      </div>
    </div>
  );
}
