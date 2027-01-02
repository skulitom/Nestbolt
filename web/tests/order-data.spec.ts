import { expect, test } from '@playwright/test';
import { csv, ORDER_LIMIT, parseOrder, pastedOrder, readOrderFile } from '../src/order-csv.js';
import { designsFor, onBoards, orderTemplate, previewOrder, projectBoards, reviewOrder, validOrder, withOrder } from '../src/order.js';
import type { OrderBoard } from '../src/order.js';
import type { Board, LibraryPart, NestRequest, RequestPart } from '../src/types.js';

function drawing(file: string, id = file.split('.')[0] + '-1', width = 10): LibraryPart {
  return { id, source: file + '#CUT:3', polygon: { outer: [[0, 0], [width, 0], [width, 8], [0, 8]], holes: [] },
    area_mm2: width * 8, bounds_mm: [0, 0, width, 8], holes: [] };
}

function job(parts: LibraryPart[], label?: string): OrderBoard {
  const asked: RequestPart[] = parts.map(({ id }) => ({ id, quantity: 1, rotations: { kind: 'free' }, allow_mirror: false, priority: 1 }));
  const request: NestRequest = { parts: asked, mode: 'all', spacing_mm: 1, edge_spacing_mm: 1, sheets: [] };
  return { label, library: { parts, warnings: [], tolerance: 0.1, version: 1 }, request, result: null };
}
const pair = job([drawing('Plate.dxf'), drawing('Rail, short.dxf')]);
const designs = designsFor([pair]);
const good = 'filename,quantity\r\n"Rail, short.dxf",8\r\nPlate.dxf,4\r\n';

test('CSV quoting, mixed line breaks, separators and spreadsheet headers keep the physical row numbers', () => {
  expect(parseOrder('\ufeffsep=;\r\nQty;File name;note\r\n\r\n2;"Plate ""A"".dxf";"any\ntext"\r\n4;"a;b.dxf";x').map(
    ({ line, name, quantity }) => [line, name, quantity])).toEqual([[4, 'Plate "A".dxf', '2'], [6, 'a;b.dxf', '4']]);
  expect(parseOrder('Rail, short.dxf\t2\nplate\t3')[0].name).toBe('Rail, short.dxf');
  expect(parseOrder('a;3\rb;4').map((r) => r.quantity)).toEqual(['3', '4']);
  expect(parseOrder('board,part_id,count\nMDF,cap-3,5')[0]).toMatchObject({ board: 'MDF', name: 'cap-3', quantity: '5' });
  expect(parseOrder('plate,4,5')[0].problem).toContain('two columns');
  expect(() => parseOrder('filename,qty,quantity\nplate,2,4')).toThrow('Use one quantity column, with the total to cut of each part. Found: qty, quantity');
  expect(() => parseOrder('filename,part,quantity\nplate,plate,4')).toThrow('once');
  expect(() => parseOrder('filename,qty')).toThrow('at least one');
  expect(() => parseOrder('filename,qty\n"abc,4')).toThrow('row 2');
  expect(() => parseOrder('a,4\n"x"y,2')).toThrow('row 2');
  expect(() => parseOrder('x'.repeat(ORDER_LIMIT + 1))).toThrow('2 MB');
  expect(() => parseOrder('a,2\n'.repeat(20_001))).toThrow('20,000');
});

test('order files handle UTF-16 from Excel and refuse broken UTF-8, binary data and oversize input', async () => {
  const text = 'part\tqty\nØ 30\t4';
  expect(await readOrderFile(new File([Buffer.from('\ufeff' + text, 'utf16le')], 'order.tsv'))).toBe(text);
  await expect(readOrderFile(new File([Uint8Array.of(0xff, 0x38)], 'bad.csv'))).rejects.toThrow('UTF-8');
  await expect(readOrderFile(new File(['x'.repeat(ORDER_LIMIT + 1)], 'huge.csv'))).rejects.toThrow('2 MB');
  expect(() => parseOrder('A\0B,3')).toThrow('CSV');
});

test('spreadsheet cells can start a preview but ordinary clipboard prose cannot', async () => {
  for (const text of ['plate.dxf\t12', 'Part no.\tRequired qty\nplate\t2', 'Qty\tDXF file\n4\tplate.dxf']) {
    const file = pastedOrder(text)!;
    expect(file.name).toMatch(/\.tsv$/);
    expect(previewOrder(await readOrderFile(file), designs.slice(0, 1)).order).toHaveLength(1);
  }
  for (const text of ['A note, with a comma.', 'one\ttwo', '12', '', 'plate,12']) expect(pastedOrder(text)).toBeNull();
});

test('an order matches by filename, stem, path or exact part ID, independently of drawing order', () => {
  for (const input of [good, 'File\tCopies\nC:\\work\\RAIL, SHORT.DXF\t8\n/parts/plate.dxf\t4',
    '"rail, short",8\nPlate,4', 'Part ID;Qty\nRail, short-1;8\nPlate-1;4']) {
    const preview = previewOrder(input, designs);
    expect(preview.problems).toEqual([]);
    expect(preview.order?.map((r) => [r.file, r.quantity])).toEqual([['Rail, short.dxf', 8], ['Plate.dxf', 4]]);
    expect(preview.total).toBe(12);
    expect(preview.changes).toBe(2);
  }
  expect(designs.map((d) => d.current)).toEqual([1, 1]);
});

test('an order can have Chinese headers, simplified or traditional', () => {
  for (const input of ['文件名,数量\r\n"Rail, short.dxf",8\r\nPlate.dxf,4', '图纸名称\t数量\n/parts/plate\t4\nRail, short\t8',
    '序号;图号;材料;数量（件）;备注\n1;Plate;Q235 3mm;4;\n2;Rail, short-1;Q235 3mm;8;急', '檔案名稱,訂單數量\nplate,4\n"rail, short",8',
    '數量(個),圖號\n4,plate\n8,"rail, short"', '零件ID,总数量\nPlate-1,4\n"Rail, short-1",8', 'board,DXF文件,Qty\n,plate.dxf,4\n,"rail, short.dxf",8']) {
    const preview = previewOrder(input, designs);
    expect(preview.problems, input).toEqual([]);
    expect(preview.order?.map((r) => [r.id, r.quantity]).sort(), input).toEqual([['Plate-1', 4], ['Rail, short-1', 8]]);
  }
  expect(pastedOrder('图号\t件数\nplate\t4')?.name).toMatch(/\.tsv$/);
  for (const header of ['套数', '台数', '套數', '臺數', '台數', '数量（套）', '數量(臺)']) expect(parseOrder(`代號,${header}\nplate,4`)[0]).toMatchObject({ name: 'plate', quantity: '4' });
  // Two quantities are for a person to settle: 2 in a set and 10 sets are 20 to cut.
  for (const header of ['零件号,数量,总数量', '图号,数量,套数', '图号,台数,数量（件）', '圖號,數量,套數', '图号,数量（件）,数量（套）',
    '图号,数量/套,套数', '图号,数量／台,台数', '图号,用量/台,台数', '图号,PCS/套,套数', '图号,单机,台数', '图号,每套件,套数', '图号,数量 Qty,套数', '图号,Qty/set,套数',
    '图号,Each,套数', '图号,单耗,台数', '图号,每份,份数', '图号,只,数量（套）', '图号,Qty,套数', '图号,台数,Quantity', '图号,Ordered,数量（套）',
    '图号,件/套,数量（套）', '圖號,數量/臺,臺數', '图号,数量/套,总数量', '图号,每套数量,套数', '图号,每套,总数量', '圖號,單臺數量,數量', '图号,单台用量,每套数量', '图号,库存数量,数量', '图号,数量（kg）,数量']) {
    const preview = previewOrder(header + '\nplate,2,10', designs.slice(0, 1));
    expect(preview.problems, header).toEqual([`Use one quantity column, with the total to cut of each part. Found: ${header.split(',').slice(1).join(', ')}`]);
    expect(preview.order, header).toBeUndefined();
  }
  for (const amount of ['2', 'x2', '2件', '2 pcs', '2个/套', '2.5', '２', '2 PCS/SET', '2套', '2付', '2 nos'])
    expect(previewOrder(`图号,用料,套数\nother,,10\nplate,${amount},10`, designs.slice(0, 1)).problems[0]).toContain('用料, 套数');
  // Or its header says so, whatever stands below.
  for (const [header, amount] of [['数量 Qty', '2 PCS/SET'], ['Qty/set', '两件'], ['每套件', '左右各1'], ['单机', '1+1'], ['PCS', '']])
    expect(previewOrder(`图号,${header},套数\nplate,${amount},10`, designs.slice(0, 1)).problems[0], header).toContain(`${header}, 套数`);
  // Numbers that are no amount, and words, say nothing of it: 304 is a steel.
  for (const passed of ['序号,图号,材料,板厚,单价,重量(kg),订单号,长(mm),备注,套数\n1,plate,304 不锈钢,3,12.5,0.8,1001,300,急,4', ',图号,材质,物料编码,规格,直径,版本,Item,Material,T,台数\n1,plate,304,2001,300,50,2,1,304,3,4'])
    expect(previewOrder(passed, designs.slice(0, 1)), passed).toMatchObject({ problems: [], total: 4 });
  // What one set or machine needs is no total.
  for (const header of ['每套数量', '每台数量', '单套数量', '单台数量', '每套', '單臺', '数量（kg）']) {
    expect(previewOrder(`图号,${header}\nplate,4`, designs.slice(0, 1)).order, header).toBeUndefined();
    expect(previewOrder(`图号,${header},qty\nplate,2,4`, designs.slice(0, 1))).toMatchObject({ unread: [header], total: 4 });
  }
  // Without a header the first row is an order, also of a drawing that is called like one.
  expect(parseOrder('法兰,3\n图纸,2').map((r) => [r.field, r.name, r.quantity])).toEqual([['design', '法兰', '3'], ['design', '图纸', '2']]);
  expect(parseOrder('苹果,梨\n法兰,3')).toHaveLength(2);
});

test('a Chinese column beside an English one, or a second name, is passed over and named', () => {
  for (const [input, unread] of [
    ['filename,名称,quantity\nplate,板,4', ['名称']], ['名称,filename,quantity\n板,plate,4', ['名称']],
    ['filename,quantity,图号\nplate,4,A-1', ['图号']], ['part,qty,总数\nplate,4,8', ['总数']], ['数量,part,qty\n8,plate,4', ['数量']],
    ['part,qty,套数\nplate,4,2', ['套数']], ['名称,图号,数量\n板,plate,4', ['名称']], ['品名,代号,图号,数量\n板,plate,A-1,4', ['品名', '图号']],
    ['图号,零件ID,数量\nA-1,Plate-1,4', ['图号']], ['名称,零件ID,图号,文件名,数量\n板,P-9,A-1,plate.dxf,4', ['名称', '零件ID', '图号']],
    ['图号,零件名称,厚度,重量,套数\nplate,板,3,0.5,4', ['零件名称', '厚度', '重量']], ['图号,名称,数量\nplate,板,4', ['名称']], ['序号,图号,名称,材料,数量,\n1,plate,板,Q235,4,', ['序号', '名称', '材料']],
    ['part,qty,sets,material\nplate,4,2,MDF', ['sets', 'material']], ['filename,quantity\nplate,4', []], ['plate,4', []],
  ] as const) {
    const preview = previewOrder(input, designs.slice(0, 1));
    expect(preview.order?.map((r) => [r.id, r.quantity]), input).toEqual([['Plate-1', 4]]);
    expect(preview.unread, input).toEqual(unread);
  }
  expect(pastedOrder('图号\t名称\t数量\nplate\t板\t4')?.name).toMatch(/\.tsv$/);
});

test('unmatched, missing, duplicate aliases and invalid quantities cannot partially update the order', () => {
  const preview = previewOrder('plate,5\nPLATE.DXF,2\nother,4', designs);
  expect(preview.order).toBeUndefined();
  expect(preview.matches.map((m) => m.problem)).toEqual(['Repeated on row 2.', 'Duplicate of row 1.', 'No matching design.', 'Missing from order.']);
  for (const q of ['', '0', '-1', '2.1', '+4', '2e2', '=2+2', '0x10', '10001', 'NaN', '９']) {
    const result = previewOrder(good.replace(',4\r', `,${q}\r`), designs);
    expect(result.order, q).toBeUndefined();
    expect(result.matches[1].problem).toContain('whole number');
  }
  expect(previewOrder(good.replace(',4\r', ',9993\r'), designs).problems[0]).toContain('10,000');
  expect(previewOrder(good.replace(',4\r', ',9992\r'), designs).order).toHaveLength(2);
  const held = designs.map((d) => ({ ...d, held: 6 }));
  expect(previewOrder(good, held).matches[1].problem).toContain('6 copies locked or already cut');
});

test('files with several designs and colliding filenames require unambiguous rows', () => {
  const multi = job([drawing('frame.dxf', 'frame-1'), drawing('frame.dxf', 'frame-2')]);
  const parts = designsFor([multi]);
  expect(previewOrder('frame,3', parts).matches[0].problem).toContain('Ambiguous');
  const template = orderTemplate(parts);
  expect(template).toContain('part_id,quantity');
  expect(previewOrder(template, parts).order).toHaveLength(2);
  const both = designsFor([job([drawing('a.dxf'), drawing('a.svg', 'a.svg-1')])]);
  expect(previewOrder('a,2', both).matches[0].problem).toContain('Ambiguous');
  expect(previewOrder('a.dxf,2\na.svg,4', both).order).toHaveLength(2);
  const converted = designsFor([job([drawing('lid.dxf'), drawing('lid.dxf.svg', 'lid.dxf-1')])]);
  expect(previewOrder(orderTemplate(converted), converted).order).toHaveLength(2);
  expect(previewOrder('lid.dxf,1\nlid.dxf.svg,2', converted).order?.map((r) => [r.id, r.quantity]))
    .toEqual([['lid-1', 1], ['lid.dxf-1', 2]]);
  const cases = designsFor([job([drawing('abc.dxf'), drawing('ABC.dxf')])]);
  expect(previewOrder('abc.dxf,1\nABC.dxf,2', cases).order).toBeUndefined();
  expect(previewOrder(orderTemplate(cases), cases).order).toHaveLength(2);
  const labelled = designsFor([job([{ ...drawing('bracket.dxf'), label: 'nearby text' }])]);
  expect(previewOrder('nearby text,5', labelled).order).toBeUndefined();
  const repeated = designsFor([job([drawing('a.dxf', 'base'), drawing('a.dxf', 'cap')])]);
  expect(previewOrder('filename,qty\na.dxf,2', repeated.slice(0, 1)).matches[0].problem).toContain('Ambiguous');
  expect(previewOrder('part_id,qty\ncap,2', repeated.slice(1)).order).toHaveLength(1);
});

test('CSV cells cannot start spreadsheet formulas, and the template still matches its own names', () => {
  const names = ['=sum(1,2).dxf', '-foot.dxf', '@stop.dxf', '+abc.svg', "'lid.dxf"];
  const rows = designsFor([job(names.map((n) => drawing(n)))]);
  const template = orderTemplate(rows);
  expect(template).toContain('"' + "'=sum(1,2).dxf" + '"');
  expect(template).toContain("'-foot.dxf,1");
  expect(csv([[' @link', 'x"y', 4]])).toBe("\ufeff' @link,\"x\"\"y\",4\r\n");
  expect(previewOrder(template, rows).order?.map((line) => line.file)).toEqual(names);
});

test('the saved reference catches swapped quantities, missing and changed drawings with a reused ID', () => {
  const order = previewOrder(good, designs).order!;
  expect(validOrder(order)).toBe(true);
  expect(validOrder([...order, order[0]])).toBe(false);
  expect(validOrder([{ ...order[0], quantity: 0 }])).toBe(false);
  const applied = withOrder(pair, order);
  expect(pair.request.parts.map((p) => p.quantity)).toEqual([1, 1]);
  expect(applied.request.parts.map((p) => p.quantity)).toEqual([4, 8]);
  expect(withOrder(applied, order)).toBe(applied);
  const listed = designsFor([applied]);
  const check = reviewOrder(listed, order);
  expect(check).toMatchObject({ issues: [], ordered: 12, toCut: 12, unplaced: 12 });
  const swapped = reviewOrder(listed.map((d, i) => ({ ...d, current: i ? 4 : 8 })), order);
  expect(swapped.issues).toHaveLength(2);
  expect(swapped.canRestore).toBe(true);
  const changed = reviewOrder([{ ...listed[0], part: drawing('Plate.dxf', 'Plate-1', 12) }], order);
  expect(changed.issues.map((r) => r.problem)).toEqual(['Drawing changed. Check it again.', 'Missing from Parts.']);
  expect(changed.canRestore).toBe(false);
});

test('the whole job can span boards, each with its own quantities, limits and part IDs', () => {
  const b = (label: string, at: number) => ({ ...job([drawing('a.dxf')], label), label, at } as Board);
  const first = b('Steel', 0), last = b('Oak', 2);
  const split = projectBoards({ ...b('Birch', 1), board: 'Birch', boards: [last, first] });
  expect(split.map((v) => v.label)).toEqual(['Steel', 'Birch', 'Oak']);
  const all = designsFor(split);
  expect(previewOrder('a,2', all).matches[0].problem).toContain('Ambiguous');
  const input = 'board,part_id,quantity\nBirch,a-1,8000\nOak,a-1,4\nSteel,a-1,3000';
  const order = previewOrder(input, all).order!;
  expect(order).toHaveLength(3);
  expect(withOrder(last, order).request.parts[0].quantity).toBe(4);
  expect(previewOrder(orderTemplate(all), all).order).toHaveLength(3);
  const joined = job([drawing('a.dxf')]);
  expect(reviewOrder(designsFor([joined]), onBoards(order, [joined])).issues.length).toBeGreaterThan(0);
  const one = previewOrder('a,1', designsFor([joined])).order!;
  expect(reviewOrder(designsFor([first]), onBoards(one, [first])).issues).toEqual([]);
});
