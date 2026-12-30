import { TrafficList } from "../../shared/components/TrafficList";
import { useApp } from "../../shared/state";
import { Sockets } from "./Sockets";

export function NetworkPage() {
  const { view: { networkTab } } = useApp();
  return <div className="network-page">{networkTab === "Process sockets" ? <Sockets /> : <TrafficList />}</div>;
}
