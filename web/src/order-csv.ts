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

/** The headers of Chinese orders, simplified and traditional. 材料, the app's word for a board, is left out: in an order
 * that column holds the material, and a board of that name would be looked for. Of those for the drawing the best comes
 * first, since names repeat and numbers don't. */
const CHINESE_NAMES: [Field, string[]][] = [
  ['file', '文件 文件名 文件名称 图纸 图纸名 图纸名称 图纸文件 图档 dxf文件 檔案 檔案名 檔案名稱 檔名 圖紙 圖紙名稱 圖檔 圖檔名 圖檔名稱 圖面 dxf檔 dxf檔案'.split(' ')],
  ['id', ['零件id']],
  ['design', '图号 零件号 零件编号 料号 代号 圖號 零件號 零件編號 料號 代號'.split(' ')],
  ['design', '零件 零件名 零件名称 工件 工件名称 名称 品名 零件名稱 工件名稱 名稱'.split(' ')],
];
const CHINESE_QUANTITY = '数量 总数 总数量 件数 个数 份数 套数 台数 订单数量 订购数量 需求数量 所需数量 數量 總數 總數量 件數 個數 份數 套數 台數 臺數 訂單數量 訂購數量 需求數量 所需數量'.split(' ');

/** An amount of any sort, such as 每套数量, 数量/套, 库存数量 or 数量（kg）: only one of the quantities above is the number to cut. */
const AMOUNT = /(?:[数數用]量|[总總件个個份套台臺][数數]|^[每单單][套台臺机機]|(?:量|件|个|個|pcs|qty|quantity)[/／每][套台臺机機])$/;
/** A number of sets, such as 套数 or 数量（套）. It is the number to cut only where no other column may say how many go
 * into one. Such a column has many names (Each, 每件, 单耗), so it is taken for one if its header speaks of an amount or
 * it has a number in it, but for those that surely are something else: a missed name then stops an order, and cuts no
 * wrong amount. Notes and ratios can hold the amount, so they are not among those. */
const SETS = /[套台臺份][数數]$|[(（][套台臺份][)）]$/;
const MAY_BE_AMOUNT = /[数數套台臺]|[单單每][机機]|(?:^|[^重质質])量|pcs|qty|quantity|pieces/;
const NO_AMOUNT = new RegExp(['[号號]$|^序$|[项項行]次$|^[项項]目$|^(?:#|no|line|item|pos|t|thk)$', '[厚价價]|金[额額]|重量|[单單总總毛净淨]重|^重$', '^[长長宽寬高]$|[长長宽寬高]度|(?:尺寸|[规規]格|[直孔外内內][径徑]|周[长長]|面[积積])$',
  '(?:材[质質料]|[编編条條][码碼]|批次|版本|工序|工[单單]|客[户戶]|[颜顏]色|[电電][话話])$|日期|交期|交[货貨]', 'price|cost|weight|thickness|width|height|length|date|material$|colou?r$'].join('|'));
const NUMBER = /^[x×*]?\s*\d+(?:[.,]\d+)?\s*(?:[件个個只片块塊张張支根条條把付套组組]|pcs?|ea|nos?)?\s*(?:[/每]\s*(?:[套台臺份组組]|set))?$/i;

const plain = (name: string) => name.toLowerCase().replace(/[\s_.-]/g, '');
const column = (name: string) => {
  const key = plain(name);
  if (['filename', 'file', 'drawing', 'drawingname', 'drawingfile', 'dxf', 'dxffile'].includes(key)) return 'file';
  if (['id', 'partid'].includes(key)) return 'id';
  if (['part', 'partname', 'partnumber', 'partno', 'design', 'name'].includes(key)) return 'design';
  if (['quantity', 'qty', 'copies', 'count', 'ordered', 'qtyrequired', 'requiredqty', 'quantityrequired'].includes(key)) return 'quantity';
  if (key === 'board') return 'board';
};
type Column = ReturnType<typeof column> | 'amount';
const isName = (c: Column): c is Field => c === 'file' || c === 'id' || c === 'design';

/** A Chinese header counts only for what no English one names, and of several for the drawing only the best. */
function columnsOf(headers: string[]): Column[] {
  const columns: Column[] = headers.map(column);
  // A quantity can have its unit beside it: 数量（件）.
  const keys = headers.map((h) => plain(h).replace(/[(（][件个個套台臺][)）]$/, ''));
  if (!columns.includes('quantity')) keys.forEach((key, i) => {
    if (CHINESE_QUANTITY.includes(key)) columns[i] = 'quantity';
    else if (AMOUNT.test(key.replace(/[(（][^()（）]*[)）]$/, ''))) columns[i] = 'amount';
  });
  for (const [field, names] of CHINESE_NAMES) {
    const at = columns.some(isName) ? -1 : keys.findIndex((key) => names.includes(key));
    if (at >= 0) columns[at] = field;
  }
  return columns;
}

/** `unread` gets the headers of the columns that are passed over. */
export function parseOrder(text: string, unread: string[] = []): OrderRow[] {
  const rows = csvRecords(text);
  const headers = rows[0]?.fields ?? [];
  const columns = columnsOf(headers);
  const names = columns.filter(isName);
  const header = names.length && columns.includes('quantity');
  // An order whose names are in an English column is read as it always was.
  const inChinese = !headers.some((h) => isName(column(h)));
  const sets = headers.findIndex((h, i) => SETS.test(plain(h)) && (columns[i] === 'quantity' || (inChinese && !columns[i])));
  if (header && sets >= 0) headers.forEach((h, i) => {
    const key = plain(h), passes = NO_AMOUNT.test(key.replace(/[(（][^()（）]*[)）]$/, '')) || CHINESE_NAMES.some(([, all]) => all.includes(key));
    // A first column without a header has the numbers of the rows.
    if (i !== sets && (columns[i] || passes || (!key && !i))) return;
    if (i === sets || MAY_BE_AMOUNT.test(key) || rows.slice(1).some(({ fields }) => NUMBER.test((fields[i] ?? '').normalize('NFKC')))) columns[i] ??= 'amount';
  });
  const amounts = headers.filter((_, i) => columns[i] === 'quantity' || columns[i] === 'amount').map((h) => h || '–');
  if (names.length && amounts.length > 1) {
    throw new Error(`Use one quantity column, with the total to cut of each part. Found: ${amounts.join(', ')}`);
  }
  if (header && (names.length > 1 || new Set(columns.filter(Boolean)).size !== columns.filter(Boolean).length)) {
    throw new Error('Use one drawing or part ID column and one quantity column. Each header must appear once.');
  }
  if (header) {
    unread.push(...headers.filter((name, i) => name && !columns[i]));
    rows.shift();
  }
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
  const header = columnsOf(first);
  const labelled = header.includes('quantity') && header.some(isName);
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
