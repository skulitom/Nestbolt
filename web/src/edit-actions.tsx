import { keysOn, placementKey } from './edit';
import { sheetNumber } from './sheets';
import type { NestResult } from './types';
import type { AppState } from './use-app';
import type { Editing } from './use-editing';

/** The buttons for changing the layout by hand, and how it stands. */
export function EditActions({ app, editing, result, showHelp, setShowHelp }: { app: AppState; editing: Editing; result: NestResult;
  showHelp: boolean; setShowHelp: (show: boolean) => void }) {
  const { job, set, label } = app;
  const { locked, cut } = job;
  const { selected, pending, checking, placed, wanted, turn, flip, isCut, toggleLock, moveToSheet, issues } = editing;
  const chosen = placed(selected);
  return (
    <div class="edit-actions" role="group" aria-label="Edit layout">
      <button type="button" disabled={locked.size === result.layout.placements.length} onClick={() => set({ locked: new Set(result.layout.placements.map(placementKey)) })}>Lock all</button>
      <button type="button" disabled={locked.size === keysOn(result.layout, cut).length} onClick={() => set({ locked: new Set(keysOn(result.layout, cut)) })}>Unlock all</button>
      {chosen && selected ? <>
        <span class="selected-name">{label(chosen.part_id)} #{chosen.copy_index + 1}</span>
        <button type="button" aria-pressed={locked.has(selected)} disabled={isCut(selected)} onClick={() => toggleLock(selected)}>{locked.has(selected) ? 'Unlock' : 'Lock'}</button>
        <button type="button" disabled={locked.has(selected)} onClick={() => turn(selected, 1)}>Rotate left</button>
        <button type="button" disabled={locked.has(selected)} onClick={() => turn(selected, -1)}>Rotate right</button>
        {wanted(chosen.part_id)?.allow_mirror ? <button type="button" disabled={locked.has(selected)} onClick={() => flip(selected)}>Mirror</button> : null}
        {result.layout.sheets.length > 1 ? <label>Sheet <select aria-label="Sheet of the selected piece" disabled={locked.has(selected)} value={chosen.sheet_id}
          onChange={(e) => moveToSheet(selected, (e.target as HTMLSelectElement).value)}>
          {result.layout.sheets.map((s) => <option key={s.id} value={s.id} disabled={cut.has(s.id)}>{sheetNumber(result.layout, s.id)}{cut.has(s.id) ? ' (already cut)' : ''}</option>)}
        </select></label> : null}
      </> : null}
      <button type="button" aria-expanded={showHelp} aria-controls="edit-help" onClick={() => setShowHelp(!showHelp)}>Help</button>
      <span class={`edit-status${!checking && !result.validation.valid ? ' invalid' : ''}`} role="status">
        {checking ? 'Checking the edited layout…'
          : pending ? 'This layout could not be checked, so it cannot be downloaded. Move a piece to check it again, or press Undo.'
          : !result.validation.valid ? `This layout has ${issues.length} problem${issues.length === 1 ? '' : 's'}. Move the marked pieces or press Undo; downloads wait for a valid layout.`
          : job.edited ? 'Edited layout: valid.'
          : locked.size ? `${locked.size} of ${result.layout.placements.length} pieces locked.` : ''}
      </span>
    </div>
  );
}

/** What has to be known while the layout is changed: the help, what is wrong with it, and what became of the last change. */
export function EditNotes({ app, editing, result, showHelp }: { app: AppState; editing: Editing; result: NestResult; showHelp: boolean }) {
  const { editNote } = app;
  const { checking, issues } = editing;
  if (!(showHelp || editNote || (!checking && !result.validation.valid))) return null;
  return (
    <div class="edit-bar">
      {showHelp ? <p class="hint" id="edit-help">Click a piece to select it, then drag it or use the arrow keys to move it, R to rotate and L to lock. A finger has to tap a piece before it can drag it. Double-click a sheet, or turn the wheel with Ctrl, to see it larger there. Locked pieces stay where they are when you press Nest again. To add parts to this layout, lock all, add them on the left and press Nest. If a sheet is already cut, tick <strong>Already cut</strong> under it: nothing is added to it, and the ZIP leaves it out. Undo takes back any change to the job, not only to this layout, and Redo puts it back.</p> : null}
      {!checking && !result.validation.valid ? <ul class="violations">
        {issues.slice(0, 5).map((text) => <li key={text}>{text}</li>)}
        {issues.length > 5 ? <li>and {issues.length - 5} more</li> : null}
      </ul> : null}
      {editNote ? <p class="hint" role="status">{editNote}</p> : null}
    </div>
  );
}
