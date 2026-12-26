// Put into the page by `nestbolt-app.exe --self-test`: works the app as a person would, then tells the program.
// web/tests/offline.spec.ts runs it in a browser, so that a change of the app's words fails there first.
addEventListener('load', async () => {
  const until = async (what, probe, seconds = 90) => {
    for (const end = performance.now() + seconds * 1000; performance.now() < end; await new Promise((next) => setTimeout(next, 50))) {
      const found = probe();
      if (found) return found;
    }
    throw new Error(`no ${what} in ${seconds} s; the page reads: ${document.body.innerText.slice(0, 400)}`);
  };
  const button = (text, within = 'button') => [...document.querySelectorAll(within)].find((b) => b.textContent.trim().startsWith(text) && !b.disabled);
  /** The layout on screen, once every part is placed and the validator agrees. */
  const layout = async (name) => {
    const summary = (await until(`layout of ${name}`, () => document.querySelector('.summary'))).textContent;
    const [placed, all] = /Placed(\d+)\/(\d+)/.exec(summary).slice(1).map(Number);
    if (placed !== all || !/Checkvalid$/.test(summary)) throw new Error(`${name}: ${summary}`);
    return `${name} ${placed}/${all}`;
  };
  try {
    const done = [];
    const input = await until('app', () => document.querySelector('.drop input[type=file]'));
    const files = new DataTransfer();
    files.items.add(new File(['<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40"><rect width="60" height="40"/><circle cx="80" cy="20" r="15"/></svg>'],
      'self-test.svg', { type: 'image/svg+xml' }));
    input.files = files.files;
    input.dispatchEvent(new Event('change', { bubbles: true }));
    (await until('import', () => document.querySelectorAll('table.parts tbody tr').length === 2 && button('Nest', 'button.primary'))).click();
    (await until('first layout', () => button('Stop and use this layout') || document.querySelector('.summary'))).click();
    done.push(await layout('self-test.svg'));
    // Two, almost at once. Without the permission app.rs gives, WebView2 holds the second back with a question. That can
    // end by itself within the time here, so a pass does not prove the permission.
    const saved = [];
    addEventListener('nestbolt-saved', (event) => saved.push(event.detail));
    (await until('SVG button', () => button('SVG', 'figcaption button'))).click();
    await new Promise((next) => setTimeout(next, 100));
    (await until('DXF button', () => button('DXF', 'figcaption button'))).click();
    await until('two saved files', () => saved.length === 2, 20);
    if (saved.includes(null)) throw new Error('a file was not saved');

    for (let i = 0; ; i++) {
      button('New').click();
      const examples = await until('examples', () => document.querySelector('.example') && document.querySelectorAll('.example'));
      if (i === examples.length) break;
      const name = examples[i].querySelector('strong').textContent;
      examples[i].click();
      (await until(`first layout of ${name}`, () => button('Stop and use this layout'))).click();
      done.push(await layout(name));
    }
    window.ipc.postMessage(`self-test placed and checked: ${done.join(', ')}`);
  } catch (error) {
    window.ipc.postMessage(`self-test failed: ${String(error.message ?? error).replace(/\s+/g, ' ')}`);
  }
});
