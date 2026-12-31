import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import type { ArchiveReport } from './check-archive';
import { DrawingWarnings } from './cutting-dialog';
import { cuttingFiles } from './cutting-list';
import { drawingChecks } from './drawing-checks';
import { inFolder } from './dxf-folder';
import { checkArchive, type SheetProgress } from './engine';
import { designsFor, projectBoards, reviewOrder } from './order';
import { ShopDialog } from './order-dialog';
import type { Project } from './types';
import { ZipProgress } from './zip-progress';
import { NAME } from './language';

function Differences({ title, files }: { title: string; files: string[] }) {
  if (!files.length) return null;
  const list = (names: string[]) => <ul>{names.map(name => <li key={name} {...NAME}>{name}</li>)}</ul>;
  return <div class="zip-files">
    <strong>{title} ({files.length})</strong>
    {list(files.slice(0, 6))}
    {files.length > 6 ? <details><summary>Show {files.length - 6} more</summary>{list(files.slice(6))}</details> : null}
  </div>;
}

function Comparison({ report, folder }: { report: ArchiveReport; folder: boolean }) {
  const { matched, missing, changed, extra } = report;
  const kind = folder ? 'folder' : 'ZIP';
  const file = folder ? 'DXF' : 'file';
  if (!missing.length && !changed.length && !extra.length)
    return <div class="zip-match" role="status">
      <strong>{matched === 1 ? `The ${file} matches` : `All ${matched} ${file}s match`} the current export.</strong>
      <p>Check the outlines and machine settings in your cutting software before cutting.</p>
    </div>;
  return <div class="zip-differences" role="alert">
    <strong>This {kind} differs from the current export.</strong>
    <p>Check the revision, sheet settings and sheets already cut. Download the sheets again if the open job is correct.</p>
    <div class="zip-groups">
      <Differences title={`Missing from this ${kind}`} files={missing} />
      <Differences title="Different contents" files={changed} />
      <Differences title={`Extra in this ${kind}`} files={extra} />
    </div>
  </div>;
}

/** A check belongs to this open dialog and its snapshot of the job. Closing
 * it also stops the worker so a result can't follow the operator into an edit. */
export function CheckDialog({ job, allowPartial, onClose }: { job: Project; allowPartial: boolean; onClose: () => void }) {
  const input = useRef<HTMLInputElement>(null);
  const directory = useRef<HTMLInputElement>(null);
  const current = useRef<AbortController>();
  const [picked, setPicked] = useState<{ name: string; folder: boolean }>();
  const [report, setReport] = useState<ArchiveReport>();
  const [step, setStep] = useState<SheetProgress>();
  const [error, setError] = useState('');
  const pending = !!picked && !report && !error;
  const { planned, cut, unplaced } = useMemo(() => reviewOrder(designsFor(projectBoards(job)), job.order), [job]);
  const sheets = useMemo(() => cuttingFiles(job).flatMap(b => b.sheets), [job]);
  const canPick = 'webkitdirectory' in HTMLInputElement.prototype && sheets.length > 0
    && sheets.every(s => s.files.some(f => f.format === 'dxf'));
  const checks = useMemo(() => drawingChecks(job), [job]);
  useLayoutEffect(() => () => current.current?.abort(), []);

  function clear() {
    current.current?.abort();
    setPicked(undefined);
    setReport(undefined);
    setStep(undefined);
    setError('');
  }

  async function compare(files: File[], folder = false) {
    clear();
    if (!files.length) { setError(folder ? 'This folder is empty.' : 'Choose one sheets ZIP.'); return; }
    const batch = folder ? inFolder(files) : undefined;
    setPicked({ name: batch?.folder ?? files[0].name, folder });
    if (batch && !batch.drawings.length) {
      setError('No DXFs directly in this folder. For an extracted ZIP, choose the sheets folder.');
      return;
    }
    if (!folder && (files.length !== 1 || /\.dxf$/i.test(files[0].name))) {
      setError(canPick ? 'Drop one sheets ZIP or use Choose DXF folder.' : 'Choose one sheets ZIP at a time.');
      return;
    }
    const controller = current.current = new AbortController();
    try {
      const result = await checkArchive(job, batch ? batch.drawings : files[0], allowPartial,
        { signal: controller.signal, progress: setStep });
      if (!controller.signal.aborted) setReport(result);
    } catch (e) {
      if (!controller.signal.aborted) setError(e instanceof Error ? e.message : String(e));
    }
  }

  return <ShopDialog title="Check sheet files" onClose={onClose}>
    <div class="shop-body zip-check" onDragOver={e => e.preventDefault()}
      onDrop={e => { e.preventDefault(); e.stopPropagation(); void compare([...e.dataTransfer?.files ?? []]); }}>
      <div>
        <strong {...NAME}>{job.name}</strong>
        <p>{planned} {planned === 1 ? 'piece' : 'pieces'} on {sheets.length} new {sheets.length === 1 ? 'sheet' : 'sheets'} · {cut} already cut</p>
        {unplaced ? <p class="cut-alert">Partial job. {unplaced} unplaced.</p> : null}
      </div>
      <p>Compare a copy on this computer or a USB drive with a fresh export. The check runs offline and leaves both copies unchanged.</p>
      <div class="zip-pick">
        <input hidden type="file" ref={input} accept=".zip,application/zip" aria-label="Sheets ZIP"
          onClick={e => { clear(); e.currentTarget.value = ''; }} onChange={e => void compare([...e.currentTarget.files ?? []])} />
        <button type="button" onClick={() => input.current?.click()}>Choose sheets ZIP</button>
        {canPick ? <>
          <input hidden multiple type="file" ref={directory} aria-label="DXF folder"
            onClick={e => { clear(); e.currentTarget.value = ''; }} onChange={e => void compare([...e.currentTarget.files ?? []], true)} />
          <button type="button" onClick={() => {
            directory.current!.webkitdirectory = true;
            directory.current!.click();
          }}>Choose DXF folder</button>
        </> : null}
        {picked ? <bdi {...NAME}>{picked.name}</bdi> : <span>or drop the original ZIP here</span>}
        {canPick && (!picked || picked.folder) ? <small>The folder check covers only DXFs in the selected folder. It skips other files and subfolders.</small> : null}
      </div>
      {pending ? <ZipProgress step={step} checking /> : null}
      {error ? <p class="error" role="alert">{picked ? `Could not check this ${picked.folder ? 'folder' : 'ZIP'}. ` : ''}{error}</p> : null}
      {report ? <Comparison report={report} folder={!!picked?.folder} /> : null}
      <DrawingWarnings checks={checks} />
    </div>
    <div class="shop-actions">
      <small>Check again after editing or marking a sheet cut.</small>
      <button type="button" onClick={onClose}>{pending ? 'Cancel check' : 'Done'}</button>
    </div>
  </ShopDialog>;
}
