import { useEffect, useRef, useState } from 'preact/hooks';

/** The name of a part in the table: click it, type another, Enter. An empty one leaves the name to the engine. */
export function PartNameBox({ name, number, onName }: { name: string; number: number; onName: (name: string) => void }) {
  const [typed, setTyped] = useState<string | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  /** The box went by a key: the focus goes back to the name. */
  const back = useRef(false);
  useEffect(() => {
    if (typed !== null || !back.current) return;
    back.current = false;
    button.current?.focus();
  }, [typed]);

  /** Some browsers send a blur for a box that is taken away: only the first end counts. */
  const open = useRef(false);
  function end(text: string | null, byKey: boolean) {
    if (!open.current) return;
    open.current = false;
    back.current = byKey;
    setTyped(null);
    const next = text?.trim().replace(/\s+/g, ' ');
    if (next !== undefined && next !== name) onName(next);
  }
  if (typed === null) {
    return <button ref={button} type="button" class="part-name" aria-label={`Rename ${name || `part ${number}`}`}
      onClick={() => { open.current = true; setTyped(name); }}>{name || '\u00a0'}</button>;
  }
  return <input class="part-name" type="text" maxLength={200} value={typed} aria-label={`Name of part ${number}`}
    ref={(box) => { if (box && document.activeElement !== box && open.current) { box.focus(); box.select(); } }}
    onInput={(e) => setTyped(e.currentTarget.value)} onBlur={(e) => end(e.currentTarget.value, false)}
    onKeyDown={(e) => {
      // Enter also ends the choice of a character in Japanese and Chinese.
      if (e.isComposing || (e.key !== 'Enter' && e.key !== 'Escape')) return;
      e.preventDefault();
      end(e.key === 'Enter' ? e.currentTarget.value : null, true);
    }} />;
}
