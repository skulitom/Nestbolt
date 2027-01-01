import { ZipBuilder } from '../src/zip.js';

/** A ZIP from the app's own writer, with any entries: a damaged, doubled or foreign one too. */
export async function makeZip(files: { name: string; data: string | Uint8Array }[]): Promise<Uint8Array> {
  const archive = new ZipBuilder();
  for (const { name, data } of files) archive.add(name, data);
  return new Uint8Array(await archive.finish().arrayBuffer());
}
