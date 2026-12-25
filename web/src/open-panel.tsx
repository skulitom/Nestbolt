import type { ComponentChildren } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { UNTITLED } from './export-names';
import { madeOf, partsText, when } from './project-state';
import type { Recent } from './project-state';
import type { AppState } from './use-app';
import type { Projects } from './use-projects';

const aboutRecent = (r: Recent) => [r.name === UNTITLED ? madeOf(r) : '', partsText(r.parts), when(r.at),
  r.state === 'changed' ? 'changed since you saved' : r.state === 'file' ? 'saved as a file' : ''].filter(Boolean).join(' · ');

/** One project of the list. What was taken out of it stays in its place, with the way back. */
function Row({ name, about, away, open, out, back }: { name: string; about: string;
  /** What became of it, once it was taken out. */
  away?: string;
  open: () => void; out: { label: string; go: () => void }; back: () => void }) {
  const button = useRef<HTMLButtonElement>(null);
  const pressed = useRef(false);
  // One button takes the place of the other, and the focus.
  useEffect(() => { if (pressed.current) button.current?.focus(); pressed.current = false; }, [away]);
  const press = (go: () => void) => () => { pressed.current = true; go(); };
  return (
    <li>
      {away ? <span class="hint">“{name}” {away}.</span>
        : <button type="button" class="project-row" onClick={open}><strong>{name}</strong><small>{about}</small></button>}
      <button type="button" class="link" ref={button} aria-label={away ? `Bring it back: ${name}` : `${out.label} ${name}`} onClick={press(away ? back : out.go)}>
        {away ? 'Bring it back' : out.label}</button>
    </li>
  );
}

/** "Open" with its list: the last projects, those that are saved in this browser, and a file. */
export function OpenPanel({ app, projects, chooseFile }: { app: AppState; projects: Projects; chooseFile: () => void }) {
  const { guarded } = app;
  const { panel, show, look, recent, saved, discarded, deleted } = projects;
  const place = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const [asking, setAsking] = useState(false);

  useEffect(() => {
    if (!panel) return;
    setAsking(false);
    const outside = (event: Event) => { if (!place.current?.contains(event.target as Node)) show(false); };
    const press = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      show(false);
      button.current?.focus();
    };
    document.addEventListener('pointerdown', outside);
    document.addEventListener('focusin', outside);
    document.addEventListener('keydown', press);
    return () => {
      document.removeEventListener('pointerdown', outside);
      document.removeEventListener('focusin', outside);
      document.removeEventListener('keydown', press);
    };
  }, [panel]);

  /** Opens something, and the list has done its work. */
  const opening = (work: () => Promise<void> | void) => () => { show(false); button.current?.focus(); guarded(async () => { await work(); })(); };
  const changing = (work: () => Promise<unknown>) => guarded(async () => { await work(); await look(); });
  const lasts = [...recent.map((r) => ({ r, kept: null })), ...discarded.map((kept) => ({ r: kept.recent, kept }))].sort((a, b) => b.r.at - a.r.at);
  const ours = [...(saved ?? []).map((s) => ({ s, project: null })),
    ...deleted.map((project) => ({ s: { name: project.name, savedAt: project.savedAt, parts: 0 }, project }))].sort((a, b) => b.s.savedAt.localeCompare(a.s.savedAt));
  const group = (title: string, id: string, children: ComponentChildren) => <section aria-labelledby={id}><h2 id={id}>{title}</h2>{children}</section>;
  return (
    <div class="open-panel" ref={place}>
      <button type="button" ref={button} aria-expanded={panel} aria-controls="open-list" onClick={() => show(!panel)}>Open</button>
      {panel ? <div id="open-list" class="open-list">
        <button type="button" onClick={opening(chooseFile)}>A project file…</button>
        {lasts.length ? group('Last projects', 'last-projects', <>
          <p class="hint">Not saved. The app keeps the ten newest of them by itself.</p>
          <ul>{lasts.map(({ r, kept }) => <Row key={r.id} name={r.name || UNTITLED} about={aboutRecent(r)} away={kept ? 'is discarded' : undefined}
            open={opening(() => projects.openRecent(r))} out={{ label: 'Discard', go: changing(() => projects.discard(r)) }}
            back={changing(() => projects.bringBack(kept!))} />)}</ul>
          {asking ? <div class="asked" role="group" aria-label="Forget the last projects">Forget all of them for good?
            <button type="button" onClick={changing(async () => { await projects.forgetLast(); setAsking(false); button.current?.focus(); })}>Forget them</button>
            <button type="button" onClick={() => setAsking(false)}>Keep them</button></div>
            : recent.length > 1 ? <button type="button" class="link" onClick={() => setAsking(true)}>Forget all last projects</button> : null}
        </>) : null}
        {group('Saved in this browser', 'saved-projects', saved === null ? <p class="hint">Looking…</p> : !ours.length ? <p class="hint">Nothing yet. “Save” puts the project here.</p>
          : <ul>{ours.map(({ s, project }) => <Row key={`${s.name} ${s.savedAt}`} name={s.name} about={`${partsText(s.parts)} · ${when(Date.parse(s.savedAt))}`}
            away={project ? 'is deleted' : undefined} open={opening(() => projects.openSaved(s.name))}
            out={{ label: 'Delete', go: changing(() => projects.remove(s.name)) }} back={changing(() => projects.putBack(project!))} />)}</ul>)}
      </div> : null}
    </div>
  );
}
