import { readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

export function checkFiles(directory = fileURLToPath(new URL('../', import.meta.url))) {
  const { files } = JSON.parse(readFileSync(join(directory, 'package.json'), 'utf8'));
  const missing = files.filter(file => !statSync(join(directory, file), { throwIfNoEntry: false })?.isFile());
  if (missing.length) {
    throw new Error(`Missing package files: ${missing.join(', ')}. ` +
      'Please run `python scripts/build_web.py --skip-bundle` (or ' +
      '`python scripts/npm_package.py --from <a wasm-bindgen --target web output folder>`) first.');
  }
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  try {
    checkFiles();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
