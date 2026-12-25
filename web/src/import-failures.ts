import { suggestedGap } from './fit.js';
import type { RequestPart } from './types.js';
import { lengthText, withUnit } from './units.js';
import type { Unit } from './units.js';

/** A drawing that was not imported, with the engine's message. */
export interface ImportFailure { file: string; message: string;
  /** The rows that an earlier version of it had in the parts table of each board, for when it opens again (drawings.ts). */
  had?: Record<string, RequestPart[]> }

/** The reason in a sentence or two. The engine's own message has every position, layer and colour. */
export function plainReason({ file, message }: ImportFailure, unit: Unit): string {
  const own = message.replace(`cannot import ${file}: `, '').replace(`${file}: `, '');
  if (/open path from/.test(own)) {
    const open = Number(/(\d+) selected contour\(s\) remain open/.exec(own)?.[1] ?? (own.match(/open path from/g) ?? []).length);
    const at = /open path from \(([-\d.]+), ([-\d.]+)\)/.exec(own);
    // The engine counts up; an SVG page counts down from its top.
    const y = at ? Number(at[2]) * (/\.svg$/i.test(file) ? -1 : 1) + 0 : 0;
    const place = at ? ` ${open > 1 ? 'The first is near' : 'It is near'} ${lengthText(Number(at[1]), unit, 1)}, ${withUnit(y, unit, 1)}.` : '';
    const limit = suggestedGap(own);
    const outlines = open > 1 ? `${open} outlines are not closed.` : 'An outline is not closed.';
    if (!/automatic repair is limited/.test(own) && limit) return `${outlines}${place} The gap is ${withUnit(limit, unit)} or less.`;
    // Named only where other layers are left to cut: often these lines are dimensions, not outlines.
    const layers = /They are on ("(?:[^"\\]|\\.)*"(?:, "(?:[^"\\]|\\.)*")*(?:, \.\.\.)?): if that is not cut/.exec(own)?.[1];
    if (layers) {
      const names = layers.replace(/"((?:[^"\\]|\\.)*)"/g, (_, name: string) => `“${name.replace(/\\(.)/g, '$1')}”`);
      const lines = open > 1 ? `${open} lines on ${names} do not close.` : `A line on ${names} does not close.`;
      return `${lines}${place} If they are not cut, as dimensions are not, leave out ${names} below “Layers and colours”. Otherwise join them in the drawing: gaps of up to ${withUnit(1, unit)} can be closed here.`;
    }
    return `${outlines}${place} The gap is too large to close here: join the lines in the drawing, or leave out their layer or colour below “Layers and colours” if they are not cut.`;
  }
  if (/^no cutting geometry selected/.test(own)) {
    if (/ignored \d+ (text|TEXT|MTEXT) /.test(own)) return 'There is no outline to cut, only text. Convert the text to paths in your drawing program, and save it again.';
    if (/ignored \d+ image /.test(own)) return 'There is no outline to cut, only a picture. Trace the picture in your drawing program, and save it again.';
  }
  if (/^invalid SVG\/XML/.test(own)) return 'The file is damaged or incomplete. Save it again as plain SVG.';
  return `${own[0]?.toUpperCase() ?? ''}${own.slice(1)}${/[.!?]$/.test(own) ? '' : '.'}`;
}

/** The smallest gap limit that would close every gap named, if one limit can. */
export const gapForAll = (failures: ImportFailure[]) => suggestedGap(failures.map((f) => f.message).join('; '));
