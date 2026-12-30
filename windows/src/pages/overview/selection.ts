import { useApp, type OverviewSelection } from "../../shared/state";

export function useSelection(): [OverviewSelection, (choice: Partial<OverviewSelection>) => void] {
  const { view, updateView } = useApp();
  return [
    view.overview,
    (choice) => updateView((prev) => ({ ...prev, overview: { ...prev.overview, ...choice } })),
  ];
}
