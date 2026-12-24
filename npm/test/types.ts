import {
  init, importFiles, jobSheet, nest, NestboltError, partLabels, partNames, partsCsv,
  type AnchorMove, type NestRequest, type PartLabels, type Progress,
} from 'nestbolt-wasm';

await init();
const library = importFiles([{ name: 'part.svg', text: '<svg><rect width="10" height="20"/></svg>' }]);
const request: NestRequest = { sheets: [{ width_mm: 200, height_mm: 150 }] };
const anchored: NestRequest = { ...request, placement_anchor: 'bottom-right' };
const onePart: NestRequest = { ...request, parts: [{ id: library.parts[0].id }] };
function onProgress({ elapsedSeconds, material, layout }: Progress) {
  console.log(elapsedSeconds, material, layout?.placements.length);
}
try {
  const result = nest(library, onePart, { seconds: 1, seed: 1, repeatable: true, liveIntervalSeconds: 0.1, onProgress });
  console.log(result.elapsed_seconds.toFixed(2), result.validation.valid);
  const moves: AnchorMove[] | undefined = result.placement_anchor;
  console.log(moves?.[0]?.dx_mm, result.validation.violations[0]?.placements?.[0]);
  console.log(library.parts[0].artwork?.contour_colors[0], library.parts[0].artwork?.elements?.[0]?.transform[4]);
  const around: NestRequest = { ...onePart, keep: result.layout };
  console.log(nest(library, around, { seconds: 1 }).layout.placements.length);
  const labelled: NestRequest = { ...onePart, labels: { text: 'name', height_mm: 4 } };
  const labels: PartLabels | null = partLabels(library, labelled);
  console.log(partNames(library, labelled)[0]?.name.length, labels?.labels[0]?.mirrored_path.length);
  console.log(jobSheet(library, labelled, result.layout, { unit: 'in', files: { 'sheet-0': ['a.svg'] } }).length);
  console.log(partsCsv(library, labelled, result.layout, { decimalComma: true }).length);
  const some = nest(library, { ...onePart, allow_missing: true }, { seconds: 1 });
  console.log(some.missing?.parts[0]?.missing, some.missing?.area?.sheets_needed, some.left_out?.[0]?.id, some.cut_short);
} catch (error) {
  if (!(error instanceof NestboltError)) throw error;
  console.error(error.code, error.field, error.cause, error.result?.missing?.message);
}

// @ts-expect-error The seed is an integer.
nest(library, request, { seconds: 1, seed: '1' });
// @ts-expect-error A repeatable flag must be a boolean.
nest(library, request, { seconds: 1, repeatable: 'true' });
// @ts-expect-error A request must be a document.
nest(library, 17, { seconds: 1 });
// @ts-expect-error A blocking search requires an explicit budget.
nest(library, request, {});
// @ts-expect-error Kept placements are a layout, not a list of part ids.
nest(library, { ...request, keep: ['part-1'] }, { seconds: 1 });
// @ts-expect-error A label is the number or the name.
nest(library, { ...request, labels: { text: 'id' } }, { seconds: 1 });
// @ts-expect-error The anchor is one of the named corners.
nest(library, { ...anchored, placement_anchor: 'top-left' }, { seconds: 1 });
