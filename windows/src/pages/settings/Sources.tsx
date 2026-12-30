import { AgentLogo } from "../../shared/components/AgentLogo";
import { Mark } from "../../shared/components/Controls";
import { PartsBar } from "../../shared/components/PartsBar";
import {
  addDays,
  briefDay,
  clockTime,
  compact,
  countLabel,
  exactDay,
  isToday,
  number,
  percent,
  stamp,
} from "../../shared/format";
import { Icon } from "../../shared/icons";
import { agentName } from "../../shared/rules";
import { useApp } from "../../shared/state";
import type { Compared, Source } from "../../shared/types";

export function Sources() {
  const { sources } = useApp();
  const groups = new Map<string, { name?: string; rows: { source: Source; index: number }[] }>();
  sources.forEach((source, index) => {
    const id = source.origin?.id ?? "";
    if (!groups.has(id)) groups.set(id, { name: source.origin?.name, rows: [] });
    groups.get(id)!.rows.push({ source, index });
  });
  if (!groups.size) groups.set("", { rows: [] });
  return <>{[...groups].map(([id, { name, rows }]) =>
    <ComputerSources key={id} name={groups.size > 1 ? name : undefined} rows={rows} />)}</>;
}

function ComputerSources({ name, rows }: { name?: string; rows: { source: Source; index: number }[] }) {
  const sources = rows.map(row => row.source);
  // Every client of one comparison has the same time. An older one means that it told no totals.
  const latest = Math.max(0, ...sources.map(({ compared }) => compared?.time ?? 0));
  const gaps = sources.filter(({ compared }) => compared && compared.missing > 0).map(({ app }) => agentName(app));
  const firstIssue = sources.findIndex(({ compared, failures, vaultGaps }) => compared?.missing || failures || vaultGaps);
  return (
    <section>
      <div className="settings-heading">
        <h2>Log sources{name && " · " + name}</h2>
        <span className="hint digits" title={scheduleOf(latest)}>
          {latest ? comparisonTime(latest) : "No comparison yet"}
        </span>
      </div>
      <div className="group digits">
        {rows.map(({ source, index }, position) => (
          <SourceRow key={source.app} index={index} source={source} latest={latest} initial={position === firstIssue} />
        ))}
        {!sources.length && <div className="item hint">No log sources found.</div>}
      </div>
      {gaps.length > 0 && (
        <p className="after hint">
          <b className="gold">Calibrate history to check again.</b> If usage is still missing, agentsDash may need an
          update to read logs from {new Intl.ListFormat("en-US").format(gaps)}.
        </p>
      )}
    </section>
  );
}

function SourceRow({ source, latest, index, initial }: {
  source: Source; latest: number; index: number; initial: boolean;
}) {
  const { app, compared, failures, files, scanned, skipped, status, vaultGaps } = source;
  const state = compared && compared.missing > 0 ? "Usage missing" : vaultGaps > 0 ? "Capture gaps" : status;
  const counts = `${failures} failed · ${skipped} skipped`;
  const summary = compared?.missing
    ? `${number(compared.missing)} of ${countLabel(compared.sessions, "session")} missing`
    : failures || skipped ? counts
    : vaultGaps ? countLabel(vaultGaps, "capture gap")
    : compared?.sessions ? countLabel(compared.sessions, "session") + " matched" +
        (compared.time === latest ? "" : " on " + exactDay(compared.time))
    : compared ? "No logs to compare" : "";
  return (
    <details className="source" id={"log-" + index} open={initial}>
      <summary>
        <AgentLogo app={app} size={28} />
        <div className="copy">
          <b>{agentName(app)}</b>
          <div className="hint">{countLabel(files, "file")}{summary && " · " + summary}</div>
        </div>
        <Mark tint={state === "Readable" ? "var(--aqua)" : "var(--gold)"}>{state}</Mark>
        <Icon name="chevron.right" size={12} />
      </summary>
      <div className="scan">
        <div className="hint result">
          <span>{scanned ? "Last scanned " + stamp(scanned) : "No scan yet"}</span>
          {source.asOf != null && <span>As of {stamp(source.asOf)}</span>}
          <span>{counts}</span>
        </div>
        {compared?.text && <span className="hint gold">{compared.text}</span>}
        {compared ? <Comparison name={agentName(app)} compared={compared} latest={latest} /> :
          <span className="hint">No comparison available yet.</span>}
      </div>
    </details>
  );
}

function Comparison({ name, compared, latest }: { name: string; compared: Compared; latest: number }) {
  const { showUnitemized } = useApp();
  const { missing, missingTokens, sessions, since, time, tokens, unitemized } = compared;
  const count = countLabel(sessions, "session");
  return (
    <div className="comparison" title={explain(name, compared, latest)}>
      {tokens > 0 && (
        <PartsBar
          least={3}
          parts={[
            { name: "Indexed", value: tokens - missingTokens - unitemized, color: "var(--aqua)" },
            { name: "Missing", value: missingTokens, color: "var(--gold)" },
            { name: "Not itemized", value: unitemized, color: "var(--secondary-ink)" },
          ]}
        />
      )}
      {/* A narrow column puts the tokens below the sessions. */}
      <div className={missing ? "result gold" : "result secondary"}>
        {missing ? (
          <b className="label">
            <Icon name="exclamationmark.triangle" size={14} />
            {number(missing)} of {count} {missing === 1 ? "is" : "are"} missing
          </b>
        ) : sessions ? (
          <span className="label">
            <Icon name="checkmark" size={13} weight={2} className="aqua" />
            {count} {time !== latest ? "matched on " + exactDay(time) : sessions === 1 ? "matches" : "match"}
          </span>
        ) : (
          "No session has a log to compare"
        )}
        {sessions > 0 && (
          <span>
            {missing > 0 && <><b>{compact(missingTokens)}</b> of </>}
            {compact(tokens)} tokens{sinceOf(compared)}
          </span>
        )}
      </div>
      {/* The Model page has a row for the runs of Claude Code. The rest of Codex is too small for one. */}
      {since !== null && unitemized > 0 && (
        <button
          className="label aqua unitemized"
          title="Show this usage on the Model page"
          onClick={() => showUnitemized(since)}
        >
          <i />
          {compact(unitemized)} tokens not itemized  ›
        </button>
      )}
    </div>
  );
}

const sinceOf = ({ since }: Compared) => (since === null ? "" : " since " + briefDay(since));

export function explain(name: string, compared: Compared, latest: number): string {
  const { gone, missing, missingTokens, time, tokens, unitemized } = compared;
  // A part never reads as nothing or as everything.
  const share = (part: number) => percent(Math.min(0.999, Math.max(0.001, part / tokens)), 1);
  const since = sinceOf(compared);
  const text = [];
  if (tokens > 0) {
    text.push(
      missing
        ? `agentsDash has ${share(tokens - missingTokens)} of the tokens that ${name} counted itself${since}.`
        : !unitemized
          ? `agentsDash has every token that ${name} counted itself${since}.`
          : since
            ? `${name} counted ${compact(tokens)} tokens in its runs${since}. ${share(unitemized)} of them have no record of their own.`
            : `agentsDash has ${share(tokens - unitemized)} of the tokens that ${name} counted itself. ${name} logged no response for the rest.`,
    );
  }
  if (gone) {
    text.push(
      gone === 1
        ? "1 older session has no log any more, so it cannot be compared."
        : `${number(gone)} older sessions have no log any more, so they cannot be compared.`,
    );
  }
  if (time !== latest) text.push(`${name} told no totals after ${exactDay(time)}.`);
  return text.join(" ");
}

export function scheduleOf(time: number): string {
  // Either nothing was compared yet, or no client tells its totals.
  if (!time) return "No comparison with the clients' own totals yet.";
  return (
    comparisonTime(time) + " with the totals that each client keeps itself. " +
    "This runs once a day and after a calibration."
  );
}

function comparisonTime(time: number) {
  const yesterday = isToday(Number(addDays(new Date(time), 1)));
  const day = isToday(time) ? "today" : yesterday ? "yesterday" : "on " + exactDay(time);
  return `Compared ${day} at ${clockTime(time, false)}`;
}
