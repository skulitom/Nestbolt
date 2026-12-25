// Prints pages of the engine without leaving the app: from a frame that nobody sees, so that no new window opens.

/** Several job sheets as one document. In each, the shapes of the parts have the same ids. */
function bound(pages: string[]): string {
  const [first, ...others] = pages.map((page) => new DOMParser().parseFromString(page, 'text/html'));
  others.forEach((page, i) => {
    for (const shape of page.querySelectorAll('[id]')) shape.id = `s${i + 2}-${shape.id}`;
    for (const use of page.querySelectorAll('[href^="#"]')) use.setAttribute('href', `#s${i + 2}-${use.getAttribute('href')!.slice(1)}`);
    first.body.append(...page.body.childNodes);
  });
  return `<!DOCTYPE html>\n${first.documentElement.outerHTML}`;
}

let frame: HTMLIFrameElement | null = null;
/** How long a browser may take to say that it prints, in ms. */
const PATIENCE = 3000;

/** Opens the browser's window for printing these pages. A window of another program, such as a laser program's, may open none, without a word. */
export function printPages(pages: string[]): Promise<void> {
  // The one before may still be going to the printer until now.
  frame?.remove();
  const next = document.createElement('iframe');
  frame = next;
  next.className = 'printed';
  next.title = 'Job sheet';
  next.tabIndex = -1;
  next.setAttribute('aria-hidden', 'true');
  return new Promise((resolve, reject) => {
    const nothing = () => reject(new Error('If nothing opened to print with: every ZIP of sheets has its job sheet. Open job-sheet.html from it in a browser, and print it there.'));
    next.onload = () => {
      const paper = next.contentWindow!;
      paper.addEventListener('beforeprint', () => resolve());
      try {
        paper.focus();
        paper.print();
        setTimeout(nothing, PATIENCE);
      } catch {
        nothing();
      }
    };
    next.srcdoc = pages.length > 1 ? bound(pages) : pages[0];
    document.body.append(next);
  });
}
