import type { ComponentChildren } from 'preact';
import { nextRotation, placementKey } from './edit';
import { ZOOM_STEP } from './sheet-view';
import type { Layout, Placement, RequestPart } from './types';

interface Props {
  children?: ComponentChildren;
  chosen?: Placement;
  label: (id: string) => string;
  parts: RequestPart[];
  layout: Layout;
  cut: ReadonlySet<string>;
  locked: ReadonlySet<string>;
  zoomed: boolean;
  toggleZoom: () => void;
  zoomBy: (factor: number) => void;
  turn: (key: string, direction: 1 | -1) => void;
  flip: (key: string) => void;
  toggleLock: (key: string) => void;
  moveToSheet: (key: string, sheet: string) => void;
  canUndo: boolean;
  undo: () => void;
}

const angle = (radians: number) => `${(Math.round(radians * 1800 / Math.PI) % 3600 + 3600) % 3600 / 10}°`;

/** Keep room for the same controls before and after selection. If the preview shifts under
 * the pointer on pointerdown, the first part of a drag moves the part by that amount too. */
export function PartTools({ children, chosen, label, parts, layout, cut, locked, zoomed, toggleZoom, zoomBy, turn, flip, toggleLock, moveToSheet, canUndo, undo }: Props) {
  const key = chosen ? placementKey(chosen) : null;
  const spec = chosen && parts.find((p) => p.id === chosen.part_id);
  const done = !!chosen && cut.has(chosen.sheet_id);
  const held = key !== null && locked.has(key);
  const fixed = spec?.rotations.kind === 'list' ? spec.rotations.degrees.length < 2
    : spec?.rotations.kind === 'step' && spec.rotations.degrees >= 360;
  const rotate = (direction: 1 | -1) => {
    const enabled = chosen && spec && !held && !done && !fixed;
    const target = enabled ? angle(nextRotation(spec.rotations, chosen.transform.rotation_radians, direction)) : '';
    const shortcut = direction === 1 ? 'R' : 'Shift+R';
    return <button type="button" disabled={!enabled} onClick={() => key && turn(key, direction)}
      title={enabled ? `Turn to ${target} (${shortcut})` : undefined}>
      <span aria-hidden="true">{direction === 1 ? '↶' : '↷'}</span> {direction === 1 ? 'Rotate left' : 'Rotate right'}
    </button>;
  };
  const name = chosen ? label(chosen.part_id) : 'Select a part to move or rotate';
  const copy = chosen ? ` #${chosen.copy_index + 1}` : '';
  return <div class="part-tools" role="group" aria-label="Edit selected part">
    {children}
    <div class="part-name" aria-live="polite">
      <span class="selected-name" title={name + copy}><span>{name}</span>{copy}</span>
      {chosen ? <strong>{done ? 'Already cut · ' : held ? 'Locked · ' : fixed ? 'Fixed · ' : ''}{angle(chosen.transform.rotation_radians)}</strong> : null}
    </div>
    <div class="edit-actions">
      <div class="zoom-buttons">
        <button type="button" aria-label="Zoom out" title="Zoom out (−)" disabled={!zoomed} onClick={() => zoomBy(1 / ZOOM_STEP)}>−</button>
        <button type="button" class="part-zoom" disabled={!chosen && !zoomed} onClick={toggleZoom}
          title={zoomed ? 'Return to the whole sheet' : 'Enlarge the selected copy and its neighbours'}>
          {zoomed ? 'Fit sheet' : 'Zoom to part'}
        </button>
        <button type="button" aria-label="Zoom in" title="Zoom in (+)" onClick={() => zoomBy(ZOOM_STEP)}>+</button>
      </div>
      {rotate(1)}{rotate(-1)}
      <button class="part-lock" type="button" aria-pressed={held} disabled={!key || done} onClick={() => key && toggleLock(key)}>{held ? 'Unlock' : 'Lock'}</button>
      {parts.some((p) => p.allow_mirror) ? <button type="button" disabled={!spec?.allow_mirror || held || done} onClick={() => key && flip(key)}>Mirror</button> : null}
      {layout.sheets.length > 1 ? <label>Sheet <select aria-label="Sheet of the selected part" disabled={!key || held || done} value={chosen?.sheet_id ?? ''}
        onChange={(e) => key && moveToSheet(key, e.currentTarget.value)}>
        <option value="" disabled>–</option>
        {layout.sheets.map((s) => <option key={s.id} value={s.id} disabled={cut.has(s.id)}>{s.id}{cut.has(s.id) ? ' (cut)' : ''}</option>)}
      </select></label> : null}
      <button type="button" disabled={!canUndo} onClick={undo}>Undo</button>
    </div>
  </div>;
}
