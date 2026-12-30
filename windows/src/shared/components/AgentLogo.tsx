import { agentLogoUrl } from "../logos";
import { agentName } from "../rules";

/** The mark of a client. It is named where no text next to it is. */
export function AgentLogo({ app, size, named = false }: { app: string; size: number; named?: boolean }) {
  const url = agentLogoUrl(app);
  return url && <img className="agent-logo" src={url} width={size} height={size} alt={named ? agentName(app) : ""} />;
}
