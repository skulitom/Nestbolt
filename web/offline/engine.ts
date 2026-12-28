// Stands in for the engine module in the workers of the one-file app.
import init from '../src/pkg/nestbolt_wasm.js';

export * from '../src/pkg/nestbolt_wasm.js';

// main.tsx sends the validated engine first. Listen at module load because
// the archive worker only calls init if it has cutting files to generate.
const engine = new Promise<Uint8Array<ArrayBuffer>>(resolve => {
  self.addEventListener('message', (event: MessageEvent<Uint8Array<ArrayBuffer>>) => {
    event.stopImmediatePropagation();
    resolve(event.data);
  }, { once: true });
});
export default () => init({ module_or_path: engine });
