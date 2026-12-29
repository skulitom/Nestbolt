import { stockId } from './boards.js';
import { drawingAdvice, type DrawingChecks } from './drawing-checks.js';
import { boardStems, exportFilename, fileStem, isNested } from './export-names.js';
import { partSize } from './fit.js';
import { csv } from './order-csv.js';
import { orderKey, projectBoards } from './order.js';
import type { Design, OrderReview } from './order.js';
import type { Placement, Project } from './types.js';

/** File names, included boards and cut sheets must agree in the ZIP and the operator's list. */
export function cuttingFiles(project: Project) {
  const { name, boards = [] } = project;
  const labels = project.board === undefined ? [] : [project.board, ...boards.map((b) => b.label)];
  const stems = boardStems(name, labels);
  // The same CSV and warning note must compare equal from every board tab.
  return projectBoards(project).flatMap(({ library, request, result, cutSheets, label }) => {
    if (!library || !result || !isNested({ result })) return [];
    const formats: ('svg' | 'dxf' | 'lbrn2')[] = library.lightburn
      ? (request.lead_in ? ['lbrn2', 'svg', 'dxf'] : ['lbrn2']) : ['svg', 'dxf'];
    const stem = library.lightburn ? '' : stems.get(label ?? '') ?? fileStem(name, '');
    const cut = new Set(cutSheets);
    const sheets = result.layout.sheets.filter((s) => !cut.has(s.id)).map((s) => ({
      ...s, files: formats.map((format) => ({
        format, name: (stem ? stem + '-' : '') + exportFilename(library, result.layout, s.id, format),
      })),
    }));
    return [{ library, request, result, label, sheets }];
  });
}

export interface SheetPart {
  design: Design;
  placements: Placement[];
  mirrored: number;
}

/** One row per design on each physical sheet. A second file format is another way to cut that same sheet. */
export function cuttingList(batches: ReturnType<typeof cuttingFiles>, review: OrderReview) {
  const designs = new Map(review.rows.flatMap((r) => r.design ? [[r.design.key, r.design] as const] : []));
  const list = batches.flatMap(({ label, sheets, request, result, library }) => {
    const bySheet = new Map(sheets.map((s) => [s.id, new Map<string, SheetPart>()]));
    for (const placement of result.layout.placements) {
      const { sheet_id, part_id, transform } = placement;
      const onSheet = bySheet.get(sheet_id);
      if (!onSheet) continue;
      const design = designs.get(orderKey(part_id, label));
      if (!design?.part) throw new Error(`Check ${part_id} on ${sheet_id} before cutting.`);
      const item: SheetPart = onSheet.get(part_id) ?? { design, placements: [], mirrored: 0 };
      item.placements.push(placement);
      if (transform.mirrored) item.mirrored++;
      onSheet.set(part_id, item);
    }
    const stocks = new Map(request.sheets.map((stock, at) => [stockId(request.sheets, at), stock]));
    const leadFlags = new Map<string, number>();
    for (const p of result.lead_in?.parts ?? []) {
      leadFlags.set(p.sheet_id, (leadFlags.get(p.sheet_id) ?? 0) + p.flags.length);
    }
    return sheets.map(({ id, stock_id, files }) => {
      const stock = stocks.get(stock_id);
      if (!stock) throw new Error(`Check stock for ${id} before cutting.`);
      const parts = [...bySheet.get(id)!.values()].map(p => ({ ...p, count: p.placements.length }))
        .sort((a, b) => a.design.id.localeCompare(b.design.id, 'en', { numeric: true }));
      const editable = request.lead_in ? files.find((f) => f.format === 'lbrn2') : undefined;
      return { id, board: label, files, stock, stockId: stock_id, library, parts, count: parts.reduce((sum, p) => sum + p.count, 0),
        editable, leads: !!request.lead_in, leadFlags: leadFlags.get(id) ?? 0, common: !!request.common_line };
    });
  });
  if (list.reduce((sum, s) => sum + s.count, 0) !== review.planned) throw new Error('Check the sheet counts before cutting.');
  return list;
}

export type CuttingList = ReturnType<typeof cuttingList>;

/** One note per drawing, including ones missing entirely. Each listed file
 * contains a surviving design from that drawing, not necessarily the defect. */
export function drawingNote(checks: DrawingChecks, list: CuttingList): string {
  const files = new Map<string, Set<string>>();
  for (const sheet of list) for (const { design } of sheet.parts) {
    if (!checks.has(design.file)) continue;
    if (!files.has(design.file)) files.set(design.file, new Set());
    for (const f of sheet.files) if (f !== sheet.editable) files.get(design.file)!.add(f.name);
  }
  return ['Check drawings before cutting', drawingAdvice,
    'Counts cover imported parts only. Use one cutting format per sheet.',
    ...[...checks].flatMap(([file, reasons]) => ['', file, ...reasons, files.has(file)
      ? `Files using this drawing — ${[...files.get(file)!].join(', ')}`
      : 'No new sheet uses this drawing.']), ''].join('\r\n');
}

// Preserve the existing CSV format for a job without any drawing warnings.
function checkColumn(checks: DrawingChecks, file?: string): string[] {
  if (!checks.size) return [];
  if (file === undefined) return ['check_drawing'];
  // The note and printed list have the full details. Avoid repeating a long
  // list of positions on every sheet containing a copy of the same design.
  const reasons = checks.get(file) ?? [];
  const more = reasons.length > 4 ? ` See the cutting list for ${reasons.length - 4} more warnings.` : '';
  return [reasons.slice(0, 4).join(' ') + more];
}

export function cuttingCsv(name: string, list: CuttingList, partial: boolean, checks: DrawingChecks): string {
  return csv([['project', 'batch', 'board', 'sheet', 'stock', 'width_mm', 'height_mm', 'dxf', 'svg', 'lightburn',
    'filename', 'part_id', 'part_width_mm', 'part_height_mm', 'on_sheet', 'of_which_mirrored',
    'lightburn_role', 'review_leadin', 'lead_flags_on_sheet', 'common_line', 'stock_source', ...checkColumn(checks)],
    ...list.flatMap((s) => {
      const file = (type: string) => s.files.find((f) => f.format === type)?.name ?? '';
      return s.parts.map(({ design, count, mirrored }) => [
        name, partial ? 'partial' : 'complete', s.board ?? '', s.id, s.stockId, s.stock.width_mm, s.stock.height_mm,
        file('dxf'), file('svg'), file('lbrn2'), design.file, design.id, ...partSize(design.part!), count, mirrored,
        s.editable ? 'editing only' : file('lbrn2') ? 'cutting' : '', s.leads ? 'yes' : 'no', s.leadFlags,
        s.common ? 'yes' : 'no', s.stock.from_import ?? '', ...checkColumn(checks, design.file),
      ]);
    })]);
}

export function countsCsv(name: string, review: OrderReview, checks: DrawingChecks): string {
  return csv([['project', 'board', 'filename', 'part_id', 'ordered', 'entered', 'cut', 'to_cut', 'on_new_sheets', 'unplaced', 'issue', ...checkColumn(checks)],
    ...review.rows.map((r) => [name, r.board ?? '', r.file, r.id, r.ordered, r.design?.current ?? '', r.cut,
      r.toCut, r.planned, r.unplaced, r.problem ?? '', ...checkColumn(checks, r.file)])]);
}
