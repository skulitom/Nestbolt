import { useEffect, useRef, useState } from 'preact/hooks';
import { newRow, onEveryBoard, rowIds, rowsOf, withDrawings, withoutFiles } from './drawings';
import { importFiles, inspectFiles, mirroredId, mirrorPart, readDrawingFile } from './engine';
import type { ImportFailure } from './import-failures';
import { boardsOf, openJob } from './job';
import type { Job } from './job';
import { isListFile } from './parts-list';
import type { ImportSelection, Library } from './types';
import { messageOf, sentence } from './use-app';
import type { AppState } from './use-app';
import type { Lists } from './use-lists';
import { meetParts } from './use-names';
import { pastedDrawings, pastedRows } from './webtool';

type Choices = Partial<Pick<Job, 'files' | 'choices' | 'inventory' | 'closeGaps' | 'gapLimit'>>;

/** The drawings of the job: files that are chosen, dropped or pasted, and importing them with the choices made for them. */
export function useDrawings(app: AppState, lists: Lists, openProject: (file: File) => Promise<void>) {
  const { job, now, change, stay, busyNow, setBusy, setError, part, label } = app;
  const [dropping, setDropping] = useState(false);
  /** News of an import that changed nothing on screen, until the next change. */
  const [news, setNews] = useState<{ job: Job; text: string } | null>(null);
  /** Why drawings were not opened at all: the list window says it too, for those that were dropped there. */
  const refusal = useRef<AppState['problem']>(null);
  function refuse(text: string) { refusal.current = { text }; app.setProblem(refusal.current); }
  /** Goes up when Undo or Redo changes the drawings at hand: the file box would still name the others. */
  const [emptied, setEmptied] = useState(0);
  /** For what choices a drawing was read, by its report in the job, which Undo takes back too: only for others is it read again. */
  const readFor = useRef(new WeakMap<object, { choice?: ImportSelection; gap?: number }>());
  const setImportChoices = (to: (current: Job['choices']) => Job['choices']) => change((j) => onEveryBoard(j, { choices: to(j.choices) }));

  /** Drawings and parts lists that were chosen, dropped or pasted, and a project file, which comes before them. */
  async function onFiles(files: FileList | File[] | null) {
    const isProject = (f: File) => /\.zip$/i.test(f.name);
    for (const file of [...files ?? []].filter(isProject)) try { await openProject(file); } catch (e) { setError(messageOf(e)); }
    const drawings = [...files ?? []].filter((f) => !isListFile(f.name) && !isProject(f));
    if (drawings.length) await openDrawings(drawings);
    // After the drawings, whose names its rows may have. A list can be looked at while a search runs.
    const tables = [...files ?? []].filter((f) => isListFile(f.name));
    if (tables.length) await lists.openFiles(tables);
    else if (drawings.length && !busyNow.current) await lists.recheck();
  }

  async function openDrawings(list: File[]) {
    if (busyNow.current) return refuse('Wait for this to finish, or stop it, before opening another drawing.');
    const isLightburn = (file: { name: string }) => /\.lbrn2?$/i.test(file.name);
    if (now().library?.lightburn && !list.some(isLightburn)) return refuse('Choose New before importing SVG/DXF parts into a separate project.');
    const here = stay();
    setError(null); setBusy('Importing…');
    const files: { name: string; text: string }[] = [];
    const unread: ImportFailure[] = [];
    for (const file of list) {
      try { files.push(await readDrawingFile(file)); } catch (e) { unread.push({ file: file.name, message: messageOf(e) }); }
    }
    // A file that cannot be listed cannot be imported either, which says why.
    const layers = files.some(isLightburn) ? []
      : (await Promise.all(files.map((f) => inspectFiles([f]).catch(() => [])))).flat();
    if (!here()) { setBusy(null); return; }
    // The others stay at hand with their questions and what was chosen for them, while there are parts of them, or parts
    // that wait for one that failed.
    const { files: before, choices, inventory } = now();
    const atHand = new Map(before.filter((f) => Object.keys(rowsOf(now(), f.name)).length).map((f) => [f.name, f]));
    for (const { file } of unread) atHand.delete(file);
    // What was chosen for a drawing was meant for what was in it.
    const others = new Set([...atHand].filter(([name, f]) => files.every((g) => g.name !== name || g.text === f.text)).map(([name]) => name));
    for (const f of files) atHand.set(f.name, f);
    await read(files, { files: [...atHand.values()], choices: Object.fromEntries(Object.entries(choices).filter(([file]) => others.has(file))),
      inventory: [...layers, ...inventory.filter((r) => others.has(r.file) && !layers.some((l) => l.file === r.file))] }, true, unread);
    if (here()) tell(files.map((f) => f.name));
  }

  /** A drawing that only other tabs have was replaced there, and nothing on screen shows it. */
  function tell(files: string[]) {
    const { board, failures } = now();
    const elsewhere = files.filter((file) => !failures.some((f) => f.file === file))
      .map((file) => ({ file, on: Object.keys(rowsOf(now(), file)) })).filter(({ on }) => board && on.length && !on.includes(board.label));
    if (!elsewhere.length) return;
    const some = elsewhere.slice(0, 5).map(({ file, on }) => `${file} (${on.join(', ')})`).join(', ');
    setNews({ job: now(), text: elsewhere.length === 1
      ? `${elsewhere[0].file} was replaced on the tab${elsewhere[0].on.length > 1 ? 's' : ''} ${elsewhere[0].on.join(', ')}. This tab does not have it.`
      : `${elsewhere.length} drawings were replaced on their tabs: ${some}${elsewhere.length > 5 ? ` and ${elsewhere.length - 5} more` : ''}. This tab does not have them.` });
  }

  // The document listener stays mounted while the importer and its project state change.
  const pasteImport = useRef(onFiles);
  pasteImport.current = onFiles;
  const pasteList = useRef(lists.openText);
  pasteList.current = lists.openText;
  useEffect(() => {
    function paste(event: ClipboardEvent) {
      const target = event.target instanceof Element ? event.target : document.activeElement;
      if (!event.clipboardData || target?.closest('input, textarea')
        || (target instanceof HTMLElement && target.isContentEditable)) return;
      // While a search runs, rows can be looked at, but no drawing can be opened.
      const files = busyNow.current ? [] : pastedDrawings(event.clipboardData);
      const rows = busyNow.current && event.clipboardData.files.length ? '' : pastedRows(event.clipboardData);
      if (!files.length && !rows) return;
      event.preventDefault();
      void (files.length ? pasteImport.current(files) : pasteList.current(rows));
    }
    document.addEventListener('paste', paste);
    return () => document.removeEventListener('paste', paste);
  }, []);

  // Anywhere on the page: a drawing dropped beside the box would otherwise replace the app in the tab.
  useEffect(() => {
    // A sheet size takes a drawing that is dropped on it for its outline.
    const holdsFiles = (event: DragEvent) => !!event.dataTransfer?.types.includes('Files')
      && !(event.target instanceof Element && event.target.closest('input[type=file], .sheet-row'));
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

  /** Reads the drawings at hand again: with new choices in `along`, which change in the same step, those that they concern. */
  async function importDrawings(along?: Choices) {
    const { files, choices, closeGaps, gapLimit, failures } = { ...now(), ...along };
    const reports = boardsOf(now()).flatMap((b) => b.library?.imports ?? []);
    const other = ({ name }: { name: string }) => {
      const report = reports.find((r) => r.file === name);
      const last = report && readFor.current.get(report);
      return !last || last.choice !== choices[name] || last.gap !== (closeGaps ? gapLimit : undefined);
    };
    await read(along ? files.filter(other) : files, along ?? {}, false);
    // A list may have been waiting for a drawing that opens now.
    const opens = ({ file }: ImportFailure) => files.some((f) => f.name === file) && !now().failures.some((f) => f.file === file);
    if (failures.some(opens)) await lists.recheck();
  }

  /** Reads files and puts what is in them in the job. `opened`: a person opened them just now. `unread` gave no text. */
  async function read(files: Job['files'], along: Choices, opened: boolean, unread: ImportFailure[] = []) {
    const { choices, closeGaps, gapLimit } = { ...now(), ...along };
    const here = stay();
    const finish = (to: (job: Job) => Job) => { if (here()) change((j) => to({ ...j, ...along })); };
    setError(null);
    setBusy('Importing…');
    try {
      if (files.some((f) => /\.lbrn2?$/i.test(f.name))) {
        if (files.length !== 1) throw new Error('Open one LightBurn project at a time.');
        const library = await importFiles(files);
        await meetParts(library);
        // A job of its own, on the sheets that are entered.
        finish((j) => ({ ...openJob(j), name: files[0].name.replace(/\.lbrn2?$/i, ''), files, library, sheetMessages: j.sheetMessages, origins: j.origins,
          request: { ...j.request, parts: library.parts.map((p) => newRow(p.id, 1)) } }));
        return;
      }
      const imported: Library[] = [];
      const failed = [...unread];
      const gap = closeGaps ? gapLimit : undefined;
      for (const file of files) {
        const choice = choices[file.name];
        try {
          const library = await importFiles([file], 0, gap, choice);
          for (const report of library.imports ?? []) readFor.current.set(report, { choice, gap });
          imported.push(library);
        } catch (e) { failed.push({ file: file.name, message: messageOf(e) }); }
      }
      // Mirror images were added in the app, so the drawing does not bring them back.
      const rows = rowIds(now());
      for (const { parts, warnings } of imported) {
        for (const original of [...parts]) {
          const copy = mirroredId(original.id);
          if (!rows.has(copy) || parts.some((p) => p.id === copy)) continue;
          try { parts.splice(parts.indexOf(original) + 1, 0, await mirrorPart(original)); }
          catch (e) { warnings.unshift(`${original.source.split('#')[0]}: ${messageOf(e)}`); }
        }
      }
      if (imported.length) await meetParts({ ...imported[0], parts: imported.flatMap((l) => l.parts) });
      const reports = imported.flatMap((r) => r.imports ?? []);
      finish((j) => withDrawings(onEveryBoard(j, { choices: j.choices,
        // The layers of a file that failed stay listed, since leaving one out may be the repair.
        inventory: j.files.flatMap((f) => reports.find((r) => r.file === f.name) ?? j.inventory.find((r) => r.file === f.name) ?? []) }), imported, failed, opened));
    } catch (e) {
      // A LightBurn project that did not open. The drawings that are there can still be read again without it.
      const others = ({ name }: { name: string }) => files.every((f) => f.name !== name);
      finish((j) => ({ ...withoutFiles(j, files.map((f) => f.name)), files: j.files.filter(others), failures: j.failures.filter((f) => f.had) }));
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
        request: { ...j.request, parts: j.request.parts.flatMap((p) => (p.id === id ? [p, { ...p, id: copy.id, ...(p.name ? { name: `${p.name} (mirrored)` } : {}) }] : [p])) } } : j));
    } catch (e) {
      // The engine names a setting of its own here, and not the button for it.
      if (here()) setError(/its text would be reversed/.test(messageOf(e)) ? `The text on ${label(id)} would read backwards on its mirror image. Choose to engrave it first, `
        + 'in the yellow box above the table: it is then drawn as lines, which stay readable. Or turn it into paths in your drawing.' : messageOf(e));
    } finally {
      setBusy(null);
    }
  }

  return { dropping, emptied, forgetFiles: () => setEmptied((n) => n + 1), setImportChoices, onFiles, importDrawings, addMirrored,
    news: news?.job === job ? news.text : null, refused: app.problem && app.problem === refusal.current ? app.problem.text : null };
}
export type Drawings = ReturnType<typeof useDrawings>;
