import { useEffect, useRef, useState } from 'preact/hooks';
import { download } from './download';
import { exportArchive, jobSheet } from './engine';
import { showsOutline } from './export-names';
import { filesInWords, labelsInWords } from './file-layers';
import { boardsOf, projectOf } from './job';
import { layoutFiles } from './layout-files';
import { LengthInput, LIMITS } from './length-input';
import { printPages } from './print';
import type { Labels, NestResult } from './types';
import type { AppState } from './use-app';
import { PRINT_KEYS } from './use-job';
import { LABEL_HEIGHT } from './use-labels';
import type { useLabels } from './use-labels';

/** What to take to the machine and to the workshop: the files of all sheets at once, the job sheet, and the label on each piece. */
export function DownloadRow({ app, result, labelling, blocked }: { app: AppState; result: NestResult; labelling: ReturnType<typeof useLabels>;
  /** Not while the layout is invalid, or not checked yet. */
  blocked: boolean }) {
  const { job, guarded, unit } = app;
  const { library, request, cut, board, name } = job;
  const { labels, wanted, setLabels } = labelling;
  const { named } = layoutFiles(app);
  const [printing, setPrinting] = useState(false);
  /** Every tab that has something to print, the one on screen among them. */
  const tabs = boardsOf(job).filter((b) => b.library && b.result?.validation.valid);
  const print = (which: typeof tabs) => guarded(async () => {
    setPrinting(true);
    try {
      const pages: string[] = [];
      for (const { label, library, request, result, cut } of which) {
        pages.push(await jobSheet({ name, board: label || undefined, library: library!, request, layout: result!.layout, cutSheets: [...cut] }, unit));
      }
      await printPages(pages);
    } finally {
      setPrinting(false);
    }
  });
  const printThis = print(tabs.filter((b) => b.label === (board?.label ?? '')));
  const latest = useRef<(() => void) | null>(null);
  latest.current = blocked || printing ? null : printThis;
  useEffect(() => {
    // The browser would print this page, with its boxes and buttons.
    const press = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== 'p' || !latest.current || document.querySelector('dialog[open]')) return;
      event.preventDefault();
      if (!event.repeat) latest.current();
    };
    document.addEventListener('keydown', press);
    return () => document.removeEventListener('keydown', press);
  }, []);
  const height = wanted?.height_mm ?? LABEL_HEIGHT.usual;
  return (
    <div class="download-row">
      <div class="downloads">
        <button class="primary" disabled={blocked} onClick={guarded(async () => download(named('sheets.zip'), await exportArchive(projectOf(job), false, unit), 'application/zip'))}>{cut.size ? 'Download sheets not cut yet (ZIP)' : 'Download all sheets (ZIP)'}</button>
        <button type="button" disabled={blocked || printing} title={`Every sheet with the number on each piece, and a table of all parts (${PRINT_KEYS})`} onClick={printThis}>Print job sheet</button>
        {tabs.length > 1 ? <button type="button" disabled={blocked || printing} onClick={print(tabs)}>
          Print {tabs.length <= job.boards.length ? `${tabs.length} of ${job.boards.length + 1}` : `all ${tabs.length}`} materials</button> : null}
        {library!.lightburn ? null : <span class="labelling">
          <label>Label on each piece <select value={wanted ? wanted.text ?? 'number' : 'none'}
            onChange={(e) => { const text = e.currentTarget.value; setLabels(text === 'none' ? undefined : { text: text as Labels['text'], height_mm: height }); }}>
            <option value="none">none</option><option value="number">number</option><option value="name">name</option></select></label>
          {wanted ? <label>up to <LengthInput limits={LIMITS.label} unit={unit} mm={height} aria-label="Height of the labels"
            onMm={(mm) => setLabels({ ...wanted, height_mm: mm })}
            // Half typed it may be anything.
            onChange={() => setLabels({ ...wanted, height_mm: Math.min(LABEL_HEIGHT.most, Math.max(LABEL_HEIGHT.least, height || LABEL_HEIGHT.usual)) })} /> {unit} high</label> : null}
        </span>}
      </div>
      <p class="hint files-hint">{filesInWords(library!, request, labels, result.layout.sheets.some((s) => showsOutline(request, result.layout, s.id)))}{labels ? ` ${labelsInWords(labels, result.layout.placements)}` : ''}</p>
    </div>
  );
}
