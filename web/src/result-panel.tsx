import { useState } from 'preact/hooks';
import { KeptParts, LiveLayout, Pending, ReadyParts } from './before-result';
import { CuttingReports } from './cutting-reports';
import { DownloadRow } from './download-row';
import { EditActions, EditNotes } from './edit-actions';
import { showsOutline } from './export-names';
import { layoutFiles } from './layout-files';
import { QuotePanel, useQuote } from './quote-panel';
import { ResultHeadline } from './result-headline';
import { ResultSheets } from './result-sheets';
import { SheetRest } from './sheet-leftover';
import type { RequestSheet } from './types';
import { CutOffRoll, UnusedSheets } from './unused-sheets';
import type { AppState } from './use-app';
import type { Editing } from './use-editing';
import type { Search } from './use-search';
import type { Shelf } from './use-shelf';

/** The right side of the page: the parts before the first nest, the search while it runs, then the layout and its files. */
export function ResultPanel({ app, editing, search, shelf, coming }: { app: AppState; editing: Editing; search: Search; shelf: Shelf;
  /** The sheet of an example that is still loading. */
  coming: RequestSheet | null }) {
  const { job, unit, busy, guarded, result, kept } = app;
  const { library, request, cut, lightburnOutline } = job;
  const { sheetEdit, toggleCut } = editing;
  const { live, progress } = search;
  const [showHelp, setShowHelp] = useState(false);
  const quoting = useQuote(app);
  const { cutName, downloadOffcut } = layoutFiles(app);
  /** Exports wait for a layout that the validator has passed. */
  const blocked = !result?.validation.valid;
  return (
    <section class="results" aria-labelledby="results-title">
      <div class="results-head">
        <h2 id="results-title">Result</h2>
        {result && library ? <EditActions app={app} editing={editing} result={result} showHelp={showHelp} setShowHelp={setShowHelp} /> : null}
      </div>
      {busy && !(busy === 'Nesting…' && live) ? (
        <Pending sheet={coming ?? request.sheets[0]} label={busy !== 'Nesting…'
          ? (busy === 'Importing…' ? 'Reading the drawing…' : busy)
          : progress.elapsed < 1 ? 'Starting the search…' : `Finding a first layout… ${progress.elapsed.toFixed(0)} s`} />
      ) : null}
      {busy === 'Nesting…' && live && library ? <LiveLayout app={app} live={live} library={library} /> : null}
      {!result && !busy && !kept ? (library && request.parts.length ? <ReadyParts app={app} />
        : <p class="hint">Drop SVG, DXF or LightBurn files anywhere on this page, choose your sheet size and press Nest.</p>) : null}
      {!result && !busy && kept && library ? <KeptParts app={app} kept={kept} library={library} shelf={shelf} /> : null}
      {result && library ? (
        <>
          <ResultHeadline editing={editing} result={result} />
          <CutOffRoll app={app} result={result} />
          <UnusedSheets app={app} search={search} result={result} />
          <CuttingReports app={app} result={result} />
          <div class="result-bar">
            <DownloadRow app={app} blocked={blocked} />
            <QuotePanel app={app} quoting={quoting} />
          </div>
          {(!library.lightburn || request.lead_in) && result.layout.sheets.some((s) => showsOutline(request, result.layout, s.id))
            ? <p class="hint">The SVG and DXF files hold the outline of the sheet too, on a layer called SHEET. Lay it over the real piece, and set that layer not to be cut.</p> : null}
          <EditNotes app={app} editing={editing} result={result} showHelp={showHelp} />
          <ResultSheets library={library} request={request} result={result} unit={unit} sheetEdit={sheetEdit} cut={cut} blocked={blocked}
            lightburnOutline={lightburnOutline} guarded={guarded} cutName={cutName} downloadOffcut={downloadOffcut} toggleCut={toggleCut}
            rest={(sheet) => <SheetRest app={app} shelf={shelf} sheet={sheet} />} />
        </>
      ) : null}
    </section>
  );
}
