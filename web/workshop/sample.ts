// The same twenty millimetre drawings and requested counts for every trial.
// Only the workshop kit and its tests import this file.
import { csv } from '../src/order-csv.js';

export type Point = [number, number];
export type Stage = 'first' | 'revision';

function outline(i: number): Point[] {
  const w = 38 + 3 * i, h = 20 + (i * 7) % 23;
  const shapes: Point[][] = [
    [[0, 0], [w, 0], [w, h], [0, h]],
    [[0, 0], [w, 0], [w, 10], [16, 10], [16, h], [0, h]],
    [[0, 0], [w, 0], [0, h]],
    [[0, 0], [w, 0], [w, h - 7], [w - 7, h], [7, h], [0, h - 7]],
    [[0, 0], [w, 0], [w, 10], [w - 14, 10], [w - 14, h], [14, h], [14, 10], [0, 10]],
    [[0, 0], [w, 0], [w, h], [w - 11, h], [w - 11, 8], [11, 8], [11, h], [0, h]],
  ];
  return shapes[i % shapes.length];
}

const order: [string, number, number?][] = [
  ['Backplate', 4], ['Angle bracket', 2, 2], ['Corner gusset', 3], ['Cable guard', 1],
  ['Mounting tab', 5], ['Motor cradle', 1], ['Base', 2], ['Latch', 4],
  ['Ramp support', 2], ['Cap', 3], ['Spacer', 5], ['Fork', 2],
  ['Rail, short', 3, 1], ['Left stay', 2], ['Top brace', 1], ['Shield', 2],
  ['Stop #2', 3, 2], ['Fork wide', 1], ['Retainer', 2], ['Right stay', 2],
];

export const drawings = order.map(([name, first, revision = 0], i) =>
  ({ name: name + '.dxf', first, revision, points: outline(i) }));

function dxf(points: Point[]) {
  // Without a version some CAD readers assume R12, before LWPOLYLINE.
  return [0, 'SECTION', 2, 'HEADER', 9, '$ACADVER', 1, 'AC1021', 9, '$INSUNITS', 70, 4, 0, 'ENDSEC',
    0, 'SECTION', 2, 'TABLES', 0, 'TABLE', 2, 'LAYER', 5, '10', 100, 'AcDbSymbolTable', 70, 1,
    0, 'LAYER', 5, '11', 330, '10', 100, 'AcDbSymbolTableRecord', 100, 'AcDbLayerTableRecord',
    2, 'CUT', 70, 0, 62, 7, 6, 'CONTINUOUS', 0, 'ENDTAB', 0, 'ENDSEC',
    0, 'SECTION', 2, 'ENTITIES', 0, 'LWPOLYLINE', 5, '101', 100, 'AcDbEntity',
    8, 'CUT', 100, 'AcDbPolyline', 90, points.length, 70, 1,
    ...points.flatMap(([x, y]) => [10, x, 20, y]), 0, 'ENDSEC', 0, 'EOF', ''].join('\r\n');
}

export function jobFiles() {
  // A multi-select in Job picks up exactly one order. Keep the revision separate.
  const files = new Map(drawings.map(({ name, points }) => ['Job/' + name, dxf(points)]));
  const header = ['filename', 'quantity'];
  const halves = [0, 1].flatMap((half) => drawings.filter((_, i) => i % 2 === half));
  files.set('Job/order.csv', csv([header, ...halves.map((d) => [d.name, d.first])]));
  files.set('Revision/revised-order.csv', csv([header, ...[...drawings].reverse().map((d) => [d.name, d.first + d.revision])]));
  return files;
}
