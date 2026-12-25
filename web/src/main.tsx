import { render } from 'preact';
import { App } from './app';
import './styles.css';
import { bringBack } from './tab';
import type { Restored } from './tab';

const root = document.getElementById('app')!;
// index.html shows a static skeleton until the app is ready.
function show(restored: Restored | null) {
  root.textContent = '';
  render(<App restored={restored} />, root);
}
/** A browser that does not answer must not keep the app from starting. */
const patience = new Promise<null>((resolve) => { setTimeout(resolve, 10_000, null); });
Promise.race([bringBack().catch(() => null), patience]).then((restored) => {
  try {
    show(restored);
  } catch (e) {
    if (!restored) throw e;
    // This copy of the app cannot show it. It stays under Open.
    render(null, root);
    show(null);
  }
});
