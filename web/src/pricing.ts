import type { JobQuote, NestRequest, Pricing, RequestSheet, ShopPricing } from './types';

/** A sheet size as the browser remembers its price. A leftover to use up has a price of its own. */
export const sizeKey = (s: RequestSheet) => `${s.width_mm}x${s.height_mm}${s.use_first ? ' first' : ''}`;

/** The sizes of a job, each once. */
export const sheetSizes = (request: NestRequest) =>
  request.sheets.filter((s, i) => request.sheets.findIndex((o) => sizeKey(o) === sizeKey(s)) === i);

/** What a sheet costs: the price of its size, or without one what a sheet costs. */
export const sheetPrice = ({ sizes, sheet_cost }: ShopPricing, sheet?: RequestSheet) => (sheet && sizes?.[sizeKey(sheet)]) ?? sheet_cost;

/** The price typed for a job's only size, which is also the price of sizes without one. */
export function onlyPrice({ sizes }: ShopPricing, sheet: RequestSheet | undefined, cost: number | undefined): Partial<ShopPricing> {
  const others = Object.entries(sizes ?? {}).filter(([key]) => !sheet || key !== sizeKey(sheet));
  return { sheet_cost: cost, sizes: Object.fromEntries(sheet && cost !== undefined ? [...others, [sizeKey(sheet), cost]] : others) };
}

/** What the engine takes: prices by stock id. A size without one costs what a sheet costs. */
export function enginePricing({ sizes: known = {}, ...pricing }: ShopPricing, request: NestRequest): Pricing {
  const own = request.sheets.flatMap((s, i): [string, number][] => {
    const cost = known[sizeKey(s)];
    return cost === undefined ? [] : [[s.id ?? `sheet-type-${i + 1}`, cost]];
  });
  return { ...pricing, stock_costs: Object.fromEntries(own) };
}

/** What an order takes more than it did before, or null when nothing the quote counts has changed. */
export function changeText({ change, costs }: JobQuote): string | null {
  if (!change) return null;
  const signed = (v: number, digits: number) => `${v < 0 ? '−' : '+'}${Math.abs(v).toFixed(digits)}`;
  const count = (n: number, what: string) => `${signed(n, 0)} ${what}${Math.abs(n) === 1 ? '' : 's'}`;
  const { sheets, placed_parts: parts, estimated_seconds: seconds, total_cost: cost } = change;
  if (!sheets && !parts && Math.abs(seconds ?? 0) < 3 && Math.abs(cost ?? 0) < 0.005) return null;
  return [count(sheets, 'sheet'), count(parts, 'part'), ...(seconds === undefined ? [] : [`${signed(seconds / 60, 1)} min`]),
    ...(cost === undefined ? [] : [`${costs!.currency} ${signed(cost, 2)}`])].join(' · ');
}
