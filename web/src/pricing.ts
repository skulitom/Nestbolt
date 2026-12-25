import type { JobQuote, NestRequest, Pricing, RequestSheet, ShopPricing } from './types';

/** A sheet size as the browser remembers its price. A leftover to use up has a price of its own. */
export const sizeKey = (s: RequestSheet) => `${s.width_mm}x${s.height_mm}${s.use_first ? ' first' : ''}`;

/** The sizes of a job, each once. */
export const sheetSizes = (request: NestRequest) =>
  request.sheets.filter((s, i) => request.sheets.findIndex((o) => sizeKey(o) === sizeKey(s)) === i);

/** What the engine takes: prices by stock id. A size without one costs what a sheet costs. */
export function enginePricing({ sizes: known = {}, ...pricing }: ShopPricing, request: NestRequest): Pricing {
  if (sheetSizes(request).length < 2) return pricing;
  const own = request.sheets.flatMap((s, i): [string, number][] => {
    const cost = known[sizeKey(s)];
    return cost === undefined ? [] : [[s.id ?? `sheet-type-${i + 1}`, cost]];
  });
  return { ...pricing, stock_costs: Object.fromEntries(own) };
}

/** What an order takes more than it did before, or null when nothing the quote counts has changed. */
export function changeText(now: JobQuote, before: JobQuote): string | null {
  const signed = (v: number, digits: number) => `${v < 0 ? '−' : '+'}${Math.abs(v).toFixed(digits)}`;
  const count = (n: number, what: string) => `${signed(n, 0)} ${what}${Math.abs(n) === 1 ? '' : 's'}`;
  const minutes = (q: JobQuote) => ((q.estimated_cut_seconds ?? 0) + (q.estimated_mark_seconds ?? 0)) / 60;
  const sheets = now.sheets_used - before.sheets_used, parts = now.placed_parts - before.placed_parts;
  const time = minutes(now) - minutes(before), cost = (now.costs?.total_cost ?? 0) - (before.costs?.total_cost ?? 0);
  if (!sheets && !parts && Math.abs(time) < 0.05 && Math.abs(cost) < 0.005) return null;
  return [count(sheets, 'sheet'), count(parts, 'part'), ...(now.estimated_cut_seconds ? [`${signed(time, 1)} min`] : []),
    ...(now.costs ? [`${now.costs.currency} ${signed(cost, 2)}`] : [])].join(' · ');
}
