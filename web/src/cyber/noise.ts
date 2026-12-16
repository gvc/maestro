// Text that turns into noise and back. The noise is drawn over the page, which keeps its text.

// Single sounds of half-width katakana, which say nothing, and hex digits in the light mode, which
// has no Japanese.
const KATAKANA = [...'ｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜﾝ'];
const HEX = [...'0123456789ABCDEF'];

/** A symbol of the noise: `at` is from 0 up to 1. */
export function symbol(at = Math.random()): string {
  const set = document.documentElement.dataset.theme === 'light' ? HEX : KATAKANA;
  return set[Math.floor(at * set.length)]!;
}

/** The value of a color of the page, as `faint`. */
export function color(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(`--${name}`);
}

/** Makes the canvas sharp at `width` by `height` CSS pixels, and returns its blank pen. */
export function penOf(canvas: HTMLCanvasElement, width: number, height: number) {
  const pen = canvas.getContext('2d');
  // A new size also clears the canvas.
  canvas.width = width * devicePixelRatio;
  canvas.height = height * devicePixelRatio;
  pen?.scale(devicePixelRatio, devicePixelRatio);
  return pen;
}

/** A character on screen. */
interface Char {
  text: string;
  box: DOMRect;
  font: string;
  color: string;
  /** Its turn among the others, from 0 up to 1, at random. */
  turn: number;
}

const within = (box: DOMRect, area: DOMRect) =>
  box.left >= area.left - 1 &&
  box.right <= area.right + 1 &&
  box.bottom > area.top &&
  box.top < area.bottom;

/** The characters of `root` that are on screen, in the order of the text. `panel` is the element
 * that scrolls them. */
export function charsOf(root: Element, panel = root): Char[] {
  const chars: Char[] = [];
  const area = panel.getBoundingClientRect();
  const range = document.createRange();
  const texts = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  while (texts.nextNode()) {
    const node = texts.currentNode as Text;
    const parent = node.parentElement!;
    const around = parent.getBoundingClientRect();
    if (around.bottom < Math.max(0, area.top) || around.top > Math.min(innerHeight, area.bottom)) {
      continue;
    }
    const style = getComputedStyle(parent);
    const upper = style.textTransform === 'uppercase';
    let at = 0;
    for (const text of node.data) {
      range.setStart(node, at);
      at += text.length;
      range.setEnd(node, at);
      if (!text.trim()) continue;
      const box = range.getBoundingClientRect();
      // A row cuts a long title, and the cut characters have a place too.
      if (box.width === 0 || !within(box, area) || !within(box, around)) continue;
      chars.push({
        text: upper ? text.toUpperCase() : text,
        box,
        font: style.font,
        color: style.color,
        turn: Math.random(),
      });
    }
  }
  return chars;
}

interface Noise {
  /** Noise of the same name ends when this one starts. */
  name?: string;
  chars: Char[];
  ms: number;
  /** What character `i` shows when the share `over` of the time, from 0 to 1, has passed. */
  shows: (char: Char, over: number, i: number) => 'text' | 'noise' | 'blank';
  /** The color of the noise. Without one, it has that of the character. */
  color?: () => string;
  /** The element whose text hides meanwhile. */
  hides?: Element;
  /** The color behind each character that is not blank. */
  behind?: string;
}

const STEP_MS = 1000 / 30;
const playing = new Map<string, () => void>();

/** Draws `chars` for a moment, some of them as noise. */
export function play({ name, chars, ms, shows, color, hides, behind }: Noise) {
  if (name) playing.get(name)?.();
  const canvas = document.createElement('canvas');
  canvas.className = 'noise';
  canvas.setAttribute('aria-hidden', 'true');
  const pen = penOf(canvas, innerWidth, innerHeight);
  if (!pen) return;
  pen.textBaseline = 'middle';
  pen.textAlign = 'center';
  hides?.setAttribute('data-noise', '');
  document.body.append(canvas);

  let frame = 0;
  const end = () => {
    cancelAnimationFrame(frame);
    canvas.remove();
    hides?.removeAttribute('data-noise');
    if (name) playing.delete(name);
  };
  if (name) playing.set(name, end);
  const start = performance.now();
  let last = -STEP_MS;
  const draw = (now: number) => {
    const at = Math.max(0, now - start);
    if (at >= ms) return end();
    frame = requestAnimationFrame(draw);
    if (at - last < STEP_MS) return;
    last = at;
    pen.clearRect(0, 0, innerWidth, innerHeight);
    chars.forEach((char, i) => {
      const what = shows(char, at / ms, i);
      if (what === 'blank') return;
      const { left, top, width, height } = char.box;
      if (behind) {
        pen.fillStyle = behind;
        pen.fillRect(left, top, width, height);
      }
      pen.font = char.font;
      pen.fillStyle = what === 'noise' && color ? color() : char.color;
      const text = what === 'noise' ? symbol() : char.text;
      pen.fillText(text, left + width / 2, top + height / 2);
    });
  };
  draw(start);
}
