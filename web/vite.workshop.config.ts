// This separate entry is only for an operator trial. No timer, answers or sample
// drawings go into the product, the hosted site or the Windows app.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import { jobFiles } from './workshop/sample.js';

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));
const read = (path: string) => readFileSync(here(path), 'utf8');
function version() {
  try {
    const git = (...args: string[]) => execFileSync('git', args, { cwd: here('..'), encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
    const head = git('rev-parse', '--short=8', 'HEAD');
    return git('status', '--porcelain', '--', 'web', 'crates', 'scripts/build_web.py') ? head + ' + local changes' : head;
  } catch { return 'local build'; }
}
const revision = version();

const trial = (reports: boolean): Plugin => ({
  name: 'workshop-kit',
  generateBundle(_, files) {
    const parts = Object.values(files);
    const script = parts.find((item) => item.type === 'chunk');
    if (!script || parts.length !== 1) this.error('Expected one self-contained script for the trial');
    delete files[script.fileName];
    const add = (fileName: string, source: string) => this.emitFile({ type: 'asset', fileName, source });
    const code = script.code.replace(/<(?=!--|\/?script)/gi, '\\x3C');
    const licences = read('../LICENSE') + '\n\n' + read('node_modules/preact/LICENSE');
    add(reports ? 'REVIEW-REPORTS.html' : 'START-HERE.html', `<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>Nestbolt · ${reports ? 'Workshop reports' : 'Workshop trial'}</title>
<style>${read('workshop/style.css')}${reports ? read('workshop/reports.css') : ''}</style></head>
<body><div id="trial" data-build="${revision}"></div><script>${code}</script>
${reports ? `<!--\n${licences}\n-->` : ''}</body></html>`);
    if (reports) return;

    const app = read('../target/offline-app/nestbolt-app.html');
    const label = 'Workshop preview ' + revision;
    const preview = app.replace('<title>Nestbolt</title>', `<title>Nestbolt · ${label}</title>`)
      .replace(/(id="bundled">\{"version":")[^"]+"/, `$1${label}"`);
    if (!preview.includes(`"version":"${label}"`)) this.error('Build the offline app before making the trial kit');
    add('Nestbolt.html', preview);
    for (const [path, content] of jobFiles()) add(path, content);
    add('LICENSE.txt', licences);
  },
});

export default defineConfig(({ mode }) => {
  // The operator gets the original kit. The reviewer needs only the other HTML file.
  const reports = mode === 'reports';
  return {
    publicDir: false,
    plugins: [trial(reports)],
    esbuild: { jsx: 'automatic', jsxImportSource: 'preact' },
    build: {
      outDir: reports ? '../target/workshop-review' : '../target/workshop',
      emptyOutDir: true, target: 'es2022', reportCompressedSize: false,
      lib: { entry: here(reports ? 'workshop/reports.tsx' : 'workshop/main.tsx'), name: 'NestboltWorkshop', formats: ['iife'] },
    },
  };
});
