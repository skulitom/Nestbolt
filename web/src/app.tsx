import { useEffect, useMemo } from 'preact/hooks';
import { Header } from './header';
import { marksTakenBack, openJob } from './job';
import { ListDialog } from './list-dialog';
import { everyPart } from './parts-list';
import { PartsSection } from './parts-section';
import { ResultPanel } from './result-panel';
import { RunBar } from './run-bar';
import { SettingsSection } from './settings-section';
import { SheetsSection } from './sheets-section';
import type { Project } from './types';
import { useApp } from './use-app';
import { useDrawings } from './use-drawings';
import { useEditing } from './use-editing';
import { useExamples } from './use-examples';
import { useUndoKeys } from './use-job';
import { useLists } from './use-lists';
import { useSearch } from './use-search';

/**
 * The page. What its parts share is in `use-app.ts`; each `use-*.ts` beside it holds one kind of work (drawings, lists,
 * searching, editing), and each section of the page has a file of its own.
 */
export function App() {
  const app = useApp();
  const { job, now, change, busy, busyNow, setError, setEditNote, canUndo, canRedo, go, unit, label } = app;
  const lists = useLists({ job, now, change, unit,
    fail: (file, message) => change((j) => ({ ...j, failures: [...j.failures.filter((f) => f.file !== file), { file, message }] })) });
  /** What the rows of a list can name. */
  const known = useMemo(() => everyPart(job), [job.library, job.boards]);
  const editing = useEditing(app);
  const search = useSearch(app, editing);
  const examples = useExamples(app, editing, search);
  const drawings = useDrawings(app, lists);

  /** Undo, when `back`, or Redo. */
  function travel(back: boolean) {
    // A search or an import that is running is the step to come: it can be stopped, not undone.
    if (busyNow.current) return;
    const from = go(back);
    if (!from) return;
    editing.dropDraft();
    setError(null);
    setEditNote(marksTakenBack(from, now()));
    if (from.files !== now().files) drawings.forgetFiles();
  }
  useUndoKeys(travel);
  // After the last step its button is disabled. If it kept the focus, some browsers would send no keys to the page.
  useEffect(() => {
    const at = document.activeElement;
    if (at instanceof HTMLButtonElement && at.disabled) at.blur();
  }, [canUndo, canRedo]);

  /** Another job in place of this one: a saved project, or an empty one. A search for this one ends with it. */
  function open(project?: Project) {
    search.leave();
    setError(null); editing.setSelected(null); editing.dropDraft();
    change((j) => openJob(j, project));
  }

  return (
    <div class="app">
      <Header app={app} open={open} travel={travel} />
      <p class="privacy">Free, open-source nesting for laser, CNC and other sheet cutting. Everything runs in this browser; files are never uploaded.</p>
      <main>
        <aside>
          <PartsSection app={app} drawings={drawings} lists={lists} examples={examples} checking={editing.checking} />
          <SheetsSection app={app} />
          <SettingsSection app={app} />
          <RunBar app={app} search={search} drawings={drawings} />
        </aside>
        <ResultPanel app={app} editing={editing} search={search} coming={examples.coming} />
      </main>
      {lists.draft ? <ListDialog key={lists.draft.list.name} list={lists.draft.list} book={lists.draft.book} drawings={known} failures={job.failures} sets={job.sets} unit={unit} busy={!!busy}
        used={lists.used} label={label} onChange={lists.edit} onSheet={lists.readSheet} onFiles={drawings.onFiles} onUse={lists.use} onRemove={lists.remove} onClose={lists.close} /> : null}
      <footer>
        Built on <a href="https://github.com/JeroenGar/jagua-rs">jagua-rs</a> and <a href="https://github.com/JeroenGar/sparrow">sparrow</a> by Jeroen Gardeyn et al. MIT licensed;{' '}
        <a href="./THIRD_PARTY_NOTICES.txt">third-party notices</a>. <a href="./results/">Benchmark results</a> against Deepnest, SVGnest and Sparrow.
      </footer>
    </div>
  );
}
