import type { MonitorField, MonitorOrder } from "../../shared/monitorOrder";
import { clockTime, shortDay } from "../../shared/format";
import { agentName, shortModelName } from "../../shared/rules";
import type { LiveLane } from "../../shared/types";
import { usedBy } from "./usage";
import { laneId, laneName, type Board } from "./words";

const lastPrompt = (lane: LiveLane) => lane.timeline?.prompts.at(-1)?.[0];
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

export function place(lane: LiveLane, field: MonitorField, now: number) {
  const parts = [lane.project, lane.branch], model = shortModelName(lane.model);
  if (field === "model") parts.unshift(model);
  else parts.push(model);
  if (field === "agent") parts.unshift(agentName(lane.app));
  if (field === "started" || field === "prompt") {
    const stamp = field === "started" ? lane.first : lastPrompt(lane);
    const day = stamp != null && new Date(stamp).toDateString() !== new Date(now).toDateString()
      ? shortDay(new Date(stamp)) + " " : "";
    parts.unshift(day + clockTime(stamp));
  }
  return parts.filter(Boolean).join(" · ");
}

/** Read each key once after any cached bars have been attached. A timer tick cannot change this order. */
export function ranking(lanes: LiveLane[], { field, ascending }: MonitorOrder, priced: boolean) {
  if (field === "status") return null;
  const read = (lane: LiveLane) => {
    switch (field) {
      case "prompt": return lastPrompt(lane);
      case "started": return lane.first;
      case "elapsed": return -lane.state.since;
      case "project": return lane.project || null;
      case "title": return lane.title || null;
      case "agent": return agentName(lane.app);
      case "model": return shortModelName(lane.model) || null;
      case "running": return lane.running;
      case "context": return lane.context || null;
      case "usage": return usedBy(lane, { priced });
    }
  };
  return lanes.map(lane => ({ id: laneId(lane), title: laneName(lane), value: read(lane) }))
    .sort((a, b) => {
      const x = a.value, y = b.value;
      const byField = x == null || y == null ? Number(x == null) - Number(y == null)
        : (ascending ? 1 : -1) * (typeof x === "number" && typeof y === "number" ? x - y : names.compare(String(x), String(y)));
      return byField || names.compare(a.title, b.title) || a.id.localeCompare(b.id);
    }).map(row => row.id);
}

/** Preserve status for badges and actions. Newly arrived rows follow the ones held under the pointer. */
export function ranked(board: Board, ids: string[]) {
  const arrange = (lanes: LiveLane[]) => {
    const left = new Map(lanes.map(lane => [laneId(lane), lane]));
    const rows: LiveLane[] = [];
    for (const id of ids) {
      const lane = left.get(id);
      if (lane) {
        rows.push(lane);
        left.delete(id);
      }
    }
    return rows.concat([...left.values()]);
  };
  return { active: arrange([...board.needs, ...board.yours, ...board.working]), quiet: arrange(board.quiet) };
}
