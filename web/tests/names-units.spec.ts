import { expect, test } from '@playwright/test';
import { artworkIn, artworkPaths, engravedPaths } from '../src/engraving.js';
import { exportFilename } from '../src/export-names.js';
import { filesInWords, labelsInWords } from '../src/file-layers.js';
import { jobSheetOf, sheetFiles } from '../src/job-sheet.js';
import type { Printed } from '../src/job-sheet.js';
import { hasOwnName, inWords, withNames, withSizes } from '../src/names.js';
import { CAP, roomOf, textOn } from '../src/piece-text.js';
import { grainOf, inOrder, keptNumber, kindOf, numberIn, sheetNumber, stockOf, toCutFirst } from '../src/sheets.js';
import type { Layout, Library, LibraryPart, NestRequest, PartLabel, PartLabels, Placement, Point, RequestPart, RequestSheet } from '../src/types.js';

// What the page calls parts and sheets, and where it writes that on the pieces: the rules, without a browser.

const part = (id: string, outer: Point[], holes: Point[][] = [], more: Partial<LibraryPart> = {}): LibraryPart => {
  const area = (ring: Point[]) => Math.abs(ring.reduce((sum, [x, y], i) => { const [u, v] = ring[(i + 1) % ring.length]; return sum + x * v - u * y; }, 0)) / 2;
  const [xs, ys] = [outer.map((p) => p[0]), outer.map((p) => p[1])];
  return { id, source: `${id}.svg#1`, polygon: { outer, holes }, holes: [], area_mm2: area(outer) - holes.reduce((sum, h) => sum + area(h), 0),
    bounds_mm: [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)], ...more };
};
const box = (w: number, h: number, x = 0, y = 0): Point[] => [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
const wants = (id: string, more: Partial<RequestPart> = {}): RequestPart => ({ id, quantity: 1, rotations: { kind: 'free' }, allow_mirror: false, priority: 1, ...more });
const sheet = (width_mm: number, height_mm: number, more: Partial<RequestSheet> = {}): RequestSheet => (
  { width_mm, height_mm, count: null, margins_mm: { left: 5, right: 5, top: 5, bottom: 5 }, defects_mm: [], ...more });
const request = (parts: RequestPart[], sheets: RequestSheet[], more: Partial<NestRequest> = {}): NestRequest => (
  { parts, sheets, spacing_mm: 1, edge_spacing_mm: 1, mode: 'all', ...more });
const placement = (part_id: string, copy_index: number, sheet_id: string): Placement => (
  { part_id, copy_index, sheet_id, transform: { translation: [0, 0], rotation_radians: 0, mirrored: false } });
const layout = (sheets: [id: string, stock?: string][], placements: Placement[] = []): Layout => (
  { version: 1, units: 'mm', sheets: sheets.map(([id, stock_id = 'sheet-type-1']) => ({ id, stock_id })), placements });
const library = (parts: LibraryPart[], more: Partial<Library> = {}): Library => ({ version: 1, tolerance: 0.01, warnings: [], parts, ...more });

test('a message of the engine names parts by number and name, and leaves other words alone', () => {
  const names = [{ id: 'BR-101-LH-1', number: 1, name: 'BR-101-LH' }, { id: 'BR-101-LH-12', number: 2, name: 'Left foot' }, { id: '12', number: 3, name: 'Shelf' }];
  expect(inWords(names[0])).toBe('1 BR-101-LH');
  expect(inWords({ number: 7, name: `${'long '.repeat(20)}` })).toBe(`7 ${'long '.repeat(12).trimEnd()}…`);
  expect(withNames('part BR-101-LH-1 does not fit. BR-101-LH-12 is 90 × 12 mm.', names)).toBe('part 1 BR-101-LH does not fit. 2 Left foot is 90 × 12 mm.');
  // A copy counts from 1, and a quantity does not run into a number.
  expect(withNames('BR-101-LH-12#0 overlaps; missing: 3 × BR-101-LH-1', names)).toBe('2 Left foot #1 overlaps; missing: 3 × BR-101-LH');
  for (const other of ['XBR-101-LH-1', 'BR-101-LH-13', '12 pieces']) expect(withNames(`${other} stays`, names)).toBe(`${other} stays`);
});

test('a message of the engine names sheet sizes as the page does', () => {
  // The first of them has left the job since.
  const sheets = [sheet(600, 400, { id: 'sheet-type-2' }), sheet(600, 400, { id: 'sheet-type-3', name: 'Door panel' })];
  expect(withSizes('invalid stock sheet-type-2: no room', sheets)).toBe('invalid stock sheet size 1: no room');
  expect(withSizes('sheet-type-3 and sheet-type-30 differ', sheets)).toBe('“Door panel” and sheet-type-30 differ');
});

test('a part without a name of its own shows its number alone on the pieces', () => {
  expect(hasOwnName(part('kitchen-10', box(9, 9), [], { source: 'kitchen.dxf#CUT/LWPOLYLINE' }), 'kitchen-10')).toBe(false);
  expect(hasOwnName(part('kitchen-10', box(9, 9), [], { source: 'kitchen.dxf#CUT/LWPOLYLINE' }), 'Side panel')).toBe(true);
  // The row of a parts list is called what it says there.
  expect(hasOwnName(part('Shelf', box(9, 9), [], { source: 'order.csv#2' }), 'Shelf')).toBe(true);
});

test('sheets count from 1 in the order of the layout, and those that are cut come last with the number they had', () => {
  const mixed = layout([['sheet-2'], ['sheet-0'], ['sheet-10'], ['sheet-1']]);
  const ordered = inOrder(mixed);
  expect(ordered.sheets.map((s) => s.id)).toEqual(['sheet-0', 'sheet-1', 'sheet-2', 'sheet-10']);
  expect(inOrder(ordered)).toBe(ordered);
  expect(ordered.sheets.map((s) => sheetNumber(ordered, s.id))).toEqual([1, 2, 3, 4]);
  expect(toCutFirst(ordered, new Set(['sheet-0'])).map((s) => sheetNumber(ordered, s.id))).toEqual([2, 3, 4, 1]);
  expect(toCutFirst(ordered, new Set())).toBe(ordered.sheets);
  // Of a layout that was set aside, only the sheets with locked parts are left.
  expect(keptNumber(layout([['sheet-2']]), 'sheet-2')).toBe(3);
  expect(numberIn({ result: null, kept: layout([['sheet-2']]) }, 'sheet-2')).toBe(3);
  expect(exportFilename(library([]), ordered, 'sheet-10', 'dxf')).toBe('sheet-4.dxf');
});

test('a heading says which size or leftover a sheet is, where there is a choice', () => {
  const [plain, small, rest] = [sheet(1220, 2440), sheet(600, 400), sheet(500, 300, { use_first: true, count: 1 })];
  const made = layout([['sheet-0', 'sheet-type-3'], ['sheet-1', 'sheet-type-1'], ['sheet-2', 'sheet-type-2']]);
  const three = request([], [plain, small, rest]);
  expect(made.sheets.map((s) => kindOf(three, made, s.id))).toEqual(['leftover', 'sheet size 1', 'sheet size 2']);
  expect(made.sheets.map((s) => stockOf(three, made, s.id))).toEqual([rest, plain, small]);
  expect(kindOf(request([], [plain]), made, 'sheet-1')).toBeNull();
  expect(kindOf(request([], [sheet(90, 90, { outline_mm: [{ outer: box(90, 60), holes: [] }] })]), made, 'sheet-1')).toBe('leftover');
  // What is written on it says most, and one that is called a leftover is not called that twice.
  expect(['Door panel', ' ', 'Leftover 7'].map((name) => kindOf(request([], [{ ...rest, name }]), made, 'sheet-1'))).toEqual(['leftover “Door panel”', 'leftover', '“Leftover 7”']);
  expect(kindOf(request([], [{ ...plain, name: 'Birch' }]), made, 'sheet-1')).toBe('“Birch”');
  expect(kindOf(request([], [sheet(1500, 3530, { roll: true })]), made, 'sheet-1')).toBe('off the roll');
});

test('a sheet shows its grain only when a part follows one', () => {
  const along = wants('a', { rotations: { kind: 'list', degrees: [0, 180] } });
  const any = wants('a', { rotations: { kind: 'list', degrees: [0, 90, 180, 270] } });
  expect(grainOf(request([along, any], []), sheet(1220, 2440))).toBe('upright');
  expect(grainOf(request([{ ...along, rotations: { kind: 'list', degrees: [90, 270] } }], []), sheet(2440, 1220))).toBe('level');
  for (const none of [[any], [wants('a')], [{ ...along, quantity: 0 }], []]) expect(grainOf(request(none, []), sheet(1220, 2440))).toBeNull();
  // The program does not know the grain of a square. Along a roll it is, however little of it is used.
  expect(grainOf(request([along], []), sheet(600, 600))).toBeNull();
  for (const length of [600, 300]) expect(grainOf(request([along], []), sheet(600, length, { roll: true }))).toBe('upright');
});

// ---- Text on the pieces ----

/** Every letter as wide: per pixel of its size, as the page measures it. */
const letters = (text: string) => 0.6 * text.length;
/** Even-odd over the outline and its holes. */
const covers = ({ polygon }: LibraryPart, [x, y]: Point) => [polygon.outer, ...polygon.holes].reduce((inside, ring) => ring.reduce((now, [ax, ay], i) => {
  const [bx, by] = ring[(i + 1) % ring.length];
  return (ay > y) !== (by > y) && x < ax + ((y - ay) * (bx - ax)) / (by - ay) ? !now : now;
}, inside), false);
/** Points all over the lines of a piece's text, in the frame of the part: turned back, and mirrored back. */
function pointsOn({ at, angle, lines }: NonNullable<ReturnType<typeof textOn>>, { degrees, mirrored }: { degrees: number; mirrored: boolean }, scale: number): Point[] {
  const w = Math.max(...lines.map((l) => letters(l.text) * l.size)) / scale;
  const h = (lines.reduce((sum, l) => sum + CAP * l.size, 0) + 4 * (lines.length - 1)) / scale;
  const turned = ([x, y]: Point, d: number): Point => { const [c, s] = [Math.cos(d * Math.PI / 180), Math.sin(d * Math.PI / 180)]; return [c * x - s * y, s * x + c * y]; };
  return [-0.5, -0.25, 0, 0.25, 0.5].flatMap((u) => [-0.5, 0, 0.5].map((v): Point => {
    const [x, y] = turned([u * w, v * h], angle);
    const [px, py] = turned([at[0] + x, at[1] + y], -degrees);
    return [mirrored ? -px : px, py];
  }));
}
const ELBOW = part('elbow', [[0, 0], [100, 0], [100, 30], [30, 30], [30, 90], [0, 90]]);
const RING = part('ring', box(90, 60), [box(60, 36, 6, 12)]);
const WEDGE = part('wedge', [[0, 0], [120, 0], [0, 70]]);
// Drawn askew: a strip of 110 x 16 mm at 30 degrees.
const STRIP = part('strip', box(110, 16).map(([x, y]): Point => [x * Math.cos(Math.PI / 6) - y * Math.sin(Math.PI / 6), x * Math.sin(Math.PI / 6) + y * Math.cos(Math.PI / 6)]));

test('numbers and names lie inside their piece, beside its holes and never upside down, however it is turned', () => {
  let named = 0;
  for (const p of [ELBOW, RING, WEDGE, STRIP]) for (let degrees = 0; degrees < 360; degrees += 15) for (const mirrored of [false, true]) for (const scale of [0.6, 1.5, 4]) {
    const lies = { degrees, mirrored };
    const text = textOn(roomOf(p), lies, scale, { number: 12, name: 'Side panel' }, letters);
    if (!text) { expect(scale).toBe(0.6); continue; }
    expect(text.angle).toBeGreaterThan(-90);
    expect(text.angle).toBeLessThanOrEqual(90);
    expect(text.lines[0].text).toMatch(/^12\b/);
    expect(Math.min(...text.lines.map((l) => l.size))).toBeGreaterThanOrEqual(9);
    for (const at of pointsOn(text, lies, scale)) expect(covers(p, at), `${p.id} at ${degrees}${mirrored ? ', mirrored' : ''}, ${scale} px/mm: ${JSON.stringify(text)}`).toBe(true);
    if (text.lines.map((l) => l.text).join(' ').includes('Side panel')) named++;
  }
  // At four pixels per millimetre there is room for the name on all of them.
  expect(named).toBeGreaterThanOrEqual(4 * 24 * 2);
});

test('a small piece keeps its number and loses its name, and a tiny one has neither', () => {
  const plate = part('plate', box(60, 40));
  const at = (scale: number, name = 'Side panel') => textOn(roomOf(plate), { degrees: 0, mirrored: false }, scale, { number: 3, name }, letters)?.lines.map((l) => l.text);
  expect(at(4)).toEqual(['3', 'Side panel']);
  expect(at(0.5)).toEqual(['3']);
  expect(at(0.1)).toBeUndefined();
  expect(at(4, '')).toEqual(['3']);
  // The letters do not grow with the sheet, and a flat strip has its number level: on its side an 8 is no number.
  const big = textOn(roomOf(plate), { degrees: 0, mirrored: false }, 40, { number: 3, name: 'Side panel' }, letters)!;
  expect(big.lines.map((l) => l.size)).toEqual([20, 14]);
  expect(textOn(roomOf(part('flat', box(120, 9))), { degrees: 0, mirrored: false }, 1, { number: 8, name: '' }, letters)).toMatchObject({ angle: 0, lines: [{ text: '8' }] });
});

test('numbers and names keep clear of what is engraved, and of a label', () => {
  const lies = { degrees: 0, mirrored: false };
  const on = (p: LibraryPart, label?: PartLabel) => pointsOn(textOn(roomOf(p, label), lies, 3, { number: 4, name: 'Lid' }, letters)!, lies, 3);
  const isAt = (points: Point[], [x0, y0, x1, y1]: number[]) => {
    const [xs, ys] = [points.map((p) => p[0]), points.map((p) => p[1])];
    return Math.min(...xs) < x1 && Math.max(...xs) > x0 && Math.min(...ys) < y1 && Math.max(...ys) > y0;
  };
  const middle = [48, 29, 52, 31];
  expect(isAt(on(part('plain', box(100, 60))), middle)).toBe(true);
  const crossed = part('crossed', box(100, 60), [], { artwork: { contour_colors: ['#000000'],
    elements: [{ svg: '<path d="M0 30L100 30" fill="none" stroke="#ff0000"/>', layer: 'MARK', transform: [1, 0, 0, 1, 0, 0] }] } });
  expect(isAt(on(crossed), [0, 29.9, 100, 30.1])).toBe(false);
  const label: PartLabel = { id: 'plain', text: '4', height_mm: 5, center_mm: [50, 30], angle_degrees: 0, path: 'M48 27.5L52 32.5', mirrored_path: '' };
  expect(isAt(on(part('plain', box(100, 60)), label), middle)).toBe(false);
});

test('a part shows the shapes and lines that its drawing has on it, in the colours of the drawing', () => {
  const at: [number, number, number, number, number, number] = [1, 0, 0, 1, 0, 0];
  const drawn = (...elements: { svg: string; layer?: string }[]) => part('a', box(60, 20), [], { artwork: { contour_colors: ['#000000'], elements: elements.map((e) => ({ ...e, transform: at })) } });
  const path = (rest: string, d = 'M0 0H4V4Z') => ({ svg: `<path d="${d}"${rest}/>` });
  const looks = (...rests: string[]) => artworkPaths(drawn(...rests.map((r) => path(r)))).map(({ fill, rule }) => [fill, rule]);
  expect(looks(' fill="#cc0000" stroke="none"', ' fill="black" fill-rule="evenodd"', ' fill="rgb(1, 2, 3)"', ' fill="currentColor" color="#00ff00"', ''))
    .toEqual([['#cc0000', undefined], ['black', 'evenodd'], ['rgb(1, 2, 3)', undefined], ['#00ff00', undefined], ['black', undefined]]);
  // A line, a shape whose fill cannot be seen, and a colour that is none.
  expect(looks(' fill="none" stroke="#ff0000"', ' fill="#cc0000" fill-opacity="0"', ' fill="url(#wood)"')).toEqual([[undefined, undefined], [undefined, undefined], ['black', undefined]]);
  // A layer that is engraved is drawn as lines, and a text that is not turned into lines cannot be drawn.
  const mixed = drawn({ svg: '<text x="1" y="1">Ann</text>' }, { ...path(' fill="#cc0000"'), layer: 'MARK' });
  expect([artworkPaths(mixed), engravedPaths(mixed)].map((paths) => paths.map((p) => p.fill))).toEqual([[undefined], [undefined]]);
  // A traced photo is left out, on the part or, where many pieces carry a little each, on the sheets.
  expect(artworkPaths(drawn(path('', `M0 0${'L1 1'.repeat(300_000)}`)))).toEqual([]);
  const tag = drawn(...Array.from({ length: 20 }, () => path('')));
  const pieces = (n: number) => layout([['sheet-0']], Array.from({ length: n }, (_, k) => placement('a', k, 'sheet-0')));
  expect([artworkIn(library([tag]), pieces(1_000))(tag).length, artworkIn(library([tag]), pieces(2_000))(tag).length]).toEqual([20, 0]);
});

// ---- Layers, files and the job sheet ----

test('the page says which cuts are on which layer or colour', () => {
  const plain = library([part('a', box(9, 9))]);
  const asked = request([wants('a')], [sheet(600, 400)]);
  expect(filesInWords(plain, asked, null)).toBe('DXF files: cuts on layer CUT. SVG files: cuts black.');
  const labels = { layer: 'LABEL-2', color: '#00a0ff' };
  expect(filesInWords(plain, { ...asked, common_line: { kerf_mm: 0.2 }, lead_in: { kerf_mm: 0.2 } } as NestRequest, labels))
    .toBe('DXF files: cuts on layer CUT, shared cuts on COMMON, lead-ins on LEADIN, labels on LABEL-2. SVG files: cuts black, shared cuts blue, lead-ins red, labels light blue (#00a0ff).');
  const drawn = (...contour_colors: string[]) => library([part('a', box(9, 9), [], { artwork: { contour_colors } })]);
  expect(filesInWords(drawn('#ff0000'), asked, null)).toContain('SVG files: cuts in the colour of the drawing, #ff0000.');
  expect(filesInWords(drawn('#ff0000', '#0000ff'), asked, null)).toContain('SVG files: cuts in the colours of the drawings.');
  const lettered = library([part('a', box(9, 9), [], { artwork: { contour_colors: ['#000000'],
    elements: [{ svg: '<path d="M2 2H4V4H2Z" fill="#cc0000"/>', transform: [1, 0, 0, 1, 0, 0] }] } })]);
  expect(filesInWords(lettered, asked, null)).toBe('DXF files: cuts on layer CUT. SVG files: cuts black, everything else on the parts as drawn.');
  // A hide or a leftover is laid under its outline.
  expect(filesInWords(plain, asked, null, true)).toBe('DXF files: cuts on layer CUT, the outline of the sheet on SHEET. SVG files: cuts black, the outline of the sheet orange. '
    + 'Lay the outline of the sheet over the real piece, and do not cut it.');
  const burn = library([part('a', box(9, 9))], { lightburn: { file: 'lamp.lbrn2' } as Library['lightburn'] });
  expect(filesInWords(burn, asked, null, true)).toBe('LightBurn files keep the layers of your project.');
  expect(filesInWords(burn, { ...asked, lead_in: { kerf_mm: 0.2 } } as NestRequest, null, true)).toBe('LightBurn files keep the layers of your project. '
    + 'Cutting files: cuts on layer CUT, black, and lead-ins on LEADIN, red; the outline of the sheet on SHEET, orange. Lay the outline of the sheet over the real piece, and do not cut it.');
  // Shared cuts need all cuts in one colour, and parts that are not cut do not count.
  expect(filesInWords(drawn('#ff0000'), { ...asked, common_line: { kerf_mm: 0.2 } }, null)).toContain('SVG files: cuts black, shared cuts blue.');
  expect(filesInWords(drawn('#ff0000'), request([wants('a', { quantity: 0 })], []), null)).toContain('SVG files: cuts black.');
});

test('the labels say what to do with them, and how many pieces have none', () => {
  const placements = [placement('a', 0, 's'), placement('a', 1, 's'), placement('b', 0, 's'), placement('c', 0, 's')];
  const labels = (without: string[], numbered: string[]): PartLabels => ({ layer: 'LABEL', color: '#00a0ff', labels: [], note: '',
    without: without.map((id) => ({ id, number: 1, name: id })), numbered: numbered.map((id) => ({ id, number: 1, name: id })) });
  expect(labelsInWords(labels([], []), placements)).toBe('Engrave the labels, do not cut them.');
  expect(labelsInWords(labels(['a'], ['b']), placements)).toBe('Engrave the labels, do not cut them. 2 pieces are too small for one. 1 piece has its number, as the name does not fit.');
});

test('the job sheet has the title of the project, and the names of the files as the download gives them', () => {
  const made = layout([['sheet-0'], ['sheet-1']], [placement('a', 0, 'sheet-0'), placement('a', 1, 'sheet-1')]);
  const printed: Printed = { name: 'Lund 18 mm', board: 'Oak', library: library([part('a', box(9, 9))]), request: request([wants('a', { quantity: 2 })], [sheet(600, 400)]),
    layout: made, cutSheets: ['sheet-0'] };
  // Nothing is cut again from a sheet that is done.
  expect(sheetFiles(printed, 'sheet-0')).toEqual([]);
  expect(sheetFiles(printed, 'sheet-1').map((f) => f.name)).toEqual(['Lund_18_mm-Oak-sheet-2.svg', 'Lund_18_mm-Oak-sheet-2.dxf']);
  const { request: asked, options } = jobSheetOf(printed, 'in');
  expect(asked).toMatchObject({ name: 'Lund 18 mm · Oak', cut_sheets: ['sheet-0'], keep: { placements: [{ copy_index: 0 }] } });
  expect(options).toEqual({ unit: 'in', files: { 'sheet-0': [], 'sheet-1': ['Lund_18_mm-Oak-sheet-2.svg', '.dxf'] } });
  // The engine warns about the edges of a leftover by its id, so there it goes by its name.
  const hide = (id: string, name?: string) => sheet(600, 400, { id, ...(name ? { name } : {}), outline_mm: [{ outer: box(600, 300), holes: [] }] });
  const hides = { ...printed, layout: layout([['sheet-0', 'sheet-type-3'], ['sheet-1', 'sheet-type-1'], ['sheet-2', 'sheet-type-4']], made.placements),
    request: request([wants('a', { quantity: 2 })], [hide('sheet-type-1', 'Hide 7'), sheet(600, 400, { id: 'sheet-type-2', name: 'Birch' }), hide('sheet-type-3', 'Hide 7'), hide('sheet-type-4')]) };
  const named = jobSheetOf(hides, 'mm');
  expect(named.request.sheets.map((s) => s.id)).toEqual(['Hide 7', 'sheet-type-2', 'sheet size 3', 'sheet size 4']);
  expect(named.layout.sheets.map((s) => s.stock_id)).toEqual(['sheet size 3', 'Hide 7', 'sheet size 4']);
  expect(named.request.keep!.sheets).toEqual([{ id: 'sheet-0', stock_id: 'sheet size 3' }]);
  // A project that nobody has named has no title.
  const plain = jobSheetOf({ ...printed, name: 'Untitled project', board: undefined, cutSheets: [] }, 'mm').request;
  expect([plain.name, plain.keep, plain.cut_sheets]).toEqual([undefined, undefined, undefined]);
  const burn = library([part('a', box(9, 9))], { lightburn: { file: 'lamp.lbrn2' } as Library['lightburn'] });
  expect(sheetFiles({ ...printed, library: burn }, 'sheet-1').map((f) => f.name)).toEqual(['lamp-sheet-2.lbrn2']);
  const withLeads = { ...printed, library: burn, request: { ...printed.request, lead_in: { kerf_mm: 0.2 } } as NestRequest };
  expect(jobSheetOf(withLeads, 'mm').options.files!['sheet-1']).toEqual(['lamp-sheet-2.lbrn2', 'lamp-sheet-2-cuts.svg', '.dxf']);
});
