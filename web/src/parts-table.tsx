import { useState } from 'preact/hooks';
import { mirroredId } from './engine';
import { fitsNoSheet } from './fit';
import { NumberInput, selectNumber } from './number-input';
import { PartThumb } from './preview';
import { QuantityBox } from './quantity-box';
import { GrainNote, RotationChoice } from './rotation-choice';
import { partGeometry } from './types';
import type { Library, LibraryPart, NestRequest, RequestPart } from './types';
import { areaText } from './units';
import type { Unit } from './units';

/** Taken over when the typing is done: on the way to 12 sets nobody wants 1. */
function Sets({ sets, most, onSets }: { sets: number; most: number; onSets: (sets: number) => void }) {
  const [typed, setTyped] = useState<string | null>(null);
  const take = () => {
    const next = Math.min(most, Math.max(1, Math.round(Number(typed)) || 1));
    if (typed !== null && next !== sets) onSets(next);
    setTyped(null);
  };
  return <p class="sets"><label>Sets <input type="number" min={1} max={most} value={typed ?? sets} onFocus={selectNumber}
    onInput={(e) => setTyped(e.currentTarget.value)} onChange={take} onBlur={take} /></label>
    <small class="hint">{sets > 1 ? `The quantities are for ${sets} sets.` : 'To make everything several times.'}</small></p>;
}

/** The list of parts to cut: how many of each, and how each may be turned. */
export function PartsTable(props: {
  request: NestRequest; library: Library | null; unit: Unit; busy: string | null;
  colors: Map<string, string>; tooLarge: string;
  part: (id: string) => LibraryPart | undefined;
  label: (id: string) => string;
  sizeText: (part: LibraryPart) => string;
  update: (change: Partial<NestRequest>) => void;
  updatePart: (i: number, change: Partial<RequestPart>) => void;
  addMirrored: (id: string) => void;
  sets: number; mostSets: number; onSets: (sets: number) => void;
}) {
  const { request, library, unit, busy, colors, tooLarge, part, label, sizeText, update, updatePart, addMirrored, sets, mostSets, onSets } = props;
  return (
    <>
      {request.parts.length ? <Sets sets={sets} most={mostSets} onSets={onSets} /> : null}
      {request.parts.length ? <table class="parts">
        <thead><tr><th></th><th>Part</th><th>Qty</th><th>Rotation</th><th title="Lets the nest turn a part over. Only for parts whose two faces are alike; for a right side to a left one, use ⇋.">Mirror</th>{request.mode === 'fill_priority' ? <th>Priority</th> : null}<th></th></tr></thead>
        <tbody>
          {request.parts.map((p, i) => {
            const lp = part(p.id);
            return (
              <tr key={p.id}>
                <td>{lp ? <PartThumb polygons={partGeometry(lp)} color={colors.get(p.id) ?? '#888'} part={lp} /> : null}</td>
                <td title={lp?.source}>{label(p.id)}<small>{lp ? `${sizeText(lp)} · ${areaText(lp.area_mm2, unit)}` : ''}</small>
                  {lp && fitsNoSheet(lp, p, request.sheets) ? <small class="too-large">{tooLarge}</small> : null}</td>
                <td><QuantityBox p={p} onQuantity={(quantity) => updatePart(i, { quantity })} /></td>
                <td><RotationChoice p={p} onRotations={(rotations) => updatePart(i, { rotations })} /></td>
                <td><input type="checkbox" checked={p.allow_mirror} aria-label={`Allow mirroring ${p.id}`}
                  onChange={(e) => updatePart(i, { allow_mirror: (e.target as HTMLInputElement).checked })} /></td>
                {request.mode === 'fill_priority' ? <td><NumberInput min={0} value={p.priority} aria-label={`Priority of ${p.id}`}
                  toValue={(t) => Number(t)} onValue={(v) => updatePart(i, { priority: v })} /></td> : null}
                <td class="row-actions">
                  {lp && !library?.lightburn && !p.id.endsWith('-mirrored') && !request.parts.some((q) => q.id === mirroredId(p.id))
                    ? <button class="icon" disabled={!!busy} aria-label={`Add the mirror image of ${p.id}`}
                        title="Add its mirror image as another part, such as the right side to a left one" onClick={() => addMirrored(p.id)}>⇋</button> : null}
                  <button class="icon" aria-label={`Remove ${p.id}`} onClick={() => update({ parts: request.parts.filter((_, j) => j !== i) })}>×</button></td>
              </tr>
            );
          })}
        </tbody>
      </table> : null}
      <GrainNote parts={request.parts} />
    </>
  );
}
