import { download } from './download';
import { exportArchive } from './engine';
import { projectOf } from './job';
import { layoutFiles } from './layout-files';
import type { AppState } from './use-app';

/** The files of all sheets at once. */
export function DownloadRow({ app, blocked }: { app: AppState;
  /** Not while the layout is invalid, or not checked yet. */
  blocked: boolean }) {
  const { job, guarded } = app;
  const { cut } = job;
  const { named } = layoutFiles(app);
  return (
    <button disabled={blocked} onClick={guarded(async () => download(named('sheets.zip'), await exportArchive(projectOf(job), false), 'application/zip'))}>{cut.size ? 'Download sheets not cut yet (ZIP)' : 'Download all sheets (ZIP)'}</button>
  );
}
