// What the page adds when it runs in the Windows program (desktop/), which gives it `window.ipc`.
import { useEffect, useState } from 'preact/hooks';

const program = (window as { ipc?: { postMessage(text: string): void } }).ipc;
export const inWindow = !!program;

/** The program saves downloads without asking, so the page says where: a path, or null for one that failed. */
export function Saved() {
  const [saved, setSaved] = useState<string | null | undefined>();
  useEffect(() => {
    const show = (event: Event) => setSaved((event as CustomEvent<string | null>).detail);
    addEventListener('nestbolt-saved', show);
    return () => removeEventListener('nestbolt-saved', show);
  }, []);
  return (
    <div class="saved" role="status" hidden={saved === undefined}>
      {saved === undefined ? null : saved === null ? <span>The file could not be saved. Is there room on the disk?</span>
        : <><span>Saved as <strong>{saved}</strong></span> <button onClick={() => program!.postMessage('show saved file')}>Show in folder</button></>}
      <button class="icon" aria-label="Close this note" onClick={() => setSaved(undefined)}>×</button>
    </div>
  );
}
