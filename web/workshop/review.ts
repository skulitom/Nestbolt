import { unzip } from '../src/zip.js';
import { csvRecords } from '../src/order-csv.js';
import { drawings } from './sample.js';
import type { Point, Stage } from './sample.js';

/** This checker is only for the supplied straight-edged, millimetre job. Read actual
 * cut contours independently of the order report, drawing names and solver. */
export const MAX_BYTES = 4 * 1024 * 1024;
const tolerance = 0.001;

// Reports retain a short category only. Parser errors can contain private filenames.
export const issues = {
  project: 'Editable project instead of cutting files',
  previous: 'A sheet from the first batch was included',
  stock: 'Sheet size or paired cutting files',
  reports: 'Order or sorting list disagreed with the cuts',
  shape: 'Drawing units or outlines',
  spacing: 'Margins or spacing',
} as const;
export class CheckError extends Error {
  constructor(readonly issue: keyof typeof issues, message: string) { super(message); }
}

// Translation, quarter turn, starting vertex and traversal direction do not change a part.
function signature(points: Point[]) {
  const variants = [];
  for (let turn = 0; turn < 4; turn++) {
    const x0 = Math.min(...points.map(([x]) => x)), y0 = Math.min(...points.map(([, y]) => y));
    const vertices = points.map(([x, y]) => `${Math.round((x - x0) * 1000)},${Math.round((y - y0) * 1000)}`);
    for (const ring of [vertices, [...vertices].reverse()]) {
      for (let i = 0; i < ring.length; i++) variants.push([...ring.slice(i), ...ring.slice(0, i)].join(' '));
    }
    points = points.map(([x, y]) => [-y, x]);
  }
  return variants.sort()[0];
}

const designs = new Map(drawings.map((d, i) => [signature(d.points), i]));
const cross = ([x, y]: Point, [u, v]: Point, [a, b]: Point) => (u - x) * (b - y) - (v - y) * (a - x);

function near(a: Point[], b: Point[]) {
  for (let i = 0; i < a.length; i++) {
    const p = a[i], q = a[(i + 1) % a.length];
    let inside = false;
    for (let j = 0; j < b.length; j++) {
      const r = b[j], s = b[(j + 1) % b.length];
      const dx = s[0] - r[0], dy = s[1] - r[1];
      if (cross(p, q, r) * cross(p, q, s) < 0 && cross(r, s, p) * cross(r, s, q) < 0) return true;
      if ((r[1] > p[1]) !== (s[1] > p[1]) && p[0] < r[0] + (p[1] - r[1]) * dx / dy) inside = !inside;
      const t = Math.min(1, Math.max(0, ((p[0] - r[0]) * dx + (p[1] - r[1]) * dy) / (dx * dx + dy * dy)));
      if (Math.hypot(p[0] - r[0] - t * dx, p[1] - r[1] - t * dy) < 1 - tolerance) return true;
    }
    if (inside) return true;
  }
  return false;
}

function countSheet(text: string) {
  const file = text.replaceAll('\r', '');
  const sections = file.split('\nENTITIES\n');
  const end = sections[1]?.indexOf('\nENDSEC\n');
  if (sections.length !== 2 || end < 0 || !/\n\$INSUNITS\n *70\n4\n/.test(sections[0])) {
    throw new CheckError('shape', 'Check that the DXFs are in millimetres.');
  }
  const lines = sections[1].slice(0, end).split('\n');
  if (lines.pop()?.trim() !== '0') throw new Error('The DXF section is incomplete.'); // ENDSEC code
  const counts = drawings.map(() => 0);
  const parts: Point[][] = [];
  // Read code/value pairs in order. An integer coordinate can look exactly
  // like a group code (e.g. 42, the polyline bulge).
  let at = 0;
  while (at < lines.length) {
    if (lines[at++].trim() !== '0' || at >= lines.length) throw new Error('A DXF entity is incomplete.');
    const kind = lines[at++];
    const fields = new Map<string, string[]>();
    while (at < lines.length && lines[at].trim() !== '0') {
      const key = lines[at++].trim();
      if (at >= lines.length) throw new Error('A DXF value is missing.');
      const values = fields.get(key) ?? [];
      values.push(lines[at++].trim());
      fields.set(key, values);
    }
    const values = (key: string) => fields.get(key) ?? [];
    if (values('8').join() === 'SHEET') continue;
    if (kind !== 'LWPOLYLINE' || values('8').join() !== 'CUT' || values('70').join() !== '1'
      || values('42').some(value => Number(value) !== 0)) {
      throw new CheckError('shape', 'Use the original sample drawings with separate, closed cut outlines.');
    }
    const xs = values('10'), ys = values('20');
    const points: Point[] = xs.map((x, i) => [Number(x), Number(ys[i])]);
    const index = xs.length === ys.length && points.length === Number(values('90').join()) && points.length <= 8 && points.length >= 3
      && points.every(([x, y]) => Number.isFinite(x) && Number.isFinite(y)) ? designs.get(signature(points)) : undefined;
    if (index === undefined) throw new CheckError('shape', 'An outline differs from the samples. Check the job, units and quarter turns.');
    if (points.some(([x, y]) => Math.min(x, y, 600 - x, 400 - y) < 6 - tolerance)) {
      throw new CheckError('spacing', 'A piece is too close to the sheet edge. Check margins and edge spacing.');
    }
    if (parts.length >= 55 || parts.some((part) => near(points, part) || near(part, points))) {
      throw new CheckError('spacing', 'Check the number of pieces and the 1 mm spacing between them.');
    }
    parts.push(points);
    counts[index]++;
  }
  if (!parts.length) throw new Error('A sheet is missing its cut outlines.');
  return { counts, parts };
}

// This job exports only straight M/L/Z paths on CUT. Never load a submitted
// SVG as an image or insert it into the page. Compare the two coordinate
// systems at the same position on the sheet, including every segment.
function checkSvg(svg: string, parts: Point[][]) {
  const fail = () => { throw new CheckError('stock', 'The SVG and DXF cuts differ. Choose the original sheets ZIP.'); };
  const layers = svg.split('<g id="CUT"');
  const layer = layers[1]?.split('</g>')[0];
  if (layers.length !== 2 || !layer || !layers[1].includes('</g>') || layer.includes('transform=')) return fail();
  const paths = layer.split('<path ').slice(1);
  if (paths.length !== parts.length) return fail();
  const same = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1]) <= tolerance;
  const remaining = [...parts];
  for (const path of paths) {
    const d = /\bd="([^"]+)"/.exec(path)?.[1];
    if (!d || d.length > 512 || !d.startsWith('M ') || !d.endsWith(' Z')) return fail();
    const points: Point[] = d.slice(2, -2).split(' L ').map(pair => {
      const [x, y, extra] = pair.split(' ');
      if (!x || !y || extra !== undefined) return fail();
      return [Number(x), 400 - Number(y)];
    });
    if (same(points[0], points[points.length - 1])) points.pop();
    const index = remaining.findIndex(part => {
      if (part.length !== points.length) return false;
      const start = part.findIndex(p => same(p, points[0]));
      return start >= 0 && [1, -1].some(step => points.every((p, i) =>
        same(p, part[(start + step * i + part.length) % part.length])));
    });
    if (index < 0) return fail();
    remaining.splice(index, 1);
  }
}

// Manual jobs have no order CSVs. Record that distinction. For a linked job,
// compare both the per-sheet sorting counts and the previous cuts with the DXFs.
function checkReports(files: Map<string, Uint8Array>, stage: Stage, bySheet: Map<string, number[]>) {
  const list = files.get('cutting-list.csv'), order = files.get('order-check.csv');
  if (!list && !order) return false;
  const fail = () => { throw new CheckError('reports', 'The order or sorting list differs from the cutting files. Check the original download.'); };
  function table(data?: Uint8Array) {
    if (!data) return fail();
    const [header, ...rows] = csvRecords(new TextDecoder('utf8', { fatal: true }).decode(data));
    if (!header || rows.length > 55 || new Set(header.fields).size !== header.fields.length) return fail();
    return rows.map(({ fields }) => (name: string) => fields[header.fields.indexOf(name)]);
  }
  const remaining = new Map([...bySheet].map(([key, counts]) => [key, counts.slice()]));
  for (const cell of table(list)) {
    const counts = remaining.get(cell('sheet'));
    const index = drawings.findIndex((d) => d.name === cell('filename'));
    if (!counts?.[index] || cell('on_sheet') !== String(counts[index]) || cell('batch') !== 'complete'
        || cell('width_mm') !== '600' || cell('height_mm') !== '400') return fail();
    counts[index] = 0;
  }
  if ([...remaining.values()].some((counts) => counts.some(Boolean))) return fail();
  const due = new Map(drawings.map((d) => [d.name, d]));
  for (const cell of table(order)) {
    const d = due.get(cell('filename'));
    if (!d) return fail();
    const cut = stage === 'revision' ? d.first : 0;
    if (cell('ordered') !== String(d[stage] + cut) || cell('entered') !== cell('ordered')
        || cell('cut') !== String(cut) || cell('to_cut') !== String(d[stage])
        || cell('on_new_sheets') !== cell('to_cut') || cell('unplaced') !== '0' || cell('issue') !== '') return fail();
    due.delete(d.name);
  }
  if (due.size) return fail();
  return true;
}

export function checkCuttingZip(bytes: Uint8Array, stage: Stage, cut: string[] = []) {
  if (bytes.length > MAX_BYTES) throw new Error('This ZIP is too large for the sample job.');
  const files = unzip(bytes);
  if (files.has('project.json')) throw new CheckError('project', 'This is the editable project. Choose the cutting ZIP for the sheets.');
  const decode = new TextDecoder('utf-8', { fatal: true });
  const counts = drawings.map(() => 0), bySheet = new Map<string, number[]>();
  for (const [name, data] of files) {
    if (name === 'cutting-list.csv' || name === 'order-check.csv') continue;
    if (name.endsWith('.svg') && files.has(name.replace(/\.svg$/, '.dxf'))) continue;
    const sheet = /^sheets\/[^/]*(sheet-(?:0|[1-9]\d*))\.dxf$/.exec(name)?.[1];
    if (!sheet || bySheet.has(sheet) || bySheet.size >= 55) throw new Error('Check the cutting files for duplicate or unknown sheets.');
    if (cut.includes(sheet)) throw new CheckError('previous', 'This ZIP includes a sheet from the first batch. Check which sheets are marked cut.');
    const svg = files.get(name.replace(/\.dxf$/, '.svg'));
    const xml = svg && decode.decode(svg);
    if (!xml || !/<svg [^>]*\bwidth="600mm" height="400mm" viewBox="0 0 600 400"/.test(xml.slice(0, 500))) {
      throw new CheckError('stock', 'Check the 600 × 400 mm sheet size and keep the original SVG and DXF pair.');
    }
    const { counts: sheetCounts, parts } = countSheet(decode.decode(data));
    checkSvg(xml, parts);
    sheetCounts.forEach((n, i) => { counts[i] += n; });
    bySheet.set(sheet, sheetCounts);
  }
  if (!bySheet.size) throw new Error('Choose the original sheet ZIP from Nestbolt.');
  const differences = drawings.filter((d, i) => d[stage] !== counts[i]).length;
  const linked = differences ? undefined : checkReports(files, stage, bySheet);
  return { counts, sheets: [...bySheet.keys()], differences, linked, pieces: counts.reduce((a, b) => a + b, 0) };
}
export type CuttingCheck = ReturnType<typeof checkCuttingZip>;
