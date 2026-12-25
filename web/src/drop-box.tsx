import { useEffect, useRef } from 'preact/hooks';
import { askedFor, listTitle } from './parts-list';
import { emptyBox } from './use-app';
import type { AppState } from './use-app';
import type { Drawings } from './use-drawings';
import type { Examples } from './use-examples';
import type { Lists } from './use-lists';
import { webToolHost } from './webtool';

const host = webToolHost(navigator.userAgent);

/** Where parts come from: files, a typed or pasted list, or an example. */
export function DropBox({ app, drawings, lists, examples }: { app: AppState; drawings: Drawings; lists: Lists; examples: Examples }) {
  const { job, busy, opened } = app;
  const { library } = job;
  const { discarded } = lists;
  const inUse = (name: string) => job.lists.some((l) => l.name === name);
  const back = useRef<HTMLButtonElement>(null);
  // The button that discarded it is gone with it.
  useEffect(() => { if (discarded && document.activeElement === document.body) back.current?.focus({ preventScroll: true }); }, [discarded]);
  return (
    <>
      {host && !library?.lightburn ? <p class="hint">In {host.product}, use <strong>Send Design to Web Tool</strong> to put your selection in Parts.
        After nesting, use the sheet’s <strong>SVG</strong> button to return it to your open project (enable <strong>Keep the file's coordinates</strong> to keep the sheet positions).</p> : null}
      <label class={`drop${drawings.dropping ? ' dropping' : ''}`}>
        <input key={`${opened} ${drawings.emptied}`} type="file" accept=".svg,.dxf,.lbrn,.lbrn2,.csv,.tsv,.txt,.xlsx,.xlsm,.xls,.ods" multiple onClick={emptyBox} onChange={(e) => drawings.onFiles((e.target as HTMLInputElement).files)} />
        <span>Import SVG, DXF or LightBurn, or a parts list (CSV, Excel). Or drop files anywhere.</span>
      </label>
      {drawings.news ? <p class="said" role="status">{drawings.news}</p> : null}
      <div class="lists">
        <button type="button" id="type-sizes" onClick={() => lists.open()}>Type sizes or paste a list…</button>
        {job.lists.map((l) => <p key={l.name}>{listTitle(l.name)}: {askedFor(l).size} {askedFor(l).size === 1 ? 'part' : 'parts'}{l.unusable
          ? <strong class="error">, {l.unusable} {l.unusable === 1 ? 'row' : 'rows'} not used</strong> : null}{lists.waiting.includes(l.name) ? ', changed since' : ''}
          {' '}<button type="button" class="link" aria-label={`Change ${listTitle(l.name)}`} onClick={() => lists.open(l.name)}>Change</button>{lists.waiting.includes(l.name) ? <>
          {' '}<button type="button" class="link" aria-label={`Discard the changes in ${listTitle(l.name)}`} onClick={() => lists.discard(l.name)}>Discard the changes</button></> : null}</p>)}
        {lists.waiting.filter((name) => !inUse(name)).map((name) => <p key={name}>{listTitle(name)}: not used yet
          {' '}<button type="button" class="link" aria-label={`Open ${listTitle(name)}`} onClick={() => lists.open(name)}>Open</button>
          {' '}<button type="button" class="link" aria-label={`Discard ${listTitle(name)}`} onClick={() => lists.discard(name)}>Discard</button></p>)}
        {discarded ? <p class="said" role="status">{inUse(discarded) ? `The changes in ${listTitle(discarded)} were` : `${listTitle(discarded)} was`} discarded.
          {' '}<button ref={back} type="button" class="link" onClick={() => { lists.bringBack(); document.getElementById('type-sizes')?.focus(); }}>Bring {inUse(discarded) ? 'them' : 'it'} back</button></p> : null}
      </div>
      {!library && examples.examples.length ? (
        <div class="examples">
          <p>Or try an example:</p>
          {examples.examples.map((e) => (
            <button key={e.id} class="example" onClick={() => examples.tryExample(e)} disabled={!!busy} title={e.summary}
              aria-label={`Try an example: ${e.title}`}>
              <strong>{e.title[0].toUpperCase() + e.title.slice(1)}</strong><small>{e.summary}</small>
            </button>
          ))}
        </div>
      ) : null}
    </>
  );
}
