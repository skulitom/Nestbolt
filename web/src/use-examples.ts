import { useEffect, useState } from 'preact/hooks';
import { importFiles } from './engine';
import { blankSheet, emptyRequest, noLayout, openJob, sameWork } from './job';
import type { Example, LibraryPart, RequestSheet } from './types';
import { messageOf } from './use-app';
import type { AppState } from './use-app';
import type { Editing } from './use-editing';
import { meetParts } from './use-names';
import type { Search } from './use-search';

/** The examples that an empty job offers. `begun` is told that the job on screen is an example as it comes. */
export function useExamples(app: AppState, { setSelected }: Editing, { run }: Search, begun: () => void) {
  const { now, change, stay, setBusy, setError } = app;
  const [examples, setExamples] = useState<Example[]>([]);
  /** The sheet of an example that is still loading, so that the skeleton already has its shape. */
  const [coming, setComing] = useState<RequestSheet | null>(null);
  useEffect(() => {
    fetch('./examples/examples.json').then((r) => r.json()).then(setExamples).catch(() => setExamples([]));
  }, []);

  /** A bundled example drawing (web/public/examples, see its LICENSES.txt), nested at once. Both are one step. */
  async function tryExample(example: Example) {
    const [w, h] = example.sheet;
    const sheet = blankSheet(w, h);
    sheet.margins_mm = { left: example.margin, right: example.margin, bottom: example.margin, top: example.margin };
    const here = stay();
    const by = {};
    setError(null); setComing(sheet);
    setBusy('Importing…');
    try {
      const text = await (await fetch(`./examples/${example.file}`)).text();
      const lib = await importFiles([{ name: example.file, text }]);
      await meetParts(lib);
      const element = (p: LibraryPart) => p.source.split('#')[1]?.split(':')[0] ?? '';
      if (!here()) return;
      setSelected(null);
      change((j) => ({ ...openJob(j), name: `Example: ${example.title}`, library: lib, seconds: example.seconds, origins: { [sheet.id!]: { start: 'example' } },
        request: { ...emptyRequest(sheet), spacing_mm: example.spacing, edge_spacing_mm: example.edge,
          parts: lib.parts.map((p) => ({ id: p.id, quantity: example.quantities[element(p)] ?? example.default_quantity ?? 1,
            rotations: example.overrides?.[element(p)] ?? example.rotations, allow_mirror: false, priority: 1 })) } }), by);
      begun();
      const plain = now();
      await run(by);
      // The layout belongs to the example, but not what somebody changed while it was made.
      if (sameWork({ ...now(), ...noLayout }, plain)) begun();
    } catch (e) {
      if (here()) setError(messageOf(e));
    } finally {
      setComing(null);
      setBusy(null);
    }
  }

  return { examples, coming, tryExample };
}
export type Examples = ReturnType<typeof useExamples>;
