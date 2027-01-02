import type { JobQuote, NestRequest, Pricing, RequestSheet, ShopPricing } from './types.js';

/** A sheet size as the browser remembers its price. A leftover to use up has a price of its own. */
export const sizeKey = (s: RequestSheet) => `${s.width_mm}x${s.height_mm}${s.use_first ? ' first' : ''}`;
const turned = (s: RequestSheet): RequestSheet => ({ ...s, width_mm: s.height_mm, height_mm: s.width_mm });

/** The sizes of a job, each once. */
export const sheetSizes = (request: NestRequest) =>
  request.sheets.filter((s, i) => request.sheets.findIndex((o) => sizeKey(o) === sizeKey(s)) === i);

/** The price typed for a size, either way round, or null for an emptied one. One to use first has the price of its size
 * until it gets its own. */
function typed({ sizes = {} }: ShopPricing, s: RequestSheet): number | null | undefined {
  const own = [s, turned(s)].map((o) => sizes[sizeKey(o)]).find((cost) => cost !== undefined);
  return own === undefined && s.use_first ? typed({ sizes }, { ...s, use_first: undefined }) : own;
}

/** A job with one size has one box, for what a sheet costs. A leftover to use first is not such a sheet. */
export const oneBox = (request: NestRequest) => sheetSizes(request).length < 2 && !request.sheets[0]?.use_first;

/** The price a size had as the only one of a job. In `sizes` it is apart from the price beside other sizes, which can be
 * that of a leftover. */
const ALONE = ' alone';
const alone = (s: RequestSheet) => sizeKey(s) + ALONE;

/** What a sheet costs in the job `request`. */
export function sheetPrice(shop: ShopPricing, request: NestRequest, sheet: RequestSheet): number | undefined {
  const [only] = request.sheets;
  const inBox = oneBox(request) && only && [only, turned(only)].some((s) => sizeKey(s) === sizeKey(sheet));
  const { sizes = {} } = shop;
  // Nobody can say of which size a stored 0 was typed: earlier versions kept it for every size.
  const sheet_cost = shop.sheet_cost || undefined;
  if (inBox) return sizes[alone(sheet)] ?? sizes[alone(turned(sheet))] ?? sheet_cost ?? typed(shop, sheet) ?? undefined;
  const own = typed(shop, sheet);
  return own === undefined ? sheet_cost : own ?? undefined;
}

/** Without the 0 that the one box keeps for a piece at hand, of every size or of `sheet`, either way round. */
function withoutFree(sizes: NonNullable<ShopPricing['sizes']>, sheet?: RequestSheet) {
  const gone = (key: string) => sizes[key + ALONE] === 0 && (!sheet || [sheet, turned(sheet)].some((s) => sizeKey(s) === key));
  return Object.fromEntries(Object.entries(sizes).filter(([key, cost]) => cost !== 0 || !gone(key.replace(ALONE, ''))));
}

/** The price typed for a size beside others; an emptied box is no price. */
export const sizePrice = ({ sizes = {} }: ShopPricing, sheet: RequestSheet, cost: number | undefined): Partial<ShopPricing> =>
  ({ sizes: { ...withoutFree(sizes, sheet), [sizeKey(sheet)]: cost ?? null } });

/** The price typed into the one box: of that size, and of sizes without their own. A free sheet is a piece at hand: its 0
 * is of that size only, and the next price typed here or for that size ends it. */
export function onlyPrice({ sizes = {} }: ShopPricing, sheet: RequestSheet, cost: number | undefined): Partial<ShopPricing> {
  const keys = [sheet, turned(sheet)].flatMap((s) => [sizeKey(s), alone(s)]);
  const others = Object.fromEntries(Object.entries(cost ? withoutFree(sizes) : sizes).filter(([key]) => !keys.includes(key)));
  return { sheet_cost: cost || undefined, sizes: cost === undefined ? others : { ...others, [sizeKey(sheet)]: cost, [alone(sheet)]: cost } };
}

/** What changes when sizes go: a whole sheet that is left alone keeps its price, which its one box then shows. */
export function pricesWithout(shop: ShopPricing, before: NestRequest, sheets: RequestSheet[]): Partial<ShopPricing> {
  const [left] = sheets;
  const cost = left && oneBox({ ...before, sheets }) && !left.count && typed(shop, left);
  if (!cost) return {};
  const { [alone(turned(left))]: _, ...sizes } = shop.sizes ?? {};
  return { sizes: { ...sizes, [alone(left)]: cost } };
}

/** What the engine takes: prices by stock id, without one for all sheets, which would be an emptied size's too. `now` is the job on screen, whose boxes the prices are from. */
export function enginePricing(shop: ShopPricing, request: NestRequest, now = request): Pricing {
  const { sizes: _, sheet_cost: _all, ...pricing } = shop;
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
