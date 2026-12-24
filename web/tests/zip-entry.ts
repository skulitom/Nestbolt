import { readFileSync } from 'node:fs';

/** Read one entry of the app's stored (uncompressed) ZIP. */
export function zipEntry(path: string, wanted: string | RegExp): string {
  const bytes = readFileSync(path);
  for (let at = 0; bytes.readUInt32LE(at) === 0x04034b50;) {
    const size = bytes.readUInt32LE(at + 18);
    const nameLength = bytes.readUInt16LE(at + 26);
    const extra = bytes.readUInt16LE(at + 28);
    const name = bytes.subarray(at + 30, at + 30 + nameLength).toString('utf8');
    const start = at + 30 + nameLength + extra;
    if (typeof wanted === 'string' ? name === wanted : wanted.test(name)) return bytes.subarray(start, start + size).toString('utf8');
    at = start + size;
  }
  throw new Error(`${wanted} not in ${path}`);
}
