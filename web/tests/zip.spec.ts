import { expect, test } from '@playwright/test';
import { unzip, zip, ZipBuilder } from '../src/zip.js';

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
