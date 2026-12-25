import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { download } from './download';
import { exportArchive } from './engine';
import { fileStem, UNTITLED } from './export-names';
import { drawingsFit, newId, openJob, projectOf } from './job';
import type { Job } from './job';
import { readProjectFile } from './project-file';
import { called, describe, isNothing, isWork, lossOf, marksOf, partsText, stateOf, surplus, when } from './project-state';
import type { Marks, Recent } from './project-state';
import { dropRecent, listRecent, readRecent, writeInHaste, writeRecent } from './recent';
import type { Kept } from './recent';
import { deleteProject, listProjects, loadProject, saveProject, watchProjects } from './storage';
import type { SavedInfo } from './storage';
import { hold, openInTabs, remember } from './tab';
import type { Restored } from './tab';
import type { Project } from './types';
import { messageOf } from './use-app';
import type { AppState } from './use-app';
import type { Lists } from './use-lists';
import { webToolHost } from './webtool';

/** A change is written down at once, and what follows within this time together after it, in milliseconds. */
const PAUSE = 800;
const TOO_LARGE = 'Its drawings are too large to keep with it: to change their layers or units, open them again.';

/** What is said when a reloaded tab has its project again. */
const welcome = ({ recent, copy, behind }: Restored) => [
  copy ? `${called(recent.name)} is open in another tab as well. This tab has a copy of its own.`
    : behind ? 'Your project is back, but without its last changes: this browser could not keep them.' : 'Your project is back as you left it.',
  recent.searching && !copy ? 'The search ended with the page: press Nest to start it again.' : '',
  recent.withoutDrawings ? TOO_LARGE : ''].filter(Boolean).join(' ');
/** "“Lamp” from yesterday at 18:02, 4 parts, was not saved." */
const about = (r: Recent) => `${[`${called(r.name)} from ${when(r.at)}`, r.parts ? partsText(r.parts) : '', lossOf(r)].filter(Boolean).join(', ')}.`;

/**
 * The project as a whole. It is kept in this browser as it changes, whether it is saved or not, so that a reload brings it
 * back and a new tab offers it; it is saved under its name or as a file, and opened again.
 */
export function useProjects(app: AppState, { restored, lists, place, back }: {
  restored: Restored | null;
  lists: Lists;
  /** Puts another job in place of this one, and ends what is going on for it. */
  place: (to: (job: Job) => Job) => void;
  /** Goes back to the job that was replaced last. */
  back: () => void;
}) {
  const { job, now, change, replaced, say, guarded, busy } = app;

  // ---- How it stands to what was saved ----

  const marks = useRef(new Map<string, Marks>([[job.id, restored ? marksOf(restored.recent, job) : { begun: job }]]));
  const [marked, setMarked] = useState(0);
  function mark(id: string, to: Marks) { marks.current.set(id, { ...marks.current.get(id), ...to }); setMarked((n) => n + 1); }
  const state = useMemo(() => stateOf(job, marks.current.get(job.id)), [job, marked]);
  /** Goes up with every save, to show that it happened. */
  const [saves, setSaves] = useState(0);
  /** A project was saved or deleted, here or in another tab: what was the saved form of a job may be gone, or back. */
  function stands(name: string, savedAt: string | null) {
    for (const [id, { saved }] of marks.current) if (saved?.name === name) mark(id, { saved: { ...saved, gone: saved.savedAt !== savedAt } });
    setMarked((n) => n + 1);
  }
  useEffect(() => {
    watchProjects(stands);
    const saved = restored?.recent.saved;
    if (saved) loadProject(saved.name).then((p) => stands(saved.name, p?.savedAt ?? null)).catch(() => {});
  }, []);

  // ---- Kept as it changes ----

  /** A job is kept under its own id. When another tab has that one, this tab goes on with a copy, under this id. */
  const copies = useRef(new Map<string, string>());
  const idOf = (jobId: string) => copies.current.get(jobId) ?? jobId;
  const known = useRef(new Set<string>());
  /** What was written down last, or is on its way. */
  const written = useRef<Job | null>(null);
  const onItsWay = useRef(0);
  /** Something changed since. */
  const waiting = useRef(false);
  const timer = useRef(0);
  const latest = useRef({ typed: lists.typed, searching: false });
  latest.current = { typed: lists.typed, searching: busy === 'Nesting…' };
  const refused = useRef(false);

  /** Writes a job down as it is now, `closing` when the page goes away. Tells whether the browser has it. */
  async function keep(job: Job, closing = false): Promise<boolean> {
    const here = job.id === now().id;
    const id = idOf(job.id);
    const { typed, searching } = latest.current;
    const recent = describe(job, id, typed, marks.current.get(job.id), here && searching);
    if (here) { written.current = job; waiting.current = false; remember(isNothing(recent) ? null : { id, at: recent.at }); }
    if (isNothing(recent)) {
      if (known.current.delete(id)) await dropRecent([id]).catch(() => {});
      return false;
    }
    if (closing && !refused.current) writeInHaste(recent, job, typed);
    onItsWay.current++;
    try {
      await writeRecent(recent, job, typed);
    } catch {
      if (here && !refused.current) say({ look: 'problem', stays: true, text: 'This browser cannot keep your project: it is gone when you close this tab.',
        ways: [{ label: 'Save as a file', go: guarded(saveFile) }] });
      refused.current = true;
      return false;
    } finally { onItsWay.current--; }
    if (refused.current) { refused.current = false; say((n) => (n?.stays ? null : n)); }
    known.current.add(id);
    return true;
  }
  useEffect(() => {
    waiting.current = true;
    const next = () => { timer.current = waiting.current ? window.setTimeout(next, PAUSE) : 0; if (waiting.current) void keep(now()); };
    if (!timer.current) next();
  }, [job, lists.typed, marked, latest.current.searching]);
  useEffect(() => {
    const leave = (closing: boolean) => {
      if (waiting.current || now() !== written.current || (closing && onItsWay.current)) void keep(now(), closing);
    };
    const hidden = () => { if (document.visibilityState === 'hidden') leave(false); };
    const close = () => leave(true);
    // On a phone a page that is out of sight may never be told that it closes.
    document.addEventListener('visibilitychange', hidden);
    addEventListener('pagehide', close);
    return () => { document.removeEventListener('visibilitychange', hidden); removeEventListener('pagehide', close); };
  }, []);

  /** Takes the lock of the job that is on the page now. The one it had until then is one of the last projects from here on. */
  async function claim(jobId: string) {
    if (!await hold(idOf(jobId)) && now().id === jobId) {
      // Undo led back to a project that another tab has opened since.
      copies.current.set(jobId, newId());
      await hold(idOf(jobId));
      say({ text: `${called(now().name)} is open in another tab as well. This tab has a copy of its own.` });
    }
    await last().catch(() => {});
  }
  useEffect(() => { void claim(job.id); }, [job.id]);

  replaced.current = (before, undone) => {
    const { typed } = latest.current;
    const recent = describe(before, idOf(before.id), typed, marks.current.get(before.id), false);
    const { id } = now();
    if (!isWork(recent)) {
      // It is saved, or an example as it came: there is nothing to find again but by Undo, which has it here.
      known.current.delete(recent.id);
      void dropRecent([recent.id]).catch(() => {});
      return;
    }
    void keep(before).then((kept) => {
      if (undone || now().id !== id || !lossOf(recent)) return;
      // New on an empty project is no step for Undo, even if a list was typed for it.
      const ways = recent.parts ? [{ label: 'Go back to it', go: back }] : kept ? [{ label: 'Go back to it', go: guarded(() => openRecent(recent)) }] : [];
      say({ text: `${called(before.name)} ${lossOf(recent)}.${kept ? ' You find it under Open.' : ''}`, ways });
    });
  };

  // ---- The last projects, and the saved ones ----

  /** Whether the list under "Open" is shown, and what is in it. */
  const [panel, setPanel] = useState(false);
  const [recent, setRecent] = useState<Recent[]>([]);
  const [saved, setSaved] = useState<SavedInfo[] | null>(null);
  /** What was discarded or deleted since the page was loaded, to bring it back. */
  const [discarded, setDiscarded] = useState<Kept[]>([]);
  const [deleted, setDeleted] = useState<Project[]>([]);

  /** The projects that would be lost, but for this list: those that no tab has open. The oldest of them go. */
  async function last(): Promise<Recent[]> {
    const [all, open] = await Promise.all([listRecent(), openInTabs()]);
    open.add(idOf(now().id));
    const old = surplus(all, open);
    await dropRecent(old);
    return all.filter((r) => isWork(r) && !open.has(r.id) && !old.includes(r.id));
  }
  async function look() {
    await Promise.all([last().catch(() => []).then(setRecent), listProjects().catch(() => []).then(setSaved)]);
  }
  useEffect(() => { if (panel) void look(); }, [panel, marked]);

  function offer([first, ...more]: Recent[]) {
    if (!first) return;
    say({ text: about(first), ways: [{ label: 'Open it', go: guarded(() => openRecent(first)) },
      { label: 'Discard', go: guarded(async () => {
        const kept = await discard(first);
        say(kept && { text: `${called(first.name)} is discarded.`,
          ways: [{ label: 'Bring it back', go: guarded(async () => { await bringBack(kept); offer([first, ...more]); }) }] });
      }) },
      ...(more.length ? [{ label: `${more.length} more under Open`, go: () => setPanel(true) }] : [])] });
  }
  useEffect(() => {
    if (restored) say({ text: welcome(restored) });
    else if (!webToolHost(navigator.userAgent)) last().then((all) => { if (now() === job) offer(all); }).catch(() => {});
  }, []);

  async function openRecent({ id, name }: Recent) {
    if (!await hold(id)) { say({ text: `${called(name)} is open in another tab.` }); return; }
    const kept = await readRecent(id).catch(() => null);
    if (!kept) { void claim(now().id); say({ text: `${called(name)} is not here any more.` }); return; }
    lists.bring(id, kept.typed);
    copies.current.delete(id);
    known.current.add(id);
    marks.current.set(id, marksOf(kept.recent, kept.job));
    place(() => kept.job);
    if (kept.recent.withoutDrawings) say({ text: TOO_LARGE });
  }
  async function discard({ id }: Recent) {
    const kept = await readRecent(id).catch(() => null);
    await dropRecent([id]);
    if (kept) setDiscarded((all) => [...all, kept]);
    return kept;
  }
  async function bringBack(kept: Kept) {
    await writeRecent(kept.recent, kept.job, kept.typed);
    setDiscarded((all) => all.filter((k) => k !== kept));
  }
  /** All that the browser keeps without being asked, but for the projects that are open in a tab. */
  async function forgetLast() {
    const open = await openInTabs();
    await dropRecent((await listRecent()).map((r) => r.id).filter((id) => !open.has(id) && id !== idOf(now().id)));
    setDiscarded([]);
  }

  async function openSaved(name: string) {
    const project = await loadProject(name);
    if (!project) { say({ text: `“${name}” is not saved here any more.` }); return; }
    place((j) => openJob(j, project));
    mark(now().id, { saved: { name, savedAt: project.savedAt, job: now() } });
  }
  async function remove(name: string) {
    const project = await deleteProject(name);
    if (project) setDeleted((all) => [...all, project]);
    // A tab that was closed with it leaves the same behind, which no list shows.
    const open = await openInTabs();
    await dropRecent((await listRecent()).filter((r) => r.state === 'saved' && r.saved?.name === name && !open.has(r.id)).map((r) => r.id));
  }
  async function putBack(project: Project) {
    await saveProject(project, undefined, 'both');
    setDeleted((all) => all.filter((p) => p !== project));
  }

  // ---- New, Open and Save ----

  /** Another project in place of this one, from a file, or an empty one. */
  function open(project?: Project) {
    place((j) => openJob(j, project));
    mark(now().id, project ? { file: now() } : { begun: now() });
  }
  const openFile = async (file: File) => open(await readProjectFile(file));

  /** Saves the project in this browser. When another one has its name, the person says what becomes of that. */
  async function save(then?: 'replace' | 'both') {
    const asked = now();
    const name = asked.name.trim() || UNTITLED;
    const mine = marks.current.get(asked.id)?.saved;
    const done = await saveProject(projectOf({ ...asked, name }), mine?.name === name ? mine.savedAt : undefined, then)
      .catch((e) => { throw new Error(`This browser could not save the project (${messageOf(e)}). Use “Save as a file” to keep it.`); });
    if ('taken' in done) {
      say({ look: 'question', text: `“${name}” is the name of another saved project, from ${when(Date.parse(done.taken.savedAt))} with ${partsText(done.taken.parts)}.`,
        ways: [{ label: 'Replace it', go: guarded(() => save('replace')) }, { label: 'Keep both', go: guarded(() => save('both')) }] });
      return;
    }
    const { saved } = done;
    if (saved.name !== asked.name) change((j) => (j.id === asked.id ? { ...j, name: saved.name } : j));
    mark(asked.id, { saved: { name: saved.name, savedAt: saved.savedAt, job: { ...asked, name: saved.name } } });
    setSaves((n) => n + 1);
    say(then === 'both' ? { text: `Saved as “${saved.name}”.` } : drawingsFit(asked) ? null : { text: `Saved. ${TOO_LARGE}` });
  }
  async function saveFile() {
    const asked = now();
    download(`${fileStem(asked.name, 'nestbolt')}.zip`, await exportArchive(projectOf(asked), true), 'application/zip');
    mark(asked.id, { file: asked });
    setSaves((n) => n + 1);
    say(null);
  }

  return { state, saves, savedAt: marks.current.get(job.id)?.saved?.savedAt, begun: () => mark(now().id, { begun: now() }),
    open, openFile, save, saveFile, panel, show: setPanel, look, recent, saved, discarded, deleted,
    openRecent, discard, bringBack, forgetLast, openSaved, remove, putBack };
}
export type Projects = ReturnType<typeof useProjects>;
