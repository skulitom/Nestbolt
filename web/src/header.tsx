import { useEffect, useRef, useState } from 'preact/hooks';
import { download } from './download';
import { exportArchive } from './engine';
import { fileStem } from './export-names';
import { projectOf } from './job';
import { deleteProject, listProjects, loadProject, saveProject } from './storage';
import type { Project } from './types';
import { emptyBox, messageOf } from './use-app';
import type { AppState } from './use-app';
import { REDO_KEYS, UNDO_KEYS } from './use-job';
import { unzip } from './zip';

/** The top of the page: the project's name, Undo and Redo, and saving and opening projects. */
export function Header({ app, open, travel }: { app: AppState;
  /** Puts a saved project, or an empty one, in place of this job. */
  open: (project?: Project) => void;
  /** Undo, when `back`, or Redo. */
  travel: (back: boolean) => void;
}) {
  const { job, set, busy, setError, guarded, canUndo, canRedo } = app;
  const { name } = job;
  const [projects, setProjects] = useState<{ name: string; savedAt: string }[]>([]);
  const zipInput = useRef<HTMLInputElement>(null);
  useEffect(() => { listProjects().then(setProjects).catch(() => setProjects([])); }, []);

  async function saveZip() {
    download(`${fileStem(name, 'nestbolt')}.zip`, await exportArchive(projectOf(job), true), 'application/zip');
  }

  async function openZip(list: FileList | null) {
    if (!list?.length) return;
    try {
      const entries = unzip(new Uint8Array(await list[0].arrayBuffer()));
      const json = entries.get('project.json');
      if (!json) throw new Error('this ZIP has no project.json');
      open(JSON.parse(new TextDecoder().decode(json)));
    } catch (e) {
      setError(messageOf(e));
    }
  }

  return (
    <header>
      <h1>Nestbolt</h1>
      <input class="name" aria-label="Project name" value={name} onInput={(e) => set({ name: (e.target as HTMLInputElement).value })} />
      <div class="steps" role="group" aria-label="Undo and redo">
        <button type="button" disabled={!!busy || !canUndo} title={`Take back the last change (${UNDO_KEYS})`} onClick={() => travel(true)}>Undo</button>
        <button type="button" disabled={!!busy || !canRedo} title={`Put back what Undo took away (${REDO_KEYS})`} onClick={() => travel(false)}>Redo</button>
      </div>
      <button onClick={guarded(async () => {
        await saveProject(projectOf(job)).catch((e) => { throw new Error(`This browser could not save the project (${messageOf(e)}). Use Project ZIP to keep it.`); });
        setProjects(await listProjects());
      })}>Save</button>
      <select aria-label="Open saved project" value="" onChange={async (e) => {
        const n = (e.target as HTMLSelectElement).value;
        const p = n && (await loadProject(n));
        if (p) open(p);
      }}>
        <option value="">Open saved…</option>
        {projects.map((p) => <option key={p.name} value={p.name}>{p.name}</option>)}
      </select>
      <button onClick={guarded(async () => { await deleteProject(name); setProjects(await listProjects()); })} disabled={!projects.some((p) => p.name === name)}>Delete</button>
      <button onClick={guarded(saveZip)}>Project ZIP</button>
      <button onClick={() => zipInput.current?.click()}>Open ZIP</button>
      <input ref={zipInput} type="file" accept=".zip" hidden onClick={emptyBox} onChange={(e) => openZip((e.target as HTMLInputElement).files)} />
      <button onClick={() => open()}>New</button>
    </header>
  );
}
