import { placementKey } from './edit';
import { cutOffText } from './rolls';
import type { NestResult, RequestSheet } from './types';
import { lengthText, withUnit } from './units';
import type { AppState } from './use-app';
import type { Search } from './use-search';

/** How much of its rolls a layout takes, but for what is cut already. */
export function CutOffRoll({ app: { job: { cut }, unit }, result }: { app: AppState; result: NestResult }) {
  const pieces = result.cut_off?.filter((p) => !cut.has(p.sheet_id)) ?? [];
  return pieces.length && !result.validation.pending ? <p class="cut-off">{cutOffText(pieces, unit)}</p> : null;
}

/** The sheets that somebody counted, or that are leftovers, and that the layout does not use: easy to miss, and maybe not
 * what was meant. */
export function UnusedSheets({ app, search, result }: { app: AppState; search: Search; result: NestResult }) {
  const { job: { request, locked, cut }, change, unit, totalCopies } = app;
  const used = new Set(result.layout.sheets.map((s) => s.stock_id));
  const unused = request.sheets.filter((s) => (s.count || s.outline_mm?.length) && !used.has(s.id!));
  if (!unused.length || result.validation.pending) return null;
  const called = (s: RequestSheet) => (s.name?.trim() ? `“${s.name.trim()}”`
    : `sheet size ${request.sheets.indexOf(s) + 1} (${lengthText(s.width_mm, unit, 0)} × ${withUnit(s.height_mm, unit, 0)})`);
  const listed = (sheets: RequestSheet[]) => sheets.map(called).join(', ').replace(/, ([^,]*)$/, ' and $1');
  /** To use them is a part of the same step as the layout that does. */
  function useFirst(sheets: RequestSheet[]) {
    const by = {};
    change((j) => ({ ...j, request: { ...j.request, sheets: j.request.sheets.map((s) => (sheets.includes(s) ? { ...s, use_first: true, count: s.count ?? 1 } : s)) } }), by);
    void search.run(by);
  }
  const [first, others] = [unused.filter((s) => s.use_first), unused.filter((s) => !s.use_first)];
  // One that is used first stays empty when no part fits on it, or when every part that is not cut or locked has a place on others of its kind.
  const early = new Set(request.sheets.filter((s) => s.use_first).map((s) => s.id));
  const late = new Set(result.layout.sheets.filter((s) => !early.has(s.stock_id) && !cut.has(s.id)).map((s) => s.id));
  const { placements } = result.layout;
  const small = placements.length < totalCopies || placements.some((p) => late.has(p.sheet_id) && !locked.has(placementKey(p)));
  const it = others.length === 1 ? 'it' : 'them';
  return (
    <>
      {others.length ? <p class="hint unused-sheets">Not used: {listed(others)}. {result.cut_off?.length ? 'Every part has a place' : 'The layout takes fewer sheets or less material'} without {it}. <button type="button" class="link" onClick={() => useFirst(others)}>Use {it} first</button></p> : null}
      {first.length ? <p class="hint unused-sheets">Not used: {listed(first)}. {small ? 'No part fits on' : 'Every part has a place without'} {first.length === 1 ? 'it' : 'them'}.</p> : null}
    </>
  );
}
