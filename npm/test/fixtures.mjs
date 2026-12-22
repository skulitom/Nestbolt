import { mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { importFiles } from 'nestbolt-wasm';

export const root = fileURLToPath(new URL('../../', import.meta.url));
export const svg = body => `<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="200mm" viewBox="0 0 300 200">${body}</svg>`;
export const files = [{ name: 'two-parts.svg', text: svg('<rect width="60" height="30"/><circle cx="150" cy="100" r="25"/>') }];
// These jobs take about 0.6 s to a first layout and 3 s to the end on the reference PC. The rest is room for a slow
// or busy computer: a search that reaches its real-time limit before a first layout is an error.
export const search = { seconds: 10, seed: 1, repeatable: true };

export function smallJob() {
  const library = importFiles(files);
  const request = {
    parts: library.parts.map(({ id }) => ({ id })),
    sheets: [{ id: 'sheet', width_mm: 200, height_mm: 150, count: 1 }],
    spacing_mm: 2, edge_spacing_mm: 3,
  };
  return { library, request };
}

export async function example(name) {
  return JSON.parse(await readFile(join(root, 'examples', name), 'utf8'));
}

export async function tempDirectory(t) {
  const target = join(root, 'target');
  await mkdir(target, { recursive: true });
  const directory = await mkdtemp(join(target, 'npm-test-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  return directory;
}
