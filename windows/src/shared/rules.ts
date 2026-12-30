// Client-side cache for the three Rust presentation rules (src/app/rules.rs):
// model naming/family/tone, tool action/noun, and session/event status words.
// Warmed in batches from Rust (`rules`) so drawing stays synchronous.
import { resolveRules } from "./bridge";
import type { ModelFamily, ModelRule, SeriesTone, ToolRule } from "./types";

const modelCache = new Map<string, ModelRule>();
const toolCache = new Map<string, ToolRule>();
const statusCache = new Map<string, string>();
const listeners = new Set<() => void>();

let pendingModels = new Set<string>();
let pendingTools = new Set<string>();
let pendingStatuses = new Set<string>();
let flushTimer: ReturnType<typeof setTimeout> | null = null;

function notify() {
  for (const fn of listeners) fn();
}

export function subscribeRules(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

function scheduleFlush() {
  if (flushTimer !== null) return;
  flushTimer = setTimeout(async () => {
    flushTimer = null;
    const models = [...pendingModels];
    const tools = [...pendingTools];
    const statuses = [...pendingStatuses];
    pendingModels = new Set();
    pendingTools = new Set();
    pendingStatuses = new Set();
    if (!models.length && !tools.length && !statuses.length) return;
    try {
      const reply = await resolveRules(models, tools, statuses);
      for (const [k, v] of Object.entries(reply.models ?? {})) {
        modelCache.set(k, {
          family: (v.family as ModelFamily | null) ?? null,
          short: v.short,
          tier: v.tier,
          tone: v.tone as SeriesTone,
        });
      }
      for (const [k, v] of Object.entries(reply.tools ?? {})) {
        toolCache.set(k, v);
      }
      for (const [k, v] of Object.entries(reply.statuses ?? {})) {
        statusCache.set(k, v);
      }
      notify();
    } catch {
      // Keep fallback values until next resolve
    }
  }, 0);
}

export function warmRules(items: { models?: string[]; tools?: string[]; statuses?: string[] }): void {
  let dirty = false;
  for (const m of items.models ?? []) {
    if (m && !modelCache.has(m)) {
      pendingModels.add(m);
      dirty = true;
    }
  }
  for (const t of items.tools ?? []) {
    if (t && !toolCache.has(t)) {
      pendingTools.add(t);
      dirty = true;
    }
  }
  for (const s of items.statuses ?? []) {
    if (s && !statusCache.has(s)) {
      pendingStatuses.add(s);
      dirty = true;
    }
  }
  if (dirty) scheduleFlush();
}

export function modelInfo(id: string): ModelRule {
  const cached = modelCache.get(id);
  if (cached) return cached;
  if (id) {
    pendingModels.add(id);
    scheduleFlush();
  }
  return { family: null, short: id, tier: "", tone: "neutral" };
}

export function shortModelName(id: string): string {
  if (!id) return "Unknown";
  return modelInfo(id).short || id;
}

export function toolInfo(name: string): ToolRule {
  const cached = toolCache.get(name);
  if (cached) return cached;
  if (name) {
    pendingTools.add(name);
    scheduleFlush();
  }
  return { action: null, name, noun: name };
}

export function statusName(status: string): string {
  const cached = statusCache.get(status);
  if (cached !== undefined) return cached;
  if (status) {
    pendingStatuses.add(status);
    scheduleFlush();
  }
  return status;
}

export const AGENTS: Record<string, { name: string; tone: SeriesTone; logo: string }> = {
  Codex: { name: "Codex", tone: "codex", logo: "codex-color" },
  "Claude Code": { name: "Claude Code", tone: "opus", logo: "claudecode-color" },
  agy: { name: "Antigravity", tone: "flash", logo: "antigravity-color" },
};

export const AGENT_ORDER = ["Codex", "Claude Code", "agy"] as const;

export const agentTone = (app: string): SeriesTone => AGENTS[app]?.tone ?? "neutral";

export function agentName(app: string): string {
  return AGENTS[app]?.name ?? (app || "Unknown");
}

export function inAgentOrder(apps: Iterable<string>): string[] {
  const set = new Set(apps);
  return AGENT_ORDER.filter((a) => set.has(a));
}

export function needsLabel(count: number): string {
  return count === 1 ? "1 session needs you" : `${count} sessions need you`;
}
