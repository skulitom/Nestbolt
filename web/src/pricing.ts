import type { NestRequest, Pricing, RequestSheet, ShopPricing } from './types';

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
