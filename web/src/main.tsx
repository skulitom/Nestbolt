import { render } from 'preact';
import { App } from './app';
import './styles.css';

// Set by the site's visit counter, https://skulitom.github.io/stats.js, which pages.yml adds to the published page.
declare global { interface Window { countStep?: (step: string, fileType?: string) => void } }

// Let the browser finish loading the page before building the form in a separate task.
// Keep the loading screen in place until the form can replace it.
setTimeout(() => {
  const root = document.getElementById('app')!;
  root.textContent = '';
  render(<App offlineUrl="https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app.html"
    onStep={(...said) => { try { window.countStep?.(...said); } catch { /* a count never gets in the way of the work */ } }} />, root);
}, 0);
