import type { JobQuote, NestRequest, Pricing, RequestSheet, ShopPricing } from './types.js';

const either = (s: RequestSheet) => `${Math.max(s.width_mm, s.height_mm)}x${Math.min(s.width_mm, s.height_mm)}`;
/** A sheet size, either way round, as the browser remembers its price. A leftover to use up has a price of its own. */
export const sizeKey = (s: RequestSheet) => `${either(s)}${s.use_first ? ' first' : ''}`;

/** The sizes of a job, each once. */
export const sheetSizes = (request: NestRequest) =>
  request.sheets.filter((s, i) => request.sheets.findIndex((o) => sizeKey(o) === sizeKey(s)) === i);

/** What a sheet of a job costs: the price typed for its size, or without one what a sheet costs. */
export function sheetPrice({ sizes = {}, sheet_cost }: ShopPricing, request: NestRequest, sheet: RequestSheet): number | undefined {
  // A size that becomes one to use first keeps its price until it gets another.
  const own = sizes[sizeKey(sheet)] ?? sizes[either(sheet)];
  // A leftover was free in a job with other sheets. The next job's only sheet is not one because it has that size.
  return own === undefined || (own === 0 && sheetSizes(request).length < 2) ? sheet_cost ?? own : own;
}

/** The price typed for a job's only size: of that size, and of every size without its own. */
export function onlyPrice({ sizes }: ShopPricing, sheet: RequestSheet, cost: number | undefined): Partial<ShopPricing> {
  const others = Object.entries(sizes ?? {}).filter(([key]) => key !== sizeKey(sheet) && key !== either(sheet));
  return { sheet_cost: cost, sizes: Object.fromEntries(cost === undefined ? others : [...others, [sizeKey(sheet), cost]]) };
}

/** What the engine takes: prices by stock id. */
export function enginePricing(shop: ShopPricing, request: NestRequest): Pricing {
  const { sizes: _, ...pricing } = shop;
  const own = request.sheets.flatMap((s, i): [string, number][] => {
    const cost = sheetPrice(shop, request, s);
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
