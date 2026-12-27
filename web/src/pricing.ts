import type { JobQuote, NestRequest, Pricing, RequestSheet, ShopPricing } from './types.js';

/** A sheet size as the browser remembers its price. A leftover to use up has a price of its own. */
export const sizeKey = (s: RequestSheet) => `${s.width_mm}x${s.height_mm}${s.use_first ? ' first' : ''}`;
const turned = (s: RequestSheet): RequestSheet => ({ ...s, width_mm: s.height_mm, height_mm: s.width_mm });

/** The sizes of a job, each once. */
export const sheetSizes = (request: NestRequest) =>
  request.sheets.filter((s, i) => request.sheets.findIndex((o) => sizeKey(o) === sizeKey(s)) === i);

/** The price typed for a size, either way round. One to use first has the price of its size until it gets its own. */
const typed = ({ sizes = {} }: ShopPricing, s: RequestSheet): number | undefined =>
  sizes[sizeKey(s)] ?? sizes[sizeKey(turned(s))] ?? (s.use_first ? typed({ sizes }, { ...s, use_first: undefined }) : undefined);

/** A job with one size has one box, for what a sheet costs. A leftover to use first is not such a sheet. */
export const oneBox = (request: NestRequest) => sheetSizes(request).length < 2 && !request.sheets[0]?.use_first;

/** What a sheet costs in this job. `sizes` can hold what a leftover of the same size cost in an earlier one, so the
 * size with the one box goes by that box. */
export function sheetPrice(shop: ShopPricing, request: NestRequest, sheet: RequestSheet): number | undefined {
  const [only] = request.sheets;
  const inBox = oneBox(request) && only && [only, turned(only)].some((s) => sizeKey(s) === sizeKey(sheet));
  return inBox ? shop.sheet_cost ?? typed(shop, sheet) : typed(shop, sheet) ?? shop.sheet_cost;
}

/** The price typed into the one box: of that size, and of sizes without their own. */
export function onlyPrice({ sizes = {} }: ShopPricing, sheet: RequestSheet, cost: number | undefined): Partial<ShopPricing> {
  const { [sizeKey(sheet)]: _, [sizeKey(turned(sheet))]: __, ...others } = sizes;
  return { sheet_cost: cost, sizes: cost === undefined ? others : { ...others, [sizeKey(sheet)]: cost } };
}

/** What is left of the prices when a size goes: a whole sheet left alone keeps its price, which its one box then shows. */
export function pricesWithout(shop: ShopPricing, before: NestRequest, sheets: RequestSheet[]): Partial<ShopPricing> {
  const [left] = sheets;
  return left && oneBox({ ...before, sheets }) && !left.count ? onlyPrice(shop, left, sheetPrice(shop, before, left)) : {};
}

/** What the engine takes: prices by stock id. `now` is the job on screen, whose boxes the prices are from. */
export function enginePricing(shop: ShopPricing, request: NestRequest, now = request): Pricing {
  const { sizes: _, ...pricing } = shop;
  const own = request.sheets.flatMap((s, i): [string, number][] => {
    const cost = sheetPrice(shop, now, s);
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
