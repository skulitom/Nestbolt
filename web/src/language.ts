// The app in Chinese, a preview: `?lang=zh` in the address shows it, and nothing in the app leads there yet.
// Every sentence stays English in the code, in projects, in CSVs and in the messages that modules compare. Only what is
// put on the page is looked up in chinese.ts, here, where Preact makes an element. A sentence without an entry stays
// English. `node scripts/check_language.cjs` lists those.
import { Fragment, options, type VNode } from 'preact';

/** An English sentence to its translation. In a key, {} is a value and {a|b} a choice of words. In the translation, {1},
 * {2} ... are the key's braces in the order they open, and {2?more} is `more` when the second one is not empty. A choice
 * of words is looked up in the table itself. */
export type Table = Record<string, string>;

const asked = typeof location === 'undefined' ? null : new URLSearchParams(location.search).get('lang');
export const language: 'en' | 'zh' = asked && /^zh(?![a-z])/i.test(asked) ? 'zh' : 'en';

/** For an element whose own text, and title, is a name that somebody chose, such as a layer called "Cut": `<td {...NAME}>`.
 * It says nothing about the elements inside. An English page gets no attribute, since a browser's own translation would
 * then skip those too. */
export const NAME: { translate?: false } = language === 'en' ? {} : { translate: false };

const CHINESE = /^[\u4e00-\u9fff]+$/;
const SHOWN = ['title', 'aria-label', 'placeholder', 'data-label'] as const;
const escape = (s: string) => s.replace(/[\\^$.*+?()[\]{}|]/g, '\\$&');

/** A value: anything that does not run into the next sentence. */
const VALUE = '((?:(?![.!?] [A-Z])[\\s\\S])+?)';
/** The pattern of a key: "{} part{|s} of {}" is ^(.+?) part(|s) of (.+?)$. */
function pattern(key: string, value = VALUE): string {
  let out = '', at = 0;
  while (at < key.length) {
    if (key[at] !== '{') {
      const next = key.indexOf('{', at), end = next < 0 ? key.length : next;
      out += escape(key.slice(at, end));
      at = end;
      continue;
    }
    let depth = 0, end = at;
    const cuts = [at];
    do {
      if (key[end] === '{') depth++;
      else if (key[end] === '}') depth--;
      else if (key[end] === '|' && depth === 1) cuts.push(end);
      end++;
    } while (depth);
    const choices = cuts.map((from, i) => key.slice(from + 1, cuts[i + 1] ?? end - 1));
    // Plain words before values, which would take the words too. The braces stay in their order.
    const plainFirst = [...choices.filter((c) => !c.includes('{')), ...choices.filter((c) => c.includes('{'))];
    out += choices.length < 2 ? value : `(${plainFirst.map((c) => pattern(c, value)).join('|')})`;
    at = end;
  }
  return out;
}

/** The words of a key outside its braces, in order. */
function fixedWords(key: string): string[] {
  const parts = [''];
  let depth = 0;
  for (const c of key) {
    if (c === '{') { if (!depth++) parts.push(''); } else if (c === '}') depth--;
    else if (!depth) parts[parts.length - 1] += c;
  }
  return parts;
}

const startsWithWords = (key: string) => /^[A-Za-z]{3}/.test(key);

/** Whether a key has too few words of its own to tell its sentences from others, such as "{} {sheet|sheets}". Its values
 * are numbers then: "3 sheets" is one of its sentences, "Save these sheets" is not. */
const isLoose = (key: string) => key.includes('{') && !startsWithWords(key) && fixedWords(key).join('').replace(/[^A-Za-z]/g, '').length < 5;

/** The whole text that a key stands for. An error at the end of a message, "Could not open {}: {}", can be several sentences. */
function wholePattern(key: string): RegExp {
  if (isLoose(key)) return new RegExp(`^${pattern(key, '([\\d.,]+)')}$`);
  return new RegExp(startsWithWords(key) && key.endsWith('{}') ? `^${pattern(key.slice(0, -2))}([\\s\\S]+?)$` : `^${pattern(key)}$`);
}

/** Whether the words all occur, in order: it rules out nearly every key before its pattern can try a long text in many ways. */
function inOrder(text: string, words: string[]): boolean {
  let at = 0;
  return words.every((word) => { const next = text.indexOf(word, at); at = next + word.length; return next >= 0; });
}

/** The own letters of a key with those of its shortest choices: how sure a match is. */
function letters(key: string): number {
  let text = key;
  for (let before = ''; before !== text;) {
    before = text;
    text = text.replace(/\{([^{}]*)\}/g, (_, choices: string) => choices.split('|').reduce((a, b) => (b.length < a.length ? b : a)));
  }
  return text.replace(/[^A-Za-z]/g, '').length;
}

export function translator(table: Table): (text: string) => string {
  const plain = new Map<string, string>();
  const made: { words: string[]; length: number; test: RegExp; to: string; isChoice: boolean[]; isSure: boolean; isOneWord: boolean }[] = [];
  for (const [key, to] of Object.entries(table)) {
    if (!key.includes('{')) plain.set(key, to);
    else {
      const words = fixedWords(key);
      made.push({ words, length: isLoose(key) ? Infinity : words.join('').length, test: wholePattern(key), to, isSure: letters(key) >= 12,
        isOneWord: startsWithWords(key) && !key.includes(': ') && words.join(' ').match(/[A-Za-z]{2,}/g)?.length === 1,
        isChoice: [...key.matchAll(/\{([^{}|]*\}?)/g)].map((m) => m[1] !== '}') });
    }
  }
  made.sort((a, b) => (a.length === b.length ? 0 : b.length - a.length)); // the most exact sentence first; one with only numbers is exact
  const seen = new Map<string, string>();
  type Made = (typeof made)[number];
  function fill({ to, isChoice }: Made, found: RegExpExecArray): string {
    return to
      .replace(/\{(\d+)\?((?:[^{}]|\{\d+\})*)\}/g, (_, n, more) => (found[Number(n)] ? more : ''))
      .replace(/\{(\d+)\}/g, (_, n) => {
        const value = found[Number(n)] ?? '';
        if (isChoice[Number(n) - 1]) {
          const words = plain.get(value.trim()) ?? value;
          return CHINESE.test(words) ? `\0${words}\0` : words;
        }
        // A name or a number stays. An error, a reason, "3 sheet sizes" and a list of such are looked up.
        if (!/ /.test(value)) return value;
        const parts = value.split(/(; |, (?=(?:one|\d+) [a-z]))/), said = parts.map((one) => say(one, true));
        // A sentence of the engine can have a "; " of its own.
        const whole = said.some((one, i) => i % 2 === 0 && one === parts[i]) ? say(value, true) : value;
        return whole === value ? said.join('') : whole;
      })
      // The spaces of a translation are for numbers and names. Chinese has none between its own words.
      .replace(/([\u4e00-\u9fff]) \0/g, '$1').replace(/\0 ([\u4e00-\u9fff])/g, '$1').replaceAll('\0', '');
  }
  function find(text: string, isValue: boolean): string {
    const to = plain.get(text);
    if (to !== undefined) return to;
    if (text.length > 20000) return text;
    for (const key of made) {
      // A drawing called "Sheet 3 of 5.dxf" is no sentence. "2 parts of lid.dxf" is one, also inside a message.
      if (isValue && !key.isSure && !/^(one|\d+) /.test(text)) continue;
      const found = text.startsWith(key.words[0]) && inOrder(text, key.words) && key.test.exec(text);
      // Nor does a drawing's name, alone or before a warning, stand for "Sheet {}" or "Count {}".
      if (found && !(key.isOneWord && /: |\.[a-z][a-z\d]{2,4}$/i.test(found.at(-1) ?? ''))) return fill(key, found);
    }
    return text;
  }
  function say(text: string, isValue = false): string {
    const [, before, inner, after] = /^(\s*)([\s\S]*?)(\s*)$/.exec(text)!;
    if (!/[A-Za-z]{2}/.test(inner)) return text;
    const asked = (isValue ? '=' : ' ') + inner;
    let to = seen.get(asked);
    if (to === undefined) {
      to = find(inner, isValue);
      if (to === inner) {
        // Several sentences that the app put together: each by itself.
        const parts = inner.split(/(?<=[.!?])\s+(?=[A-Z\d“\ue000-\uf8ff])/);
        const said = parts.map((part) => (parts.length > 1 ? say(part, isValue) : part));
        if (said.some((part, i) => part !== parts[i])) to = said.reduce((all, part) => all + (/[。！？；：，]$/.test(all) ? '' : ' ') + part);
      }
      if (seen.size > 20000) seen.clear();
      seen.set(asked, to);
    }
    return to === inner ? text : before + to + after;
  }
  return (text) => say(text);
}

const isText = (c: unknown) => typeof c === 'string' || typeof c === 'number';

/** JSX hands a sentence over in pieces. Elements inside it are values, and may change places. */
function shown(children: unknown, say: (text: string) => string): unknown {
  if (typeof children === 'string') return say(children);
  if (!Array.isArray(children) || !children.some((c) => typeof c === 'string' && /[A-Za-z]{2}/.test(c))) return children;
  const inside: unknown[] = [];
  // One private-use character stands for each element. A name can have such characters of its own: then the pieces stay.
  const text = children.some((c) => isText(c) && /[\ue000-\uf8ff]/.test(String(c))) ? ''
    : children.map((c) => (isText(c) ? String(c) : c === null || c === undefined || typeof c === 'boolean' ? ''
      : String.fromCharCode(0xe000 + inside.push(c) - 1))).join('');
  const to = say(text);
  // No sentence of its own: words beside a value or an icon are looked up one by one.
  if (to === text) return children.map((c) => (typeof c === 'string' ? say(c) : c));
  return to.split(/([\ue000-\uf8ff])/).map((piece) => (/^[\ue000-\uf8ff]$/.test(piece) ? inside[piece.charCodeAt(0) - 0xe000] : piece));
}

/** Show the page in `table`. */
export function showIn(table: Table, lang: string) {
  const say = translator(table);
  document.documentElement.lang = lang;
  const before = options.vnode;
  options.vnode = (vnode: VNode) => {
    const props = vnode.props as Record<string, unknown> & { children?: unknown };
    if (typeof vnode.type === 'string' || vnode.type === Fragment) {
      const isName = props.translate === false;
      // Without a value of its own, an option's value is its text, which the code compares.
      if (vnode.type === 'option' && props.value === undefined && isText(props.children)) props.value = props.children;
      for (const name of SHOWN) if (typeof props[name] === 'string' && !(isName && name === 'title')) props[name] = say(props[name]);
      if (!isName) props.children = shown(props.children, say);
    }
    before?.(vnode);
  };
}
