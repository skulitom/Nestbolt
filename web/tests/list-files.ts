import type { Page } from '@playwright/test';
import { crc32 } from 'node:zlib';

// Drawings, lists and workbooks for the tests that open them, and dropping them somewhere.

const drawing = (width: number, height: number) => Buffer.from(
  `<svg xmlns="http://www.w3.org/2000/svg" width="${width}mm" height="${height}mm" viewBox="0 0 ${width} ${height}"><path d="M0 0h${width}v${height}h${-width}z"/></svg>`);
export const svg = (name: string, width: number, height: number) => ({ name, mimeType: 'image/svg+xml', buffer: drawing(width, height) });
export const csv = (name: string, text: string) => ({ name, mimeType: 'text/csv', buffer: Buffer.from(text) });

/** A ZIP with these files, stored without compression. */
function zip(files: Record<string, string>): Buffer {
  const parts: Buffer[] = [];
  const index: Buffer[] = [];
  let at = 0;
  for (const [name, text] of Object.entries(files)) {
    const data = Buffer.from(text);
    const head = Buffer.alloc(26);
    head.writeUInt16LE(20, 0);
    head.writeUInt32LE(crc32(data), 10);
    head.writeUInt32LE(data.length, 14);
    head.writeUInt32LE(data.length, 18);
    head.writeUInt16LE(name.length, 22);
    const entry = Buffer.alloc(16);
    entry.writeUInt32LE(at, 12);
    index.push(Buffer.from('PK\x01\x02\x14\x00'), head, entry.subarray(2), Buffer.from(name));
    parts.push(Buffer.from('PK\x03\x04'), head, Buffer.from(name), data);
    at += 4 + 26 + name.length + data.length;
  }
  const end = Buffer.alloc(22);
  end.write('PK\x05\x06');
  end.writeUInt16LE(Object.keys(files).length, 8);
  end.writeUInt16LE(Object.keys(files).length, 10);
  end.writeUInt32LE(Buffer.concat(index).length, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, ...index, end]);
}
/** An Excel workbook with these sheets. */
export function workbook(sheets: Record<string, (string | number)[][]>): Buffer {
  const names = Object.keys(sheets);
  const cell = (v: string | number) => (typeof v === 'number' ? `<c><v>${v}</v></c>` : `<c t="inlineStr"><is><t>${v}</t></is></c>`);
  const main = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
  const relations = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
  const related = (type: string, ...targets: string[]) => `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${
    targets.map((target, i) => `<Relationship Id="rId${i + 1}" Type="${relations}/${type}" Target="${target}"/>`).join('')}</Relationships>`;
  return zip({
    '_rels/.rels': related('officeDocument', 'xl/workbook.xml'),
    'xl/workbook.xml': `<workbook xmlns="${main}" xmlns:r="${relations}"><sheets>${names.map((n, i) => (
      `<sheet name="${n}" sheetId="${i + 1}" r:id="rId${i + 1}"/>`)).join('')}</sheets></workbook>`,
    'xl/_rels/workbook.xml.rels': related('worksheet', ...names.map((_, i) => `worksheets/sheet${i + 1}.xml`)),
    ...Object.fromEntries(names.map((n, i) => [`xl/worksheets/sheet${i + 1}.xml`,
      `<worksheet xmlns="${main}"><sheetData>${sheets[n].map((r) => `<row>${r.map(cell).join('')}</row>`).join('')}</sheetData></worksheet>`])),
  });
}
/** Drop files on whatever is in front. */
export async function dropOn(page: Page, target: string, ...files: { name: string; buffer: Buffer }[]) {
  const data = await page.evaluateHandle((list) => {
    const transfer = new DataTransfer();
    for (const { name, text } of list) transfer.items.add(new File([text], name));
    return transfer;
  }, files.map(({ name, buffer }) => ({ name, text: buffer.toString() })));
  await page.locator(target).dispatchEvent('drop', { dataTransfer: data });
}
