import { useEffect, useRef, useSyncExternalStore } from "react";
import { resourceRequest } from "../../shared/bridge";
import type { Inventory, Request, ResourceTab, Snapshot, Status } from "./types";

const reuseMs = 30_000;
const message = (e: unknown) => e instanceof Error ? e.message : String(e);

interface Readings {
  snapshot?: Snapshot;
  inventory?: Inventory;
  readAt?: number;
  storageAt?: number;
  busy: boolean;
  issue?: string;
  statusIssue?: string;
}

// One controller per desktop window. A navigation can detach the view while the native
// request is running. Reattach to the same operation, including any user-initiated changes.
export class ResourceQueries {
  private value: Readings = { busy: false };
  private listeners = new Set<() => void>();
  private expiry?: ReturnType<typeof setTimeout>;
  private version = 0;
  private polling = false;

  read = () => this.value;
  subscribe = (listener: () => void) => {
    clearTimeout(this.expiry);
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
      this.releaseWhenIdle();
    };
  };

  private releaseWhenIdle() {
    if (this.listeners.size || this.value.busy) return;
    clearTimeout(this.expiry);
    this.expiry = setTimeout(() => {
      this.version++;
      this.value = { busy: false };
    }, reuseMs);
  }

  private publish(changes: Partial<Readings>) {
    this.value = { ...this.value, ...changes };
    for (const notify of this.listeners) notify();
  }

  request = async (request: Request) => {
    if (this.value.busy) return;
    this.version++;
    this.publish({ busy: true, issue: undefined, statusIssue: undefined });
    try {
      if (request.action === "storage" || request.action === "cleanStorage") {
        const inventory = await resourceRequest<Inventory>(request);
        const current = this.value.snapshot;
        const snapshot = current && inventory.history ? { ...current, history: inventory.history } : current;
        this.publish({ inventory, snapshot, storageAt: Date.now(), busy: false });
      } else {
        const snapshot = await resourceRequest<Snapshot>(request);
        const scanned = request.action === "scan" || request.action === "clean" || request.action === "stop";
        this.publish({ snapshot, readAt: scanned ? Date.now() : this.value.readAt, busy: false });
      }
    } catch (e) {
      this.publish({ issue: message(e), busy: false });
    } finally {
      this.releaseWhenIdle();
    }
  };

  poll = async () => {
    if (!this.value.snapshot || this.value.busy || this.polling) return;
    const version = this.version;
    this.polling = true;
    try {
      const status = await resourceRequest<Status>({ action: "status" });
      if (version !== this.version) return;
      const snapshot = this.value.snapshot;
      if (JSON.stringify(snapshot.status) !== JSON.stringify(status)) {
        this.publish({ snapshot: { ...snapshot, status }, statusIssue: undefined });
      } else if (this.value.statusIssue) this.publish({ statusIssue: undefined });
    } catch (e) {
      if (version === this.version && this.value.statusIssue !== message(e)) this.publish({ statusIssue: message(e) });
    } finally {
      this.polling = false;
    }
  };
}

export const desktopQueries = new ResourceQueries();

export function useResources(queries: ResourceQueries, tab: ResourceTab, active: boolean, paused: boolean, refresh: number) {
  const readings = useSyncExternalStore(queries.subscribe, queries.read);
  const { busy, snapshot, inventory, issue, statusIssue, readAt, storageAt } = readings;
  const manual = useRef(refresh);
  const visit = useRef<number | undefined>(undefined);
  const tried = useRef(new Set<string>());

  useEffect(() => {
    if (!active || busy) return;
    // Expire data on a new visit, never on incidental renders or a focus change.
    visit.current ??= Date.now();
    const staleBefore = visit.current - reuseMs;
    const storage = tab === "Storage" && !!snapshot;
    const explicit = manual.current !== refresh;
    manual.current = refresh;
    const action = storage ? "storage" : "scan";
    const stamp = storage ? storageAt : readAt;
    const stale = stamp == null || stamp <= staleBefore;
    if (!explicit && (!stale || tried.current.has(action))) return;
    tried.current.add(action);
    void queries.request({ action });
  }, [active, busy, refresh, tab, snapshot, readAt, storageAt, queries]);

  const live = tab === "Automation" && active && !paused && !!snapshot;
  useEffect(() => {
    if (!live) return;
    const timer = setInterval(queries.poll, 15_000);
    return () => clearInterval(timer);
  }, [live, queries]);

  return { snapshot, inventory, busy, request: queries.request,
    issue: issue || (tab === "Automation" ? statusIssue : undefined),
    updated: tab === "Storage" && inventory ? storageAt : snapshot && snapshot.scanned * 1000 };
}
