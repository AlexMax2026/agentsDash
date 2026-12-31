import { compact, dollars, shortBytes } from "../../shared/format";
import { useApp, type OverviewSelection } from "../../shared/state";

export function useSelection(): [OverviewSelection, (choice: Partial<OverviewSelection>) => void] {
  const { view, updateView } = useApp();
  return [
    view.overview,
    (choice) => updateView((prev) => ({ ...prev, overview: { ...prev.overview, ...choice } })),
  ];
}

export const METRICS = {
  Tokens: { key: "tokens", text: (value: number) => compact(Math.trunc(value)) },
  Cost: { key: "cost", text: dollars },
  "Request I/O": { key: "requests", text: (value: number) => compact(Math.trunc(value)) },
  "Data I/O": { key: "data", text: (value: number) => shortBytes(Math.trunc(value)) },
} as const;
export type Metric = keyof typeof METRICS;
