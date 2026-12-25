import type { Layout, NestRequest, RequestSheet } from './types.js';

/** Which of the request's sheet sizes a sheet is, from 0: the engine calls one `sheet-type-1` if it has no id. */
export function sizeOf(request: NestRequest, layout: Layout, sheet: string): number {
  const stock = layout.sheets.find((s) => s.id === sheet)?.stock_id;
  const own = request.sheets.findIndex((s) => s.id === stock);
  const at = own >= 0 ? own : Number(stock?.replace('sheet-type-', '')) - 1;
  return request.sheets[at] ? at : 0;
}

/** The size that a sheet was taken from. */
export const stockOf = (request: NestRequest, layout: Layout, sheet: string): RequestSheet => request.sheets[sizeOf(request, layout, sheet)];
