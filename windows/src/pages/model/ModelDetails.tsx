import { PeriodBars } from "../../shared/components/PeriodBars";
import { SeriesMark } from "../../shared/components/SeriesMark";
import { briefDay, compact, countLabel, dateSpan, dollars, number, outputNote, percent } from "../../shared/format";
import { familyLogoUrl, toneColor } from "../../shared/logos";
import {
  cachedShare,
  costOf,
  costPerResponse,
  logsOf,
  newInput,
  outputPerMinute,
  outputPerResponse,
  priceCoverage,
  tokenRate,
} from "../../shared/models";
import { highestPeriod, type Periods } from "../../shared/periods";
import { agentName, modelInfo, shortModelName } from "../../shared/rules";
import type { ModelUsage } from "../../shared/types";
import { ModelPrice } from "./ModelPrice";
import { Facts, Section, TokenMakeup } from "./parts";

export function ModelDetails({ model, periods }: { model: ModelUsage; periods: Periods }) {
  const { name, stats, firstSeen, bars, apps, efforts, projects } = model;
  const { family, tone } = modelInfo(name);
  const color = toneColor(tone);
  const label = shortModelName(name);
  const about = [
    name || "Unknown",
    apps.map(agentName).join(", "),
    stats.first && stats.last ? dateSpan(stats.first, stats.last) : "",
    "First seen " + (firstSeen ? briefDay(firstSeen) : "—"),
  ];
  const hit = cachedShare(stats);
  const most = Math.max(0, ...efforts.map(({ share }) => share));
  return (
    <>
      <section className="identity">
        <div className="name">
          <SeriesMark logo={familyLogoUrl(family)} color={color} />
          <b className="cut">{label}</b>
        </div>
        <span className="secondary selectable">{about.filter(Boolean).join(" · ")}</span>
        <Facts
          facts={[
            ["Tokens", compact(stats.tokens, 4), number(stats.tokens) + " tokens"],
            ["Est. cost", dollars(costOf(stats)), priceCoverage(stats, "response")],
            ["Responses", number(stats.responses), "Completed model responses in this range"],
            ["Sessions", number(stats.threads), "Distinct sessions that used this model"],
          ]}
        />
        <ModelPrice key={name} model={model} />
      </section>
      <Section title={periods.title} note={highestPeriod(periods, bars)}>
        <PeriodBars periods={periods} values={bars} peak={Math.max(0, ...bars.map((bar) => bar ?? 0))} name={label} color={color} />
      </Section>
      <Section title="Token makeup" note={hit == null ? "" : percent(hit, 1) + " of input cached"}>
        <TokenMakeup
          reads={stats.cached}
          writes={stats.written}
          fresh={newInput(stats)}
          output={stats.output}
          tone={tone}
          missing={logsOf(model) + " do not report this value."}
        />
        {outputNote(stats) && <span className="secondary">{outputNote(stats)}</span>}
      </Section>
      <section className="efforts">
        <div className="secondary">
          <b className="heading">Effort</b>
          <span>Responses</span>
          <span>Avg. output</span>
          <span>Avg. cost</span>
        </div>
        {efforts.map((effort) => {
          const output = outputPerResponse(effort.stats);
          const cost = costPerResponse(effort.stats);
          return (
            <div key={effort.name}>
              <span className="line">
                <span className="level">{effort.name || "Not reported"}</span>
                <span className="meter"><i style={{ width: percent(effort.share / most, 1), background: color }} /></span>
              </span>
              <span>{number(effort.stats.responses)}</span>
              <span>{output == null ? "—" : number(output)}</span>
              <span>{cost == null ? "—" : dollars(cost)}</span>
            </div>
          );
        })}
      </section>
      <Section title="Top projects">
        {projects.map((project) => (
          <div key={project.name} className="line">
            <span className="cut">{project.name || "No project"}</span>
            <span className="end secondary">
              {project.stats.tokens != null && stats.tokens ? percent(project.stats.tokens / stats.tokens) : ""}
            </span>
            <span className="amount">{compact(project.stats.tokens, 4)}</span>
          </div>
        ))}
      </Section>
      <TimingAndIdentity model={model} />
    </>
  );
}

const IDENTITY = {
  same: { title: "Same ID", ink: "strong aqua" },
  different: { title: "Different IDs", ink: "strong gold" },
  unconfirmed: { title: "Unconfirmed", ink: "secondary" },
};

function TimingAndIdentity({ model }: { model: ModelUsage }) {
  const { stats, identity, ids } = model;
  const logs = logsOf(model);
  const speed = outputPerMinute(stats);
  const count = countLabel(stats.responses, "response");
  const verdict = {
    same: `${number(ids.reduce((sum, pair) => sum + pair.responses, 0))} of ${count} report both IDs.`,
    different: ids
      .map(({ requested, returned, responses }) => `${requested} → ${returned} · ${countLabel(responses, "response")}`)
      .join("\n"),
    unconfirmed: logs + " do not record both the requested and the returned ID.",
  };
  const measured = (name: string, value: string | null, help: string) => (
    <div className="line" title={value == null ? logs + " do not record response timing." : help}>
      <span className="secondary">{name}</span>
      <span className={value == null ? "end secondary" : "end"}>{value ?? "Not reported"}</span>
    </div>
  );
  return (
    <Section title="Timing and identity">
      {measured("First token", stats.ttft == null ? null : number(stats.ttft) + " ms", "Average of responses that report it")}
      {measured(
        "Output rate",
        speed == null ? null : tokenRate(speed),
        "Output tokens divided by turn time, including tools and waits",
      )}
      <div className="line" title={verdict[identity]}>
        <span className="secondary">Requested and returned ID</span>
        <span className={"end " + IDENTITY[identity].ink}>{IDENTITY[identity].title}</span>
      </div>
    </Section>
  );
}
