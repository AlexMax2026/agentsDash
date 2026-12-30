// Series tones, 6-step heat ramps (exact parity with mac/Shared/SeriesPalette.swift)
// and agent/family logos.
import { AGENTS } from "./rules";
import type { ModelFamily, SeriesTone } from "./types";

export const TONE_ORDER: SeriesTone[] = [
  "haiku",
  "sonnet",
  "opus",
  "fable",
  "mythos",
  "luna",
  "codex",
  "gpt",
  "sol",
  "astra",
  "flashLite",
  "flash",
  "pro",
  "ultra",
  "olive",
  "lemon",
  "orchid",
  "slate",
  "neutral",
];

const HEAT_RAMPS: Record<SeriesTone, string[]> = {
  haiku: ["#4b3e24", "#73613b", "#9f8653", "#c3a467", "#e6c27b", "#f3dfb9"],
  sonnet: ["#593710", "#88561e", "#bb782c", "#e59439", "#f8b97b", "#fbdbbd"],
  opus: ["#6d2600", "#a53e00", "#e05700", "#ff7e45", "#ffb293", "#ffd8c8"],
  fable: ["#7b0020", "#ba0035", "#f13654", "#ff7881", "#ffafb0", "#ffd6d6"],
  mythos: ["#760044", "#b30069", "#e63890", "#ff6eaf", "#ffaacb", "#ffd4e3"],
  luna: ["#294830", "#426f4c", "#5d996a", "#73bc83", "#8bde9d", "#b8f2c3"],
  codex: ["#134c2d", "#237548", "#33a064", "#41c57c", "#4ee893", "#96fbbb"],
  gpt: ["#2b4546", "#466b6c", "#619395", "#79b5b7", "#8fd6d8", "#b1eff0"],
  sol: ["#004b40", "#007463", "#00a089", "#00c4a9", "#00e7c7", "#65ffe1"],
  astra: ["#004661", "#006c94", "#0095ca", "#00b7f8", "#80d3ff", "#c0e8ff"],
  flashLite: ["#2a4259", "#436788", "#5f8eba", "#84add5", "#b1cbe4", "#d6e3f0"],
  flash: ["#113d7e", "#1f5fbe", "#4587ed", "#7baaf2", "#acc9f6", "#d3e2fa"],
  pro: ["#480b9e", "#6a3ccf", "#8e69fa", "#aa97fc", "#c7befd", "#e1ddfe"],
  ultra: ["#5d0087", "#8927be", "#b156ea", "#cc82ff", "#deb3ff", "#edd7ff"],
  olive: ["#374619", "#576c2c", "#79953f", "#95b74f", "#b0d95e", "#c8f472"],
  lemon: ["#454112", "#6b6621", "#938d31", "#b5ad3e", "#d6cc4a", "#f2e755"],
  orchid: ["#5b285e", "#89438d", "#b26ab6", "#d489d8", "#e8b2ea", "#f3d7f4"],
  slate: ["#303b6e", "#525f95", "#7886ba", "#9ca7cc", "#bfc7de", "#dde1ed"],
  neutral: ["#3c3f49", "#5f636e", "#858993", "#a6a8b0", "#c5c7cc", "#e0e1e4"],
};

/** For the hours of a week. No model uses this hue. */
const WORK_RAMP = ["#3f2b66", "#5f4496", "#8261c4", "#a581ea", "#c9a9ff", "#e6d8ff"];

export function toneColor(tone: SeriesTone | string): string {
  return `var(--series-${tone || "neutral"})`;
}

/** The shade of an amount, from 0 for nothing to 6. More stands out more from the window in both themes. */
export function heatColor(tone: SeriesTone | "work", band: number, light: boolean): string {
  if (band <= 0) return light ? "#e5e4eb" : "#2f2e36";
  const ramp = tone === "work" ? WORK_RAMP : (HEAT_RAMPS[tone] ?? HEAT_RAMPS.neutral);
  const idx = Math.max(0, Math.min(5, band - 1));
  return light ? ramp[5 - idx] : ramp[idx];
}

export function agentLogoUrl(app: string): string | null {
  const info = AGENTS[app];
  return info ? `/logos/${info.logo}.png` : null;
}

/** A mark in one color. The logo of Codex is a solid tile once it is tinted, so its maker's outline stands in. */
export function agentMarkUrl(app: string): string | null {
  return app === "Codex" ? "/logos/openai.png" : agentLogoUrl(app);
}

const FAMILY_LOGO: Partial<Record<ModelFamily, string>> = {
  Claude: "claude-color",
  GPT: "openai",
  Gemini: "gemini-color",
  DeepSeek: "deepseek-color",
  Qwen: "qwen",
  Kimi: "moonshot",
  GLM: "zhipu",
  MiniMax: "minimax",
  Mistral: "mistral",
};

export function familyLogoUrl(family: ModelFamily | null | undefined): string | null {
  if (!family) return null;
  const file = FAMILY_LOGO[family];
  return file ? `/logos/${file}.png` : null;
}
