import { download } from './download';
import { exportFilename, exportOffcut, extractOffcuts } from './engine';
import { boardStem } from './export-names';
import { sheetNumber } from './sheets';
import type { OffcutMode } from './types';
import { lengthText, withUnit } from './units';
import type { AppState } from './use-app';

/** The files of the layout on screen, and what they are called. */
export function layoutFiles(app: AppState) {
  const { job: { name, library, request, board }, result, unit } = app;
  /** A download's name, with the project's name in front once it has one. */
  const named = (file: string) => { const stem = boardStem(name, board?.label); return stem ? `${stem}-${file}` : file; };
  /** LightBurn's own names already start with its project file's. */
  const cutName = (sheet: string, format: 'svg' | 'dxf') => {
    const file = exportFilename(library!, result!.layout, sheet, format);
    return library!.lightburn ? file : named(file);
  };
  async function downloadOffcut(sheetId: string, mode: OffcutMode, format: 'svg' | 'dxf') {
    if (!library || !result) return;
    const report = await extractOffcuts(library, request, result.layout, sheetId, { mode });
    if (!report.remnants.length) {
      throw new Error(`No usable ${mode} offcut left on sheet ${sheetNumber(result.layout, sheetId)} (minimum ${lengthText(50, unit)}×${withUnit(50, unit)} area and ${withUnit(25, unit)} width/height).`);
    }
    const primary = report.remnants.reduce((a, b) => (b.area_mm2 > a.area_mm2 ? b : a));
    const text = await exportOffcut(primary, format);
    // The engine puts the sheet's own id in front.
    download(named(`${primary.id.replace(sheetId, `sheet-${sheetNumber(result.layout, sheetId)}`)}.${format}`), text, format === 'svg' ? 'image/svg+xml' : 'application/dxf');
  }
  return { named, cutName, downloadOffcut };
}
