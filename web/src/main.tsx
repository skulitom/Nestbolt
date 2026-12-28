import { render } from 'preact';
import { App } from './app';
import './styles.css';

// Let the browser finish loading the page before building the form in a separate task.
// Keep the loading screen in place until the form can replace it.
setTimeout(() => {
  const root = document.getElementById('app')!;
  root.textContent = '';
  render(<App offlineUrl="https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app.html" />, root);
}, 0);
