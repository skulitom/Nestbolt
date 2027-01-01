import { askedCuts } from './skeleton-cuts';
import type { Library, NestRequest, OffcutLineOptions, SkeletonCutsOptions } from './types';

interface Segment { kind: 'line' | 'arc' | 'quad' | 'cubic'; radii?: [number, number] }
interface Contour { segments: Segment[] }

/** A spline or an elliptical arc, which some cutting software cannot read from a DXF. */
const free = (contour: Contour | undefined) => !!contour?.segments?.some((s) => s.kind === 'quad' || s.kind === 'cubic'
  || (s.kind === 'arc' && !!s.radii && Math.abs(s.radii[0] - s.radii[1]) > 1e-9 * Math.max(...s.radii)));

/** Whether the DXF files of the requested parts would have splines or ellipses, as drawn. */
export function hasFreeCurves(library: Library, request: NestRequest): boolean {
  const used = new Set(request.parts.map((p) => p.id));
  return library.parts.some((part) => (used.has(part.id)
    && [(part as unknown as { outer?: Contour }).outer, ...(part.holes as Contour[])].some(free))
    || (used.has(part.id) && !!part.artwork?.elements?.some((e) => e.layer && !e.lettering && / d="[^"]*[CcSsQqTtAa]/.test(e.svg))));
}

/** Whether the cutting files of a job can have lines of Nestbolt's own, an offcut line or skeleton cuts: a LightBurn file cannot. */
export const takesOffcutLine = (library: Library | null | undefined, request: NestRequest) => !library?.lightburn || !!request.lead_in;

/** The request as the cut files are written from it. */
export const forFiles = (library: Library | null, request: NestRequest,
  options: { dxfArcs?: boolean; dxfInches?: boolean; offcutLine?: OffcutLineOptions; skeletonCuts?: SkeletonCutsOptions }): NestRequest => ({
  ...request, ...(options.dxfArcs ? { dxf_arcs: true } : {}), ...(options.dxfInches ? { dxf_inches: true } : {}),
  ...(options.offcutLine && takesOffcutLine(library, request) ? { offcut_line: options.offcutLine } : {}),
  ...(askedCuts(request, options.skeletonCuts) && takesOffcutLine(library, request) ? { skeleton_cuts: askedCuts(request, options.skeletonCuts) } : {}),
});
