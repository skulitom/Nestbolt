import { expect, test } from '@playwright/test';
import { unzip, zip, ZipBuilder } from '../src/zip.js';
import { CheckArchive } from '../src/check-archive.js';

test('the sheets ZIP check compares bytes by name and rejects damaged or ambiguous originals', async () => {
  const dxf = { name: 'sheets/café.dxf', data: 'a' };
  const svg = { name: 'sheets/café.svg', data: 'β' };
  const archive = new CheckArchive(zip([svg, dxf, { name: 'other.csv', data: '' }]));
  await archive.add(dxf.name, 'b');
  await archive.add(svg.name, 'β');
  await archive.add('order-check.csv', '');
  expect(archive.finish()).toEqual({ matched: 1, changed: [dxf.name], missing: ['order-check.csv'], extra: ['other.csv'] });
  expect(() => new CheckArchive(zip([dxf, dxf]))).toThrow('two entries');
  expect(() => new CheckArchive(zip([{ name: 'project.json', data: '{}' }]))).toThrow('Project ZIP');
  const compressed = zip([dxf]);
  const directory = new DataView(compressed.buffer).getUint32(compressed.length - 6, true);
  compressed[directory + 10] = 8;
  expect(() => new CheckArchive(compressed)).toThrow('repacked');
  expect(() => unzip(compressed)).toThrow('Project ZIP');
  for (const offset of [6, 8, 14, 18, 22, 31, 30 + new TextEncoder().encode(dxf.name).length]) {
    const copy = zip([dxf]);
    copy[offset] ^= 1;
    expect(() => new CheckArchive(copy)).toThrow();
  }
  // A name that another program wrote in an older encoding, where é is one byte.
  const older = zip([{ name: 'caf~.dxf', data: 'a' }]).map((byte) => (byte === 0x7e ? 0x82 : byte));
  expect(() => new CheckArchive(older)).toThrow('repacked');
  const trailing = Uint8Array.from([...zip([dxf]), 0]);
  expect(() => new CheckArchive(trailing)).toThrow();
});

test('a folder check reads only same-size sheet files and stops on an unreadable copy', async () => {
  let reads = 0;
  const bad = (name: string) => {
    const file = new File(['broken'], name);
    file.arrayBuffer = async () => { reads++; throw new Error('drive ejected'); };
    return file;
  };
  const extra = bad('old.dxf');
  expect(() => new CheckArchive([extra, extra])).toThrow('duplicate');
  const folder = new CheckArchive([extra, bad('truncated.dxf'), new File(['β'], 'sheet-0.dxf')]);
  await folder.add('truncated.dxf', 'longer contents');
  await folder.add('sheet-0.dxf', 'β');
  expect(folder.finish()).toEqual({ matched: 1, changed: ['truncated.dxf'], missing: [], extra: ['old.dxf'] });
  expect(reads).toBe(0);
  const unavailable = new CheckArchive([bad('lost.dxf')]);
  await expect(unavailable.add('lost.dxf', 'intact')).rejects.toThrow('Could not read lost.dxf');
  expect(reads).toBe(1);
});

test('incremental Blob ZIP preserves stored-format bytes, Unicode and byte views', async () => {
  const backing = new Uint8Array([91, 0, 1, 255, 92]);
  const files = [{ name: 'sheets/café.svg', data: '<svg>Ω</svg>' },
    { name: 'bytes.bin', data: backing.subarray(1, 4) }, { name: 'empty.txt', data: '' }];
  const archive = new ZipBuilder();
  for (const file of files) archive.add(file.name, file.data);
  const blob = archive.finish();
  expect(blob.type).toBe('application/zip');
  const bytes = new Uint8Array(await blob.arrayBuffer());
  expect(bytes).toEqual(zip(files));
  // Blob ownership is immutable, including when a caller reuses a byte buffer.
  backing[2] = 77;
  const entries = unzip(bytes);
  expect(new TextDecoder().decode(entries.get('sheets/café.svg'))).toBe('<svg>Ω</svg>');
  expect(entries.get('bytes.bin')).toEqual(new Uint8Array([0, 1, 255]));
  expect(entries.get('empty.txt')?.length).toBe(0);
  expect(new Uint8Array(await blob.arrayBuffer())).toEqual(bytes);
});

test('empty Blob ZIP remains readable by the project ZIP reader', async () => {
  const bytes = new Uint8Array(await new ZipBuilder().finish().arrayBuffer());
  expect(bytes).toEqual(zip([]));
  expect(unzip(bytes).size).toBe(0);
});

test('project and cutting ZIPs use a valid fixed date in both headers and still read older saves', async () => {
  const file = { name: 'project.json', data: '{}' };
  const archive = new ZipBuilder();
  archive.add(file.name, file.data);
  const bytes = new Uint8Array(await archive.finish().arrayBuffer());
  expect(bytes).toEqual(zip([file]));
  const view = new DataView(bytes.buffer);
  const directory = view.getUint32(bytes.length - 22 + 16, true);
  for (const offset of [12, directory + 14]) {
    const date = view.getUint16(offset, true);
    expect([1980 + (date >> 9), (date >> 5) & 15, date & 31]).toEqual([1980, 1, 1]);
    view.setUint16(offset, 0, true); // Older saves left both dates unset.
  }
  expect(new TextDecoder().decode(unzip(bytes).get(file.name))).toBe(file.data);
});

test('a damaged quantity and two versions of a project cannot silently replace the saved job', () => {
  const entry = { name: 'project.json', data: '{"quantity":5}' };
  const bytes = zip([entry]);
  bytes[30 + entry.name.length + entry.data.indexOf('5')] = '8'.charCodeAt(0);
  expect(() => unzip(bytes)).toThrow('project.json is damaged');
  expect(() => unzip(zip([entry, entry]))).toThrow('two entries named project.json');
  const wrongName = zip([entry]);
  wrongName[30] = 'x'.charCodeAt(0);
  expect(() => unzip(wrongName)).toThrow('project.json is damaged');
});
