import { useEffect, useRef } from 'preact/hooks';
import type { News } from './use-app';

/** The line under the header: what just happened to the project, a question about it, or else what this page is. */
export function NewsLine({ news }: { news: News | null }) {
  const line = useRef<HTMLDivElement>(null);
  const pressed = useRef(false);
  useEffect(() => {
    // The button that was pressed is gone, and the focus with it: it stays here instead of going back to the top.
    if (pressed.current && document.activeElement === document.body) line.current?.focus();
    pressed.current = false;
  }, [news]);
  const { look, text, ways = [] } = news ?? {};
  return (
    <div class="news">
      <div class={news ? (look === 'question' ? 'asked' : `said${look === 'problem' ? ' error' : ''}`) : undefined} role="status" ref={line} tabIndex={-1}>
        {text}{ways.map(({ label, go }) => (
          <button key={label} type="button" class={look === 'question' ? undefined : 'link'} onClick={() => { pressed.current = true; go(); }}>{label}</button>))}
      </div>
      {news ? null : <p class="privacy">Free, open-source nesting for laser, CNC and other sheet cutting. Everything runs in this browser; files are never uploaded.</p>}
    </div>
  );
}
