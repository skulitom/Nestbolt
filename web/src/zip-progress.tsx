import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { exportArchive, type SheetProgress } from './engine';
import { ShopDialog } from './order-dialog';
import type { Project } from './types';
import { NAME } from './language';

export function ZipProgress({ step, checking }: { step?: SheetProgress; checking?: boolean }) {
  const label = checking ? 'Checking files' : 'Preparing files';
  return <div class="zip-progress" role="status">
    {step ? `${step.done} of ${step.total} ${step.total === 1 ? 'sheet' : 'sheets'} ${checking ? 'checked' : 'prepared'}` : `${label}…`}
    <progress aria-label={label} max={step?.total} value={step?.done} />
  </div>;
}

export interface ZipDownload { name: string; job: Project; includeProject: boolean; allowPartial: boolean }

/** Keep the job and its filename together until the browser receives the ZIP.
 * The modal blocks further edits, including marking a sheet cut mid-export. */
export function DownloadDialog({ file, onReady, onClose }: {
  file: ZipDownload; onReady: (data: Blob) => void; onClose: () => void;
}) {
  const current = useRef<AbortController>();
  const [step, setStep] = useState<SheetProgress>();
  const [failure, setFailure] = useState<string>();
  useLayoutEffect(() => {
    const controller = current.current = new AbortController();
    const { signal } = controller;
    async function write() {
      try {
        const data = await exportArchive(file.job, file.includeProject, file.allowPartial, { signal, progress: setStep });
        if (signal.aborted) return;
        onReady(data);
        onClose();
      } catch (error) {
        if (!signal.aborted) setFailure((error instanceof Error ? error.message : String(error)) || 'Could not create the ZIP.');
      }
    }
    void write();
    return () => controller.abort();
  }, [file]);
  const cancel = () => { current.current?.abort(); onClose(); };
  const title = file.includeProject ? 'Preparing project ZIP' : 'Preparing sheets ZIP';
  return <ShopDialog title={failure ? 'ZIP download failed' : title} onClose={cancel}>
    <div class="shop-body zip-download">
      <strong {...NAME}>{file.name}</strong>
      {failure ? <p class="error" role="alert">{failure}</p> : <ZipProgress step={step} />}
    </div>
    <div class="shop-actions">
      <small>{failure ? 'Your job is still open.' : 'Cancelling keeps the job open.'}</small>
      <button type="button" onClick={cancel}>{failure ? 'Back to job' : 'Cancel download'}</button>
    </div>
  </ShopDialog>;
}
