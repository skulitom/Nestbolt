// Which text or number box is being typed in. The history needs it twice: what is typed in one visit to a box is one
// step, and while a box holds what was typed, Ctrl+Z is the browser's own. Watching the page once means that no box
// has to say so itself.

type Box = HTMLInputElement | HTMLTextAreaElement;
const TYPED = /^(text|number|search|email|tel|url|password)$/;
const isBox = (target: EventTarget | null): target is Box =>
  target instanceof HTMLTextAreaElement || (target instanceof HTMLInputElement && TYPED.test(target.type));

/** The box with the focus, what it held before the typing began, and whether anything was typed. */
let visit: { box: Box; text: string | null; typed: boolean } | null = null;
let handling = false;

export function watchTyping(): () => void {
  const enter = ({ target }: Event) => { visit = isBox(target) ? { box: target, text: target.value, typed: false } : null; };
  const leave = () => { visit = null; };
  const start = ({ target }: Event) => { if (visit?.box === target && !visit.typed) visit.text = visit.box.value; };
  const before = ({ target }: Event) => {
    if (!isBox(target)) return;
    if (visit?.box !== target) visit = { box: target, text: null, typed: false };
    visit.typed = true;
    handling = true;
  };
  const after = () => { handling = false; };
  addEventListener('focusin', enter);
  addEventListener('focusout', leave);
  addEventListener('beforeinput', start, true);
  addEventListener('input', before, true);
  addEventListener('input', after);
  return () => {
    removeEventListener('focusin', enter);
    removeEventListener('focusout', leave);
    removeEventListener('beforeinput', start, true);
    removeEventListener('input', before, true);
    removeEventListener('input', after);
  };
}

/** While a box handles what is typed in it: this visit to it, the same one until the focus leaves. */
export const typedIn = (): object | undefined => (handling && visit ? visit : undefined);

/** Whether Ctrl+Z (`back`) or its opposite is the browser's: in a box with typed text to take back or put back. */
export const isBrowsers = (target: EventTarget | null, back: boolean): boolean =>
  !!visit && visit.box === target && visit.typed && !(back && visit.box.value === visit.text);

/** The job went a step back or forward, and the box with it: what it shows now was not typed. */
export function notTyped() { if (visit) visit.typed = false; }
