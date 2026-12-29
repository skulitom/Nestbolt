// Minimal ZIP (stored, no compression) for project files: enough for a few
// JSON, SVG and DXF files and readable by every unzip tool.

// First valid DOS date, 1980-01-01. Keep exports reproducible without
// writing a zero month or day that strict readers cannot represent.
const zipDate = (1 << 5) | 1;

const table = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();

function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (const b of bytes) c = table[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

export function zip(files: { name: string; data: string | Uint8Array }[]): Uint8Array {
  const encoder = new TextEncoder();
  const local: Uint8Array[] = [];
  const central: Uint8Array[] = [];
  let offset = 0;
  for (const file of files) {
    const name = encoder.encode(file.name);
    const data = typeof file.data === 'string' ? encoder.encode(file.data) : file.data;
    const crc = crc32(data);
    const header = new DataView(new ArrayBuffer(30));
    header.setUint32(0, 0x04034b50, true);
    header.setUint16(4, 20, true);
    header.setUint16(6, 0x0800, true); // UTF-8 names
    header.setUint16(12, zipDate, true);
    header.setUint32(14, crc, true);
    header.setUint32(18, data.length, true);
    header.setUint32(22, data.length, true);
    header.setUint16(26, name.length, true);
    local.push(new Uint8Array(header.buffer), name, data);
    const entry = new DataView(new ArrayBuffer(46));
    entry.setUint32(0, 0x02014b50, true);
    entry.setUint16(4, 20, true);
    entry.setUint16(6, 20, true);
    entry.setUint16(8, 0x0800, true);
    entry.setUint16(14, zipDate, true);
    entry.setUint32(16, crc, true);
    entry.setUint32(20, data.length, true);
    entry.setUint32(24, data.length, true);
    entry.setUint16(28, name.length, true);
    entry.setUint32(42, offset, true);
    central.push(new Uint8Array(entry.buffer), name);
    offset += 30 + name.length + data.length;
  }
  const size = central.reduce((n, a) => n + a.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, files.length, true);
  end.setUint16(10, files.length, true);
  end.setUint32(12, size, true);
  end.setUint32(16, offset, true);
  const parts = [...local, ...central, new Uint8Array(end.buffer)];
  const out = new Uint8Array(parts.reduce((n, a) => n + a.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

/** Stored ZIP with the same byte format as zip(), without a final contiguous
 * copy or retained input strings. Build off the main thread for large exports. */
export class ZipBuilder {
  private local: Blob[] = [];
  private central: Uint8Array[] = [];
  private offset = 0;
  private count = 0;

  add(filename: string, value: string | Uint8Array) {
    const encoder = new TextEncoder();
    const name = encoder.encode(filename);
    const data = typeof value === 'string' ? encoder.encode(value) : value;
    const size = 30 + name.length + data.length;
    if (name.length > 0xffff || this.count >= 0xffff || this.offset + size > 0xffffffff) {
      throw new Error('This ZIP exceeds the supported archive size. Download the sheets separately.');
    }
    const crc = crc32(data);
    const header = new DataView(new ArrayBuffer(30));
    header.setUint32(0, 0x04034b50, true);
    header.setUint16(4, 20, true);
    header.setUint16(6, 0x0800, true);
    header.setUint16(12, zipDate, true);
    header.setUint32(14, crc, true);
    header.setUint32(18, data.length, true);
    header.setUint32(22, data.length, true);
    header.setUint16(26, name.length, true);
    this.local.push(new Blob([header.buffer as ArrayBuffer, name as BlobPart, data as BlobPart]));
    const entry = new DataView(new ArrayBuffer(46));
    entry.setUint32(0, 0x02014b50, true);
    entry.setUint16(4, 20, true);
    entry.setUint16(6, 20, true);
    entry.setUint16(8, 0x0800, true);
    entry.setUint16(14, zipDate, true);
    entry.setUint32(16, crc, true);
    entry.setUint32(20, data.length, true);
    entry.setUint32(24, data.length, true);
    entry.setUint16(28, name.length, true);
    entry.setUint32(42, this.offset, true);
    this.central.push(new Uint8Array(entry.buffer), name);
    this.offset += size;
    this.count++;
  }

  finish(): Blob {
    const size = this.central.reduce((n, a) => n + a.length, 0);
    const end = new DataView(new ArrayBuffer(22));
    end.setUint32(0, 0x06054b50, true);
    end.setUint16(8, this.count, true);
    end.setUint16(10, this.count, true);
    end.setUint32(12, size, true);
    end.setUint32(16, this.offset, true);
    return new Blob([...this.local, ...this.central.map(p => p as BlobPart), end.buffer as ArrayBuffer], { type: 'application/zip' });
  }
}

/** Read the stored entries of a ZIP written by `zip`. When checking a USB copy
 * of an original download, also reject gaps, hidden entries and conflicting
 * local headers. Project recovery can still read the older stored format. */
export function unzip(bytes: Uint8Array, original = false): Map<string, Uint8Array> {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let end = bytes.length - 22;
  while (end >= 0 && view.getUint32(end, true) !== 0x06054b50) end--;
  if (end < 0) throw new Error('not a ZIP file');
  const count = view.getUint16(end + 10, true);
  let at = view.getUint32(end + 16, true);
  const directory = at;
  if (directory + view.getUint32(end + 12, true) !== end || count * 46 > end - directory) throw new Error('damaged ZIP directory');
  const invalid = 'Choose an original Nestbolt ZIP. This copy has been repacked or damaged.';
  if (original && (end !== bytes.length - 22 || view.getUint32(end + 4, true) !== 0
    || view.getUint16(end + 8, true) !== count || view.getUint16(end + 20, true) !== 0)) throw new Error(invalid);
  const decoder = new TextDecoder('utf-8', { fatal: original, ignoreBOM: original });
  const nameAt = (start: number, length: number) => {
    // Another program can write a name in an older encoding.
    try { return decoder.decode(bytes.subarray(start, start + length)); } catch { throw new Error(invalid); }
  };
  let next = 0;
  const files = new Map<string, Uint8Array>();
  for (let i = 0; i < count; i++) {
    if (at + 46 > end || view.getUint32(at, true) !== 0x02014b50) throw new Error('damaged ZIP directory');
    const method = view.getUint16(at + 10, true);
    const size = view.getUint32(at + 20, true);
    const nameLength = view.getUint16(at + 28, true);
    const extra = view.getUint16(at + 30, true);
    const comment = view.getUint16(at + 32, true);
    const offset = view.getUint32(at + 42, true);
    const name = nameAt(at + 46, nameLength);
    if (method !== 0) throw new Error(original ? invalid : `${name} is compressed. Choose the original Project ZIP.`);
    if (files.has(name)) throw new Error(`The ZIP contains two entries named ${name}.`);
    if (offset + 30 > directory || view.getUint32(offset, true) !== 0x04034b50) throw new Error('damaged ZIP entry');
    const localName = view.getUint16(offset + 26, true);
    const localExtra = view.getUint16(offset + 28, true);
    const start = offset + 30 + localName + localExtra;
    if (original && (offset !== next || extra || localExtra || comment || localName !== nameLength
      || view.getUint16(at + 8, true) !== 0x0800 || view.getUint16(offset + 6, true) !== 0x0800
      || view.getUint16(offset + 8, true) !== method || view.getUint32(offset + 14, true) !== view.getUint32(at + 16, true)
      || view.getUint32(offset + 18, true) !== size || view.getUint32(offset + 22, true) !== size)) throw new Error(invalid);
    next = start + size;
    // A changed digit in a quantity can still parse as JSON. Check the stored bytes first.
    const data = bytes.subarray(start, start + size);
    if (start + size > directory || view.getUint32(at + 24, true) !== size
      || nameAt(offset + 30, localName) !== name
      || crc32(data) !== view.getUint32(at + 16, true)) throw new Error(`${name} is damaged. Open the original ZIP again.`);
    files.set(name, data);
    at += 46 + nameLength + extra + comment;
  }
  if (at !== end || (original && next !== directory)) throw new Error('damaged ZIP directory');
  return files;
}
