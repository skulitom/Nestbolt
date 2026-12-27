import { readFileSync } from 'node:fs';

/** The entries of the app's stored (uncompressed) ZIP. */
function* entries(path: string): Generator<{ name: string; data: Buffer }> {
  const bytes = readFileSync(path);
  for (let at = 0; bytes.readUInt32LE(at) === 0x04034b50;) {
    const size = bytes.readUInt32LE(at + 18);
    const nameLength = bytes.readUInt16LE(at + 26);
    const extra = bytes.readUInt16LE(at + 28);
    const start = at + 30 + nameLength + extra;
    yield { name: bytes.subarray(at + 30, at + 30 + nameLength).toString('utf8'), data: bytes.subarray(start, start + size) };
    at = start + size;
  }
}

/** Read one entry of the app's ZIP. */
export function zipEntry(path: string, wanted: string | RegExp): string {
  for (const { name, data } of entries(path)) {
    if (typeof wanted === 'string' ? name === wanted : wanted.test(name)) return data.toString('utf8');
  }
  throw new Error(`${wanted} not in ${path}`);
}

/** The names of its files, in order. */
export const zipNames = (path: string): string[] => [...entries(path)].map(({ name }) => name);
