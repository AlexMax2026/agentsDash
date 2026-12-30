import { useMemo } from "react";
import { FirstRead, UnreadIndex } from "../../shared/components/Blank";
import { ModelTable, tableColumns } from "../../shared/components/ModelTable";
import { PageSearch } from "../../shared/components/PageSearch";
import { ReportStatus } from "../../shared/components/ReportStatus";
import { TipLayer } from "../../shared/components/TipLayer";
import { Icon } from "../../shared/icons";
import { countLabel, rangeEdges } from "../../shared/format";
import { periodsOf } from "../../shared/periods";
import { useRead } from "../../shared/read";
import { shortModelName } from "../../shared/rules";
import { useSize } from "../../shared/size";
import { useApp } from "../../shared/state";
import type { ModelUsage, Report, ScopePayload } from "../../shared/types";
import { Figures } from "./Figures";
import { ModelComparison } from "./ModelComparison";
import { ModelDetails } from "./ModelDetails";
import { Panel } from "./parts";
import { UnitemizedPanel } from "./UnitemizedPanel";

/** At the limit, a new choice replaces the oldest one. */
const LIMIT = 3;

interface Answer {
  edges: number[];
  report: Report;
}

export function ModelPage() {
  const {
    filters: { app, computer, project },
    followPricing,
    readStatistics,
    reportFooter,
    view: { modelRange: range },
  } = useApp();
  const { answer, previous, issue } = useRead(
    JSON.stringify([range, app, computer, project]),
    async (): Promise<Answer> => {
      const edges = rangeEdges(range, new Date());
      const { step } = periodsOf(edges);
      // Week bars follow the calendar.
      const bars = step === 7 ? { bar: 0, calendarWeeks: true } : { bar: step, calendarWeeks: false };
      const scope: ScopePayload = { prices: true, app, computer, project, history: "models", edges, ...bars };
      return { edges, report: await readStatistics<Report>("report", scope) };
    },
    ({ report }) => {
      followPricing(report.pricing);
      reportFooter({
        updated: Date.now(),
        summary: `${countLabel(report.total.threads, "session")}  ·  ${countLabel(report.total.responses, "response")}`,
        lost: report.lost ?? null,
        scope: report.scope,
      });
    },
  );
  if (answer) return <ModelReport {...answer} previous={previous} issue={issue} />;
  if (issue) return <UnreadIndex reason={issue} />;
  return <FirstRead>Reading model usage…</FirstRead>;
}

function ModelReport({ edges, report, previous, issue }: Answer & { previous: boolean; issue: string | null }) {
  const { openHistoryModel, openSessionsForModel, search, setSearch, updateView, view } = useApp();
  const { modelOrder: order, modelPicked, modelUnitemized } = view;
  const [ref, { width }] = useSize<HTMLDivElement>();
  const periods = useMemo(() => periodsOf(edges), [edges]);
  const models = report.modelUsage ?? [];
  // A filter or range can leave out a selected model. It returns with its rows.
  const chosen = modelPicked.flatMap((name) => models.find((model) => model.name === name) ?? []);
  const names = chosen.map(({ name }) => name);
  const pick = (picked: string[]) => updateView({ modelPicked: picked.slice(-LIMIT), modelUnitemized: false });
  const close = () => pick([]);
  const whole = modelUnitemized ? report.unitemized : null;

  const term = search.trim().toLowerCase();
  const found = term ? models.filter((model) => matches(model, term)) : null;
  const open = chosen.length > 0 || whole != null;
  const side = open ? Math.min(520, Math.max(384, Math.round(width * .32))) + 1 : 0;
  const columns = tableColumns(width - side, { open });
  return (
    <TipLayer>
      <div className="model-page" ref={ref}>
        <ReportStatus report="model usage" previous={previous} failed={previous && issue !== null} />
        {width > 0 && (
          <div className="report" inert={previous}>
            <div className="overall">
              <div className="model-tools">
                <b className="digits">{countLabel((found ?? models).length, "model")}</b>
                <PageSearch prompt="Search models" immediate fixed />
              </div>
              {found?.length === 0 ? (
                <div className="blank">
                  <Icon name="cpu" size={27} className="secondary" />
                  <span className="title">No matching models</span>
                  <span className="hint">Try another period or adjust the filters.</span>
                  <button className="command" onClick={() => setSearch("")}>Clear search</button>
                </div>
              ) : (
                <>
                  <Figures report={report} found={found} small={columns.narrow} />
                  <div className="hairline" />
                  <ModelTable
                    models={found ?? models}
                    columns={columns}
                    order={order}
                    onOrder={(modelOrder) => updateView({ modelOrder })}
                    choice={{
                      periods,
                      // A search looks for models, and this is none.
                      unitemized: found ? null : (report.unitemized ?? null),
                      picked: names,
                      showsUnitemized: whole != null,
                      show: (name) => pick(names.length === 1 && names[0] === name ? [] : [name]),
                      toggle: (name) => pick(names.includes(name) ? names.filter((other) => other !== name) : [...names, name]),
                      clear: close,
                      toggleUnitemized: () => updateView({ modelPicked: [], modelUnitemized: whole == null }),
                    }}
                  />
                </>
              )}
            </div>
            {open && <div className="hairline vertical" />}
            {whole ? (
              <UnitemizedPanel usage={whole} periods={periods} close={close} />
            ) : chosen.length > 1 ? (
              <Panel title="Compare" hint={`Up to ${LIMIT} models`} close={close}>
                <ModelComparison models={chosen} periods={periods} />
              </Panel>
            ) : chosen.length ? (
              <Panel
                key={names[0]}
                title="Details"
                hint="Check another model to compare"
                close={close}
                actions={["Show sessions", "Open in History"].map((title, i) => (
                  <button
                    key={title}
                    className="command"
                    disabled={!names[0]}
                    onClick={() =>
                      i ? openHistoryModel(names[0]) : openSessionsForModel(names[0], [edges[0], edges[edges.length - 1]])
                    }
                  >
                    {title}
                  </button>
                ))}
              >
                <ModelDetails model={chosen[0]} periods={periods} />
              </Panel>
            ) : null}
          </div>
        )}
      </div>
    </TipLayer>
  );
}

const matches = ({ name }: ModelUsage, term: string) =>
  name.toLowerCase().includes(term) || shortModelName(name).toLowerCase().includes(term);
