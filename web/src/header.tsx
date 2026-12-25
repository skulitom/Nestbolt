import { useEffect, useRef } from 'preact/hooks';
import { OpenPanel } from './open-panel';
import { STATE_TEXT, when } from './project-state';
import { emptyBox } from './use-app';
import type { AppState } from './use-app';
import { REDO_KEYS, UNDO_KEYS } from './use-job';
import type { Projects } from './use-projects';

/** The top of the page: the project's name and whether it is saved, Undo and Redo, and opening and saving projects. */
export function Header({ app, projects, travel }: { app: AppState; projects: Projects;
  /** Undo, when `back`, or Redo. */
  travel: (back: boolean) => void;
}) {
  const { job, set, busy, guarded, canUndo, canRedo } = app;
  const { state, saves, savedAt } = projects;
  const file = useRef<HTMLInputElement>(null);
  const save = guarded(() => projects.save());

  const latest = useRef(save);
  latest.current = save;
  useEffect(() => {
    // The browser's own Ctrl+S would save the page without the project.
    const press = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== 's') return;
      event.preventDefault();
      if (!event.repeat && !document.querySelector('dialog[open]')) latest.current();
    };
    document.addEventListener('keydown', press);
    return () => document.removeEventListener('keydown', press);
  }, []);

  return (
    <header>
      <h1>Nestbolt</h1>
      <div class="project">
        <input class="name" aria-label="Project name" value={job.name} onInput={(e) => set({ name: (e.target as HTMLInputElement).value })} />
        <span class="state" role="status" title={savedAt && state !== 'unsaved' ? `Last saved ${when(Date.parse(savedAt))}` : undefined}>
          <span key={saves} class={saves ? `just-saved${state === 'saved' || state === 'file' ? ' now' : ''}` : undefined}>{STATE_TEXT[state]}</span></span>
      </div>
      <div class="steps" role="group" aria-label="Undo and redo">
        <button type="button" disabled={!!busy || !canUndo} title={`Take back the last change (${UNDO_KEYS})`} onClick={() => travel(true)}>Undo</button>
        <button type="button" disabled={!!busy || !canRedo} title={`Put back what Undo took away (${REDO_KEYS})`} onClick={() => travel(false)}>Redo</button>
      </div>
      <div class="project-files" role="group" aria-label="Project">
        <button type="button" onClick={() => projects.open()}>New</button>
        <OpenPanel app={app} projects={projects} chooseFile={() => file.current?.click()} />
        <button type="button" title="Save in this browser" onClick={save}>Save</button>
        <button type="button" title="A ZIP with the project and its cut files, to keep or to pass on" onClick={guarded(projects.saveFile)}>Save as a file</button>
        <input ref={file} type="file" accept=".zip" hidden onChange={(e) => {
          const [chosen] = (e.target as HTMLInputElement).files ?? [];
          // The same file can be chosen again.
          emptyBox(e);
          if (chosen) guarded(() => projects.openFile(chosen))();
        }} />
      </div>
    </header>
  );
}
