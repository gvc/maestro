// The effects of the cyber look: what an event plays over the page, with the words and the times of
// the TUI (`src/tui/cyber.rs`). React does not know about them, so an effect never holds up a change
// of the page. The plain look has none.

import type { Page } from '../types';
import { charsOf, color, play } from './noise';
import words from './words.json';

type Tone = 'cool' | 'gold' | 'orange' | 'moss';

const STRIP_MS = 1100;
/** The time that the strip takes to open, and to close. `cyber.css` has it too. */
const OPEN_MS = 110;
const LETTER_MS = 14;

const root = document.documentElement;
/** A hidden page draws no frames. */
const on = () => root.dataset.look === 'cyber' && !document.hidden;

/** Whether the user asks the system for less motion. */
export const still = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches;

export type Change =
  | { what: 'done'; id: string; merged: boolean }
  | { what: 'waiting' | 'ready'; id: string };

/** What maestro does with an agent. It is no state of the agent. */
const BUSY = ['launching', 'resuming', 'merging'];

/** The changes from `old` to `next` that have an effect. */
export function changes(old: Page, next: Page): Change[] {
  const before = new Map(old.tasks.map((t) => [t.id, t]));
  return next.tasks.flatMap((t): Change[] => {
    const was = before.get(t.id);
    if (!was) return [];
    const { id, agent } = t;
    if (t.status === 'done') {
      const pr = (t.launch ?? was.launch)?.pr;
      return was.status === 'done' ? [] : [{ what: 'done', id, merged: pr?.state === 'merged' }];
    }
    if (agent === was.agent || BUSY.includes(was.agent ?? '')) return [];
    if (agent === 'waiting') return [{ what: 'waiting', id }];
    // The first state of an agent is ready too. Its start has an effect already.
    return agent === 'ready' && was.agent ? [{ what: 'ready', id }] : [];
  });
}

/** Calls `draw`, which changes the page from `old` to `next`, and shows what happened. */
export function drawChange(old: Page, next: Page, draw: () => void) {
  if (old.look !== next.look) return sweep(draw);
  if (!on()) return draw();
  const all = changes(old, next);
  for (const { what, id } of all) if (what === 'done') burst(id); // its row is still there
  draw();
  for (const change of all) {
    if (change.what === 'done') showDone(change.id, change.merged);
    // A question waits for the user, so its light stays longest.
    else if (change.what === 'waiting') flash(change.id, 'orange', 900);
    else flash(change.id, 'moss', 600);
  }
}

/** The new look replaces the old one from top to bottom. `cyber.css` has the motion. */
function sweep(draw: () => void) {
  if (!document.startViewTransition || document.hidden || still()) return draw();
  // Another sweep cuts this one short.
  document.startViewTransition(draw).ready.catch(() => {});
}

/** Task `id` launches, or its agent resumes. */
export function showLaunch(id: string) {
  strip('cool', pick('launch'), id);
}

/** The agent of task `id` started. */
export function showStarted(id: string) {
  strip('gold', pick('started'), `${id} RUNNING`);
  flash(id, 'gold', 600);
}

function showDone(id: string, merged: boolean) {
  const said = merged ? pick('done', 'merged') : pick('done');
  strip('moss', said, `${id} ${merged ? 'MERGED' : 'DONE'}`);
}

/** Another view is open: its text comes out of the noise from left to right. */
export function showView() {
  if (!on() || still()) return;
  for (const name of ['list', 'details']) {
    const panel = document.querySelector(`.${name}`);
    if (!panel) continue;
    play({
      name,
      chars: charsOf(panel),
      ms: 220,
      shows: ({ turn, box }, over) =>
        turn * 0.75 + (box.left / innerWidth) * 0.25 > over ? 'noise' : 'text',
      color: fixed('faint'),
      hides: panel,
    });
  }
}

/** The line at the bottom has a new text. */
export function showNotice() {
  const line = document.querySelector('.status p');
  if (!line || !on() || still()) return;
  const [cool, red] = [color('cool'), color('red')];
  play({
    name: 'notice',
    chars: charsOf(line),
    ms: 380,
    shows: (_, over) => (Math.random() < 0.35 * (1 - over) ? 'noise' : 'text'),
    color: () => (Math.random() < 0.5 ? cool : red),
    hides: line,
  });
}

/** The row of task `id`, which is about to go, breaks up. */
function burst(id: string) {
  const row = document.getElementById(`row-${id}`);
  const list = row?.closest('.list');
  if (!row || !list || still()) return;
  play({
    chars: charsOf(row, list),
    ms: 420,
    shows: ({ turn }, over) => {
      const at = over * 1.2;
      if (turn >= at) return 'text';
      return turn < at - 0.35 ? 'blank' : 'noise';
    },
    color: fixed('neon'),
    behind: color('page'),
  });
}

/** The row of task `id` lights up and fades in two beats. */
function flash(id: string, tone: Tone, ms: number) {
  if (!on()) return;
  const frames = [0, 0.25, 0.5, 0.75, 1].map((over) => {
    const beat = 0.75 + 0.25 * Math.cos(over * Math.PI * 4);
    const light = `color-mix(in srgb, var(--${tone}) ${45 * (1 - over) * beat}%, transparent)`;
    return { boxShadow: `inset 0 0 0 100px ${light}` };
  });
  document.getElementById(`row-${id}`)?.animate?.(frames, ms);
}

/** Opens the words of an event across the middle of the list, and closes them. */
function strip(tone: Tone, said: string, about: string) {
  const list = document.querySelector('.list')?.getBoundingClientRect();
  if (!on() || !list) return;
  document.querySelector('.strip')?.remove();
  const line = document.createElement('div');
  line.className = 'strip';
  line.setAttribute('aria-hidden', 'true');
  line.style.setProperty('--tone', `var(--${tone})`);
  line.style.left = `${list.left}px`;
  line.style.width = `${list.width}px`;
  line.style.top = `${list.top + list.height / 2}px`;
  const bold = document.createElement('strong');
  bold.textContent = said;
  const rest = document.createElement('span');
  rest.textContent = about;
  line.append(bold, rest);
  document.body.append(line);
  setTimeout(() => line.remove(), STRIP_MS);
  if (still()) return;
  // The words come out of the noise when the strip is open.
  line.setAttribute('data-noise', '');
  setTimeout(() => {
    if (!line.isConnected) return;
    const letters = said.replaceAll(' ', '').length;
    const ms = letters * LETTER_MS;
    play({
      name: 'strip',
      chars: charsOf(line),
      ms,
      shows: (_, over, i) => (i < letters && i * LETTER_MS > over * ms ? 'noise' : 'text'),
      hides: line,
    });
  }, OPEN_MS);
}

const fixed = (name: string) => {
  const value = color(name);
  return () => value;
};

const last = new Map<string, string>();

/** One of the words for an event, at random, but never the same twice in a row. */
function pick(...lists: (keyof typeof words)[]): string {
  const event = lists[0]!;
  const all = lists.flatMap((name) => words[name]).filter((w) => w !== last.get(event));
  const said = all[Math.floor(Math.random() * all.length)]!;
  last.set(event, said);
  return said;
}
