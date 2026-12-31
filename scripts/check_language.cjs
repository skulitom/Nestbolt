// Compare the sentences the browser app shows with their Chinese, web/src/zh.json, and look for the words of
// web/src/zh-engine.json in the engine.
// usage: node scripts/check_language.cjs [--list]
// Needs the npm packages in web/. It reads the sentences from the TypeScript syntax tree, as web/src/language.ts looks
// them up: {} is a value or an element inside the sentence, {a|b} a choice of words. A sentence without an entry is
// shown in English, so run this before a release, not for every change. Exit code 1 when something is missing or wrong.
// It cannot tell a single lower-case word from a key; the ones that are shown are in ALSO.
const fs = require('node:fs'), path = require('node:path');
const web = path.join(__dirname, '..', 'web');
const ts = require(path.join(web, 'node_modules', 'typescript'));

const SHOWN_ATTRIBUTE = new Set(['title', 'aria-label', 'placeholder', 'hint', 'label', 'alt', 'heading', 'text', 'summary', 'note', 'name', 'data-label']);
// Calls, properties and attributes whose text nobody reads on the page.
const HIDDEN_CALL = /^(addEventListener|removeEventListener|querySelector|querySelectorAll|getElementById|closest|matches|createElement|createElementNS|setAttribute|getAttribute|removeAttribute|hasAttribute|postMessage|getItem|setItem|removeItem|startsWith|endsWith|includes|indexOf|lastIndexOf|split|test|exec|setProperty|removeProperty|getPropertyValue|onStep|call|matchMedia|URL|RegExp|TextDecoder|Set|require|open|transaction|objectStore|createObjectStore|index|toLocaleString|localeCompare|getContext|observe|has|get|fetch|execCommand|setData|getData|padStart|padEnd|normalize|DOMParser|parseFromString|contains|toggle|join|replace|replaceAll)$/;
const HIDDEN_PROPERTY = /^(type|kind|mode|class|style|format|accept|id|value|role|key|code|algorithm|mime|method|transform|fill|stroke|behavior|block|inline|credentials|cache|d|viewBox|width|height|cursor|display|pointerEvents|schema|version|to|preset|units|rel|href|tag|event|keyPath|durability|gridTemplateColumns|aspectRatio)$/;
// Not on the page, or a name that stays: file, then text.
const NOT = [/^fault\.ts /, /^language\.ts /, /^translation-note\.tsx /, /^boards\.ts \{\}-\{\}-/, /^pricing\.ts \{\}x\{\}/, /^export-names\.ts \{\}-sheet-/, / AbortError$/,
  /^engraving\.ts geometry on layer/, /^order-csv\.ts Pasted cells/, /^webtool\.ts pasted-/, /^\S+ (Nestbolt|LightBurn|SVG|DXF|USD|Glowforge|ZIP|Shift\+R)$/];
const ALSO = { 'app.tsx': ['0/180° (grain)', '90/270° (grain)', '{} sheets', 'w, wide', 'h, high'], 'boards.ts': ['{} {is|are} {}'],
  'check-dialog.tsx': ['folder', 'file'], 'engraving.ts': ['text'], 'import-choices.ts': ['layer', 'colour'],
  'pricing.ts': ['sheet', 'part'], 'quantities.ts': ['it', 'its', 'them', 'their'] };

const letters = /[A-Za-z]{2,}/;
const isString = (n) => ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n);
const isTextNode = (n) => isString(n) || ts.isTemplateExpression(n);
const bare = (n) => { while (ts.isParenthesizedExpression(n) || ts.isAsExpression(n)) n = n.expression; return n; };
const oneSpace = (text) => text.replace(/\s+/g, ' ').trim();
/** As JSX does it: a line break and the spaces around it vanish at the ends and are one space inside. */
const jsxText = (text) => {
  const lines = text.split(/\r?\n/);
  return lines.map((line, i) => {
    line = line.replace(/\t/g, ' ');
    if (i) line = line.replace(/^ +/, '');
    return i < lines.length - 1 ? line.replace(/ +$/, '') : line;
  }).filter(Boolean).join(' ').replace(/&amp;/g, '&').replace(/&nbsp;/g, '\u00a0');
};

/** Every sentence of one file, as [key, line]. */
function sentences(file) {
  const source = ts.createSourceFile(file, fs.readFileSync(path.join(web, file), 'utf8'), ts.ScriptTarget.Latest, true,
    file.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
  const found = [], seen = new Set(), attributes = [], also = ALSO[path.basename(file)] ?? [];
  let inside = []; // elements in the sentence at hand; they are read on their own after it
  const add = (n, text) => {
    text = oneSpace(text);
    if (letters.test(text.replace(/\{[^{}]*\}/g, (m) => (m.includes('|') ? m : ' '))))
      found.push([text, source.getLineAndCharacterOfPosition(n.getStart()).line + 1]);
  };
  const tag = (n) => (ts.isJsxElement(n) ? n.openingElement.tagName.getText() : '');

  /** The text of a node, with {} for a value. */
  function compose(n) {
    if (ts.isJsxText(n)) return jsxText(n.text);
    if (isString(n)) { seen.add(n); return n.text; }
    if (ts.isTemplateExpression(n)) {
      seen.add(n);
      return n.head.text + n.templateSpans.map((s) => hole(s.expression) + s.literal.text).join('');
    }
    if (ts.isJsxExpression(n)) return n.expression ? hole(n.expression) : '';
    if (ts.isJsxElement(n)) { elementAttributes(n.openingElement); inside.push(n); return '{}'; }
    if (ts.isJsxFragment(n)) { inside.push(n); return '{}'; }
    if (ts.isJsxSelfClosingElement(n)) { elementAttributes(n); return '{}'; }
    return ts.isParenthesizedExpression(n) ? compose(n.expression) : hole(n);
  }
  function hole(e) {
    e = ts.isParenthesizedExpression(e) ? bare(e) : e;
    if (isTextNode(e)) return compose(e);
    if (ts.isConditionalExpression(e)) {
      const branches = [e.whenTrue, e.whenFalse].map((b) => (ts.isParenthesizedExpression(b) ? bare(b) : b));
      if (branches.some((b) => isTextNode(b) || ts.isConditionalExpression(b) || ts.isJsxFragment(b))) {
        const words = branches.map((b) => (b.kind === ts.SyntaxKind.NullKeyword ? '' : compose(b)));
        visit(e.condition);
        return `{${words.join('|')}}`;
      }
    }
    if (ts.isBinaryExpression(e) && /^(&&|\|\||\?\?)$/.test(e.operatorToken.getText()) && isTextNode(e.right)) {
      visit(e.left);
      return `{${compose(e.right)}}`;
    }
    visit(e);
    return '{}';
  }
  function elementAttributes(open) {
    if (seen.has(open)) return;
    seen.add(open);
    for (const a of open.attributes.properties) {
      if (!ts.isJsxAttribute(a)) { visit(a); continue; }
      const name = a.name.getText(), value = a.initializer;
      if (!value) continue;
      if (SHOWN_ATTRIBUTE.has(name) && (name !== 'name' || /^[A-Z]/.test(open.tagName.getText()))) {
        if (ts.isJsxExpression(value)) whole(value.expression); else add(a, compose(value));
      } else if (ts.isJsxExpression(value) && value.expression) { attributes.push(name); visit(value.expression); attributes.pop(); }
    }
  }
  /** An expression that is shown by itself: each branch is a sentence of its own. */
  function whole(e) {
    e = bare(e);
    if (isTextNode(e)) add(e, compose(e));
    else if (ts.isConditionalExpression(e)) { visit(e.condition); whole(e.whenTrue); whole(e.whenFalse); }
    else if (ts.isBinaryExpression(e) && /^(&&|\|\||\?\?)$/.test(e.operatorToken.getText())) { visit(e.left); whole(e.right); }
    else visit(e);
  }
  /** Whether a string in the code is clearly not shown. */
  function hidden(n) {
    let child = n, p = n.parent;
    while (ts.isParenthesizedExpression(p) || ts.isAsExpression(p) || ts.isSatisfiesExpression(p)
      || (ts.isConditionalExpression(p) && child !== p.condition)) { child = p; p = p.parent; }
    const called = (c) => (ts.isPropertyAccessExpression(c.expression) ? c.expression.name.text : c.expression.getText());
    const isCall = (c) => ts.isCallExpression(c) || ts.isNewExpression(c);
    if (ts.isExportDeclaration(p) || ts.isElementAccessExpression(p) || ts.isCaseClause(p)) return true;
    if (ts.isPropertyAssignment(p) && (p.name === child || HIDDEN_PROPERTY.test(p.name.getText()))) return true;
    if (ts.isBinaryExpression(p) && /^(===|!==|==|!=|in)$/.test(p.operatorToken.getText())) return true;
    if (isCall(p) && HIDDEN_CALL.test(called(p))) return true;
    if (ts.isArrayLiteralExpression(p)) {
      const q = p.parent;
      if ((isCall(q) && HIDDEN_CALL.test(called(q))) || (ts.isPropertyAccessExpression(q) && HIDDEN_CALL.test(q.name.text))
        || (ts.isAsExpression(q) && /const/.test(q.type.getText()))) return true;
    }
    return attributes.length > 0 && !attributes.at(-1).startsWith('on');
  }
  function visit(n) {
    if (!n || seen.has(n) || ts.isTypeNode(n) || ts.isInterfaceDeclaration(n) || ts.isTypeAliasDeclaration(n) || ts.isImportDeclaration(n)) return;
    if (ts.isJsxElement(n) || ts.isJsxFragment(n)) {
      if (ts.isJsxElement(n)) elementAttributes(n.openingElement);
      seen.add(n);
      if (n.children.some((c) => ts.isJsxText(c) && letters.test(c.text))) {
        const outside = inside;
        inside = [];
        add(n, n.children.map(compose).join(''));
        const later = inside;
        inside = outside;
        for (const element of later) { seen.delete(element); visit(element); }
      } else for (const c of n.children) if (ts.isJsxExpression(c) && c.expression) whole(c.expression); else visit(c);
    } else if (ts.isJsxSelfClosingElement(n)) elementAttributes(n);
    else if (isTextNode(n)) {
      const isHidden = hidden(n), text = oneSpace(compose(n)), own = text.replace(/\{[^{}|]*\}/g, ' ').trim();
      if (isHidden) return;
      let up = n.parent;
      while (ts.isParenthesizedExpression(up) || ts.isConditionalExpression(up)) up = up.parent;
      const isThrown = ts.isNewExpression(up) && /(Error|Exception)$/.test(up.expression.getText());
      const isSentence = ((own.match(/[A-Za-z’']+/g) ?? []).length >= 2 && own.includes(' ')) || /^[A-Z][a-z]+/.test(own) || own.endsWith('…');
      const isStyle = /^[\w-]+(\s*[:;,]\s*[\w#.()%-]+)+;?$/.test(own);
      if (isThrown || (isSentence && !isStyle) || also.includes(text)) add(n, text);
    } else ts.forEachChild(n, visit);
  }
  visit(source);
  return found.filter(([text]) => !NOT.some((not) => not.test(`${path.basename(file)} ${text}`)));
}

/** The choices of each brace of a key, in the order they open; null for a value. */
function braces(key) {
  const open = [], all = [];
  [...key].forEach((c, i) => {
    if (c === '{') { const brace = { cuts: [i] }; open.push(brace); all.push(brace); }
    else if (c === '|') open.at(-1)?.cuts.push(i);
    else if (c === '}') open.pop().end = i;
  });
  return all.map(({ cuts, end }) => (cuts.length < 2 ? null : cuts.map((from, i) => key.slice(from + 1, cuts[i + 1] ?? end))));
}

/** A choice as it can read, with the choices inside it made: "Open it {here|there} too." is two sentences. Those with a value
 * inside are left out: the page looks them up with the value filled in. */
function readings(choice) {
  const inner = /\{([^{}]*)\}/.exec(choice);
  if (!inner) return [choice.trim()];
  if (!inner[1].includes('|')) return [];
  return inner[1].split('|').flatMap((word) => readings(choice.replace(inner[0], () => word)));
}

const keys = new Map();
for (const folder of ['src', 'offline']) for (const name of fs.readdirSync(path.join(web, folder)).sort()) {
  if (/\.tsx?$/.test(name) && !name.endsWith('.d.ts') && name !== 'bench.ts')
    for (const [key, line] of sentences(`${folder}/${name}`)) if (!keys.has(key)) keys.set(key, `web/${folder}/${name}:${line}`);
}
const examples = 'public/examples/examples.json';
for (const { title, summary } of JSON.parse(fs.readFileSync(path.join(web, examples), 'utf8'))) // as app.tsx shows them
  for (const key of [title[0].toUpperCase() + title.slice(1), summary]) keys.set(key, `web/${examples}`);
if (process.argv.includes('--list')) {
  console.log(JSON.stringify([...keys].map(([key, at]) => ({ key, at })), null, 1));
  process.exit(0);
}

const table = JSON.parse(fs.readFileSync(path.join(web, 'src/zh.json'), 'utf8'));
const taken = new Set(); // words of a choice that a translation prints
let missing = 0, wrong = 0;
const report = (what, at, text) => console.error(`${what}: ${at}  ${text}`);
for (const [key, at] of keys) {
  const to = table[key], all = braces(key);
  if (!to?.trim()) { missing++; report('no translation', at, key); continue; }
  for (const [, n, end] of to.matchAll(/\{(\d+)([?}])/g)) {
    if (n < 1 || n > all.length) { wrong++; report(`no brace ${n} in the sentence`, at, to); continue; }
    if (end !== '}') continue;
    for (const word of (all[n - 1] ?? []).flatMap(readings)) {
      if (!/[A-Za-z]/.test(word)) continue;
      taken.add(word);
      if (!table[word]) { wrong++; report('a word that the translation prints has none', at, word); }
    }
  }
  all.forEach((choices, i) => { if (!choices && !new RegExp(`\\{${i + 1}[?}]`).test(to)) { wrong++; report(`value ${i + 1} is not in the translation`, at, key); } });
}
// The engine's messages: their words are still in its source. Rust continues a string on the next line after a backslash.
const rust = fs.readdirSync(path.join(__dirname, '..', 'crates/core/src'), { recursive: true }).filter((f) => f.endsWith('.rs'))
  .map((f) => fs.readFileSync(path.join(__dirname, '..', 'crates/core/src', f), 'utf8').replace(/\\\r?\n\s*/g, '')).join('\n');
for (const key of Object.keys(JSON.parse(fs.readFileSync(path.join(web, 'src/zh-engine.json'), 'utf8')))) {
  const gone = key.split(/\{[^{}]*\}|[{}|]| mm²?/).filter((words) => words.trim().length > 7 && !rust.includes(words.trim()));
  if (gone.length) { wrong++; report('not in the engine any more', 'web/src/zh-engine.json', gone.join(' … ')); }
}
const stale = Object.keys(table).filter((key) => !keys.has(key) && !taken.has(key));
for (const key of stale) report('not in the app any more', 'web/src/zh.json', key);
console.log(`${keys.size} sentences: ${missing} without a translation, ${wrong} faults, ${stale.length} entries left over`);
process.exit(missing || wrong || stale.length ? 1 : 0);
