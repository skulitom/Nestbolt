import { useEffect, useRef, useState } from 'preact/hooks';
import { layerOf } from './boards';
import { importFiles, inspectFiles, mirroredId, mirrorPart, readDrawingFile } from './engine';
import type { ImportFailure } from './import-failures';
import type { Job } from './job';
import { isListFile } from './parts-list';
import { ROTATIONS } from './rotation-choice';
import type { Library, LibraryPart } from './types';
import { messageOf, sentence } from './use-app';
import type { AppState } from './use-app';
import type { Lists } from './use-lists';
import { pastedDrawings, pastedRows } from './webtool';

/** The job without what these files gave it: parts of a drawing that no longer opens must not be nested. */
function withoutFiles(job: Job, names: string[]): Job {
  const { library, request } = job;
  if (!library) return job;
  if (library.lightburn) return names.includes(library.lightburn.file) ? { ...job, library: null, request: { ...request, parts: [] } } : job;
  const theirs = (source: string) => names.some((name) => source.startsWith(`${name}#`));
  const parts = library.parts.filter((p) => !theirs(p.source));
  const ids = new Set(parts.map((p) => p.id));
  return { ...job, request: { ...request, parts: request.parts.filter((p) => ids.has(p.id)) },
    library: { ...library, parts, sheet_outlines: (library.sheet_outlines ?? []).filter((s) => !theirs(s.source)),
      warnings: library.warnings.filter((w) => !names.some((name) => w.startsWith(`${name}:`))),
      imports: (library.imports ?? []).filter((r) => !names.includes(r.file)) } };
}

/** The drawings of the job: files that are chosen, dropped or pasted, and importing them with the choices made for them. */
export function useDrawings(app: AppState, lists: Lists, openProject: (file: File) => Promise<void>) {
  const { now, change, stay, busyNow, setBusy, setError, part } = app;
  const [dropping, setDropping] = useState(false);
  /** Goes up when Undo or Redo changes the drawings at hand: the file box would still name the others. */
  const [emptied, setEmptied] = useState(0);
  const setImportChoices = (to: (current: Job['choices']) => Job['choices']) => change((j) => ({ ...j, choices: to(j.choices) }));

  /** Drawings and parts lists that were chosen, dropped or pasted, and a project file, which comes before them. */
  async function onFiles(files: FileList | File[] | null) {
    const isProject = (f: File) => /\.zip$/i.test(f.name);
    for (const file of [...files ?? []].filter(isProject)) try { await openProject(file); } catch (e) { setError(messageOf(e)); }
    const drawings = [...files ?? []].filter((f) => !isListFile(f.name) && !isProject(f));
    if (drawings.length) await openDrawings(drawings);
    // After the drawings, whose names its rows may have.
    const tables = [...files ?? []].filter((f) => isListFile(f.name));
    if (busyNow.current) return;
    if (tables.length) await lists.openFiles(tables);
    else if (drawings.length) await lists.recheck();
  }

  async function openDrawings(list: File[]) {
    if (busyNow.current) { setError('Wait for this to finish, or stop it, before opening another drawing.'); return; }
    const isLightburn = (file: { name: string }) => /\.lbrn2?$/i.test(file.name);
    if (now().library?.lightburn && ![...list].some(isLightburn)) {
      setError('Choose New before importing SVG/DXF parts into a separate project.');
      return;
    }
    const here = stay();
    setError(null); setBusy('Importing…');
    const files: { name: string; text: string }[] = [];
    const unread: ImportFailure[] = [];
    for (const file of [...list]) {
      try { files.push(await readDrawingFile(file)); } catch (e) { unread.push({ file: file.name, message: messageOf(e) }); }
    }
    // A file that cannot be listed cannot be imported either, which says why.
    const inventory = files.some(isLightburn) ? []
      : (await Promise.all(files.map((f) => inspectFiles([f]).catch(() => [])))).flat();
    if (here()) await importDrawings({ files, choices: {}, inventory }, unread);
    else setBusy(null);
  }

  // The document listener stays mounted while the importer and its project state change.
  const pasteImport = useRef(onFiles);
  pasteImport.current = onFiles;
  const pasteList = useRef(lists.openText);
  pasteList.current = lists.openText;
  useEffect(() => {
    function paste(event: ClipboardEvent) {
      const target = event.target instanceof Element ? event.target : document.activeElement;
      if (busyNow.current || !event.clipboardData || target?.closest('input, textarea')
        || (target instanceof HTMLElement && target.isContentEditable)) return;
      const files = pastedDrawings(event.clipboardData);
      const rows = pastedRows(event.clipboardData);
      if (!files.length && !rows) return;
      event.preventDefault();
      void (files.length ? pasteImport.current(files) : pasteList.current(rows));
    }
    document.addEventListener('paste', paste);
    return () => document.removeEventListener('paste', paste);
  }, []);

  // Anywhere on the page: a drawing dropped beside the box would otherwise replace the app in the tab.
  useEffect(() => {
    const holdsFiles = (event: DragEvent) => !!event.dataTransfer?.types.includes('Files')
      && !(event.target instanceof Element && event.target.closest('input[type=file]'));
    const over = (event: DragEvent) => { if (holdsFiles(event)) { event.preventDefault(); setDropping(true); } };
    const leave = (event: DragEvent) => { if (!event.relatedTarget) setDropping(false); };
    const drop = (event: DragEvent) => {
      setDropping(false);
      // A file box that is dropped on is the browser's, which says nothing of a file that the box names already.
      const box = event.target instanceof Element && event.target.closest<HTMLInputElement>('input[type=file]');
      if (box && event.dataTransfer?.types.includes('Files')) box.value = '';
      if (!holdsFiles(event)) return;
      event.preventDefault();
      void pasteImport.current(event.dataTransfer!.files);
    };
    document.addEventListener('dragover', over);
    document.addEventListener('dragleave', leave);
    document.addEventListener('drop', drop, true);
    return () => {
      document.removeEventListener('dragover', over);
      document.removeEventListener('dragleave', leave);
      document.removeEventListener('drop', drop, true);
    };
  }, []);

  /** Import the drawings at hand, as one step with `along`: what changes with them. `unreadable` are files that gave no text. */
  async function importDrawings(along: Partial<Pick<Job, 'files' | 'choices' | 'inventory' | 'closeGaps' | 'gapLimit'>> = {}, unreadable?: ImportFailure[]) {
    const { files, choices, closeGaps, gapLimit, failures, library, board } = { ...now(), ...along };
    // Files that could not even be read stay listed when the others are imported again.
    const unread = unreadable ?? failures.filter((f) => !files.some((g) => g.name === f.file));
    const here = stay();
    const finish = (to: (job: Job) => Job) => { if (here()) change((j) => to({ ...j, ...along, failures: [] })); };
    setError(null);
    setBusy('Importing…');
    try {
      const projectFiles = files.filter(f => /\.lbrn2?$/i.test(f.name));
      if (projectFiles.length) {
        if (files.length !== 1) throw new Error('Open one LightBurn project at a time.');
        const next = await importFiles(files);
        finish((j) => ({ ...j, board: null, boards: [], library: next, inventory: [], closeGaps: false, lightburnOutline: true,
          name: files[0].name.replace(/\.lbrn2?$/i, ''),
          request: { ...j.request, parts: next.parts.map(p => ({ id: p.id, quantity: 1, rotations: ROTATIONS[0].value, allow_mirror: false, priority: 1 })) } }));
        return;
      }
      // Part ids are `<file stem>-<n>`: importing a file again replaces its parts.
      const imported: Library[] = [];
      const failed = [...unread];
      for (const file of files) {
        try { imported.push(await importFiles([file], 0, closeGaps ? gapLimit : undefined, choices[file.name])); } catch (e) { failed.push({ file: file.name, message: messageOf(e) }); }
      }
      const named = [...files.map((f) => f.name), ...unread.map((f) => f.file)];
      if (!imported.length) { finish((j) => ({ ...withoutFiles(j, named), failures: failed })); return; }
      const merged: Library = { version: 1, tolerance: imported[0].tolerance,
        sheet_outlines: imported.flatMap((r) => r.sheet_outlines ?? []),
        parts: imported.flatMap((r) => r.parts), warnings: imported.flatMap((r) => r.warnings), imports: imported.flatMap((r) => r.imports ?? []) };
      // The same drawing again brings back this board's parts only.
      if (board) {
        const again = (p: LibraryPart) => !library?.imports?.some(({ file }) => p.source.startsWith(`${file}#`)) || layerOf(p) === board.label;
        if (merged.parts.some(again)) merged.parts = merged.parts.filter(again);
      }
      // Mirror images were added in the app, so the drawing does not bring them back.
      for (const original of [...merged.parts]) {
        const copy = mirroredId(original.id);
        if (!now().request.parts.some((p) => p.id === copy) || merged.parts.some((p) => p.id === copy)) continue;
        try { merged.parts.splice(merged.parts.indexOf(original) + 1, 0, await mirrorPart(original)); }
        catch (e) { merged.warnings.unshift(`${original.source.split('#')[0]}: ${messageOf(e)}`); }
      }
      finish((j) => {
        const { library: others, request: rest } = withoutFiles(j, named);
        return { ...j, failures: failed,
          // The layers of a file that failed stay listed, since leaving one out may be the repair.
          inventory: files.flatMap((f) => merged.imports!.find((r) => r.file === f.name) ?? j.inventory.find((r) => r.file === f.name) ?? []),
          library: { version: 1, tolerance: merged.tolerance, parts: [...(others?.parts ?? []), ...merged.parts],
            sheet_outlines: [...(others?.sheet_outlines ?? []), ...(merged.sheet_outlines ?? [])],
            warnings: [...(others?.warnings ?? []), ...merged.warnings], imports: [...(others?.imports ?? []), ...(merged.imports ?? [])] },
          // The same drawing again keeps what was typed for its parts; engraving cannot be mirrored.
          request: { ...rest, parts: [...rest.parts, ...merged.parts.map((p) => {
            const known = j.request.parts.find((q) => q.id === p.id);
            return known ? { ...known, allow_mirror: known.allow_mirror && !p.artwork?.elements?.length }
              : { id: p.id, quantity: j.sets, rotations: ROTATIONS[0].value, allow_mirror: false, priority: 1 };
          })] } };
      });
    } catch (e) {
      finish((j) => withoutFiles(j, files.map((f) => f.name)));
      if (here()) setError(`${sentence(e)} No parts from this import were kept. Correct the drawing or options and apply again.`);
    } finally {
      setBusy(null);
    }
  }

  /** Add the right side to a left one, as many as there are of it. */
  async function addMirrored(id: string) {
    const original = part(id);
    if (!original) return;
    const here = stay();
    setError(null); setBusy('Mirroring…');
    try {
      const copy = await mirrorPart(original);
      if (here()) change((j) => (j.library ? { ...j,
        library: { ...j.library, parts: j.library.parts.flatMap((p) => (p.id === id ? [p, copy] : p.id === copy.id ? [] : [p])) },
        request: { ...j.request, parts: j.request.parts.flatMap((p) => (p.id === id ? [p, { ...p, id: copy.id }] : [p])) } } : j));
    } catch (e) {
      if (here()) setError(messageOf(e));
    } finally {
      setBusy(null);
    }
  }

  return { dropping, emptied, forgetFiles: () => setEmptied((n) => n + 1), setImportChoices, onFiles, importDrawings, addMirrored };
}
export type Drawings = ReturnType<typeof useDrawings>;
