import { unzip } from './zip.js';

export interface ArchiveReport {
  matched: number;
  missing: string[];
  changed: string[];
  extra: string[];
}

/** An alternative destination for the export worker. Compare each regenerated
 * file directly with its stored bytes, then release the regenerated text. No
 * second archive, and no trust in a count or checksum stored in the input. */
export class CheckArchive {
  private remaining: Map<string, Uint8Array>;
  private encoder = new TextEncoder();
  private matched = 0;
  private missing: string[] = [];
  private changed: string[] = [];

  constructor(bytes: Uint8Array) {
    this.remaining = unzip(bytes, true);
    if (this.remaining.has('project.json'))
      throw new Error('This is a Project ZIP. Choose the ZIP from Download all sheets or Download sheets not cut yet.');
  }

  add(name: string, text: string) {
    const data = this.remaining.get(name);
    if (!data) { this.missing.push(name); return; }
    this.remaining.delete(name);
    const expected = this.encoder.encode(text);
    if (expected.length !== data.length || expected.some((b, i) => b !== data[i])) this.changed.push(name);
    else this.matched++;
  }

  finish(): ArchiveReport {
    return { matched: this.matched, missing: this.missing, changed: this.changed, extra: [...this.remaining.keys()] };
  }
}
