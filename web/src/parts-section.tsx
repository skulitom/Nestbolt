import { BoardsBar } from './boards-bar';
import { DropBox } from './drop-box';
import { ImportOptions } from './import-options';
import { ImportQuestions } from './import-questions';
import { LightburnLayers } from './lightburn-layers';
import { mostSets, withSets } from './parts-list';
import { PartsTable } from './parts-table';
import type { AppState } from './use-app';
import type { Drawings } from './use-drawings';
import type { Editing } from './use-editing';
import type { Examples } from './use-examples';
import type { Lists } from './use-lists';

/** What is to be cut: the drawings and lists it comes from, and the table of the parts. */
export function PartsSection({ app, drawings, lists, examples, checking, selected, placed }: { app: AppState; drawings: Drawings; lists: Lists; examples: Examples } & Pick<Editing, 'checking' | 'selected' | 'placed'>) {
  const { job, change, update, updatePart, unit, busy, colors, tooLarge, part, names, partText } = app;
  const { library, request, sets } = job;
  return (
    <section aria-labelledby="parts-title">
      <h2 id="parts-title">Parts</h2>
      <DropBox app={app} drawings={drawings} lists={lists} examples={examples} />
      <BoardsBar app={app} checking={checking} />
      <LightburnLayers app={app} />
      <ImportQuestions app={app} drawings={drawings} />
      <PartsTable request={request} library={library} unit={unit} busy={busy} colors={colors} tooLarge={tooLarge} part={part} names={names} chosen={placed(selected)?.part_id} sizeText={partText}
        update={update} updatePart={updatePart} addMirrored={drawings.addMirrored} sets={sets} mostSets={mostSets(job)} onSets={(n) => change((j) => withSets(j, n))} />
      {busy === 'Importing…' && !request.parts.length
        ? <div class="parts-loading" aria-hidden="true">{[0, 1, 2].map((k) => <div key={k} class="skeleton line" />)}</div>
        : null}
      <ImportOptions app={app} drawings={drawings} />
    </section>
  );
}
