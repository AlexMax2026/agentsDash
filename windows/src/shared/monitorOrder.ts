const alphabet = ["A–Z", "Z–A"];
const time = ["Oldest first", "Newest first"];
const amount = ["Lowest first", "Highest first"];
const fields = {
  status: ["Status", ["Default", "Default"]],
  prompt: ["Last prompt", time],
  started: ["Start time", time],
  elapsed: ["Time in state", ["Shortest first", "Longest first"]],
  project: ["Project", alphabet],
  title: ["Session title", alphabet],
  agent: ["Agent", alphabet],
  model: ["Model", alphabet],
  running: ["Subagents", ["Fewest first", "Most first"]],
  context: ["Context", amount],
  usage: ["Tokens", amount],
} as const;

export type MonitorField = keyof typeof fields;
export interface MonitorOrder {
  field: MonitorField;
  ascending: boolean;
}

export const monitorFields = Object.keys(fields) as MonitorField[];
export const sortLabel = (field: MonitorField, priced: boolean) =>
  field === "usage" && priced ? "API value" : fields[field][0];
export const direction = ({ field, ascending }: MonitorOrder) => fields[field][1][ascending ? 0 : 1];

export function selectOrder(order: MonitorOrder, field: MonitorField): MonitorOrder {
  return { field, ascending: field === order.field && field !== "status" ? !order.ascending : fields[field][1] === alphabet };
}
