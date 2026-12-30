import { seconds, turnTitle } from "../detail";
import { historyDate } from "../format";
import { Icon } from "../icons";
import { agentName } from "../rules";
import { useApp } from "../state";
import { useTrace } from "../trace";
import type { TraceRequest } from "../types";
import { AgentLogo } from "./AgentLogo";
import { LostEvents } from "./Banners";
import { Segments } from "./Controls";
import { InspectorContent, NoCalls } from "./InspectorContent";
import { InspectorTree } from "./InspectorTree";
import { Sheet } from "./Sheet";

/** The calls of a session that another page points to. */
export function TraceSheet() {
  const { trace } = useApp();
  return trace && <TraceContent key={JSON.stringify(trace)} origin={trace} />;
}

function TraceContent({ origin }: { origin: TraceRequest }) {
  const { collectorActive, paused, setTrace } = useApp();
  const trace = useTrace(origin, collectorActive && !paused && !origin.end);
  const { control, data, event, issue, pick, raw, setTab } = trace;
  const { app, thread } = origin;
  const project = data?.events[0]?.project;
  const first = data?.stats?.first;
  const close = () => setTrace(null);
  return (
    <Sheet className="trace" label="Session calls" close={close}>
      <header>
        <AgentLogo app={app} size={24} />
        <div className="about">
          <span>
            <strong>{agentName(app)}</strong>
            {project && <span className="cut">/  {project}</span>}
          </span>
          <span className="hint">
            <code className="cut selectable" title={thread}>{thread}</code>
            {first != null && <span>{historyDate(new Date(first))}</span>}
          </span>
        </div>
        <Segments label="View" items={["Call tree", "Raw events"]} value={raw ? "Raw events" : "Call tree"} onChange={setTab} />
        {control && <button className="command" title={control.help} onClick={control.act}>{control.name}</button>}
        <button className="command" onClick={close}>Done</button>
      </header>
      <div className="hairline" />
      <LostEvents count={data?.lost} />
      {issue && <div className="issue danger" role="alert">{issue}</div>}
      {data?.stats ? (
        <main>
          <InspectorTree data={data} trace={trace} />
          <div className="hairline vertical" />
          <div className="chosen">
            <InspectorContent key={event?.id ?? "turn"} data={data} event={event} pick={pick} />
            {event && data.terminal && (
              <>
                <div className="hairline" />
                <button className="turn-link hint digits" onClick={() => pick(null)}>
                  <span className="aqua">{turnTitle(data)}</span>
                  {data.terminal.duration != null && <span>{seconds(data.terminal.duration)}</span>}
                  {data.terminal.first_token_ms != null && <span>First token {seconds(data.terminal.first_token_ms)}</span>}
                  <span className="spacer" />
                  <Icon name="chevron.right" size={12} />
                </button>
              </>
            )}
          </div>
        </main>
      ) : (
        <NoCalls trace={trace} />
      )}
    </Sheet>
  );
}
