import { fingerprint, heldOn } from './boards.js';
import { csv, parseOrder } from './order-csv.js';
import { copiesByPart, MAX_COPIES, quantityIssue } from './quantities.js';
import type { Board, Library, LibraryPart, OrderLine, Project, RequestPart } from './types.js';

export type OrderBoard = Pick<Board, 'library' | 'request' | 'result' | 'locked' | 'kept' | 'cutSheets'> & { label?: string };
export const orderKey = (id: string, board?: string) => JSON.stringify([board, id]);
export function projectBoards(project: Pick<Project, keyof Omit<OrderBoard, 'label'> | 'board' | 'boards'>): OrderBoard[] {
  const boards: OrderBoard[] = [...project.boards ?? []].sort((a, b) => a.at - b.at);
  const taken = new Set(project.boards?.map((b) => b.at));
  const at = boards.findIndex((_, i) => !taken.has(i));
  boards.splice(at < 0 ? boards.length : at, 0, { ...project, label: project.board });
  return boards;
}

export interface Design {
  key: string;
  id: string;
  file: string;
  board?: string;
  part?: LibraryPart;
  current: number;
  held: number;
  cut: number;
  /** On a validated sheet that has not been cut. */
  planned: number;
  multiple: boolean;
}

const folded = (s: string) => s.trim().normalize('NFC').toLowerCase();
const stem = (s: string) => s.replace(/\.(?:dxf|svg|lbrn2?)$/i, '');

/** A filename may itself contain a #. Only treat it as the boundary after a known filename. */
function drawingName(library: Library, part: LibraryPart): string {
  if (library.lightburn) return library.lightburn.file;
  const source = part.source;
  const first = source.split('#', 1)[0];
  if (first.length === source.length || source.indexOf('#', first.length + 1) < 0) return first;
  return library.imports?.filter((i) => source.startsWith(i.file + '#')).sort((a, b) => b.file.length - a.file.length)[0]?.file ?? first;
}

export function designsFor(boards: OrderBoard[]): Design[] {
  return boards.flatMap((b) => {
    const { library } = b;
    const parts = new Map(library?.parts.map((p) => [p.id, p]));
    const files = new Map<string, string>(), count = new Map<string, number>();
    if (library) for (const p of library.parts) {
      const file = drawingName(library, p);
      files.set(p.id, file);
      count.set(file, (count.get(file) ?? 0) + 1);
    }
    const held = copiesByPart(heldOn(b));
    const cut = copiesByPart(b.result?.layout ?? b.kept, new Set(b.cutSheets));
    const placed = copiesByPart(b.result?.validation.valid ? b.result.layout : null);
    return b.request.parts.map(({ id, quantity }) => {
      const file = files.get(id) ?? '', done = cut.get(id) ?? 0;
      return { key: orderKey(id, b.label), board: b.label, id, file, current: quantity, part: parts.get(id),
        multiple: (count.get(file) ?? 0) > 1, held: held.get(id) ?? 0, cut: done,
        planned: Math.max(0, (placed.get(id) ?? 0) - done) };
    });
  });
}

// A part number can be reused for different geometry on a later import. Make the operator review that
// change, including engraving. Each import creates new part objects. Typing quantities never rehashes them.
const fingerprints = new WeakMap<LibraryPart, string>();
function drawingOf(part?: LibraryPart): string {
  if (!part) return '';
  let value = fingerprints.get(part);
  if (!value) {
    value = fingerprint(JSON.stringify([part.source, part.label, part.polygon, part.components, part.holes, part.artwork]));
    fingerprints.set(part, value);
  }
  return value;
}

export function orderTemplate(designs: Design[]): string {
  const boards = designs.some((d) => d.board !== undefined);
  const ids = designs.some((d) => d.multiple) || new Set(designs.map((d) => folded(d.file))).size !== designs.length;
  return csv([[...boards ? ['board'] : [], ids ? 'part_id' : 'filename', 'quantity'],
    ...designs.map((d) => [...boards ? [d.board ?? ''] : [], ids ? d.id : d.file, d.current])]);
}

/** A split or join that only changes the tab carrying a design preserves its reference. When two boards
 * share an ID, do not guess which copy or which quantity a joined part stands for. */
export function onBoards(order: OrderLine[], boards: OrderBoard[]): OrderLine[] {
  const names = new Map<string, string | undefined>(), repeated = new Set<string>();
  for (const b of boards) for (const p of b.request.parts) {
    if (names.has(p.id)) repeated.add(p.id);
    names.set(p.id, b.label);
  }
  const seen = new Set<string>();
  for (const { id } of order) {
    if (seen.has(id)) repeated.add(id);
    seen.add(id);
  }
  return order.map((line) => names.has(line.id) && !repeated.has(line.id) ? { ...line, board: names.get(line.id) } : line);
}

/** Reject broken references. A job over the combined limit can be reopened and split again. */
export function validOrder(order: OrderLine[]): boolean {
  if (!Array.isArray(order) || !order.length) return false;
  const seen = new Set<string>();
  for (const line of order) {
    if (!line || typeof line.id !== 'string' || !line.id || typeof line.file !== 'string' || typeof line.drawing !== 'string' || !line.drawing
      || (line.board !== undefined && typeof line.board !== 'string') || quantityIssue(line.quantity)) return false;
    const key = orderKey(line.id, line.board);
    if (seen.has(key)) return false;
    seen.add(key);
  }
  return true;
}

export interface Match {
  line?: number;
  name: string;
  design?: Design;
  quantity?: number;
  entered?: string;
  previous?: number;
  changed?: boolean;
  replaced?: boolean;
  problem?: string;
}
export interface Preview {
  matches: Match[];
  problems: string[];
  order?: OrderLine[];
  total: number;
  changes: number;
  drawingsToCheck: string[];
}

/** Each name must identify exactly one listed design. The same drawing can appear on several boards. */
function matcher(designs: Design[]) {
  // One ambiguous filename may represent thousands of parts. Do not scan them all again on every row.
  const byName = new Map<string, Design | null>();
  const put = (key: string, d: Design) => {
    const previous = byName.get(key);
    byName.set(key, previous === undefined || previous === d ? d : null);
  };
  const add = (kind: string, name: string, d: Design) => {
    if (!name.trim()) return;
    const key = kind + name;
    put(key, d);
    if (d.board !== undefined) put(JSON.stringify([d.board, key]), d);
  };
  for (const d of designs) {
    add('exact:', d.id, d);
    add('id:', folded(d.id), d);
    add('file:', folded(d.file), d);
    add('stem:', folded(stem(d.file)), d);
  }
  // Undo the spreadsheet-safe prefix of a downloaded template.
  const plain = (s: string) => s.replace(/^'(?=\s*[=+@\-\uFF1D\uFF0B\uFF0D\uFF20'])/, '');
  return (field: 'id' | 'file' | 'design', name: string, board?: string) => {
    const wanted = plain(name);
    const get = (key: string) => byName.get(board === undefined ? key : JSON.stringify([plain(board), key]));
    if (field === 'id') return get('exact:' + wanted) ?? get('id:' + folded(wanted));
    const basename = folded(wanted.split(/[\\/]/).pop()!);
    const full = get('file:' + basename);
    // e.g. lid.dxf and lid.dxf.svg. A complete filename outranks another file's shortened name.
    const file = full === undefined ? get('stem:' + basename) : full;
    if (field === 'file') return file?.multiple ? null : file;
    const id = get('id:' + folded(wanted));
    // A DXF label may be inferred from nearby text. Only filenames and IDs are reliable order references.
    if (file === undefined) return id;
    if (id !== undefined && id !== file) return null;
    return file?.multiple && !id ? null : file;
  };
}

export function previewOrder(text: string, designs: Design[], previous?: OrderLine[]): Preview {
  const preview: Preview = { matches: [], problems: [], total: 0, changes: 0, drawingsToCheck: [] };
  const { matches, problems } = preview;
  let rows;
  try { rows = parseOrder(text); }
  catch (error) { problems.push((error as Error).message); return preview; }
  const find = matcher(designs);
  const before = new Map(previous?.map((line) => [orderKey(line.id, line.board), line]));
  const identify = (d: { id: string; board?: string }) => d.board === undefined ? d.id : d.board + ' · ' + d.id;
  const seen = new Map<string, Match>();
  const totals = new Map<string | undefined, number>();
  for (const row of rows) {
    const { name, line, board, field } = row;
    const m: Match = { name, line, problem: row.problem, entered: row.quantity };
    matches.push(m);
    if (m.problem) continue;
    if (!name) { m.problem = 'Missing drawing name.'; continue; }
    const d = find(field, name, board);
    if (d === undefined) { m.problem = board === undefined ? 'No matching design.' : `No match on board ${board}.`; continue; }
    if (d === null) {
      m.problem = 'Ambiguous name. Use the part IDs in the template.';
      continue;
    }
    m.design = d;
    const other = seen.get(d.key);
    if (other) {
      m.problem = `Duplicate of row ${other.line}.`;
      other.problem = `Repeated on row ${line}.`;
      continue;
    }
    seen.set(d.key, m);
    if (!d.part) { m.problem = 'Reopen this drawing.'; continue; }
    const old = before.get(d.key);
    before.delete(d.key);
    if (old) {
      m.previous = old.quantity;
      m.replaced = old.drawing !== drawingOf(d.part) || old.file !== d.file;
      if (m.replaced) preview.drawingsToCheck.push(`${identify(d)} changed.`);
    }
    const quantity = /^\d+$/.test(row.quantity) ? Number(row.quantity) : NaN;
    if (Number.isSafeInteger(quantity)) m.quantity = quantity;
    m.problem = quantityIssue(quantity, Math.max(d.held, d.cut));
    if (m.problem) continue;
    totals.set(d.board, (totals.get(d.board) ?? 0) + quantity);
    preview.total += quantity;
    m.changed = quantity !== d.current || (!!previous && (old?.quantity !== quantity || !!m.replaced));
    if (m.changed) preview.changes++;
  }
  for (const d of designs) {
    if (!seen.has(d.key)) matches.push({ name: d.file, design: d, problem: 'Missing from order.' });
  }
  for (const [board, total] of totals) {
    if (total > MAX_COPIES) problems.push(`${board === undefined ? 'The job' : 'Board ' + board} has ${total.toLocaleString()} copies. The limit is 10,000.`);
  }
  if (!problems.length && !matches.some((m) => m.problem)) {
    for (const removed of before.values()) {
      preview.drawingsToCheck.push(`${identify(removed)} will be removed (previously ${removed.quantity}).`);
    }
    preview.order = matches.map(({ design, quantity }) => {
      const { id, board, file, part } = design!;
      return { id, board, file, drawing: drawingOf(part), quantity: quantity! };
    });
  }
  return preview;
}

export function quantitiesFor(parts: RequestPart[], board: string | undefined, order: OrderLine[]): RequestPart[] {
  const values = new Map(order.filter((line) => line.board === board).map((line) => [line.id, line.quantity]));
  if (parts.every((p) => values.get(p.id) === p.quantity)) return parts;
  return parts.map((p) => ({ ...p, quantity: values.get(p.id) ?? p.quantity }));
}

/** Applying the whole order in one operation keeps locks and discards only the layouts that actually changed. */
export function withOrder<B extends OrderBoard>(board: B, order: OrderLine[]): B {
  const parts = quantitiesFor(board.request.parts, board.label, order);
  return parts === board.request.parts ? board : { ...board, request: { ...board.request, parts }, result: null, kept: heldOn(board) };
}

export interface CountRow {
  id: string;
  board?: string;
  file: string;
  design?: Design;
  ordered: number;
  cut: number;
  planned: number;
  toCut: number;
  unplaced: number;
  problem?: string;
}

export function reviewOrder(designs: Design[], order?: OrderLine[]) {
  const lines = new Map<string, OrderLine>();
  const totals = new Map<string | undefined, number>();
  for (const line of order ?? []) {
    lines.set(orderKey(line.id, line.board), line);
    totals.set(line.board, (totals.get(line.board) ?? 0) + line.quantity);
  }
  let canRestore = !!order;
  const rows: CountRow[] = designs.map((d) => {
    const { id, board, file, cut, planned } = d;
    const line = lines.get(d.key);
    lines.delete(d.key);
    const ordered = line?.quantity ?? (order ? 0 : d.current);
    let problem: string | undefined;
    if (order && !line) problem = 'Missing from order.';
    else if (!d.part || (line && (line.drawing !== drawingOf(d.part) || line.file !== d.file))) problem = 'Drawing changed. Check it again.';
    else if ((totals.get(board) ?? 0) > MAX_COPIES) problem = 'Over 10,000 copies on this board. Split by layer or revise the order.';
    else if (line && quantityIssue(ordered, Math.max(d.cut, d.held))) problem = 'Check locked and cut copies.';
    if (problem) canRestore = false;
    else if (line && ordered !== d.current) problem = `Entered ${d.current}, ordered ${ordered}.`;
    else if (ordered < cut + planned) { problem = 'Too many copies on sheets.'; canRestore = false; }
    return { id, board, file, design: d, ordered, cut, planned, toCut: Math.max(0, ordered - cut),
      unplaced: Math.max(0, ordered - cut - planned), problem };
  });
  for (const line of lines.values()) {
    canRestore = false;
    rows.push({ ...line, ordered: line.quantity, cut: 0, planned: 0, toCut: line.quantity, unplaced: line.quantity,
      problem: 'Missing from Parts.' });
  }
  const issues = rows.filter((r) => r.problem);
  const sum = (field: 'ordered' | 'cut' | 'planned' | 'toCut' | 'unplaced') => rows.reduce((n, r) => n + r[field], 0);
  return { rows, issues, canRestore: canRestore && !!issues.length, ordered: sum('ordered'), cut: sum('cut'),
    planned: sum('planned'), toCut: sum('toCut'), unplaced: sum('unplaced') };
}

export type OrderReview = ReturnType<typeof reviewOrder>;
