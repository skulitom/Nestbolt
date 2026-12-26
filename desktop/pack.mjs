// Packs nestbolt-app-windows-x64.zip: the program, the page it holds, their licences and a first page to read.
// node desktop/pack.mjs [--program FILE] [--page FILE] [--out DIR]
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { cargoVersion, root, textFile, writeUnchangedOrNew } from '../mcpb/build.mjs';
import { sha256, writeZip } from '../mcpb/zip.mjs';

const { values } = parseArgs({ options: {
  program: { type: 'string', default: path.join(root, 'desktop/target/release/nestbolt-app.exe') },
  page: { type: 'string', default: path.join(root, 'target/offline-app/nestbolt-app.html') },
  out: { type: 'string', default: path.join(root, 'target/dist/release') },
} });

const program = await readFile(values.program), page = await readFile(values.page);
if (!program.includes(page)) throw new Error(`${values.program} was not built with ${values.page}`);
const inPage = (id) => new RegExp(`<script type="[^"]+" id="${id}">([^<]+)</script>`).exec(page.toString('utf8'))[1];
const { version, files } = JSON.parse(inPage('bundled'));
if (version !== await cargoVersion()) throw new Error(`the page is of version ${version}, not Cargo.toml's`);

const zip = writeZip(new Map([
  ['nestbolt-app.exe', program],
  ['nestbolt-app.html', page],
  ['START-HERE.txt', await textFile(path.join(root, 'desktop/START-HERE.txt'))],
  ['LICENSE', await textFile(path.join(root, 'LICENSE'))],
  ['THIRD_PARTY_NOTICES', Buffer.from(`${await textFile(path.join(root, 'desktop/THIRD_PARTY_NOTICES'))}\n${files['THIRD_PARTY_NOTICES.txt']}`)],
]));
const file = path.join(values.out, 'nestbolt-app-windows-x64.zip');
await writeUnchangedOrNew(file, zip);
console.log(`${file}: ${zip.length} bytes, engine SHA-256 ${sha256(Buffer.from(inPage('engine'), 'base64'))}`);
