import { heatColor } from "./logos";
import { useApp } from "./state";
import type { SeriesTone } from "./types";

export function useHeat() {
  const { view: { theme } } = useApp();
  return (tone: SeriesTone | "work", shade: number) => heatColor(tone, shade, theme === "Light");
}
