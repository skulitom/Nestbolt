import { fillCountLine, searchNote } from './fill-count';
import type { NestResult } from './types';
import type { Editing } from './use-editing';

/** How good the layout is, in a few numbers, and what the search has to say about it. */
export function ResultHeadline({ editing, result }: { editing: Editing; result: NestResult }) {
  const { pending, checking } = editing;
  const metrics = result.validation.metrics;
  // Not while an edited layout is being checked: the line speaks for a checked layout only.
  const fillLine = !pending ? fillCountLine({ algorithm: result.algorithm, valid: result.validation.valid,
    placed: result.layout.placements.length, requested: metrics?.requested_parts ?? Infinity,
    sheets: metrics?.sheets_used ?? result.layout.sheets.length }) : null;
  const note = result.unsupported && searchNote(result.unsupported, result.algorithm);
  return (
    <>
      <dl class="summary">
        <div><dt>Sheets</dt><dd>{metrics ? metrics.sheets_used : result.layout.sheets.length}</dd></div>
        <div title="Material used, in whole sheets: 1.25 is one sheet and a quarter of another"><dt>Material</dt><dd>{metrics ? metrics.normalized_material.toFixed(3) : '–'}</dd></div>
        <div><dt>Utilisation</dt><dd>{metrics ? `${(metrics.utilization * 100).toFixed(1)}%` : '–'}</dd></div>
        <div><dt>Placed</dt><dd>{metrics ? `${metrics.placed_parts}/${metrics.requested_parts}` : result.layout.placements.length}</dd></div>
        <div><dt>Check</dt><dd>{checking ? 'checking…' : pending ? 'not checked' : result.validation.valid ? 'valid' : 'invalid'}</dd></div>
        {result.parts_in_holes ? <div><dt>In holes</dt><dd>{result.parts_in_holes}</dd></div> : null}
      </dl>
      {fillLine ? <p class="fill-count-result" role="status">{fillLine}</p> : null}
      {note ? <p class="hint search-note" role="note">{note}</p> : null}
    </>
  );
}
