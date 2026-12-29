import { unzip } from './zip.js';

export interface ArchiveReport {
  matched: number;
  missing: string[];
  changed: string[];
  extra: string[];
}

/** An original sheets ZIP, or just the DXFs directly inside a chosen folder. */
export type CheckSource = File | File[];

/** An alternative destination for the export worker. Compare each regenerated
 * file directly with its stored bytes, then release the regenerated text.
 * Read a loose file only when its name and size agree with a current sheet. */
export class CheckArchive {
  private remaining: Map<string, Uint8Array | File>;
  private encoder = new TextEncoder();
  private matched = 0;
  private missing: string[] = [];
  private changed: string[] = [];

  constructor(source: Uint8Array | File[]) {
    if (Array.isArray(source)) {
      this.remaining = new Map(source.map(file => [file.name, file]));
      if (source.length !== this.remaining.size) throw new Error('The folder contains duplicate filenames.');
      return;
    }
    this.remaining = unzip(source, true);
    if (this.remaining.has('project.json'))
      throw new Error('This is a Project ZIP. Choose the ZIP from Download all sheets or Download sheets not cut yet.');
  }

  async add(name: string, text: string) {
    const stored = this.remaining.get(name);
    if (!stored) { this.missing.push(name); return; }
    this.remaining.delete(name);
    const expected = this.encoder.encode(text);
    if (!(stored instanceof Uint8Array) && stored.size !== expected.length) {
      this.changed.push(name);
      return;
    }
    let data: Uint8Array;
    try {
      data = stored instanceof Uint8Array ? stored : new Uint8Array(await stored.arrayBuffer());
    } catch {
      throw new Error(`Could not read ${name}. Check the drive and choose the folder again.`);
    }
    if (expected.length !== data.length || expected.some((b, i) => b !== data[i])) this.changed.push(name);
    else this.matched++;
  }

  finish(): ArchiveReport {
    return { matched: this.matched, missing: this.missing, changed: this.changed, extra: [...this.remaining.keys()] };
  }
}
