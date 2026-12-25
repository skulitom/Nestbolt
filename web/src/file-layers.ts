import { engravedPaths } from './engraving.js';
import type { Library, NestRequest, PartLabels, Placement } from './types.js';

// Which layer or colour the cut files have for what (docs/IMPORTING.md, "Export colours and LightBurn"), said once beside the downloads.

/** What the colours are called that the engine gives to labels first. */
const CALLED: Record<string, string> = { '#00a0ff': 'light blue', '#808080': 'grey', '#8cd78c': 'light green', '#fa9ed4': 'pink' };

const listed = (all: (string | false | null)[]) => all.filter(Boolean).join(', ');

/** `outlined`: the files of a sheet have the outline of the sheet itself (`showsOutline`). */
export function filesInWords(library: Library, request: NestRequest, labels: Pick<PartLabels, 'layer' | 'color'> | null, outlined = false): string {
  const leads = !!request.lead_in;
  const lay = outlined ? ' Lay the outline of the sheet over the real piece, and do not cut it.' : '';
  if (library.lightburn) {
    return `LightBurn files keep the layers of your project.${leads ? ` Cutting files: cuts on layer CUT, black, and lead-ins on LEADIN, red${outlined ? '; the outline of the sheet on SHEET, orange' : ''}.${lay}` : ''}`;
  }
  const used = new Set(request.parts.filter((p) => p.quantity > 0).map((p) => p.id));
  const parts = library.parts.filter((p) => used.has(p.id));
  const shared = !!request.common_line;
  const engraved = parts.some((p) => engravedPaths(p).length > 0);
  const others = parts.some((p) => p.artwork?.elements?.some((e) => !e.layer));
  // Shared cuts and lead-ins need all cuts in one place; without them an SVG keeps the colours that its drawing has.
  const colors = [...new Set(leads || shared ? ['#000000'] : parts.flatMap((p) => p.artwork?.contour_colors ?? ['#000000']))];
  const own = colors.length > 1 ? 'cuts in the colours of the drawings' : colors[0] === '#000000' || !colors.length ? 'cuts black' : `cuts in the colour of the drawing, ${colors[0]}`;
  const dxf = listed(['cuts on layer CUT', shared && 'shared cuts on COMMON', leads && 'lead-ins on LEADIN', engraved && 'engraving on layers of its own', labels && `labels on ${labels.layer}`, outlined && 'the outline of the sheet on SHEET']);
  const svg = listed([own, shared && 'shared cuts blue', leads && 'lead-ins red', engraved && 'engraving in other colours', others && 'everything else on the parts as drawn', labels && `labels ${CALLED[labels.color] ? `${CALLED[labels.color]} (${labels.color})` : labels.color}`, outlined && 'the outline of the sheet orange']);
  return `DXF files: ${dxf}. SVG files: ${svg}.${lay}`;
}

/** What to do with the labels, and which pieces have none. */
export function labelsInWords(labels: PartLabels, placements: Placement[]): string {
  const on = (parts: { id: string }[]) => { const ids = new Set(parts.map((p) => p.id)); return placements.filter((p) => ids.has(p.part_id)).length; };
  const [without, numbered] = [on(labels.without), on(labels.numbered)];
  return ['Engrave the labels, do not cut them.',
    without && `${without} ${without === 1 ? 'piece is' : 'pieces are'} too small for one.`,
    numbered && `${numbered} ${numbered === 1 ? 'piece has its number' : 'pieces have their number'}, as the name does not fit.`].filter(Boolean).join(' ');
}
