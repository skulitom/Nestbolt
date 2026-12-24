/** The sheet inputs start at 1 mm. Cap dimensions supplied in an address at 100 metres. */
export function parseBedSize(search: string) {
  const params = new URLSearchParams(search);
  const dimension = (name: string) => {
    const text = params.get(name)?.trim() ?? '';
    return /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(text) ? Number(text) : NaN;
  };
  const width_mm = dimension('bed_width'), height_mm = dimension('bed_height');
  return [width_mm, height_mm].every(n => n >= 1 && n <= 100_000) ? { width_mm, height_mm } : null;
}

export function webToolHost(userAgent: string) {
  const match = /(?:^|\s)(LightBurn|MillMage)\/(\d[\w.+-]*)$/.exec(userAgent);
  return match ? { product: match[1] as 'LightBurn' | 'MillMage', version: match[2] } : null;
}

// Recognise the root without parsing the whole drawing on the UI thread.
const processingInstruction = /^<\?[\s\S]*?\?>/;
const comment = /^<!--[\s\S]*?-->/;
const doctype = /^<!DOCTYPE\s+(?:"[^"]*"|'[^']*'|[^["'>])*(?:\[[\s\S]*?\]\s*)?>/;

export function isSvgDocument(text: string): boolean {
  let start = text.trimStart();
  while (!/^<(?:[A-Za-z_][\w.-]*:)?svg(?=[\s/>])/.test(start)) {
    const prefix = processingInstruction.exec(start) ?? comment.exec(start) ?? doctype.exec(start);
    if (!prefix) return false;
    start = start.slice(prefix[0].length).trimStart();
  }
  // A whole document: the root closes at the end, before any trailing comments or processing instructions.
  // "<svg width=…>" alone, or prose after "<svg", is not a drawing.
  let end = start.trimEnd();
  for (let i = 0; (end.endsWith('-->') || end.endsWith('?>')) && i < 64; i++) {
    const open = end.lastIndexOf(end.endsWith('-->') ? '<!--' : '<?');
    if (open <= 0) return false;
    end = end.slice(0, open).trimEnd();
  }
  return /<\/(?:[A-Za-z_][\w.-]*:)?svg\s*>$/.test(end) || /^<[^>]*\/>$/.test(end);
}

/** The browser's own XML parser: a pasted document that is not well-formed would only fail to import. */
function wellFormed(text: string) {
  if (typeof DOMParser === 'undefined') return true;
  const doc = new DOMParser().parseFromString(text, 'image/svg+xml');
  // Firefox makes the error the document element; Chromium puts an XHTML parsererror inside the root.
  return doc.documentElement.localName === 'svg'
    && doc.getElementsByTagNameNS('http://www.w3.org/1999/xhtml', 'parsererror').length === 0;
}

// Each pasted text gets a name of its own (pasted-1.svg, pasted-2.svg, ...): importing a name again replaces that
// name's parts, and a failed import removes them, so a shared name would let one paste undo another.
let pastes = 0;

export function pastedDrawings(data: DataTransfer): File[] {
  const files = Array.from(data.files).filter(file => /\.(svg|dxf)$/i.test(file.name));
  if (files.length) return files;
  for (const type of ['image/svg+xml', 'text/plain']) {
    const text = data.getData(type).trim();
    if (isSvgDocument(text) && wellFormed(text)) return [new File([text], `pasted-${++pastes}.svg`, { type: 'image/svg+xml' })];
  }
  return [];
}

/** Text on the clipboard that can be rows of a parts list; empty for a drawing's source, or for words alone. */
export function pastedRows(data: DataTransfer): string {
  const text = data.getData('text/plain').trim();
  return /\d/.test(text) && !text.startsWith('<') && text.length < 1_000_000 ? text : '';
}
