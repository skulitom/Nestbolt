// The browser app as one HTML file that works from disk with no network: the site's own App and engine.
// vite.offline.config.ts puts what the site would load beside its page into two data blocks of this one. Here they
// are handed over where the app asks for them: `fetch('./…')`, `new Worker(…)` and links to `./…`.
import { options, render } from 'preact';
import { App } from '../src/app';
import { chinese } from '../src/chinese';
import { language, showIn } from '../src/language';
import '../src/styles.css';
import { About, openAbout } from './about';
import { inWindow } from './window';
import './offline.css';

export interface Bundled { version: string; files: Record<string, string>; workers: Record<string, string> }

const SITE = 'https://skulitom.github.io/Nestbolt/';
const block = (id: string) => document.getElementById(id)!.textContent!;
const bundled: Bundled = JSON.parse(block('bundled'));
const engine = block('engine');

function decodeEngine(encoded: string): Uint8Array<ArrayBuffer> {
  if ('fromBase64' in Uint8Array && typeof Uint8Array.fromBase64 === 'function') return Uint8Array.fromBase64(encoded);
  // Chrome 109 and Firefox 115 need atob. Fill one buffer without an iterator and callback per byte.
  const binary = atob(encoded);
  const data = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) data[i] = binary.charCodeAt(i);
  return data;
}

// Without these the page would show an app in which nothing works. Stopping here leaves the page's own message:
// an engine this browser cannot read, or WebAssembly refused (its first 8 bytes are a module that does nothing).
const bytes = decodeEngine(engine);
if (!WebAssembly.validate(bytes)) throw new Error('this browser cannot read the engine');
new WebAssembly.Module(bytes.slice(0, 8));

const network = window.fetch;
window.fetch = (input, init) => {
  if (typeof input !== 'string' || !input.startsWith('./')) return network(input, init);
  const file = bundled.files[input.slice(2)];
  return Promise.resolve(file === undefined ? new Response(null, { status: 404 }) : new Response(file));
};

// A worker on a file:// page cannot fetch the page's engine blob in Chromium.
// Give it a copy of the bytes we already checked, before its first request.
const workerUrls = new Map(Object.entries(bundled.workers).map(([name, code]) => [name, URL.createObjectURL(
  new Blob([code], { type: 'text/javascript' }))]));
const NativeWorker = window.Worker;
window.Worker = class extends NativeWorker {
  constructor(url: string | URL) {
    // Always a classic worker, without the options asked for: Chromium refuses a module worker from a blob on a
    // file:// page, and says nothing.
    super(workerUrls.get(String(url).split('/').pop()!)!);
    super.postMessage(bytes);
  }
};

// Links open beside the app, so a click never costs the work on screen, and lead to the site where they are relative.
const created = options.vnode;
options.vnode = (vnode) => {
  const props = vnode.props as { href?: string; target?: string; rel?: string; title?: string; children?: unknown; onClick?: (event: Event) => void };
  // In the Windows program there is no browser to speak of. A list's entries are names that a person typed.
  if (inWindow && vnode.type !== 'option') for (const text of ['title', 'children'] as const) {
    if (typeof props[text] === 'string') props[text] = props[text].replace(/\b(this|your) browser\b/gi, (_, which) => which === 'This' ? 'This program' : 'this program');
  }
  if (vnode.type === 'a' && props.href === './THIRD_PARTY_NOTICES.txt') {
    props.href = '#about';
    props.onClick = openAbout;
  } else if (vnode.type === 'a' && props.href && !props.href.startsWith('#')) {
    props.href = new URL(props.href, SITE).href;
    props.target = '_blank';
    props.rel = 'noreferrer';
  }
  created?.(vnode);
};

// Before the changes above, which are made to the page's words: a sentence is looked up as the code has it.
if (language === 'zh') showIn(chinese, 'zh-CN');

const root = document.getElementById('app')!;
root.textContent = '';
render(<><App /><About version={bundled.version} files={bundled.files} /></>, root);
// Where its link was opened in a tab of its own.
if (location.hash === '#about') openAbout();
