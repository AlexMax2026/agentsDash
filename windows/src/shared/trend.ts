// The value axis of a rate chart — parity with mac/Shared/Reports/TrendScale.swift. All values are rates already.
const STEPS = [1.25, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10];

export interface TrendScale {
  top: number;
  /** Powers of ten that a logarithmic axis covers. Zero on a linear one. */
  decades: number;
}

export function trendCeiling(peak: number): number {
  if (!(peak > 0)) return 1;
  const unit = 10 ** Math.floor(Math.log10(peak));
  return (STEPS.find((step) => step * unit >= peak) ?? 10) * unit;
}

/** A quarter of the axis is a whole number of decades, so its labels are powers of ten. */
export function logScale(top: number, least: number): TrendScale {
  const high = Math.ceil(Math.log10(top));
  const low = Math.floor(Math.log10(least));
  return { top: 10 ** high, decades: 4 * Math.max(1, Math.ceil((high - low) / 3)) };
}

/** A share of the height. Zero has no logarithm and stays on the baseline. */
export function trendHeight(value: number, { top, decades }: TrendScale): number {
  if (value <= 0) return 0;
  return decades ? Math.max(0, 1 + Math.log10(value / top) / decades) : value / top;
}

/** The value at a quarter of the axis, from the top. */
export function trendTick(quarter: number, { top, decades }: TrendScale): number {
  if (quarter >= 4) return 0;
  return top * (decades ? 10 ** ((-decades * quarter) / 4) : 1 - quarter / 4);
}
