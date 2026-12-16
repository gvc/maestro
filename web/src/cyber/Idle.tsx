// What moves while nothing happens, as in the TUI. It stops while another window has the focus, so
// that the page does not distract you from that one.

import { useEffect, useRef, useState } from 'react';

import { still } from './effects';
import { penOf, symbol } from './noise';

const FOCUS_MS = 500;
const STEP_MS = 100;

/** Whether the idle motion runs. `cyber.css` moves what has no component while `data-moving` is
 * there. */
export function useMoving(cyber: boolean): boolean {
  const [moving, setMoving] = useState(false);
  useEffect(() => {
    if (!cyber) return setMoving(false);
    const check = () => setMoving(document.hasFocus() && !still());
    check();
    // The page gets no event when the focus goes from the frame of a pull request to another window.
    const timer = setInterval(check, FOCUS_MS);
    return () => clearInterval(timer);
  }, [cyber]);
  useEffect(() => {
    document.documentElement.toggleAttribute('data-moving', moving);
  }, [moving]);
  return moving;
}

/** Faint characters that fall through the blank part of the list: more of them while more agents
 * work. */
export function Rain({ working }: { working: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const share = 0.08 + 0.048 * Math.min(working, 4);
  useEffect(() => {
    const timer = setInterval(() => drawRain(canvas.current!, performance.now(), share), STEP_MS);
    return () => clearInterval(timer);
  }, [share]);
  return <canvas ref={canvas} className="rain" aria-hidden="true" />;
}

// The size of a cell, in pixels.
const WIDTH = 10;
const HEIGHT = 18;
const TAIL = 4;

function drawRain(canvas: HTMLCanvasElement, clock: number, share: number) {
  const { clientWidth, clientHeight } = canvas;
  const pen = penOf(canvas, clientWidth, clientHeight);
  const rows = Math.floor(clientHeight / HEIGHT);
  if (!pen || rows < 2) return;
  const style = getComputedStyle(canvas);
  pen.font = style.font;
  pen.fillStyle = style.color;
  const cycle = rows + TAIL + 14;
  for (let x = 1; x < clientWidth / WIDTH - 1; x++) {
    const pace = 260 * (0.8 + 0.7 * noise(x, 7, 0));
    const tick = Math.floor(clock / pace) + Math.floor(noise(x, 3, 0) * 500);
    const [run, at] = [Math.floor(tick / cycle), tick % cycle];
    if (noise(x, run, 1) > share) continue;
    for (let k = 0; k < TAIL; k++) {
      const y = at - k;
      if (y < 0 || y >= rows) continue;
      pen.globalAlpha = 0.34 * (1 - k / TAIL);
      pen.fillText(symbol(noise(x, y, run)), x * WIDTH, (y + 1) * HEIGHT);
    }
  }
}

/** A number from 0 up to 1 that looks random and is the same for the same arguments. */
function noise(a: number, b: number, c: number): number {
  let h = Math.imul(a, 0x9e3779b1) ^ Math.imul(b, 0xc2b2ae3d) ^ Math.imul(c, 0x165667b1);
  h = Math.imul(h ^ (h >>> 15), 0xd6e8feb9);
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
  return ((h ^ (h >>> 16)) >>> 0) / 2 ** 32;
}
