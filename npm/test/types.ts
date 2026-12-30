import { init, importFiles, nest, exportSheets, NestboltError, type AnchorMove, type NestRequest, type Progress } from 'nestbolt-wasm';

await init();
const library = importFiles([{ name: 'part.svg', text: '<svg><rect width="10" height="20"/></svg>' }]);
const request: NestRequest = { sheets: [{ width_mm: 200, height_mm: 150 }] };
const anchored: NestRequest = { ...request, placement_anchor: 'bottom-right' };
const onePart: NestRequest = { ...request, parts: [{ id: library.parts[0].id }] };
function onProgress({ elapsedSeconds, material, layout }: Progress) {
  console.log(elapsedSeconds, material, layout?.placements.length);
}
try {
  const result = nest(library, onePart, { seconds: 1, seed: 1, repeatable: true, timeLimitSeconds: 30, liveIntervalSeconds: 0.1, onProgress });
  console.log(result.elapsed_seconds.toFixed(2), result.validation.valid);
  const sheetId = result.layout.sheets[0].id;
  const drawings: string[] = exportSheets(library, onePart, result.layout, [{ sheetId }, { sheetId, format: 'dxf' }]);
  console.log(drawings.length);
  // @ts-expect-error Each requested drawing needs a sheet id.
  exportSheets(library, onePart, result.layout, [{ format: 'svg' }]);
  // @ts-expect-error Unsupported drawing format.
  exportSheets(library, onePart, result.layout, [{ sheetId, format: 'pdf' }]);
  const moves: AnchorMove[] | undefined = result.placement_anchor;
  console.log(moves?.[0]?.dx_mm, result.validation.violations[0]?.placements?.[0]);
  console.log(library.parts[0].artwork?.contour_colors[0], library.parts[0].artwork?.elements?.[0]?.transform[4]);
  const around: NestRequest = { ...onePart, keep: result.layout };
  console.log(nest(library, around, { seconds: 1 }).layout.placements.length);
} catch (error) {
  if (!(error instanceof NestboltError)) throw error;
  console.error(error.code, error.field, error.cause);
}

// @ts-expect-error The seed is an integer.
nest(library, request, { seconds: 1, seed: '1' });
// @ts-expect-error A repeatable flag must be a boolean.
nest(library, request, { seconds: 1, repeatable: 'true' });
// @ts-expect-error The optional real-time limit is in seconds.
nest(library, request, { seconds: 1, repeatable: true, timeLimitSeconds: '30' });
// @ts-expect-error A request must be a document.
nest(library, 17, { seconds: 1 });
// @ts-expect-error A blocking search requires an explicit budget.
nest(library, request, {});
// @ts-expect-error Kept placements are a layout, not a list of part ids.
nest(library, { ...request, keep: ['part-1'] }, { seconds: 1 });
// @ts-expect-error The anchor is one of the named corners.
nest(library, { ...anchored, placement_anchor: 'top-left' }, { seconds: 1 });
