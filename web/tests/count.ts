import { expect, type Page } from '@playwright/test';
import { boardStems, fileStem } from '../src/export-names.js';
import type { LibraryPart, Placement, Project } from '../src/types.js';
import { partGeometry } from '../src/types.js';
import { zipEntry, zipNames } from './zip-entry.js';

type Box = [x0: number, y0: number, x1: number, y1: number];
const boxOf = (points: [number, number][]): Box => {
  const [x, y] = [points.map((p) => p[0]), points.map((p) => p[1])];
  return [Math.min(...x), Math.min(...y), Math.max(...x), Math.max(...y)];
};
const near = (a: Box, b: Box) => a.every((v, i) => Math.abs(v - b[i]) < 0.01);

/** Where one copy of a part lies on its sheet. */
function boxOnSheet(part: LibraryPart, { transform: { mirrored, rotation_radians: a, translation: [tx, ty] } }: Placement): Box {
  return boxOf(partGeometry(part).flatMap((p) => p.outer).map(([x, y]) => {
    const px = mirrored ? -x : x;
    return [Math.cos(a) * px - Math.sin(a) * y + tx, Math.sin(a) * px + Math.cos(a) * y + ty];
  }));
}

/** Outlines on layer CUT of a DXF file. Straight edges only, as the drawings of these tests have. */
export function cutOutlines(dxf: string): [number, number][][] {
  const lines = dxf.split(/\r?\n/);
  const found: { layer: string; x: number[]; y: number[] }[] = [];
  let entity: (typeof found)[number] | null = null;
  for (let i = lines.indexOf('ENTITIES') + 1; i + 1 < lines.length; i += 2) {
    const [code, value] = [lines[i].trim(), lines[i + 1].trim()];
    if (code === '0') { entity = value === 'LWPOLYLINE' ? { layer: '', x: [], y: [] } : null; if (entity) found.push(entity); }
    else if (entity && code === '8') entity.layer = value;
    else if (entity && code === '10') entity.x.push(Number(value));
    else if (entity && code === '20') entity.y.push(Number(value));
  }
  return found.filter((e) => e.layer === 'CUT').map((e) => e.x.map((x, i) => [x, e.y[i]]));
}

export function cutBoxes(dxf: string): Box[] {
  return cutOutlines(dxf).map(boxOf);
}

/** What a finished job has lost, or has twice, between its list of parts, its layout and its files, each of them written
 * apart from the others: empty when copies asked for = copies on sheets already cut + copies in the files to cut. Every
 * board counts, and one that is not nested has lost all its parts. */
export async function miscounted(page: Page): Promise<string[]> {
  const onScreen = await page.locator('table.parts tbody tr').evaluateAll((rows) => rows.map((row) => {
    const box = row.querySelector<HTMLInputElement>('input[aria-label^="Quantity of "]')!;
    return { id: box.getAttribute('aria-label')!.slice('Quantity of '.length), quantity: Number(box.value) };
  }));
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  const path = await download.path();
  const project = JSON.parse(zipEntry(path, 'project.json')) as Project;
  const files = new Set(zipNames(path).filter((name) => /^sheets\/.*\.dxf$/.test(name)));
  const wrong: string[] = [];
  const stems = boardStems(project.name, project.board === undefined ? [] : [project.board, ...(project.boards ?? []).map((b) => b.label)]);
  for (const { library, result, cutSheets = [], label, listed } of [{ ...project, label: project.board, listed: onScreen },
    ...(project.boards ?? []).map((b) => ({ ...b, listed: b.request.parts }))]) {
    const stem = stems.get(label ?? '') ?? fileStem(project.name, '');
    const parts = library?.parts ?? [];
    for (const { id } of parts) {
      if (parts.filter((p) => p.id === id).length > 1) wrong.push(`${id}: two parts have this id`);
      if (!listed.some((p) => p.id === id)) wrong.push(`${id}: imported, but not on the list`);
    }
    const left = new Map(listed.map((p) => [p.id, p.quantity]));
    for (const sheet of result?.layout.sheets ?? []) {
      const copies = result!.layout.placements.filter((p) => p.sheet_id === sheet.id);
      for (const { part_id } of copies) left.set(part_id, (left.get(part_id) ?? 0) - 1);
      const file = `sheets/${stem && `${stem}-`}${sheet.id}.dxf`;
      const has = files.delete(file);
      // A second file for a sheet that is cut would be cut again.
      if (has === cutSheets.includes(sheet.id)) wrong.push(`${file}: ${has ? 'is cut already' : 'missing'}`);
      if (!has) continue;
      const drawn = cutBoxes(zipEntry(path, file));
      for (const copy of copies) {
        const at = drawn.findIndex((box) => near(box, boxOnSheet(parts.find((p) => p.id === copy.part_id)!, copy)));
        if (at < 0) wrong.push(`${copy.part_id} #${copy.copy_index + 1}: not in ${file}`);
        else drawn.splice(at, 1);
      }
      if (drawn.length) wrong.push(`${file}: ${drawn.length} outlines too many`);
    }
    for (const [id, n] of left) if (n) wrong.push(n > 0 ? `${id}: ${n} not placed` : `${id}: ${-n} too many`);
  }
  for (const file of files) wrong.push(`${file}: no sheet of this job`);
  return wrong;
}

/** Every copy is accounted for, by `miscounted`. */
export const expectCounted = async (page: Page) => expect(await miscounted(page)).toEqual([]);
