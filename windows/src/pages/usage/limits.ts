import { clockTime, compact, dollars, intervalDrop, limitPeriod, portion, shortDollars, weekday } from "../../shared/format";
import type { UsageAgent, UsageChange, UsageLeft, UsageLimit } from "../../shared/types";

/** Tokens, or what they would cost at API prices. */
export type Unit = "tokens" | "cost";
export interface Amount {
  tokens: number;
  usd: number;
}

export const amountOf = ({ tokens, usd }: Amount, unit: Unit) => (unit === "tokens" ? tokens : usd);
export const tokenText = (tokens: number) => compact(Math.round(tokens));
export function amountText(amount: Amount, unit: Unit): string {
  if (unit === "tokens") return tokenText(amount.tokens);
  return amount.usd > 0 ? dollars(amount.usd) : "$0";
}

/** Where the room is short, such as beside an axis. Like `amountText`, it stops at a tenth of a cent. */
export function briefAmount(value: number, unit: Unit): string {
  const text = compact(Math.round(value), 2);
  if (unit === "tokens") return text;
  if (value >= 1000) return "$" + text;
  return value > 0 && value < 0.1 ? dollars(value) : shortDollars(value);
}

export const usedText = (used: number) => portion(used / 100);
export const leftText = ({ used }: { used: number }) => usedText(Math.min(100, Math.max(0, 100 - used)));

export function planName(app: string, plan: string): string {
  if (!plan) return app === "agy" ? "—" : "Unknown";
  if (app === "Codex" && plan === "prolite") return "Pro 100";
  if (app === "Codex" && plan === "pro") return "Pro 200";
  return plan.split("_").filter(Boolean).map((word) => word[0].toUpperCase() + word.slice(1)).join(" ");
}

export const moment = (time: number) => weekday(time) + " " + clockTime(time, false);
export const transition = (app: string, { before, after, action }: UsageChange) =>
  before === after ? action : planName(app, before) + " → " + planName(app, after);
export const resetRule = (change: UsageChange) => change.fresh ? "New 7d period" : "Same reset";
export const consumed = (limit: UsageLimit) => Math.max(0, Math.round((limit.used - limit.baseline) * 10) / 10);

export const changesBetween = (main: UsageLimit[], from: number, until: number) =>
  main.filter((l) => l.endsAtChange && from < l.end && l.end < until).map((l) => l.end);

/** A percentage point can represent different amounts on opposite sides of a plan change. */
export function usageDrop(main: UsageLimit[], from: number, until: number) {
  if (changesBetween(main, from, until).length) return null;
  return intervalDrop(main.map((l) => l.curve), from, until);
}

export function changeDetails(app: string, change: UsageChange, current: UsageLimit) {
  const balance = (used: number) => leftText({ used }) + " left";
  const note = !change.after ? "The plan could not be identified. Earlier estimates stay in history."
    : change.blocked ? "The new allowance was already used up when the plan changed."
    : change.fresh ? "A new 7d period started with the plan change."
    : "The balance adjustment is excluded from usage.";
  return {
    title: transition(app, change),
    note,
    rows: [
      { label: "Before change", value: balance(change.previous) },
      { label: "After change", value: balance(change.baseline) },
      { label: "Now", value: balance(current.used) },
      { label: resetRule(change), value: moment(current.resets) },
    ],
  };
}

/** Logs name an account only by a number. */
export const accountName = (account: string) => account || "Unknown account";

/** The two main limits of a client share their models. `some` has the weekly limits of some models only. */
export function groupsOf({ left, limits }: UsageAgent) {
  const main = limits.filter((limit) => limit.main);
  const models = left.find((limit) => limit.main)?.models ?? main[0]?.models ?? "";
  return {
    models,
    main,
    short: limits.filter((limit) => !limit.main && limit.models === models && limit.minutes < 1440),
    some: limits.filter((limit) => limit.models !== models && limit.minutes >= 1440),
  };
}

/** Beside the limits of the main models, only the period is new. The others are weekly unless they say so. */
export function limitName({ minutes, models }: UsageLeft, mainModels: string): string {
  const period = limitPeriod(minutes);
  if (models === mainModels) return period;
  const family = models.replaceAll(" models", "").replaceAll(" and ", ", ");
  return minutes === 10_080 ? family : `${family} ${period}`;
}

export function limitInk({ main, models, used }: UsageLeft, mainModels: string) {
  if (main) return used >= 80 ? "danger" : "primary-ink";
  return models === mainModels ? "short" : "some";
}
