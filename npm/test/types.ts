import { init, importFiles, nest, NestboltError, type NestRequest, type Progress } from 'nestbolt-wasm';

await init();
const library = importFiles([{ name: 'part.svg', text: '<svg><rect width="10" height="20"/></svg>' }]);
const request: NestRequest = { sheets: [{ width_mm: 200, height_mm: 150 }] };
const onePart: NestRequest = { ...request, parts: [{ id: library.parts[0].id }] };
function onProgress({ elapsedSeconds, material, layout }: Progress) {
  console.log(elapsedSeconds, material, layout?.placements.length);
}
try {
  const result = nest(library, onePart, { seconds: 1, seed: 1, repeatable: true, liveIntervalSeconds: 0.1, onProgress });
  console.log(result.elapsed_seconds.toFixed(2), result.validation.valid);
} catch (error) {
  if (!(error instanceof NestboltError)) throw error;
  console.error(error.code, error.field, error.cause);
}

// @ts-expect-error The seed is an integer.
nest(library, request, { seconds: 1, seed: '1' });
// @ts-expect-error A repeatable flag must be a boolean.
nest(library, request, { seconds: 1, repeatable: 'true' });
// @ts-expect-error A request must be a document.
nest(library, 17, { seconds: 1 });
// @ts-expect-error A blocking search requires an explicit budget.
nest(library, request, {});
