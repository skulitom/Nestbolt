import { findEdge, isFaint } from './photo-edge';
import type { Hints, Pixels } from './photo-edge';
import type { Point } from './types';

/** The edge that was found, and those of its lines where nobody can say from the pixels that the edge runs there. */
export interface Found { outline: Point[]; spots: Point[][]; faint: (readonly [Point, Point])[] }

// Looking for the edge takes a second or more, in which the page goes on.
self.onmessage = ({ data: { picture, hints } }: MessageEvent<{ picture: Pixels; hints: Hints }>) => {
  const edge = findEdge(picture, hints);
  const found: Found | null = edge && { ...edge, faint: edge.outline.map((p, i) => [p, edge.outline[(i + 1) % edge.outline.length]] as const)
    .filter(([a, b]) => isFaint(picture, a, b)) };
  self.postMessage(found);
};
