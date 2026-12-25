import { useEffect, useRef, useState } from 'preact/hooks';
import { mirroredId } from './engine';
import { fitsNoSheet } from './fit';
import { NumberInput, selectNumber } from './number-input';
import { PartNameBox } from './part-name';
import { pointing } from './pointing';
import { PartThumb } from './preview';
import { QuantityBox } from './quantity-box';
import { GrainNote, RotationChoice } from './rotation-choice';
import { partGeometry } from './types';
import type { Library, LibraryPart, NestRequest, PartName, RequestPart } from './types';
import { areaText } from './units';
import type { Unit } from './units';
import { useDrawn } from './use-drawn';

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

/** What a part is made from, for a pointer that rests on it. */
const origin = ({ source, area_mm2 }: LibraryPart, unit: Unit) => `${source.replace(/#[^#]*$/, '')} · ${areaText(area_mm2, unit)}. Click the name to change it.`;

/** The list of parts to cut: the number and the name of each, how many, and how it may be turned. */
export function PartsTable(props: {
  request: NestRequest; library: Library | null; unit: Unit; busy: string | null;
  colors: Map<string, string>; tooLarge: string;
  part: (id: string) => LibraryPart | undefined;
  names: ReadonlyMap<string, PartName>;
  /** The part of the piece that is chosen on a sheet. */
  chosen?: string;
  sizeText: (part: LibraryPart) => string;
  update: (change: Partial<NestRequest>) => void;
  updatePart: (i: number, change: Partial<RequestPart>) => void;
  addMirrored: (id: string) => void;
  sets: number; mostSets: number; onSets: (sets: number) => void;
}) {
  const { request, library, unit, busy, colors, tooLarge, part, names, chosen, sizeText, update, updatePart, sets, mostSets, onSets } = props;
  const row = useRef<HTMLTableRowElement>(null);
  const latest = useRef(props);
  latest.current = props;
  const drawn = useDrawn();
  // Only where the parts have a scroll bar of their own: on a phone the page would leave the sheet.
  useEffect(() => { if (chosen && matchMedia('(min-width: 861px)').matches) row.current?.scrollIntoView({ block: 'nearest' }); }, [chosen]);
  return (
    <>
      {request.parts.length ? <Sets sets={sets} most={mostSets} onSets={onSets} /> : null}
      {request.parts.length ? <table class="parts">
        <thead><tr><th></th><th></th><th>Part</th><th>Qty</th><th>Rotation</th><th title="Lets the nest turn a part over. Only for parts whose two faces are alike; for a right side to a left one, use ⇋.">Mirror</th>{request.mode === 'fill_priority' ? <th>Priority</th> : null}<th></th></tr></thead>
        <tbody {...pointing}>
          {request.parts.map((p, i) => {
            const lp = part(p.id);
            const { number, name: known } = names.get(p.id) ?? { number: i + 1, name: p.id };
            const name = known || `part ${number}`;
            const color = colors.get(p.id) ?? '#888';
            const mirrors = !!lp && !library?.lightburn && !p.id.endsWith('-mirrored') && !request.parts.some((q) => q.id === mirroredId(p.id));
            return drawn(p.id, [p, i, lp, number, name, color, mirrors, p.id === chosen, busy, unit, tooLarge, request.sheets, request.mode], () => (
              <tr key={p.id} data-part={p.id} ref={p.id === chosen ? row : undefined} aria-current={p.id === chosen ? 'true' : undefined}>
                <td class="number">{number}</td>
                <td class="picture">{lp ? <PartThumb polygons={partGeometry(lp)} color={color} part={lp} /> : null}</td>
                <td class="named" title={lp && origin(lp, unit)}><PartNameBox name={known} number={number} onName={(to) => updatePart(i, { name: to || undefined })} />
                  {lp ? <small>{sizeText(lp)}</small> : null}
                  {lp && fitsNoSheet(lp, p, request.sheets) ? <small class="too-large">{tooLarge}</small> : null}</td>
                <td class="quantity"><QuantityBox p={p} name={name} onQuantity={(quantity) => updatePart(i, { quantity })} /></td>
                <td class="turning"><RotationChoice p={p} name={name} onRotations={(rotations) => updatePart(i, { rotations })} /></td>
                <td class="mirroring"><label><input type="checkbox" checked={p.allow_mirror} aria-label={`Allow mirroring ${name}`}
                  onChange={(e) => updatePart(i, { allow_mirror: (e.target as HTMLInputElement).checked })} /> <span class="narrow">Mirror</span></label></td>
                {request.mode === 'fill_priority' ? <td class="priority"><label><span class="narrow">Priority</span> <NumberInput min={0} value={p.priority} aria-label={`Priority of ${name}`}
                  toValue={(t) => Number(t)} onValue={(v) => updatePart(i, { priority: v })} /></label></td> : null}
                <td class="row-actions">
                  {mirrors ? <button class="icon" disabled={!!busy} aria-label={`Add the mirror image of ${name}`}
                        title="Add its mirror image as another part, such as the right side to a left one" onClick={() => latest.current.addMirrored(p.id)}>⇋</button> : null}
                  <button class="icon" aria-label={`Remove ${name}`} onClick={() => update({ parts: latest.current.request.parts.filter((q) => q.id !== p.id) })}>×</button></td>
              </tr>
            ));
          })}
        </tbody>
      </table> : null}
      <GrainNote parts={request.parts} />
    </>
  );
}
