/** Excel copies cells as tab-separated text. Its CSV files can use a comma or a semicolon. */
export const ORDER_LIMIT = 2 * 1024 * 1024;
const LIMIT_MESSAGE = 'Use an order of at most 2 MB.';
export type Field = 'file' | 'id' | 'design';
export interface OrderRow {
  line: number;
  field: Field;
  name: string;
  board?: string;
  quantity: string;
  problem?: string;
}

/** Reject binary workbooks and undecodable bytes instead of changing part names. */
export async function readOrderFile(file: File): Promise<string> {
  if (file.size > ORDER_LIMIT) throw new Error(LIMIT_MESSAGE);
  const bytes = new Uint8Array(await file.arrayBuffer());
  const encoding = bytes[0] === 255 && bytes[1] === 254 ? 'utf-16le' : bytes[0] === 254 && bytes[1] === 255 ? 'utf-16be' : 'utf-8';
  try { return new TextDecoder(encoding, { fatal: true }).decode(bytes); }
  catch { throw new Error('Save the order as CSV UTF-8 or paste the cells from your spreadsheet.'); }
}

/** A tab outside quotes always separates clipboard cells, even when a name contains a comma. */
function delimiter(first: string) {
  let quoted = false, firstSeparator = '';
  for (const c of first) {
    if (c === '"') quoted = !quoted;
    else if (!quoted) {
      if (c === '\t') return c;
      if (c === ',' || c === ';') firstSeparator ||= c;
      if (c === '\n') break;
    }
  }
  return firstSeparator || ',';
}

export function csvRecords(text: string) {
  if (text.length > ORDER_LIMIT || new TextEncoder().encode(text).length > ORDER_LIMIT) throw new Error(LIMIT_MESSAGE);
  if (/[\0\ufffd]/.test(text)) throw new Error('Save as CSV UTF-8 or paste the cells from your spreadsheet.');
  const input = text.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n');
  const directive = /^sep=([,;\t])\n/i.exec(input);
  const sep = directive?.[1] ?? delimiter(input.replace(/^(?:[ ]*\n)+/, ''));
  let line = directive ? 2 : 1;
  const rows: { line: number; fields: string[] }[] = [];
  for (let at = directive?.[0].length ?? 0; at < input.length; line++) {
    const start = line, fields: string[] = [];
    while (true) {
      if (fields.length >= 100) throw new Error(`Row ${line} has too many columns. Paste just the drawing names and quantities.`);
      let value = '';
      if (input[at] === '"') {
        at++;
        while (true) {
          if (at >= input.length) throw new Error(`Close the quotation mark on row ${start}.`);
          const c = input[at++];
          if (c === '"') {
            if (input[at] !== '"') break;
            at++;
          }
          if (c === '\n') line++;
          value += c;
        }
        while (input[at] === ' ') at++;
        if (at < input.length && input[at] !== sep && input[at] !== '\n') throw new Error(`Unexpected text after a quote on row ${start}.`);
      } else {
        const from = at;
        while (at < input.length && input[at] !== sep && input[at] !== '\n') at++;
        value = input.slice(from, at);
        if (value.includes('"')) throw new Error(`Check the quotation marks on row ${start}.`);
      }
      fields.push(value.trim());
      if (input[at++] !== sep) break;
    }
    if (fields.length === 1 && !fields[0]) continue;
    if (rows.length >= 20_001) throw new Error('Use at most 20,000 order rows.');
    rows.push({ line: start, fields });
  }
  return rows;
}

const column = (name: string) => {
  const key = name.toLowerCase().replace(/[\s_.-]/g, '');
  if (['filename', 'file', 'drawing', 'drawingname', 'drawingfile', 'dxf', 'dxffile'].includes(key)) return 'file';
  if (['id', 'partid'].includes(key)) return 'id';
  if (['part', 'partname', 'partnumber', 'partno', 'design', 'name'].includes(key)) return 'design';
  if (['quantity', 'qty', 'copies', 'count', 'ordered', 'qtyrequired', 'requiredqty', 'quantityrequired'].includes(key)) return 'quantity';
  if (key === 'board') return 'board';
};

export function parseOrder(text: string): OrderRow[] {
  const rows = csvRecords(text);
  const columns = rows[0]?.fields.map(column) ?? [];
  const names = columns.filter((c): c is Field => c === 'file' || c === 'id' || c === 'design');
  const header = names.length && columns.includes('quantity');
  if (header && (names.length > 1 || new Set(columns.filter(Boolean)).size !== columns.filter(Boolean).length)) {
    throw new Error('Use one drawing or part ID column and one quantity column. Each header must appear once.');
  }
  if (header) rows.shift();
  if (!rows.length) throw new Error('Include at least one drawing and its quantity.');
  if (rows.length > 20_000) throw new Error('Use at most 20,000 order rows.');
  const nameAt = header ? columns.indexOf(names[0]) : 0;
  const qtyAt = header ? columns.indexOf('quantity') : 1;
  const boardAt = header ? columns.indexOf('board') : -1;
  return rows.map(({ line, fields }) => ({
    line, field: header ? names[0] : 'design', name: fields[nameAt] ?? '', quantity: fields[qtyAt] ?? '',
    ...(boardAt >= 0 && fields[boardAt] ? { board: fields[boardAt] } : {}),
    problem: fields.length === (header ? columns.length : 2) ? undefined
      : header ? 'Columns differ from the header.' : 'Use two columns, drawing and quantity.',
  }));
}

/** Outside the editor, recognise spreadsheet cells, not ordinary prose containing commas. */
export function pastedOrder(text: string): File | null {
  if (!text.includes('\t')) return null;
  const first = text.trimStart().split(/[\r\n]/, 1)[0].split('\t');
  if (first.length < 2) return null;
  const header = first.map(column);
  const labelled = header.includes('quantity') && header.some((h) => h === 'file' || h === 'id' || h === 'design');
  if (!labelled && (first.length !== 2 || !/^-?\d+(?:[.,]\d+)?$/.test(first[1].trim()))) return null;
  return new File([text], 'Pasted cells.tsv', { type: 'text/tab-separated-values' });
}

/** Spreadsheet programs can run formulas even inside quoted CSV cells. Escape text only. */
export function csv(rows: (string | number)[][]): string {
  const cell = (value: string | number) => {
    if (typeof value === 'number') return String(value);
    const safe = /^[\s\uFEFF]*[=+@\-\uFF1D\uFF0B\uFF0D\uFF20']|^[\t\r\n]/.test(value) ? "'" + value : value;
    return /[",;\t\r\n]/.test(safe) ? `"${safe.replaceAll('"', '""')}"` : safe;
  };
  return '\ufeff' + rows.map((row) => row.map(cell).join(',') + '\r\n').join('');
}
