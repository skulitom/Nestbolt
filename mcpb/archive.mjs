// Native release archives with fixed metadata. Node 20+, no external archiver.
// Adapted from skulitom's MIT-licensed Inkbolt distribution scripts.
import { readFile } from 'node:fs/promises';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { gzipSync } from 'node:zlib';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { cargoVersion, root, textFile, writeUnchangedOrNew } from './build.mjs';
import { PROTOCOL } from './mcp-client.mjs';
import { writeZip } from './zip.mjs';

export const TARGETS = {
  'x86_64-pc-windows-msvc': { platform: 'win32', arch: 'x64', suffix: '.exe', extension: 'zip' },
  'x86_64-unknown-linux-gnu': { platform: 'linux', arch: 'x64', suffix: '', extension: 'tar.gz' },
  'aarch64-apple-darwin': { platform: 'darwin', arch: 'arm64', suffix: '', extension: 'tar.gz' }
};
export const DOCUMENTS = ['LICENSE', 'README.md', 'THIRD_PARTY_NOTICES', 'llms.txt'];
// For someone who unpacks the archive and expects a program with a window, and the
// drawing for the first command in it.
export const START_HERE = 'START-HERE.txt';
export const EXAMPLE = 'example.svg';

/** A document as it lies in an archive: a link to a file that is not beside it leads to the release on GitHub. */
export const linked = (text, beside, version) => text.replace(/(!?)\[([^\]]*)\]\((?!https?:|mailto:|#)([^)\s]+)\)/g, (link, image, words, target) =>
  beside.has(target.split('#')[0]) ? link
    : `${image}[${words}](https://${image ? 'raw.githubusercontent.com/skulitom/Nestbolt' : 'github.com/skulitom/Nestbolt/blob'}/v${version}/${target})`);

// Short root-level names fit the ustar name field; preserve the executable bits.
export function writeTarGz(files, executables) {
  const blocks = [], octal = (value, length) => value.toString(8).padStart(length - 1, '0') + '\0';
  for (const [name, data] of [...files].sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)) {
    if (!/^[A-Za-z0-9_.-]{1,100}$/.test(name)) throw new Error(`Unsupported tar entry name: ${name}`);
    const header = Buffer.alloc(512);
    header.write(name); header.write(octal(executables.has(name) ? 0o755 : 0o644, 8), 100);
    header.write(octal(0, 8), 108); header.write(octal(0, 8), 116);
    header.write(octal(data.length, 12), 124); header.write(octal(315532800, 12), 136);
    header.fill(32, 148, 156); header.write('0', 156); header.write('ustar\0' + '00', 257);
    header.write(octal(header.reduce((sum, byte) => sum + byte, 0), 7) + ' ', 148);
    blocks.push(header, data, Buffer.alloc((512 - data.length % 512) % 512));
  }
  blocks.push(Buffer.alloc(1024));
  const bytes = gzipSync(Buffer.concat(blocks), { level: 9 });
  bytes[9] = 3; // Fixed gzip OS marker (Unix).
  return bytes;
}

function run(binary, args, input, base) {
  const result = spawnSync(path.resolve(binary), args, { cwd: base, input, encoding: 'utf8', timeout: 15000, maxBuffer: 8 * 1024 * 1024, windowsHide: true });
  if (result.error) throw result.error;
  return result;
}

/** Both executables start and report the release version. */
export function smoke({ cli, server, version, base = root }) {
  const printed = run(cli, ['--version'], '', base);
  if (printed.status !== 0 || printed.stdout.trim() !== `nestbolt ${version}`) throw new Error(`CLI version check failed: ${printed.stdout}${printed.stderr}`);
  const initialize = JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: PROTOCOL, capabilities: {}, clientInfo: { name: 'nestbolt-archive', version: '1.0.0' } } });
  const reply = JSON.parse(run(server, [], initialize + '\n', base).stdout.split('\n')[0]);
  if (reply.result?.serverInfo?.version !== version) throw new Error(`MCP server version check failed: ${JSON.stringify(reply)}`);
}

/** The command-line tool has the whole browser app inside it: the page, what it loads, and its examples. */
export async function checkApp({ cli, base = root }) {
  const program = spawn(path.resolve(cli), ['app', '--no-browser', '--port', '0'], { cwd: base, stdio: ['ignore', 'pipe', 'pipe'], timeout: 120000, windowsHide: true });
  try {
    let said = '';
    program.stderr.on('data', words => { said += words; });
    const ended = once(program, 'close').then(() => { throw new Error(`nestbolt app ended: ${said}`); });
    const [address] = await Promise.race([once(createInterface(program.stdout), 'line'), ended]);
    // What a browser refuses, or shows wrongly, under another type. The app itself reads the rest, such as a DXF example.
    const types = { '': 'text/html', css: 'text/css', js: 'text/javascript', json: 'application/json', svg: 'image/svg+xml', txt: 'text/plain', wasm: 'application/wasm' };
    const load = async name => {
      const answer = await fetch(new URL(name, address), { redirect: 'error' }), found = answer.headers.get('content-type');
      if (answer.status !== 200 || !found?.startsWith(types[name.split('.').pop()] ?? '')) throw new Error(`The app lacks ${name || 'its page'}: ${answer.status}, ${found}`);
      return Buffer.from(await answer.arrayBuffer());
    };
    const page = (await load('')).toString();
    if (!page.includes('<html data-program')) throw new Error('The page of the app does not say that a program serves it.');
    // Scripts name others beside them, and the engine.
    const names = [...page.matchAll(/(?:src|href)="\.\/(assets\/[^"]+)"/g)].map(match => match[1]);
    for (const name of names) {
      const text = (await load(name)).toString('latin1');
      if (name.endsWith('.js')) for (const [, other] of text.matchAll(/["'`](?:\.\/)?([\w-]+-[\w-]{8}\.(?:js|css|wasm))["'`]/g)) if (!names.includes(`assets/${other}`)) names.push(`assets/${other}`);
    }
    if (!names.some(name => name.endsWith('.wasm'))) throw new Error(`The app lacks its engine: ${names}`);
    for (const { file } of JSON.parse(await load('examples/examples.json'))) await load(`examples/${file}`);
    await load('THIRD_PARTY_NOTICES.txt');
  } finally { program.kill(); }
}

export async function archive({ target, cli, server, base = root, out = path.join(root, 'target/dist/release'), check = true }) {
  const spec = TARGETS[target];
  if (!spec) throw new Error(`Unsupported release target: ${target}`);
  if (!cli || !server) throw new Error('--cli and --server are required.');
  const version = await cargoVersion(base);
  if (check) {
    if (process.platform !== spec.platform || process.arch !== spec.arch) throw new Error(`Build ${target} on its native runner.`);
    smoke({ cli, server, version, base });
    await checkApp({ cli, base });
  }
  const names = [`nestbolt${spec.suffix}`, `nestbolt-mcp${spec.suffix}`];
  const files = new Map([[names[0], await readFile(cli)], [names[1], await readFile(server)]]);
  files.set(START_HERE, await textFile(path.join(base, 'mcpb', spec.platform === 'win32' ? START_HERE : 'START-HERE.unix.txt')));
  files.set(EXAMPLE, await textFile(path.join(base, 'examples/parts.svg')));
  const beside = new Set([...files.keys(), ...DOCUMENTS]);
  for (const name of DOCUMENTS) files.set(name, Buffer.from(linked((await textFile(path.join(base, name))).toString(), beside, version)));
  const bytes = spec.extension === 'zip' ? writeZip(files) : writeTarGz(files, new Set(names));
  const file = path.resolve(out, `nestbolt-v${version}-${target}.${spec.extension}`);
  await writeUnchangedOrNew(file, bytes);
  return { file, bytes };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  Promise.resolve().then(async () => {
    const options = {}, args = process.argv.slice(2);
    for (let i = 0; i < args.length; i += 2) {
      if (!['--target', '--cli', '--server', '--out'].includes(args[i]) || !args[i + 1] || args[i + 1].startsWith('--') || Object.hasOwn(options, args[i].slice(2))) throw new Error(`Unknown or incomplete option: ${args[i]}`);
      options[args[i].slice(2)] = args[i + 1];
    }
    const result = await archive(options); console.log(`${result.file}: ${result.bytes.length} bytes; both programs start, and the app is in nestbolt.`);
  }).catch(error => { console.error(error.message); process.exitCode = 1; });
}
