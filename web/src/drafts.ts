import { listName } from './parts-list.js';
import type { ListText, PartsList } from './types.js';

// The lists that are in the list window, or were: read from a file, pasted, typed or changed, and perhaps not used yet.

/** The file that a list was read from, while it is at hand, and what it says: a workbook may have another sheet to read. */
export interface Book extends ListText { file: string; bytes: Uint8Array }

/** A list as it was last seen in the window. */
export interface Draft {
  list: PartsList;
  book: Book | null;
  /** As it came from its file or from the clipboard: it goes when the window closes. Typed or changed there: it stays
   * until it is used or discarded. Or used: it is as the job has it. */
  state: 'opened' | 'typed' | 'used';
  /** Lists that were there already, from other files of the same name. Whether this one takes the place of one of them,
   * only a person can say. */
  like?: string[];
}

/** "order.csv" for "order (2).csv" too, as this app and browsers call the second file of a name. */
const plain = (name: string) => name.replace(/ \(\d+\)(?=(\.[^.]*)?$)/, '');

/**
 * The list that a file is. If its text was read before, that is the list as it was left, whatever has been changed in it
 * since. Otherwise it is a new one, with a name that no other has. `unit_mm` is for one that is not like another.
 */
export function listFor(book: Book, known: Draft[], unit_mm: number): Draft {
  const own = listName(book.file, book.sheet, book.sheets);
  // The sheets of a workbook may have numbers for names.
  const base = book.sheets.length > 1 ? own : plain(own);
  const alike = known.filter(({ list }) => list.name === own || plain(list.name) === base);
  const same = alike.find((d) => (d.book ?? d.list).text === book.text || d.list.text === book.text);
  if (same) return { ...same, book };
  let name = own;
  for (let n = 2; known.some((d) => d.list.name === name); n++) name = base.replace(/(\.[^.]*)?$/, (ending) => ` (${n})${ending}`);
  return { list: { name, text: book.text, unit_mm: alike[0]?.list.unit_mm ?? unit_mm }, book, state: 'opened',
    ...(alike.length ? { like: alike.map((d) => d.list.name) } : {}) };
}

/** A length or a number of pieces by itself. A phone number begins with a 0. */
const NUMBER = /^((0|[1-9]\d*)([.,]\d+)?|([1-9]\d* )?\d+\/\d+)\s*(mm|cm|m|in|inch|inches|"|″)?$/i;
const isNumber = (cell: string) => NUMBER.test(cell.trim());

/** Whether text from the clipboard is cells, also where they cannot be read as parts yet: names and numbers side by side,
 * whatever separates them. Sentences, addresses and phone numbers are not, although they have commas and spaces too. */
export function hasCells(text: string): boolean {
  if (text.includes('\t')) return true;
  const lines = text.split('\n').map((line) => line.trim()).filter(Boolean);
  const cells = (line: string) => [';', '|', ','].map((sign) => line.split(sign)).find((c) => c.length > 1) ?? [];
  const isRow = (line: string) => {
    if (line.includes('://')) return false;
    const words = line.split(/\s+/);
    return cells(line).some(isNumber) || (words.length > 3 && !isNumber(words[0]) && words.slice(-3).every(isNumber));
  };
  const rows = lines.filter(isRow);
  if (rows.length !== 1) return rows.length > 1 && 2 * rows.length >= lines.length;
  // One row by itself, or below its titles, has to be plainer.
  const row = cells(rows[0]);
  if (lines.length > 3 || !row.length) return false;
  if (/[;|]/.test(rows[0])) return true;
  const [first, ...rest] = row;
  if (rest.length > 2 && !isNumber(first) && rest.every(isNumber)) return true;
  // "12,5" and "Total 1,220" are numbers, and a comma in a sentence has a space after it.
  return !/,\s/.test(rows[0]) && row.some((c) => /\p{L}/u.test(c) && !isNumber(c)) && !row.some((c) => !isNumber(c) && /\s\d+$/.test(c));
}
