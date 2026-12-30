import type { CSSProperties } from "react";
import { agentMarkUrl, familyLogoUrl, toneColor } from "../logos";
import { agentName, agentTone, modelInfo, shortModelName } from "../rules";

export function SeriesMark({ logo, color }: { logo: string | null; color: string }) {
  return (
    <i
      className={logo ? "series-mark" : "series-mark plain"}
      style={{ color, "--logo": logo && `url(${logo})` } as CSSProperties}
    />
  );
}

/** A model in a list. Views that compare exact IDs show the ID itself. */
export function ModelName({ id }: { id: string }) {
  const { family, tone } = modelInfo(id);
  return (
    <span className="model-name" title={id || "Unknown"}>
      <SeriesMark logo={familyLogoUrl(family)} color={toneColor(tone)} />
      <span className="cut">{shortModelName(id)}</span>
    </span>
  );
}

export function GroupName({ name, byApp }: { name: string; byApp: boolean }) {
  if (!byApp) return <ModelName id={name} />;
  return (
    <span className="model-name">
      <SeriesMark logo={agentMarkUrl(name)} color={toneColor(agentTone(name))} />
      <span className="cut">{agentName(name)}</span>
    </span>
  );
}
