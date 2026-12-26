// The browser app as one HTML file, target/offline-app/nestbolt-app.html (`python scripts/build_web.py --offline`).
// The site's build (vite.config.ts) knows nothing of it.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { defineConfig, normalizePath, type Plugin } from 'vite';

const here = (path: string) => normalizePath(fileURLToPath(new URL(path, import.meta.url)));
const read = (path: string) => readFileSync(here(path), 'utf8');

const ENGINE = here('./offline/engine.ts');
/** In the workers, offline/engine.ts takes the place of the engine's module, which it wraps. */
const engineFromPage = (): Plugin => ({
  name: 'nestbolt-engine-from-page',
  enforce: 'pre',
  resolveId: (source, importer) =>
    source.endsWith('/pkg/nestbolt_wasm.js') && importer !== ENGINE ? ENGINE : null,
});

/** What the app loads from beside its page: see offline/main.tsx. */
function siteFiles() {
  const examples: { file: string }[] = JSON.parse(read('./public/examples/examples.json'));
  return Object.fromEntries([
    ['LICENSE', read('../LICENSE')],
    ...['THIRD_PARTY_NOTICES.txt', 'examples/LICENSES.txt', 'examples/examples.json', ...examples.map((e) => `examples/${e.file}`)]
      .map((name) => [name, read(`./public/${name}`)]),
  ]);
}

/** Fold every output into the page. An output this does not know stops the build: the file would miss it. */
const oneFile = (): Plugin => ({
  name: 'nestbolt-one-file',
  enforce: 'post',
  generateBundle(_, bundle) {
    const outputs = Object.keys(bundle);
    const take = (pattern: RegExp) => {
      const names = Object.keys(bundle).filter((name) => pattern.test(name));
      return names.map((name) => {
        const output = bundle[name];
        delete bundle[name];
        return { name: name.split('/').pop()!, content: output.type === 'chunk' ? output.code : output.source };
      });
    };
    const only = (pattern: RegExp) => {
      const found = take(pattern);
      if (found.length !== 1) this.error(`expected one ${pattern} among ${outputs.join(', ')}`);
      return found[0].content;
    };
    const page = String(only(/^index\.html$/));
    const script = String(only(/^assets\/index-[^/]+\.js$/));
    const styles = String(only(/^assets\/index-[^/]+\.css$/));
    const engine = Buffer.from(only(/^assets\/nestbolt_wasm_bg-[^/]+\.wasm$/)).toString('base64');
    const workers = Object.fromEntries(take(/^assets\/[\w-]*worker-[^/]+\.js$/).map(({ name, content }) => [name, String(content)]));
    if (Object.keys(bundle).length) this.error(`the one-file app has no place for ${Object.keys(bundle).join(', ')}`);

    // The version `nestbolt --version` prints.
    const version = /^version = "([^"]+)"/m.exec(read('../Cargo.toml'))![1];
    const bundled = JSON.stringify({ version, files: siteFiles(), workers }).replaceAll('<', '\\u003c');
    // These three would end or escape an inline script; \x3C is the same character in JavaScript's strings and patterns.
    const code = script.replace(/<(?=!--|\/?script)/gi, '\\x3C');
    const tags: [RegExp, string][] = [
      [/<link rel="stylesheet"[^>]*>/, `<style>${styles}</style>`],
      [/<script type="module"[^>]*><\/script>/, ''],
      // Last in the page: see its own script.
      [/<\/body>/, `<script type="text/plain" id="engine">${engine}</script>
    <script type="application/json" id="bundled">${bundled}</script>
    <script type="module">${code}</script>
  </body>`],
    ];
    let html = page;
    for (const [tag, content] of tags) {
      if (!tag.test(html)) this.error(`the built page has no ${tag}`);
      html = html.replace(tag, () => content);
    }
    this.emitFile({ type: 'asset', fileName: 'nestbolt-app.html', source: html });
  },
});

export default defineConfig({
  root: here('./offline'),
  base: './',
  // The site's public folder is read by siteFiles, not copied.
  publicDir: false,
  esbuild: { jsx: 'automatic', jsxImportSource: 'preact' },
  // Classic workers: see offline/main.tsx.
  worker: { format: 'iife', plugins: () => [engineFromPage()] },
  plugins: [oneFile()],
  build: {
    // The last Chrome and Edge for Windows 7 and 8.1, and Firefox's for them: a workshop PC with no network is where
    // browsers are oldest. offline/index.html names them to a browser that is older still.
    target: ['chrome109', 'edge109', 'firefox115', 'safari16.4'],
    outDir: here('../target/offline-app'),
    emptyOutDir: true,
    modulePreload: false,
  },
});
