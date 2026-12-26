// Stands in for the engine's own module in the workers of the one-file app. That module loads the .wasm file beside
// its script, and a file on disk has none: main.tsx puts the engine in front of each worker's code, as a data: address.
import init from '../src/pkg/nestbolt_wasm.js';

export * from '../src/pkg/nestbolt_wasm.js';
export default () => init({ module_or_path: (self as unknown as { nestboltEngine: string }).nestboltEngine });
