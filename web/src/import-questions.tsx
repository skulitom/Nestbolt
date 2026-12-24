import { cutLayers } from './boards';
import { guessedSize, isUnitMessage, sizeQuestions, unitChosen, withSvgOrDxfUnit } from './drawing-size';
import { EngineNote } from './engine-note';
import { describe, isCovered, isLeftLayer, leftLayers, unengraved } from './engraving';
import { split } from './job';
import { quantitiesInNames } from './parts-list';
import { withUnit } from './units';
import type { AppState } from './use-app';
import type { Drawings } from './use-drawings';

/** What only a person can say about the drawings: their size, what is engraved, how many to cut. Then what the import has to report. */
export function ImportQuestions({ app, drawings }: { app: AppState; drawings: Drawings }) {
  const { job, change, set, unit, busy, setError, inMm } = app;
  const { library, board, files: lastFiles, choices: importChoices } = job;
  const { setImportChoices, importDrawings } = drawings;
  const marks = library?.lightburn ? [] : (library?.imports ?? [])
    .flatMap(({ file, report }) => unengraved(file, report, importChoices[file]?.engraveLayers) ?? []);
  // More layers than this are hardly boards.
  const layers = board || cutLayers(library).length > 6 ? [] : cutLayers(library);
  const leftOut = library?.lightburn ? [] : (library?.imports ?? []).filter(({ file }) => lastFiles.some((f) => f.name === file))
    .flatMap(({ file, report }) => leftLayers(file, report, importChoices[file]) ?? []);
  // Asked only where the answer can be applied: the drawing itself is at hand.
  const sizes = library?.lightburn ? [] : (library?.imports ?? []).filter(({ file }) => lastFiles.some((f) => f.name === file))
    .flatMap(({ file, report }) => guessedSize(file, report, importChoices[file]) ?? []);
  const unitSettled = (library?.imports ?? []).map(({ file }) => file)
    .filter((file) => sizes.some((s) => s.file === file) || unitChosen(file, importChoices[file]));
  const importMessages = (library?.warnings ?? []).filter((w) => !isCovered(w, marks) && !isLeftLayer(w, leftOut) && !unitSettled.some((file) => isUnitMessage(w, file)));
  function settleUnit(files: string[], mm: number, apply: boolean) {
    const choices = { ...importChoices };
    for (const file of files) choices[file] = withSvgOrDxfUnit(file, choices[file], mm);
    if (apply) void importDrawings({ choices });
    else set({ choices });
  }
  /** Keep layers that are not cut, such as pockets and drilling, on their parts. */
  function keepLayers(file: string, names: string[]) {
    const choices = { ...importChoices, [file]: { ...importChoices[file],
      engraveLayers: [...new Set([...(importChoices[file]?.engraveLayers ?? []), ...names])] } };
    void importDrawings({ choices });
  }
  function engraveMarks() {
    const choices = { ...importChoices };
    for (const { file, texts, lines } of marks) {
      choices[file] = { ...choices[file], engraveLayers: [...new Set([...(choices[file]?.engraveLayers ?? []),
        ...(texts ? ['text'] : []), ...(lines ? ['open'] : [])])] };
    }
    void importDrawings({ choices });
  }
  const inNames = library?.lightburn ? [] : quantitiesInNames(job);
  return (
    <>
      {sizeQuestions(sizes).map(({ ask: s, files }) => <div key={s.file} class="guessed-size" role="group" aria-label={`Size of ${s.file}`}>
        <p>{files.length > 1 ? `${files.length} drawings do not say ${s.svg ? 'how big they are' : 'their units'}. ` : `${s.file} does not say ${s.svg ? 'how big it is' : 'its units'}. `}
          {s.svg && s.likely ? `${files.length > 1 ? 'They look' : 'It looks'} like ${files.length > 1 ? '' : 'an '}Adobe Illustrator drawing${files.length > 1 ? 's' : ''}, which most programs read too small. ` : ''}
          How long is the largest part{files.length > 1 ? ` in ${s.file}` : ''}?</p>
        <div class="choices">
          <button disabled={!!busy} onClick={() => settleUnit(files, s.unit, false)}>{withUnit(s.mm, unit, 1)}</button>
          <button disabled={!!busy} onClick={() => settleUnit(files, s.otherUnit, true)}>{withUnit(s.otherMm, unit, 1)}</button>
          <small class="hint">{s.svg ? `${withUnit(s.otherMm, unit, 1)} if it comes from Illustrator.` : `${withUnit(s.otherMm, unit, 1)} if it was drawn in inches.`}</small>
        </div>
      </div>)}
      {leftOut.map(({ file, layers }) => <div key={file} class="engrave" role="group" aria-label={`Other layers in ${file}`}>
        <p>{layers.length === 1 ? 'One layer' : `${layers.length} layers`} in {file} {layers.length === 1 ? 'is' : 'are'} not cut, and will be missing from the DXF files. Keep pockets, drilling and engraving:</p>
        <ul class="left-layers">{layers.slice(0, 8).map(({ name, count }) => <li key={name}>
          <button disabled={!!busy} onClick={() => keepLayers(file, [name])}>Keep {name}</button> <small class="hint">{count} {count === 1 ? 'shape' : 'shapes'}</small></li>)}</ul>
        {layers.length > 8 ? <p class="hint">And {layers.length - 8} more under Layers and colours, below.</p> : null}
        <small class="hint">A kept layer moves with its part and stays a layer of its own.</small>
      </div>)}
      {marks.length ? <div class="engrave" role="group" aria-label="Engraving">
        {marks.map((u) => <p key={u.file}>{describe(u)} in {u.file} {u.texts + u.lines === 1 ? 'is' : 'are'} not cut, and will be missing from the DXF files.</p>)}
        {marks.some((u) => lastFiles.some((f) => f.name === u.file))
          ? <><button disabled={!!busy} onClick={engraveMarks}>Engrave {marks.reduce((n, u) => n + u.texts + u.lines, 0) === 1 ? 'it' : 'them'}</button>
            <small class="hint"> on layers of their own. Text becomes plain single lines.</small></>
          : <small class="hint">To engrave them, open the drawing again.</small>}
      </div> : null}
      {!board && layers.length ? <div class="split" role="group" aria-label="Boards">
        <p>The parts are drawn on {layers.length} layers: {layers.map((l) => `${l.layer} (${l.parts})`).join(', ')}. Are they different boards, such as 18 mm and 6 mm?</p>
        <button type="button" disabled={!!busy} onClick={() => { setError(null); change(split); }}>Nest each layer on its own sheets</button>
        {leftOut.length || marks.length ? <small class="hint"> Keep pockets and engraving first.</small> : null}
      </div> : null}
      {inNames.length ? <div class="engrave" role="group" aria-label="Quantities in file names">
        <p>{inNames.length === 1 ? `The name of ${inNames[0].file} asks for ${inNames[0].quantity} pieces.`
          : `The names of ${inNames.length} files say how many to cut: ${inNames.slice(0, 6).map((n) => `${n.file} (${n.quantity})`).join(', ')}${inNames.length > 6 ? ' and more' : ''}.`}</p>
        <button type="button" disabled={!!busy} onClick={() => change((j) => {
          const of = new Map(quantitiesInNames(j).flatMap((n) => n.ids.map((id) => [id, n.quantity * j.sets] as const)));
          return { ...j, request: { ...j.request, parts: j.request.parts.map((p) => ({ ...p, quantity: of.get(p.id) ?? p.quantity })) } };
        })}>Cut that many</button>{' '}
        <button type="button" class="link" disabled={!!busy} onClick={() => setImportChoices((current) => ({ ...current,
          ...Object.fromEntries(inNames.map(({ file }) => [file, { ...current[file], ignoreQuantity: true }])) }))}>No, one of each</button>
      </div> : null}
      {importMessages.length ? <ul class="warnings">{importMessages.slice(0, 5).map((w) => <li>{w}</li>)}</ul> : null}
      {library?.warnings.some((w) => inMm(w)) ? <EngineNote /> : null}
      {importMessages.length > 5 ? <details><summary>Show all import messages ({importMessages.length})</summary>
        <ul class="warnings">{importMessages.map((w) => <li>{w}</li>)}</ul></details> : null}
    </>
  );
}
