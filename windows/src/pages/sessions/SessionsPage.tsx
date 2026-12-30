import { useEffect, useState } from "react";
import { watchSession } from "../../shared/bridge";
import { Blank, FirstRead, UnreadIndex } from "../../shared/components/Blank";
import { lastPage } from "../../shared/components/Pager";
import { TipLayer } from "../../shared/components/TipLayer";
import { countLabel } from "../../shared/format";
import { useEmptyFooter, useRead } from "../../shared/read";
import { hasLocalSession, sessionId } from "../../shared/sessions";
import { useApp } from "../../shared/state";
import type { Report, ScopePayload } from "../../shared/types";
import { familiesOf, familyOf } from "./family";
import { SessionDetail } from "./SessionDetail";
import { SessionList } from "./SessionList";

interface Answer {
  scope: ScopePayload;
  report: Report;
}

function selectedRow({ groups, threads }: Report, chosen: string | null) {
  return threads.find((session) => sessionId(session) === chosen) ?? (groups.length ? threads[groups[0].root] : undefined);
}

export function SessionsPage({ onExportScope }: { onExportScope: (scope: string | null) => void }) {
  const { drillDown, filters, readStatistics, reportFooter, search, updateView, view } = useApp();
  const { sessionId: chosen, sessionOrder, sessionState } = view;
  const { chartRange, span } = drillDown ?? {};
  const list = JSON.stringify([filters, search, sessionState, sessionOrder, span?.start, span?.end, chartRange]);
  const [page, setPage] = useState({ list, offset: 0 });
  const offset = page.list === list ? page.offset : 0;
  const turn = (to: number) => setPage({ list, offset: to });
  // The family whose Subagents table lists every subagent.
  const [complete, setComplete] = useState<string | null>(null);

  const scopeOf = (): ScopePayload => {
    const { minutes, ...picked } = filters;
    const until = Date.now() + 1;
    return {
      ...picked,
      prices: true,
      search,
      sessionOrder,
      state: sessionState,
      offset,
      edges: span ? [span.start, span.end] : [minutes ? until - minutes * 60_000 : 0, until],
      ...(chartRange && { context: chartRange }),
    };
  };

  const { answer: shown, issue } = useRead(
    JSON.stringify([list, offset]),
    async (): Promise<Answer> => {
      const scope = scopeOf();
      return { scope, report: await readStatistics<Report>("report", scope) };
    },
    ({ report: { lost, scope, threadCount, threads, total } }) => {
      if (!threads.length && offset) {
        turn(lastPage(threadCount));
        return;
      }
      reportFooter({
        updated: Date.now(),
        summary: `${countLabel(total.threads, "session")}  ·  ${countLabel(total.responses, "model call")}`,
        lost: lost ?? null,
        scope,
      });
    },
  );

  // Another search or filter keeps the list until the next one is there. Another computer does not.
  const other = shown !== null && shown.scope.computer !== filters.computer;
  const answer = other ? null : shown;
  useEmptyFooter(other);

  // The export has every status. The list asks for prices to show costs, which an export refuses.
  const exportScope = answer?.report.total.threads
    ? JSON.stringify({ ...answer.scope, prices: undefined, state: "", offset: 0 })
    : null;
  useEffect(() => onExportScope(exportScope), [exportScope, onExportScope]);

  const row = answer ? selectedRow(answer.report, chosen) : undefined;
  const open = row && hasLocalSession(row) ? sessionId(row) : null;
  useEffect(() => void watchSession(open), [open]);
  useEffect(() => () => void watchSession(null), []);

  if (!answer) {
    return issue ? (
      <UnreadIndex reason={issue} />
    ) : (
      <FirstRead>{search ? "Searching…" : "Reading the local index…"}</FirstRead>
    );
  }
  const { report, scope } = answer;
  const { threads } = report;
  const parent = row && threads.find(({ app, thread }) => app === row.app && thread === row.parent);
  const families = familiesOf(report);
  const family = row && familyOf(families, row);
  return (
    <TipLayer>
      <div className="sessions-page">
        <SessionList
          report={report}
          families={families}
          offset={scope.offset!}
          onTurn={turn}
          selected={row}
          onSelect={(session) => updateView({ sessionId: sessionId(session) })}
        />
        <div className="hairline vertical" />
        {row ? (
          <SessionDetail key={JSON.stringify([sessionId(row), scope.computer])}
            row={row} parent={parent} family={family} list={report} scope={scope}
            allSubagents={!!family && complete === family.id}
            onAllSubagents={(all) => setComplete(all && family ? family.id : null)} />
        ) : (
          <Blank icon="waveform.path.ecg" title="No sessions" reason="Select a different range or clear filters." />
        )}
      </div>
    </TipLayer>
  );
}
