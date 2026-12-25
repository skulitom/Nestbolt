import { useEffect, useState } from 'preact/hooks';
import { partLabels } from './engine';
import type { Job } from './job';
import type { Labels, PartLabels } from './types';
import type { AppState } from './use-app';

/** How high a label may be, in mm, and how high it is unless someone says so: as the engine has it. */
export const LABEL_HEIGHT = { least: 1, most: 100, usual: 5 };

/** The same on every tab: a job is cut with one setting for its labels. */
const labelled = (job: Job, labels: Labels | undefined): Job => ({ ...job, request: { ...job.request, labels },
  boards: job.boards.map((b) => ({ ...b, request: { ...b.request, labels } })) });

/** What the cut files write on every piece. The engine adds it to the finished layout, so none is set aside for it. */
export function useLabels({ job: { library, request }, names, change }: AppState) {
  const wanted = request.labels;
  const [made, setMade] = useState<PartLabels | null>(null);
  useEffect(() => {
    if (!library || library.lightburn || !wanted) { setMade(null); return; }
    let gone = false;
    partLabels(library, request).then((labels) => { if (!gone) setMade(labels); }, () => { if (!gone) setMade(null); });
    return () => { gone = true; };
    // Of the request, the names of the parts and the setting are all that counts.
  }, [library, names, wanted?.text, wanted?.height_mm]);
  return { labels: made, wanted, setLabels: (labels: Labels | undefined) => change((job) => labelled(job, labels)) };
}
