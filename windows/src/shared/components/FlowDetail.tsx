import { useState } from "react";
import { number, stamp } from "../format";
import { agentName } from "../rules";
import type { Flow } from "../types";
import { Caption, Tag } from "./Controls";
import { PayloadReader } from "./PayloadReader";
import { Sheet } from "./Sheet";

export const flowTint = (status: string) => (status === "Delivered" ? "var(--aqua)" : "var(--gold)");

export function FlowDetail({ flow, close, openTrace }: {
  flow: Flow;
  close: () => void;
  openTrace?: () => void;
}) {
  const [side, setSide] = useState<"Up" | "Down" | null>(null);
  const bytes = (value: number) => number(value) + " B";
  const fields: [string, string][] = [
    ["Site", `${flow.host}:${flow.port}`],
    ["Peer IP", flow.ip],
    ["Endpoint", flow.endpoint],
    ["Provider status", flow.code ? "HTTP " + flow.code : "No response"],
    ["Connection", `↑ ${bytes(flow.sent)}    ↓ ${bytes(flow.received)}`],
    ["Body", `${bytes(flow.upload)} proposed    ${bytes(flow.download)} received`],
    ["To client", bytes(flow.delivered) + " queued"],
    ["Elapsed", flow.elapsed > 0 ? number(flow.elapsed) + " ms" : "In progress"],
    ["Model", `${flow.model || "Unknown"}  →  ${flow.returned || "Unknown"}`],
    ["Response", flow.response],
  ];
  if (flow.providerTokens != null) {
    fields.push(["API usage", number(flow.providerTokens) + " tokens · separate from the activity total"]);
  }
  fields.push(["Session", flow.session], ["Evidence", flow.link || "Unmatched"], ["Project", flow.project], ["Launch", flow.run]);
  if (flow.decisions) fields.push(["Decisions", flow.decisions]);
  if (flow.detail) fields.push(["Policy", flow.detail]);
  return (
    <Sheet className="flow" label="Gateway request" close={close}>
      <div className="head">
        <Caption icon="globe" title={agentName(flow.app)} />
        <Tag tint={flowTint(flow.status)}>{flow.status}</Tag>
        <span className="spacer" />
        <span className="hint digits">{stamp(flow.ts)}</span>
        <button className="command" onClick={close}>Done</button>
      </div>
      <div className="hairline" />
      <dl className="digits">
        {fields.map(([name, value]) => (
          <div key={name}>
            <dt className="secondary">{name}</dt>
            <dd className="selectable">{value || "—"}</dd>
          </div>
        ))}
      </dl>
      <div className="hairline" />
      <div className="head">
        <button className="command" disabled={!flow.hasUp} onClick={() => setSide("Up")}>Request body</button>
        <button className="command" disabled={!flow.hasDown} onClick={() => setSide("Down")}>Response body</button>
        <span className="spacer" />
        {openTrace && Number(flow.event) > 0 && (
          <button className="command filled" onClick={openTrace}>Open call chain</button>
        )}
      </div>
      {side && <PayloadReader id={flow.id} side={side} close={() => setSide(null)} />}
    </Sheet>
  );
}
