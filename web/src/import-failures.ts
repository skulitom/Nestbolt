import { suggestedGap } from './fit.js';
import { lengthText, withUnit } from './units.js';
import type { Unit } from './units.js';
import type { ImportReport, Point } from './types.js';

const isSvg = (file: string) => /\.svg$/i.test(file);
// The engine counts up; an SVG page counts down from its top.
export const placeText = (file: string, [x, y]: Point, unit: Unit) =>
  `${lengthText(x, unit, 1)}, ${withUnit(isSvg(file) ? 0 - y : y, unit, 1)}`;

/** The parts of a drawing that were left out because their outlines cross themselves. */
export interface LeftOut { file: string; parts: { name: string; layer: string; at: Point | null }[] }

export function leftOutParts(file: string, report: ImportReport): LeftOut | null {
  const parts = (report.entries ?? []).flatMap((e) => (e.kind === 'outline_crosses'
    ? [{ name: e.source.id ?? (isSvg(file) ? e.source.entity : `${e.source.entity} on layer ${e.source.layer}`),
      layer: e.source.layer, at: e.at_mm ?? null }] : []));
  return parts.length ? { file, parts } : null;
}

/** "2 parts of box.svg" */
export const leftOutText = ({ file, parts }: LeftOut) => `${parts.length} part${parts.length === 1 ? '' : 's'} of ${file}`;

/** "end1, near 213.0, 13.0 mm" */
export const leftOutPart = (file: string, { name, at }: LeftOut['parts'][number], unit: Unit) =>
  (at ? `${name}, near ${placeText(file, at, unit)}` : name);

/** Whether an import message says only that a part of one of these drawings was left out. */
export const isLeftOut = (warning: string, found: LeftOut[]): boolean => found.some(({ file }) =>
  warning.startsWith(`${file}: `) && /: outline crosses or touches itself( at \([^)]*\) mm)?; part skipped$/.test(warning));

/** A drawing that was not imported, with the engine's message. */
export interface ImportFailure {
  file: string;
  message: string;
  /** It was opened before the job was split by layer, so its parts are for the boards of their layers. */
  beforeSplit?: boolean;
}

/** Whether a DXF was refused for open lines that no repair closes. Bend lines are often drawn on the layer of the cuts;
 * those that lie on a part can be engraved instead. In an SVG they never stop an import. */
export const hasOpenLines = ({ file, message }: ImportFailure) =>
  /\.dxf$/i.test(file) && /open path from/.test(message) && /automatic repair is limited/.test(message);

/** The reason in a sentence or two. The engine's own message has every position, layer and colour. `engraved` tells that
 * open lines on parts are engraved already, so that only others are left. */
export function plainReason({ file, message }: ImportFailure, unit: Unit, engraved = false): string {
  const own = message.replace(`cannot import ${file}: `, '').replace(`${file}: `, '');
  // Whole sentences, so that each can be translated by itself.
  const say = (...sentences: string[]) => sentences.filter(Boolean).join(' ');
  const near = (at: RegExpExecArray | RegExpMatchArray | null | undefined, several: boolean) => {
    if (!at) return '';
    const place = placeText(file, [Number(at[1]), Number(at[2])], unit);
    return several ? `The first is near ${place}.` : `It is near ${place}.`;
  };
  if (/open path from/.test(own)) {
    const open = Number(/(\d+) selected contour\(s\) remain open/.exec(own)?.[1] ?? (own.match(/open path from/g) ?? []).length);
    const places = [...own.matchAll(/open path from \(([-\d.]+), ([-\d.]+)\)(?:(?!open path from)[\s\S])*/g)];
    const place = near(places[0], open > 1);
    if (engraved && hasOpenLines({ file, message })) {
      // An outline that nearly closes is never engraved: Close gaps is for that one. Not every line need be in the message.
      const lines = places.filter(([text]) => /automatic repair is limited/.test(text)), isOne = open === places.length && lines.length === 1;
      return say(isOne ? 'An open line crosses the edge of a part or lies on no part, so it cannot be engraved.'
        : 'Several open lines cross the edge of a part or lie on no part, so they cannot be engraved.', near(lines[0], !isOne),
      'Join the lines if they are an outline.', 'If not, take them out of the drawing, or leave out their layer or colour below “Layers and colours”.');
    }
    const limit = suggestedGap(own);
    return say(open > 1 ? `${open} outlines are not closed.` : 'An outline is not closed.', place,
      /automatic repair is limited/.test(own) || !limit
        ? 'The gap is too large to close here: join the lines in the drawing, or leave out their layer or colour below “Layers and colours” if they are not cut.'
        : `The gap is ${withUnit(limit, unit)} or less.`);
  }
  // Every part of the drawing was left out. The message holds the first few, so it gives no number.
  const crossed = [...own.matchAll(/outline crosses or touches itself(?: at \(([-\d.]+), ([-\d.]+)\) mm)?; part skipped/g)];
  if (/^no closed part outlines found/.test(own) && crossed.length) {
    const several = crossed.length > 1, place = near(crossed.find((m) => m[1]), several);
    return several ? say('Several outlines cross or touch themselves, and no part is left.', place, 'Correct them in the drawing and open it again.')
      : say('An outline crosses or touches itself, and no part is left.', place, 'Correct it in the drawing and open it again.');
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

/** The browser imports one DXF at a time. Small writers often omit the same layer table in every file.
 * Keep distinct messages first and the original list available under “Show all import messages”. */
export function shortMessages(messages: string[]): string[] {
  if (messages.length < 3) return messages;
  const layers = new Map<string, Set<string>>();
  const names = messages.map((message) => {
    const tuple = /^(.+\.dxf): undefined layer (".*") is referenced by \d+ DXF record\(s\)/i.exec(message);
    if (!tuple) return;
    const [, file, layer] = tuple;
    if (!layers.has(layer)) layers.set(layer, new Set());
    layers.get(layer)!.add(file);
    return layer;
  });
  const grouped = [...layers].filter(([, files]) => files.size >= 3);
  if (!grouped.length) return messages;
  const own = messages.filter((_, i) => !names[i] || layers.get(names[i]!)!.size < 3);
  return [...own, ...grouped.map(([layer, files]) =>
    `${files.size} drawings use undefined layer ${layer}. The default colour and visibility apply.`)];
}
