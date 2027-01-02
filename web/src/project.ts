import { validOrder } from './order.js';
import type { Board, CheckReport, ImportEntry, ImportSelection, Layout, Library, NamedSize, NestRequest, NestResult, Project } from './types.js';
import { isSkeletonCuts } from './skeleton-cuts.js';
import { unzip } from './zip.js';

export async function readProjectZip(file: File): Promise<unknown> {
  const json = unzip(new Uint8Array(await file.arrayBuffer())).get('project.json');
  if (!json) throw new Error('This ZIP has no project.json. Choose a Project ZIP.');
  try {
    return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(json));
  } catch {
    throw new Error('The project.json in this ZIP is unreadable. Open an intact project copy.');
  }
}

function hasRequest(r: NestRequest) {
  return Array.isArray(r?.parts) && r.parts.every(p => typeof p?.id === 'string' && p.rotations
      && (p.rotations.kind !== 'list' || Array.isArray(p.rotations.degrees)))
    && Array.isArray(r.sheets) && r.sheets.length > 0
    && r.sheets.every(s => Number.isFinite(s?.width_mm) && Number.isFinite(s.height_mm)
      && s.margins_mm && Array.isArray(s.defects_mm));
}

function hasLayout(layout: Layout) {
  return Array.isArray(layout?.sheets) && layout.sheets.every(s => typeof s?.id === 'string')
    && Array.isArray(layout.placements) && layout.placements.every(p => typeof p?.part_id === 'string'
      && typeof p.sheet_id === 'string' && Array.isArray(p.transform?.translation));
}

const strings = (value: unknown) => Array.isArray(value) && value.every(s => typeof s === 'string');
const pair = (value: unknown) => Array.isArray(value) && value.length === 2 && value.every(Number.isFinite);
const sizes = (parts: NamedSize[]) => Array.isArray(parts) && parts.every(p => typeof p?.id === 'string' && pair(p.size_mm));

function hasSelection(c: ImportSelection) {
  return c && typeof c === 'object' && !Array.isArray(c)
    && [c.layers, c.unticked, c.colors, c.engraveLayers, c.sheetLayers].every(list => list === undefined || strings(list));
}

// Import warnings and revision notes are displayed even when the project has
// no layout for the engine to check. Older jobs may have no structured entries.
function hasEntry(e: ImportEntry) {
  if (typeof e?.kind !== 'string') return false;
  if ('source' in e && (typeof e.source?.entity !== 'string' || typeof e.source.layer !== 'string'
    || (e.source.id != null && typeof e.source.id !== 'string'))) return false;
  switch (e.kind) {
    case 'outline_crosses': return !!e.source && (e.at_mm == null || pair(e.at_mm));
    case 'unknown_block': return !!e.source && typeof e.block === 'string';
    case 'unresolved_use': return !!e.source && typeof e.href === 'string';
    case 'skipped': return !!e.source && typeof e.reason === 'string';
    case 'degenerate_contour': return !!e.source;
    case 'open_artwork': return Array.isArray(e.sources);
    case 'not_selected': return typeof e.layer === 'string';
    default: return true;
  }
}

function hasImports({ imports }: Pick<Library, 'imports'>) {
  if (imports === undefined) return true;
  if (!Array.isArray(imports)) return false;
  for (const item of imports) {
    if (typeof item?.file !== 'string' || (item.drawing !== undefined && typeof item.drawing !== 'string')) return false;
    const { report, newer } = item;
    if (!report || typeof report !== 'object' || Array.isArray(report)) return false;
    if (report.entries !== undefined && !(Array.isArray(report.entries) && report.entries.every(hasEntry))) return false;
    const holes = report.holes_from_other_layers;
    if (holes !== undefined && !(strings(holes?.layers) && strings(holes.shared) && Number.isFinite(holes.holes))) return false;
    const splitting = report.splitting_colors;
    if (splitting !== undefined && !(Array.isArray(splitting) && splitting.every(c => typeof c?.color === 'string'
      && /^#[0-9a-f]{6}$/.test(c.rgb) && Number.isFinite(c.outlines) && Number.isFinite(c.holes)))) return false;
    const around = report.outlines_around_parts;
    if (around !== undefined && !(Number.isFinite(around?.outlines) && Number.isFinite(around.taken) && strings(around.parts))) return false;
    for (const list of [report.layers, report.colors]) {
      if (list !== undefined && !(Array.isArray(list) && list.every(c => typeof c?.name === 'string'))) return false;
    }
    if (![item.options, item.chosen].every(c => c === undefined || hasSelection(c))) return false;
    if (newer !== undefined && !(Array.isArray(newer) && newer.every(n =>
      typeof n?.board === 'string' && sizes(n.added) && sizes(n.gone)))) return false;
  }
  return true;
}

// A cut mark on a missing sheet would silently turn into more pieces to cut.
function hasCutSheets(b: Project | Board) {
  if (b.cutSheets === undefined) return true;
  if (!strings(b.cutSheets)) return false;
  const layout = b.result?.layout ?? b.kept;
  const ids = new Set(layout?.sheets.map(s => s.id));
  return b.cutSheets.every(id => ids.has(id));
}

/** Check the structures needed to reopen a job before replacing any of the current state.
 * Unfinished orders and layouts that still need edits must remain recoverable. The engine
 * independently checks geometry before exporting cutting files. */
function hasJob(b: Project | Board) {
  const lib = b?.library;
  return hasRequest(b?.request)
    && (lib === null ? b.request.parts.length === 0 : Array.isArray(lib?.parts) && strings(lib.warnings) && hasImports(lib)
      && lib.parts.every(p => typeof p?.id === 'string' && typeof p.source === 'string'
        && Array.isArray(p.bounds_mm) && Array.isArray(p.polygon?.outer) && Array.isArray(p.polygon.holes)))
    && (b.result === null || (hasLayout(b.result?.layout) && typeof b.result.validation?.valid === 'boolean'
      && Array.isArray(b.result.validation.violations)))
    && (!b.kept || hasLayout(b.kept))
    && (!b.before || (hasRequest(b.before.request) && hasLayout(b.before.layout)))
    && (!b.failed || (Array.isArray(b.failed.parts) && b.failed.parts.every(p => typeof p?.id === 'string' && typeof p.source === 'string')
      && Array.isArray(b.failed.asked) && b.failed.asked.every(p => typeof p?.id === 'string') && hasImports(b.failed)))
    && (!b.choices || Object.values(b.choices).every(hasSelection))
    && (b.locked === undefined || strings(b.locked)) && hasCutSheets(b);
}

/** A split job saves its current board at the top level. Its position is the only
 * one missing from the other boards. Tabs and orders address each board by label. */
function hasBoardList({ board, boards }: Project): boolean {
  if (boards === undefined) return board === undefined;
  if (!Array.isArray(boards)) return false;
  if (!boards.length) return board === undefined;
  if (typeof board !== 'string') return false;
  const names = new Set([board]), positions = new Set<number>();
  for (const b of boards) {
    if (typeof b?.label !== 'string' || names.has(b.label) || !hasJob(b)
      || !Number.isInteger(b.at) || b.at < 0 || b.at > boards.length || positions.has(b.at)) return false;
    names.add(b.label);
    positions.add(b.at);
  }
  return true;
}

export function withCheck(result: NestResult, report: CheckReport): NestResult {
  const { common_line = null, lead_in = null, offcut_lines: _, skeleton_cuts: _cuts, metrics_as_cut: _as_cut, ...validation } = report;
  return { ...result, validation, common_line, lead_in };
}

const hasOffcutLine = (line: Project['offcutLine']) => !!line && ['straight', 'stepped'].includes(line.shape)
  && typeof line.gap_mm === 'number' && line.gap_mm >= 0.1 && line.gap_mm <= 1000;

type Check = (library: Library, request: NestRequest, layout: Layout) => Promise<CheckReport>;

export async function checkedProject(value: unknown, check: Check): Promise<Project> {
  const p = value as Project;
  if (p?.version !== 1 || typeof p.name !== 'string' || !hasJob(p)
    || [p.dxfInches, p.dxfArcs, p.sheetMarks, p.lightburnOutline].some(v => v !== undefined && typeof v !== 'boolean')
    || (p.answered !== undefined && !strings(p.answered))
    || (p.offcutLine !== undefined && !hasOffcutLine(p.offcutLine))
    || (p.skeletonCuts !== undefined && !isSkeletonCuts(p.skeletonCuts))
    || (p.unopened !== undefined && (!Array.isArray(p.unopened) || !p.unopened.every(f => typeof f === 'string' && f.length)))) {
    throw new Error('This is an incomplete or unsupported Nestbolt project. Your current job is unchanged.');
  }
  if (!hasBoardList(p)) throw new Error('The boards in this project are incomplete or inconsistent. Open an intact copy. Your current job is unchanged.');
  if (p.order !== undefined && !validOrder(p.order)) throw new Error('The saved order is unreadable. Open an intact project copy.');
  // A saved report may predate the layout or the current engine. Check every
  // board before showing counts, including boards outside the current tab.
  // Keep invalid layouts editable. A partial set of locks (kept) is not a result.
  const next = { ...p, boards: p.boards?.map(board => ({ ...board })) };
  for (const job of [next, ...next.boards ?? []]) {
    if (!job.result) continue;
    if (!job.library) throw new Error('The layout has no drawings. Your current job is unchanged.');
    try {
      const report = await check(job.library, job.request, job.result.layout);
      job.result = withCheck(job.result, report);
    } catch (error) {
      const board = 'label' in job ? job.label : next.board;
      throw new Error(`Could not check ${board ? `board ${board}` : 'the saved layout'}. Your current job is unchanged. ${error instanceof Error ? error.message : error}`);
    }
  }
  return next;
}
